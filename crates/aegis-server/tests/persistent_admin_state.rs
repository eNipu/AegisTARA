//! Integration tests for persistent server admin state (connectors, service
//! accounts, AI gateway) and end-to-end AI Gateway gRPC RPCs.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use aegis_auth::http::HyperClient;
use aegis_model::{AssetId, ElementRef, Methodology, Op, OpCodec, Provenance};
use aegis_server::accounts::{AccountBackend, AuditKind, EventLog, MemoryAccounts};
use aegis_server::ai_gateway::audit::AiAuditRetention;
use aegis_server::ai_gateway::{
    AiFeature, AiGateway, AiGatewayError, GatewayKey, PolicyRule, ProjectClassification,
    ProviderAdapter, ProviderInput, prompt,
};
use aegis_server::auth::Principal;
use aegis_server::config::ServerConfig;
use aegis_server::connector::secret::{ConnectorCredentials, SecretKey};
use aegis_server::connector::{ConnectorError, ConnectorKind, ConnectorRegistry, ProjectMapping};
use aegis_server::golden::{Gate, Version};
use aegis_server::ids::ProjectId;
use aegis_server::methodologies::Methodologies;
use aegis_server::pb;
use aegis_server::pb::aegis_server::Aegis as _;
use aegis_server::service_accounts::{ServiceAccountStore, TokenScope};
use aegis_server::{AegisService, MemoryStore, Registry};
use serde_json::json;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpListener;
use tonic::Request;

const TEST_KEY_HEX: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const WRONG_KEY_HEX: &str = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("aegis-persist-{label}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn admin() -> Principal {
    Principal::admin("admin@example.com")
}

fn author() -> Principal {
    Principal::user("alice@example.com")
}

fn authed<T>(msg: T, who: &Principal) -> Request<T> {
    let mut req = Request::new(msg);
    req.extensions_mut().insert(who.clone());
    let contract = aegis_model::ClientContract::current();
    req.metadata_mut().insert(
        pb::ENGINE_SEMANTICS_HEADER,
        contract.engine_semantics.to_string().parse().expect("hdr"),
    );
    req.metadata_mut().insert(
        pb::PROTOCOL_VERSION_HEADER,
        contract.protocol_version.to_string().parse().expect("hdr"),
    );
    req
}

struct MockLlm {
    base_url: String,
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
        let handle = tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                tokio::spawn(async move {
                    let mut buf = vec![0_u8; 64 * 1024];
                    let Ok(n) = sock.read(&mut buf).await else {
                        return;
                    };
                    if n == 0 {
                        return;
                    }
                    // Every text the request's schema asks for.
                    let content = json!({
                        "title": "Loss of CAN key confidentiality",
                        "description": "An attacker extracts the signing key from flash.",
                        "overview": "The item keeps the keys of a CAN bus.",
                        "translated_text": "CANバス認証キーの保護",
                        "T1": "An attacker reads the CAN Auth Key from flash."
                    });
                    let body = json!({
                        "choices": [{
                            "message": {
                                "content": content.to_string()
                            }
                        }]
                    })
                    .to_string();
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                    let _ = sock.shutdown().await;
                });
            }
        });
        Self {
            base_url: format!("http://{addr}"),
            handle,
        }
    }
}

