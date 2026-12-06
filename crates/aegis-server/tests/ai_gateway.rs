//! End-to-end tests for the server-side AI gateway (AI-01 to AI-05, 088):
//! off by default, encrypted keys, OpenAI-compatible & Anthropic Messages
//! adapters, policy & data-egress enforcement, permission-bounded context,
//! schema & citation checks, and bounded AI audit log with retention.

use std::sync::Arc;

use aegis_auth::http::HyperClient;
use aegis_model::{AssetId, ComponentId, Methodology, Op, Project, Provenance};
use aegis_server::access::Access;
use aegis_server::ai_gateway::audit::{AiAuditRetention, AiDecision};
use aegis_server::ai_gateway::context::{FieldType, OutputSchema};
use aegis_server::ai_gateway::{
    AiFeature, AiGateway, AiGatewayError, GatewayKey, PolicyRule, ProjectClassification,
    ProviderAdapter, ProviderInput,
};
use aegis_server::auth::{AuthMethod, Principal};
use aegis_server::ids::ProjectId;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpListener;
use tokio::sync::Mutex;

struct MockAiServer {
    base_url: String,
    next_payload: Arc<Mutex<String>>,
    handle: tokio::task::JoinHandle<()>,
}

impl Drop for MockAiServer {
    fn drop(&mut self) {
        self.handle.abort();
    }
}

impl MockAiServer {
    async fn start(initial_json: &str) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let next_payload = Arc::new(Mutex::new(initial_json.to_owned()));
        let payload_ref = Arc::clone(&next_payload);
        let handle = tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let payload_ref = Arc::clone(&payload_ref);
                tokio::spawn(async move {
                    let mut buf = vec![0_u8; 32 * 1024];
                    let Ok(n) = sock.read(&mut buf).await else {
                        return;
                    };
                    if n == 0 {
                        return;
                    }
                    let raw = String::from_utf8_lossy(&buf[..n]);
                    let first = raw.lines().next().unwrap_or_default();
                    let path = first.split_whitespace().nth(1).unwrap_or_default();
                    let content = payload_ref.lock().await.clone();

                    let (status, resp_body) = if path == "/v1/chat/completions"
                        && raw.contains("Bearer openai-secret-key")
                    {
                        (
                            "200 OK",
                            json!({
                                "choices": [{
                                    "message": { "content": content }
                                }]
                            })
                            .to_string(),
                        )
                    } else if path == "/v1/messages"
                        && raw.contains("x-api-key: anthropic-secret-key")
                        && raw.contains("anthropic-version: 2023-06-01")
                    {
                        (
                            "200 OK",
                            json!({
                                "content": [{ "type": "text", "text": content }]
                            })
                            .to_string(),
                        )
                    } else {
                        ("401 Unauthorized", "{}".to_owned())
                    };
                    let resp = format!(
                        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{resp_body}",
                        resp_body.len()
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                });
            }
        });
        Self {
            base_url: format!("http://{addr}"),
            next_payload,
            handle,
        }
    }
}

fn sample_project() -> (Project, String, String) {
    let m = Arc::new(Methodology::iso21434_r155().expect("builtin"));
    let props = m.all_properties();
    let mut p = Project::new(m);
    let prov = Provenance::human("alice", 1_700_000_000_000);
    let comp = ComponentId::new_v7();
    let asset = AssetId::new_v7();
    p.apply(Op::AddComponent {
        id: comp,
        name: "Gateway ECU".into(),
        parent: None,
        provenance: prov.clone(),
    })
    .expect("comp");
    p.apply(Op::AddAsset {
        id: asset,
        name: "Firmware Key".into(),
        properties: props,
        provenance: prov,
    })
    .expect("asset");
    let comp_vid = p
        .component_visual_id(p.component_idx(&comp).expect("cidx"))
        .expect("cvid");
    let asset_vid = p
        .asset_visual_id(p.asset_idx(&asset).expect("aidx"))
        .expect("avid");
    (p, comp_vid, asset_vid)
}

fn damage_schema() -> OutputSchema {
    OutputSchema {
        required_fields: vec![("summary".into(), FieldType::NonEmptyString)],
        require_citations: true,
    }
}

