//! End-to-end tests for golden-gate enforcement (090), AI Wave 1 with engine
//! number checks (091), AI translation into content language fields (093), and
//! live `WithServiceTokens` authentication in `auth_layer`.

use std::collections::BTreeSet;
use std::sync::Arc;

use aegis_auth::http::HyperClient;
use aegis_model::{
    AssetId, ComponentId, ElementId, ElementKind, ElementRef, Methodology, Op, Project, Provenance,
};
use aegis_server::access::Access;
use aegis_server::ai_gateway::audit::{AiAuditRetention, AiDecision};
use aegis_server::ai_gateway::translate::translate_element_description;
use aegis_server::ai_gateway::wave1::{
    draft_damage_scenario, draft_rating_rationale, draft_report_summary, suggest_threats,
};
use aegis_server::ai_gateway::{
    AiFeature, AiGateway, AiGatewayError, GatewayKey, PolicyRule, ProjectClassification,
    ProviderAdapter, ProviderInput,
};
use aegis_server::auth::Principal;
use aegis_server::auth_layer::{Authn as _, RequestInfo, WithServiceTokens};
use aegis_server::golden::{Gate as GoldenGate, Score, Thresholds, Version as GoldenVersion};
use aegis_server::ids::ProjectId;
use aegis_server::service_accounts::{ServiceAccountStore, TokenScope};
use serde_json::json;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpListener;
use tokio::sync::Mutex;

struct MockLlm {
    base_url: String,
    reply: Arc<Mutex<String>>,
    handle: tokio::task::JoinHandle<()>,
}

impl Drop for MockLlm {
    fn drop(&mut self) {
        self.handle.abort();
    }
}

impl MockLlm {
    async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let reply = Arc::new(Mutex::new("{}".to_owned()));
        let reply_ref = Arc::clone(&reply);
        let handle = tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let reply_ref = Arc::clone(&reply_ref);
                tokio::spawn(async move {
                    let mut buf = vec![0_u8; 32 * 1024];
                    let Ok(n) = sock.read(&mut buf).await else {
                        return;
                    };
                    if n == 0 {
                        return;
                    }
                    let content = reply_ref.lock().await.clone();
                    let body = json!({
                        "choices": [{ "message": { "content": content } }]
                    })
                    .to_string();
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                });
            }
        });
        Self {
            base_url: format!("http://{addr}"),
            reply,
            handle,
        }
    }
}

struct RejectInner;

impl aegis_server::auth_layer::Authn for RejectInner {
    async fn authenticate(&self, _request: &RequestInfo) -> Result<Principal, String> {
        Err("inner rejected".into())
    }
}

#[tokio::test]
async fn with_service_tokens_authenticates_valid_sa_bearer_and_rejects_bad() {
    let store = ServiceAccountStore::new(None);
    let admin = Principal::admin("admin");
    let now = aegis_server::config::system_clock_ms();
    let issued = store
        .create_token(
            &admin,
            "ci-bridge",
            BTreeSet::from([TokenScope::Read]),
            Vec::new(),
            now,
            None,
        )
        .await
        .expect("token");
    let authn = WithServiceTokens {
        inner: RejectInner,
        tokens: store.clone(),
    };

    let mut headers = http::HeaderMap::new();
    headers.insert(
        "authorization",
        format!("Bearer {}", issued.secret_token)
            .parse()
            .expect("hdr"),
    );
    let principal = authn
        .authenticate(&RequestInfo {
            headers,
            method: "POST".into(),
            url: "http://127.0.0.1/aegis.v1.Aegis/ListProjects".into(),
        })
        .await
        .expect("sa auth ok");
    assert_eq!(principal.subject.as_ref(), "sa:ci-bridge");
    assert!(!principal.admin);

    // Revoked token is rejected cleanly.
    store
        .revoke_token(&admin, &issued.info.id)
        .await
        .expect("revoke");
    let mut headers2 = http::HeaderMap::new();
    headers2.insert(
        "authorization",
        format!("Bearer {}", issued.secret_token)
            .parse()
            .expect("hdr"),
    );
    assert!(
        authn
            .authenticate(&RequestInfo {
                headers: headers2,
                method: "POST".into(),
                url: "http://127.0.0.1/aegis.v1.Aegis/ListProjects".into(),
            })
            .await
            .is_err()
    );
}