#[tokio::test]
async fn connector_registry_persists_encrypted_state_across_restart() {
    let dir = TempDir::new("connectors");
    let path = dir.path().join("connectors.json");
    let pid = ProjectId::new_v7();
    let secret_token = "ATATT3x-super-secret-jira-token-999";

    {
        let key = SecretKey::from_hex(TEST_KEY_HEX).expect("key");
        let reg = ConnectorRegistry::with_backing_file(path.clone(), key, None).expect("open");
        reg.set_connector(
            &admin(),
            "jira-prod",
            ConnectorKind::JiraCloud,
            "https://acme.atlassian.net",
            10_000,
            true,
            &ConnectorCredentials::JiraCloud {
                email: "bot@acme.example".into(),
                api_token: secret_token.into(),
            },
        )
        .await
        .expect("set_connector");
        reg.set_project_mapping(
            &admin(),
            ProjectMapping {
                project_id: pid,
                connector_id: "jira-prod".into(),
                remote_project_key: "SEC".into(),
                requirement_issue_type: "Story".into(),
                control_issue_type: "Task".into(),
                extra_fields: BTreeMap::new(),
            },
        )
        .await
        .expect("set_project_mapping");
    }

    // Raw file must never contain plaintext credentials.
    let raw = std::fs::read_to_string(&path).expect("read connectors.json");
    assert!(
        !raw.contains(secret_token),
        "plaintext secret leaked to disk"
    );
    assert!(
        !raw.contains("bot@acme.example"),
        "plaintext email leaked to disk"
    );

    // Reload with the same key succeeds and decrypts cleanly.
    let key = SecretKey::from_hex(TEST_KEY_HEX).expect("key");
    let reloaded = ConnectorRegistry::with_backing_file(path.clone(), key, None).expect("reload");
    assert_eq!(reloaded.list_connectors().len(), 1);
    assert!(reloaded.project_mapping(pid).is_some());
    let (_, creds) = reloaded.resolve_credentials("jira-prod").expect("open");
    assert_eq!(
        creds,
        ConnectorCredentials::JiraCloud {
            email: "bot@acme.example".into(),
            api_token: secret_token.into(),
        }
    );

    // Reload with the wrong key cannot decrypt credentials.
    let wrong = SecretKey::from_hex(WRONG_KEY_HEX).expect("wrong key");
    let bad = ConnectorRegistry::with_backing_file(path, wrong, None).expect("reload");
    assert_eq!(
        bad.resolve_credentials("jira-prod").unwrap_err(),
        ConnectorError::Crypto
    );
}

#[tokio::test]
async fn service_accounts_persist_hashed_tokens_and_revocations_across_restart() {
    let dir = TempDir::new("service-accounts");
    let path = dir.path().join("service_accounts.json");

    let (token_id, secret) = {
        let store = ServiceAccountStore::with_backing_file(path.clone(), None).expect("open");
        let issued = store
            .create_token(
                &admin(),
                "ci-bot",
                BTreeSet::from([TokenScope::Read, TokenScope::Propose]),
                Vec::new(),
                1_000,
                None,
            )
            .await
            .expect("create_token");
        (issued.info.id, issued.secret_token)
    };

    // Raw file must never contain the plaintext bearer secret.
    let raw = std::fs::read_to_string(&path).expect("read service_accounts.json");
    assert!(
        !raw.contains(&secret),
        "plaintext service token leaked to disk"
    );
    assert!(!raw.contains("aegis_sa_"), "token prefix leaked to disk");

    // Reload authenticates the original token, then revokes it.
    {
        let reloaded = ServiceAccountStore::with_backing_file(path.clone(), None).expect("reload");
        let auth = reloaded
            .authenticate(&secret, 2_000)
            .expect("token valid after restart");
        assert_eq!(auth.info.scopes.len(), 2);
        reloaded
            .revoke_token(&admin(), &token_id)
            .await
            .expect("revoke");
    }

    // Reload after revocation rejects the token.
    let after_revoke = ServiceAccountStore::with_backing_file(path, None).expect("reload");
    assert!(after_revoke.authenticate(&secret, 3_000).is_err());
}

#[tokio::test]
async fn ai_gateway_persists_encrypted_provider_and_policies_across_restart() {
    let dir = TempDir::new("ai-gateway");
    let path = dir.path().join("ai_gateway.json");
    let api_key = "sk-ant-super-secret-provider-key-42";
    let project = ProjectId::new_v7();

    {
        let key = GatewayKey::from_hex(TEST_KEY_HEX).expect("key");
        let gw = AiGateway::with_backing_file(
            path.clone(),
            HyperClient::new(),
            key,
            AiAuditRetention::default(),
        )
        .expect("open");
        gw.set_enabled(&admin(), true).expect("enable");
        gw.set_provider(
            &admin(),
            &ProviderInput {
                id: "local-vllm".into(),
                adapter: ProviderAdapter::OpenAiCompatible,
                base_url: "http://127.0.0.1:8000".into(),
                model: "qwen2.5-72b".into(),
                data_leaves_company: false,
                model_license: "Apache-2.0".into(),
                api_key: api_key.into(),
            },
        )
        .expect("set_provider");
        gw.set_policy(
            &admin(),
            AiFeature::DamageWriter,
            ProjectClassification::Internal,
            PolicyRule {
                enabled: true,
                provider_id: "local-vllm".into(),
                allow_external_data: false,
            },
        )
        .expect("set_policy");
        gw.set_classification(&admin(), project, ProjectClassification::Internal)
            .expect("set_classification");
    }

    // Raw file must never contain plaintext API key.
    let raw = std::fs::read_to_string(&path).expect("read ai_gateway.json");
    assert!(
        !raw.contains(api_key),
        "plaintext AI API key leaked to disk"
    );

    // Reload with the same key preserves enabled flag and providers.
    let key = GatewayKey::from_hex(TEST_KEY_HEX).expect("key");
    let reloaded =
        AiGateway::with_backing_file(path, HyperClient::new(), key, AiAuditRetention::default())
            .expect("reload");
    assert!(reloaded.is_enabled());
    let providers = reloaded.list_providers(&admin()).expect("list");
    assert_eq!(providers.len(), 1);
    assert_eq!(providers[0].id, "local-vllm");
    assert_eq!(
        reloaded.classification(project),
        ProjectClassification::Internal
    );
    assert_eq!(
        reloaded.classification(ProjectId::new_v7()),
        ProjectClassification::Restricted
    );
}