#[tokio::test]
async fn gateway_enforces_default_off_adapters_egress_permissions_schema_citations_and_audit() {
    let (project, comp_vid, asset_vid) = sample_project();
    let valid_json = json!({
        "summary": "Unauthorized firmware overwrite on Gateway ECU",
        "citations": [comp_vid, asset_vid]
    })
    .to_string();
    let mock = MockAiServer::start(&valid_json).await;

    let gw = AiGateway::new(
        HyperClient::new(),
        GatewayKey::generate().expect("key"),
        AiAuditRetention {
            max_entries: 4,
            max_age_ms: 10_000,
        },
    );
    assert!(!gw.is_enabled(), "gateway must be off by default");

    let admin = Principal::admin("admin");
    let dev_user = Principal::user("alice");
    let project_id = ProjectId::new_v7();
    let access = Access::new();
    let schema = damage_schema();

    // Off by default refuses invocations.
    assert_eq!(
        gw.invoke(
            &dev_user,
            project_id,
            ProjectClassification::Internal,
            AiFeature::DamageWriter,
            &project,
            &access,
            "Draft a damage scenario",
            &schema,
            1_000,
        )
        .await,
        Err(AiGatewayError::Disabled)
    );

    // Non-admin cannot enable or configure providers.
    assert_eq!(
        gw.set_enabled(&dev_user, true),
        Err(AiGatewayError::Forbidden)
    );

    // Admin enables gateway and registers both OpenAI-compatible (on-prem) and Anthropic (external).
    gw.set_enabled(&admin, true).expect("enable");
    let openai_input = ProviderInput {
        id: "onprem-openai".into(),
        adapter: ProviderAdapter::OpenAiCompatible,
        base_url: mock.base_url.clone(),
        model: "qwen-tara-7b".into(),
        data_leaves_company: false,
        model_license: "Apache-2.0".into(),
        api_key: "openai-secret-key".into(),
    };
    assert!(!format!("{openai_input:?}").contains("openai-secret-key"));
    gw.set_provider(&admin, &openai_input).expect("openai");

    let anthropic_input = ProviderInput {
        id: "cloud-anthropic".into(),
        adapter: ProviderAdapter::AnthropicMessages,
        base_url: mock.base_url.clone(),
        model: "claude-sonnet".into(),
        data_leaves_company: true,
        model_license: "Commercial".into(),
        api_key: "anthropic-secret-key".into(),
    };
    gw.set_provider(&admin, &anthropic_input)
        .expect("anthropic");
    assert_eq!(gw.list_providers(&admin).expect("list").len(), 2);

    // Restricted project mapped to external provider is blocked (AI-03).
    gw.set_policy(
        &admin,
        AiFeature::DamageWriter,
        ProjectClassification::Restricted,
        PolicyRule {
            enabled: true,
            provider_id: "cloud-anthropic".into(),
            allow_external_data: true,
        },
    )
    .expect("policy");
    assert_eq!(
        gw.invoke(
            &dev_user,
            project_id,
            ProjectClassification::Restricted,
            AiFeature::DamageWriter,
            &project,
            &access,
            "Draft damage",
            &schema,
            2_000,
        )
        .await,
        Err(AiGatewayError::DataEgressBlocked)
    );

    // Switching Restricted to on-prem OpenAI-compatible provider succeeds.
    gw.set_policy(
        &admin,
        AiFeature::DamageWriter,
        ProjectClassification::Restricted,
        PolicyRule {
            enabled: true,
            provider_id: "onprem-openai".into(),
            allow_external_data: false,
        },
    )
    .expect("policy onprem");
    let resp = gw
        .invoke(
            &dev_user,
            project_id,
            ProjectClassification::Restricted,
            AiFeature::DamageWriter,
            &project,
            &access,
            "Draft damage",
            &schema,
            3_000,
        )
        .await
        .expect("openai ok");
    assert_eq!(resp.provider_id, "onprem-openai");
    assert_eq!(resp.citations.len(), 2);
    assert!(gw.record_decision(resp.audit_id, AiDecision::Accepted));

    // Internal project using Anthropic Messages adapter succeeds.
    gw.set_policy(
        &admin,
        AiFeature::ThreatSuggestions,
        ProjectClassification::Internal,
        PolicyRule {
            enabled: true,
            provider_id: "cloud-anthropic".into(),
            allow_external_data: true,
        },
    )
    .expect("policy anthropic");
    let ant_resp = gw
        .invoke(
            &dev_user,
            project_id,
            ProjectClassification::Internal,
            AiFeature::ThreatSuggestions,
            &project,
            &access,
            "Suggest threats",
            &schema,
            4_000,
        )
        .await
        .expect("anthropic ok");
    assert_eq!(ant_resp.provider_id, "cloud-anthropic");
    assert!(gw.record_decision(ant_resp.audit_id, AiDecision::Rejected));

    // Caller without read permission on project is refused.
    let mut outsider = Principal::user("mallory");
    outsider.method = AuthMethod::Password;
    assert_eq!(
        gw.invoke(
            &outsider,
            project_id,
            ProjectClassification::Internal,
            AiFeature::ThreatSuggestions,
            &project,
            &access,
            "Read secret project",
            &schema,
            5_000,
        )
        .await,
        Err(AiGatewayError::Forbidden)
    );

    // Hallucinated citation is rejected (AI-04).
    *mock.next_payload.lock().await = json!({
        "summary": "Hallucinated finding",
        "citations": ["NO-SUCH-ID-99"]
    })
    .to_string();
    assert_eq!(
        gw.invoke(
            &dev_user,
            project_id,
            ProjectClassification::Internal,
            AiFeature::ThreatSuggestions,
            &project,
            &access,
            "Suggest threats",
            &schema,
            6_000,
        )
        .await,
        Err(AiGatewayError::InvalidCitations(vec![
            "NO-SUCH-ID-99".into()
        ]))
    );

    // Schema violation (missing required field) is rejected (AI-04).
    *mock.next_payload.lock().await = json!({ "citations": [comp_vid] }).to_string();
    assert!(matches!(
        gw.invoke(
            &dev_user,
            project_id,
            ProjectClassification::Internal,
            AiFeature::ThreatSuggestions,
            &project,
            &access,
            "Suggest threats",
            &schema,
            7_000,
        )
        .await,
        Err(AiGatewayError::SchemaViolation(_))
    ));

    // Audit log respects max_entries=4, never contains API keys, and trims old entries.
    let recent = gw.audit_log().recent(10);
    assert_eq!(recent.len(), 4);
    for entry in &recent {
        assert!(!entry.response_summary.contains("openai-secret-key"));
        assert!(!entry.response_summary.contains("anthropic-secret-key"));
    }
    let trimmed = gw.audit_log().trim(50_000);
    assert_eq!(trimmed, 4);
    assert!(gw.audit_log().recent(10).is_empty());
    let _: Value = resp.output;
}