#[tokio::test]
async fn golden_gate_wave1_engine_number_check_and_ai_translation() {
    let mock = MockLlm::start().await;
    let m = Arc::new(Methodology::iso21434_r155().expect("builtin"));
    let props = m.all_properties();
    let mut project = Project::new(m);
    let prov = Provenance::human("alice", 1_700_000_000_000);
    let comp = ComponentId::new_v7();
    let asset = AssetId::new_v7();
    let req = ElementId::new_v7();
    for op in [
        Op::SetProjectLanguages {
            langs: vec!["en".into(), "ja".into()].into(),
            provenance: prov.clone(),
        },
        Op::AddComponent {
            id: comp,
            name: "Telematics Unit".into(),
            parent: None,
            provenance: prov.clone(),
        },
        Op::AddAsset {
            id: asset,
            name: "TLS Private Key".into(),
            properties: props,
            provenance: prov.clone(),
        },
        Op::AddElement {
            id: req,
            kind: ElementKind::Requirement,
            name: "Store TLS key in HSM".into(),
            provenance: prov.clone(),
        },
        Op::SetDescription {
            target: ElementRef::Element(req),
            text: "The telematics unit must store the TLS private key inside a hardware security module.".into(),
            provenance: prov,
        },
    ] {
        project.apply(op).expect("setup");
    }
    let asset_vid = project
        .asset_visual_id(project.asset_idx(&asset).expect("aidx"))
        .expect("avid");

    let gw = AiGateway::new(
        HyperClient::new(),
        GatewayKey::generate().expect("key"),
        AiAuditRetention::default(),
    );
    let admin = Principal::admin("admin");
    let user = Principal::user("alice");
    let pid = ProjectId::new_v7();
    let access = Access::new();
    gw.set_enabled(&admin, true).expect("enable");
    gw.set_provider(
        &admin,
        &ProviderInput {
            id: "local".into(),
            adapter: ProviderAdapter::OpenAiCompatible,
            base_url: mock.base_url.clone(),
            model: "qwen-tara".into(),
            data_leaves_company: false,
            model_license: "Apache-2.0".into(),
            api_key: "local-secret".into(),
        },
    )
    .expect("provider");
    for feat in [
        AiFeature::DamageWriter,
        AiFeature::ThreatSuggestions,
        AiFeature::RatingRationale,
        AiFeature::ReportSummary,
        AiFeature::Translation,
    ] {
        gw.set_policy(
            &admin,
            feat,
            ProjectClassification::Internal,
            PolicyRule {
                enabled: true,
                provider_id: "local".into(),
                allow_external_data: false,
            },
        )
        .expect("policy");
    }

    // 090: Attach an empty golden gate -> blocks DamageWriter until it passes.
    let mut gate = GoldenGate::default();
    gw.set_golden_gate(&admin, Some(gate.clone()))
        .expect("gate");
    assert_eq!(
        draft_damage_scenario(
            &gw,
            &user,
            pid,
            ProjectClassification::Internal,
            &project,
            &access,
            "TLS Private Key",
            1_000,
        )
        .await,
        Err(AiGatewayError::GoldenGateBlocked)
    );

    // Record passing golden runs for all 5 wave1 + translation versions.
    let need = Thresholds {
        recall: 800,
        precision: 800,
        rating_agreement: 0,
    };
    let passing = Score {
        expected: 10,
        produced: 10,
        matched: 9,
        rated: 0,
        agreed: 0,
        unresolved: 0,
    };
    for (feat, pv) in [
        (AiFeature::DamageWriter, "wave1-damage-v1"),
        (AiFeature::ThreatSuggestions, "wave1-threats-v1"),
        (AiFeature::RatingRationale, "wave1-rationale-v1"),
        (AiFeature::ReportSummary, "wave1-summary-v1"),
        (AiFeature::Translation, "translate-v1"),
    ] {
        let short = gate.record(
            GoldenVersion {
                feature: feat.as_str().into(),
                prompt: pv.into(),
                model: "local/qwen-tara".into(),
            },
            passing,
            need,
        );
        assert!(short.is_empty());
    }
    gw.set_golden_gate(&admin, Some(gate)).expect("gate passed");

    // 091a: Damage scenario writer.
    *mock.reply.lock().await = json!({
        "title": "Loss of TLS key confidentiality",
        "description": "Attacker extracts TLS Private Key and impersonates vehicle.",
        "citations": [asset_vid]
    })
    .to_string();
    let dmg = draft_damage_scenario(
        &gw,
        &user,
        pid,
        ProjectClassification::Internal,
        &project,
        &access,
        "TLS Private Key",
        2_000,
    )
    .await
    .expect("damage draft");
    assert_eq!(dmg.title, "Loss of TLS key confidentiality");

    // 091b: Threat suggestions with STRIDE & catalog citations.
    *mock.reply.lock().await = json!({
        "threats": [{
            "name": "Extract TLS key via debug port",
            "stride_category": "Information Disclosure",
            "catalog_ref": "UN-R155-4.3.2",
            "rationale": "Exposed JTAG allows flash readout."
        }],
        "citations": [asset_vid]
    })
    .to_string();
    let threats = suggest_threats(
        &gw,
        &user,
        pid,
        ProjectClassification::Internal,
        &project,
        &access,
        "Telematics Unit",
        3_000,
    )
    .await
    .expect("threats");
    assert_eq!(threats.suggestions[0].catalog_ref, "UN-R155-4.3.2");

    // 091c: Rating rationale.
    *mock.reply.lock().await = json!({
        "rationale": "High expertise and bespoke equipment required to decap HSM.",
        "citations": [asset_vid]
    })
    .to_string();
    let rat = draft_rating_rationale(
        &gw,
        &user,
        pid,
        ProjectClassification::Internal,
        &project,
        &access,
        "TLS key extraction",
        4_000,
    )
    .await
    .expect("rationale");
    assert!(rat.rationale.contains("HSM"));

    // 091d: Report summary with engine number verification (wrong count rejected, exact count accepted).
    *mock.reply.lock().await = json!({
        "summary": "This TARA found 99 threats.",
        "citations": [asset_vid],
        "counts": {
            "components": 1,
            "assets": 1,
            "damage_scenarios": 0,
            "threat_scenarios": 99,
            "controls": 0,
            "requirements": 1
        }
    })
    .to_string();
    let err = draft_report_summary(
        &gw,
        &user,
        pid,
        ProjectClassification::Internal,
        &project,
        &access,
        5_000,
    )
    .await
    .expect_err("wrong count must fail");
    assert!(matches!(err, AiGatewayError::EngineNumberMismatch(_)));

    *mock.reply.lock().await = json!({
        "summary": "Baseline TARA covers 1 component, 1 asset, and 1 requirement.",
        "citations": [asset_vid],
        "counts": {
            "components": 1,
            "assets": 1,
            "damage_scenarios": 0,
            "threat_scenarios": 0,
            "controls": 0,
            "requirements": 1
        }
    })
    .to_string();
    let summary = draft_report_summary(
        &gw,
        &user,
        pid,
        ProjectClassification::Internal,
        &project,
        &access,
        6_000,
    )
    .await
    .expect("exact counts pass");
    assert_eq!(summary.engine_counts.requirements, 1);

    // 093: AI translation into Japanese content field (human reviews before applying).
    *mock.reply.lock().await = json!({
        "translated_text": "テレマティクスユニットはTLS秘密鍵をHSM内に保存しなければならない。"
    })
    .to_string();
    let prop = translate_element_description(
        &gw,
        &user,
        pid,
        ProjectClassification::Internal,
        &project,
        &access,
        ElementRef::Element(req),
        "ja",
        7_000,
    )
    .await
    .expect("translate");
    assert!(
        project
            .description_translation(ElementRef::Element(req), "ja")
            .is_none()
    );
    project.apply(prop.op).expect("human accepts translation");
    assert!(gw.record_decision(prop.audit_id, AiDecision::Accepted));
    assert_eq!(
        project.description_translation(ElementRef::Element(req), "ja"),
        Some("テレマティクスユニットはTLS秘密鍵をHSM内に保存しなければならない。")
    );
}