#[tokio::test]
async fn ai_gateway_grpc_rpcs_work_end_to_end() {
    let store = Arc::new(MemoryStore::new());
    let meths = Arc::new(Methodologies::builtin().expect("builtin methodologies"));
    let registry = Arc::new(Registry::new(
        store,
        meths,
        Arc::new(ServerConfig::default()),
    ));
    let key = GatewayKey::from_hex(TEST_KEY_HEX).expect("key");
    // The gate file as `aegis-golden` writes it and the server reads it.
    let dir = TempDir::new("golden-gate");
    let file = dir.path().join("ai_golden_gate.json");
    let measured: Gate = AiFeature::ALL
        .into_iter()
        .map(|feature| Version {
            feature: feature.as_str().into(),
            prompt: prompt::version(feature),
            model: "local-mock/test-model".into(),
        })
        .collect();
    let gateway = Arc::new(
        AiGateway::new(HyperClient::new(), key, AiAuditRetention::default())
            .with_golden_file(&file, "2.0.0")
            .expect("no file yet"),
    );
    // Measured while the server runs.
    measured.save(&file, "2.0.0").expect("save");
    let events = EventLog::standalone(AccountBackend::Memory(MemoryAccounts::new()));
    let service = AegisService::new(Arc::clone(&registry))
        .with_event_log(events.clone())
        .with_ai_gateway(gateway);

    let meth = Arc::new(Methodology::iso21434_r155().expect("iso21434"));
    // Create a project and add one asset with a description.
    let created = service
        .create_project(authed(
            pb::CreateProjectRequest {
                name: "Gateway Demo".into(),
                methodology_key: meth.key().to_owned(),
            },
            &author(),
        ))
        .await
        .expect("create_project")
        .into_inner();
    let pid = created.project.expect("project").project_id;

    let lease = service
        .acquire_lock(authed(
            pb::LockRequest {
                project_id: pid.clone(),
            },
            &author(),
        ))
        .await
        .expect("lease")
        .into_inner();

    let asset_id = AssetId::new_v7();
    let props = meth.all_properties();
    let add_op = Op::AddAsset {
        id: asset_id,
        name: Arc::from("CAN Auth Key"),
        properties: props,
        provenance: Provenance::human(Arc::from("alice@example.com"), 1),
    };
    let mut local = aegis_model::Project::new(Arc::clone(&meth));
    local.apply(add_op.clone()).expect("apply");
    let (asset_idx, _, _) = local.assets().next().expect("asset");
    let asset_cite = local.asset_visual_id(asset_idx).expect("asset visual id");

    let codec = OpCodec::new(meth);
    let add_asset = codec.encode(&add_op).expect("encode");
    let set_desc = codec
        .encode(&Op::SetDescription {
            target: ElementRef::Asset(asset_id),
            text: Arc::from("Protects CAN bus message authentication."),
            provenance: Provenance::human(Arc::from("alice@example.com"), 2),
        })
        .expect("encode");
    service
        .submit_ops(authed(
            pb::SubmitOpsRequest {
                project_id: pid.clone(),
                lock_token: lease.token.clone(),
                base_seq: 0,
                ops: vec![add_asset.into(), set_desc.into()],
                company_library_item_ids: Vec::new(),
            },
            &author(),
        ))
        .await
        .expect("submit_ops");

    let mock = MockLlm::start().await;

    // Default off: DraftAiDamage must fail with FailedPrecondition.
    let err = service
        .draft_ai_damage(authed(
            pb::DraftAiDamageRequest {
                project_id: pid.clone(),
                asset_name: "CAN Auth Key".into(),
                hint: String::new(),
            },
            &author(),
        ))
        .await
        .unwrap_err();
    assert_eq!(err.code(), tonic::Code::FailedPrecondition);

    // Admin enables gateway, configures provider, sets policies.
    service
        .set_ai_gateway_enabled(authed(
            pb::SetAiGatewayEnabledRequest { enabled: true },
            &admin(),
        ))
        .await
        .expect("enable");
    service
        .set_ai_provider(authed(
            pb::SetAiProviderRequest {
                id: "local-mock".into(),
                adapter: "openai_compatible".into(),
                base_url: mock.base_url.clone(),
                model: "test-model".into(),
                data_leaves_company: false,
                model_license: "Apache-2.0".into(),
                api_key: "sk-local-test".into(),
            },
            &admin(),
        ))
        .await
        .expect("set_ai_provider");

    let listed = service
        .list_ai_providers(authed(pb::ListAiProvidersRequest {}, &admin()))
        .await
        .expect("list_ai_providers")
        .into_inner();
    assert!(listed.enabled);
    assert_eq!(listed.providers.len(), 1);

    // Only an administrator says how confidential a project is.
    let classify = |who: &Principal| {
        let request = pb::SetAiClassificationRequest {
            project_id: pid.clone(),
            classification: "internal".into(),
        };
        service.set_ai_classification(authed(request, who))
    };
    let refused = classify(&author()).await.expect_err("not an admin");
    assert_eq!(refused.code(), tonic::Code::PermissionDenied);
    classify(&admin()).await.expect("set_ai_classification");
    for feature in [
        "damage_writer",
        "threat_suggestions",
        "report_summary",
        "translation",
    ] {
        service
            .set_ai_policy(authed(
                pb::SetAiPolicyRequest {
                    classification: "internal".into(),
                    feature: feature.into(),
                    allowed: true,
                    provider_id: "local-mock".into(),
                    allow_external_data: false,
                },
                &admin(),
            ))
            .await
            .expect("set_ai_policy");
    }

    let log = events.recent(20).await.expect("events");
    let of = |kind| log.iter().filter(move |e| e.kind == kind);
    let provider = of(AuditKind::AiProviderSet).next().expect("logged");
    assert_eq!(provider.target, "local-mock");
    assert!(!provider.detail.contains("sk-local-test"));
    assert_eq!(of(AuditKind::AiPolicySet).count(), 5);

    // 1. DraftAiDamage
    let dmg = service
        .draft_ai_damage(authed(
            pb::DraftAiDamageRequest {
                project_id: pid.clone(),
                asset_name: "CAN Auth Key".into(),
                hint: "flash readout".into(),
            },
            &author(),
        ))
        .await
        .expect("draft_ai_damage")
        .into_inner();
    assert_eq!(dmg.title, "Loss of CAN key confidentiality");
    assert_eq!(dmg.citations, vec![asset_cite]);
    assert!(dmg.audit_id > 0);
    assert_eq!(dmg.encoded_ops.len(), 2, "the scenario and its description");

    // 2. DraftAiReportSummary (verifies exact engine counts)
    let summary = service
        .draft_ai_report_summary(authed(
            pb::DraftAiReportSummaryRequest {
                project_id: pid.clone(),
            },
            &author(),
        ))
        .await
        .expect("draft_ai_report_summary")
        .into_inner();
    let counts = summary.engine_counts.expect("counts");
    assert_eq!(counts.assets, 1);
    assert_eq!(counts.threat_scenarios, 0);
    assert!(summary.summary.contains("1 asset, 0 damage scenarios"));

    // Threats come with the ops that add them, for the client to submit.
    let threats = service
        .suggest_ai_threats(authed(
            pb::SuggestAiThreatsRequest {
                project_id: pid.clone(),
                scope_hint: String::new(),
            },
            &author(),
        ))
        .await
        .expect("suggest_ai_threats")
        .into_inner();
    assert!(!threats.suggestions.is_empty());
    let first = &threats.suggestions[0];
    assert_eq!(first.asset_id, asset_id.to_string());
    assert!(first.name.ends_with(": CAN Auth Key"), "{}", first.name);
    let ops: Vec<Op> = first
        .encoded_ops
        .iter()
        .map(|raw| codec.decode(raw).expect("decodes"))
        .collect();
    assert!(matches!(ops[0], Op::AddThreatScenario { .. }));
    assert!(matches!(ops[1], Op::SetDescription { .. }));

    // 3. TranslateAiDescription (returns unapplied op with Provenance::ai)
    let tr = service
        .translate_ai_description(authed(
            pb::TranslateAiDescriptionRequest {
                project_id: pid.clone(),
                target_kind: "asset".into(),
                target_id: asset_id.to_string(),
                target_lang: "ja".into(),
            },
            &author(),
        ))
        .await
        .expect("translate_ai_description")
        .into_inner();
    assert_eq!(tr.target_lang, "ja");
    assert_eq!(tr.translated_text, "CANバス認証キーの保護");
    assert!(!tr.encoded_op.is_empty());

    // 4. RecordAiDecision
    service
        .record_ai_decision(authed(
            pb::RecordAiDecisionRequest {
                audit_id: tr.audit_id,
                accepted: true,
            },
            &author(),
        ))
        .await
        .expect("record_ai_decision");

    // 5. Wrong-key check on GatewayKey::from_hex
    assert_eq!(
        GatewayKey::from_hex("short").unwrap_err(),
        AiGatewayError::InvalidInput("gateway key must be 64 hex characters (32 bytes)")
    );
}

/// The model next to the server (`AEGIS_ASSIST_API_KEY`): registered at every
/// start, never switched on by itself, and ready only after its golden run.
#[test]
fn the_local_model_is_registered_but_not_switched_on() {
    let dir = TempDir::new("local-model");
    let path = dir.path().join("ai_gateway.json");
    let open = |gate: Gate| {
        let key = GatewayKey::from_hex(TEST_KEY_HEX).expect("key");
        AiGateway::with_backing_file(
            path.clone(),
            HyperClient::new(),
            key,
            AiAuditRetention::default(),
        )
        .expect("open")
        .with_golden_gate(gate)
    };
    let local = ProviderInput {
        id: "assist-model".into(),
        adapter: ProviderAdapter::OpenAiCompatible,
        base_url: "http://127.0.0.1:8080".into(),
        model: "qwen4-35b-a3b".into(),
        data_leaves_company: false,
        model_license: "Apache-2.0".into(),
        api_key: "sk-local".into(),
    };

    let gateway = open(Gate::default());
    for elsewhere in [
        ProviderInput {
            base_url: "https://models.example.com".into(),
            ..local.clone()
        },
        ProviderInput {
            data_leaves_company: true,
            ..local.clone()
        },
    ] {
        assert!(gateway.use_local_model(&elsewhere).is_err());
    }
    gateway.use_local_model(&local).expect("register");
    assert!(!gateway.is_enabled());
    assert!(!gateway.is_ready(), "no golden run yet");

    // An administrator forbids one feature; the next start keeps that.
    let (feature, class) = (AiFeature::MissedPaths, ProjectClassification::Restricted);
    let off = PolicyRule {
        enabled: false,
        provider_id: "assist-model".into(),
        allow_external_data: false,
    };
    gateway
        .set_policy(&admin(), feature, class, off)
        .expect("policy");
    let passed = |feature: AiFeature| -> Gate {
        [Version {
            feature: feature.as_str().into(),
            prompt: prompt::version(feature),
            model: "assist-model/qwen4-35b-a3b".into(),
        }]
        .into_iter()
        .collect()
    };
    let again = open(passed(feature));
    again.use_local_model(&local).expect("register again");
    assert!(!again.is_ready(), "the only checked feature is forbidden");
    let again = open(passed(AiFeature::MissedThreats));
    again.use_local_model(&local).expect("register again");
    assert!(again.is_ready());
    assert!(!again.is_enabled());
    assert_eq!(again.list_providers(&admin()).expect("list").len(), 1);

    // The gate file of a running server: a new run counts at once.
    let file = dir.path().join("ai_golden_gate.json");
    let live = open(Gate::default())
        .with_golden_file(&file, "2")
        .expect("no file yet");
    assert!(!live.is_ready());
    passed(AiFeature::MissedThreats)
        .save(&file, "2")
        .expect("passed");
    assert!(live.is_ready());
    Gate::default().save(&file, "2").expect("not passed");
    assert!(!live.is_ready());
    std::fs::write(&file, "{").expect("damaged");
    assert!(!live.is_ready(), "a damaged file approves nothing");
    assert!(open(Gate::default()).with_golden_file(&file, "2").is_err());
}
