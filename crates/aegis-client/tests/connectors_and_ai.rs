//! End-to-end gRPC integration tests for `aegis_client::connection::Connection`
//! calling Connectors, Service Accounts, and AI Gateway RPCs on `aegis-server`.

use std::sync::Arc;
use std::time::Duration;

use aegis_auth::http::HyperClient;
use aegis_client::commands::Command;
use aegis_client::connection::{Connection, DevLogin};
use aegis_client::sample::sample_ops;
use aegis_client::session::{Session, SessionConfig};
use aegis_client::state::{ConnectionView, Mode, Severity, SyncView, ViewModel};
use aegis_client::suggest::{SuggestionAction, SuggestionPlace};
use aegis_model::{AssetId, ComponentId, ElementRef, Methodology, Op, OpCodec, Provenance};
use aegis_proto as pb;
use aegis_server::accounts::service::{AccountsService, LoginOptions};
use aegis_server::ai_gateway::audit::{AiAuditEntry, AiAuditRetention, AiDecision};
use aegis_server::ai_gateway::{AiFeature, AiGateway, GatewayKey, prompt};
use aegis_server::auth_layer::{AuthLayer, DevAuthn, WithServiceTokens};
use aegis_server::config::ServerConfig;
use aegis_server::connector::ConnectorRegistry;
use aegis_server::connector::secret::SecretKey;
use aegis_server::golden::Version;
use aegis_server::methodologies::Methodologies;
use aegis_server::service_accounts::ServiceAccountStore;
use aegis_server::{AegisService, MemoryStore, Registry, server};
use serde_json::json;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpListener;
use tokio_stream::wrappers::TcpListenerStream;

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
                        "overview": "The item keeps the key of a bootloader.",
                        "translated_text": "ECUブートローダー署名鍵",
                        "threats": [{
                            "key": "Bootloader Key / information-disclosure",
                            "name": "Key read from the flash",
                            "story": "A workshop thief reads the flash with a debugger.",
                            "damage": "new",
                            "why": "The key is in every unit."
                        }],
                        "paths": [{
                            "goal": "Clone a stolen key",
                            "steps": [{ "do": "Borrow the key", "via": "Main board" }, { "do": "Copy it", "via": "Main board" }],
                            "why": "Nobody notices a copy."
                        }],
                        // What a second look adds, area by area.
                        "people": [{
                            "goal": "Pose as a service engineer",
                            "steps": [{ "do": "Ask for the board", "via": "Main board" }],
                            "why": "Boards are swapped every week."
                        }]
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

type Gateway = Arc<AiGateway<HyperClient>>;

async fn start_test_server() -> (String, Gateway, tokio::task::JoinHandle<()>) {
    let store = Arc::new(MemoryStore::new());
    let meths = Arc::new(Methodologies::builtin().expect("builtin"));
    let registry = Arc::new(Registry::new(
        store,
        meths,
        Arc::new(ServerConfig::default()),
    ));
    let connectors = ConnectorRegistry::new(SecretKey::generate().expect("key"), None);
    let service_accounts = ServiceAccountStore::new(None);
    let gate = AiFeature::ALL
        .into_iter()
        .map(|feature| Version {
            feature: feature.as_str().into(),
            prompt: prompt::version(feature),
            model: "local-mock/local-model".into(),
        })
        .collect();
    let gateway = Arc::new(
        AiGateway::new(
            HyperClient::new(),
            GatewayKey::generate().expect("key"),
            AiAuditRetention::default(),
        )
        .with_golden_gate(gate),
    );
    let service = AegisService::new(registry)
        .with_connectors(connectors)
        .with_service_accounts(service_accounts.clone())
        .with_ai_gateway(Arc::clone(&gateway));
    let public = AccountsService::new(None, LoginOptions::development("Test"));
    let layer = AuthLayer::new(
        Arc::new(WithServiceTokens {
            inner: DevAuthn,
            tokens: service_accounts,
        }),
        "",
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    let handle = tokio::spawn(async move {
        let _ = server::router(service, public, layer)
            .serve_with_incoming(TcpListenerStream::new(listener))
            .await;
    });
    (format!("http://{addr}"), gateway, handle)
}

#[tokio::test]
async fn client_connection_drives_connectors_service_tokens_and_ai_gateway() {
    let (url, _, server_handle) = start_test_server().await;

    let admin = Connection::connect(&url, Arc::new(DevLogin::new("admin", true)))
        .await
        .expect("admin connect");
    let author = Connection::connect(&url, Arc::new(DevLogin::new("alice", false)))
        .await
        .expect("author connect");

    // 1. Connectors via client Connection
    let conn_info = admin
        .set_connector(pb::SetConnectorRequest {
            id: "jira-eu".into(),
            kind: "jira_cloud".into(),
            base_url: "https://acme.atlassian.net".into(),
            timeout_ms: 8_000,
            enabled: true,
            email: "bot@acme.example".into(),
            secret_token: "secret-api-token".into(),
        })
        .await
        .expect("set_connector");
    assert_eq!(conn_info.id, "jira-eu");
    assert_eq!(admin.list_connectors().await.expect("list").len(), 1);
    admin.remove_connector("jira-eu").await.expect("remove");
    assert!(admin.list_connectors().await.expect("list").is_empty());

    // 2. Service Accounts via client Connection
    let issued = admin
        .create_service_token(pb::CreateServiceTokenRequest {
            name: "ci-exporter".into(),
            scopes: vec!["read".into()],
            allowed_project_ids: Vec::new(),
            expires_ms: 0,
        })
        .await
        .expect("create_service_token");
    assert!(issued.secret_token.starts_with("aegis_sa_"));
    let token_id = issued.info.expect("info").id;
    assert_eq!(admin.list_service_tokens().await.expect("list").len(), 1);
    admin.revoke_service_token(&token_id).await.expect("revoke");

    // 3. Create project + asset, then call AI Gateway RPCs via client Connection
    let meth = Arc::new(Methodology::iso21434_r155().expect("iso21434"));
    let proj = author
        .create_project("Client AI Demo", meth.key())
        .await
        .expect("create_project");
    let lease = author.acquire(&proj.project_id).await.expect("acquire");

    let asset_id = AssetId::new_v7();
    let add_op = Op::AddAsset {
        id: asset_id,
        name: Arc::from("Bootloader Key"),
        properties: meth.all_properties(),
        provenance: Provenance::human(Arc::from("alice"), 1),
    };

    let codec = OpCodec::new(meth);
    let ops = vec![
        codec.encode(&add_op).expect("encode").into(),
        codec
            .encode(&Op::SetDescription {
                target: ElementRef::Asset(asset_id),
                text: Arc::from("ECU bootloader signing key."),
                provenance: Provenance::human(Arc::from("alice"), 2),
            })
            .expect("encode")
            .into(),
    ];
    author
        .submit(&proj.project_id, &lease.token, 0, ops)
        .await
        .expect("submit");

    let mock = MockLlm::start().await;
    assert!(
        admin
            .set_ai_gateway_enabled(true)
            .await
            .expect("enable gateway")
    );
    admin
        .set_ai_provider(pb::SetAiProviderRequest {
            id: "local-mock".into(),
            adapter: "openai_compatible".into(),
            base_url: mock.base_url.clone(),
            model: "local-model".into(),
            data_leaves_company: false,
            model_license: "Apache-2.0".into(),
            api_key: "sk-local".into(),
        })
        .await
        .expect("set_ai_provider");
    let listed = admin.list_ai_providers().await.expect("list_ai_providers");
    assert!(listed.enabled);
    assert_eq!(listed.providers.len(), 1);

    for feature in ["report_summary", "translation", "missed_threats"] {
        admin
            .set_ai_policy(pb::SetAiPolicyRequest {
                classification: "internal".into(),
                feature: feature.into(),
                allowed: true,
                provider_id: "local-mock".into(),
                allow_external_data: false,
            })
            .await
            .expect("set_ai_policy");
    }

    // Only an administrator says how confidential a project is.
    let refused = author
        .set_ai_classification(&proj.project_id, "internal")
        .await;
    assert!(refused.is_err());
    admin
        .set_ai_classification(&proj.project_id, "internal")
        .await
        .expect("set_ai_classification");

    let summary = author
        .draft_ai_report_summary(&proj.project_id)
        .await
        .expect("draft_ai_report_summary");
    assert!(
        summary
            .summary
            .starts_with("The item keeps the key of a bootloader.")
    );
    assert_eq!(summary.engine_counts.expect("counts").assets, 1);

    let tr = author
        .translate_ai_description(&proj.project_id, "asset", &asset_id.to_string(), "ja")
        .await
        .expect("translate_ai_description");
    assert_eq!(tr.target_lang, "ja");
    assert_eq!(tr.translated_text, "ECUブートローダー署名鍵");
    assert!(!tr.encoded_op.is_empty());

    let missed = author
        .propose_ai_missed(&proj.project_id, "threats", "", Vec::new())
        .await
        .expect("propose_ai_missed");
    let [idea] = &missed.ideas[..] else {
        panic!("one idea: {:?}", missed.ideas)
    };
    assert_eq!(idea.title, "Key read from the flash");
    assert_eq!(idea.reason, "The key is in every unit.");
    author
        .submit(&proj.project_id, &lease.token, 2, idea.encoded_ops.clone())
        .await
        .expect("the idea can be submitted as it is");
    for (kind, threat) in [("everything", ""), ("paths", "no-id")] {
        let refused = author
            .propose_ai_missed(&proj.project_id, kind, threat, Vec::new())
            .await;
        assert!(refused.is_err(), "{kind}");
    }

    author
        .record_ai_decision(tr.audit_id, true)
        .await
        .expect("record_ai_decision");

    server_handle.abort();
}

/// The button of the attack tree shows the model's paths with their reasons.
#[tokio::test]
async fn an_open_tree_gets_the_paths_of_the_model_or_the_built_in_steps() {
    let (url, gateway, server_handle) = start_test_server().await;
    let login = |name: &str, admin| Arc::new(DevLogin::new(name, admin));
    let admin = Connection::connect(&url, login("admin", true))
        .await
        .expect("admin");
    let alice = Connection::connect(&url, login("alice", false))
        .await
        .expect("alice");
    let meth = Arc::new(Methodology::iso21434_r155().expect("iso21434"));
    let id = alice
        .create_project("Tree", meth.key())
        .await
        .expect("project")
        .project_id;
    let lease = alice.acquire(&id).await.expect("lease");
    let codec = OpCodec::new(Arc::clone(&meth));
    let mut ops = sample_ops(&meth, "alice", 1).expect("sample");
    ops.push(Op::AddComponent {
        id: ComponentId::new_v7(),
        name: "Main board".into(),
        parent: None,
        provenance: Provenance::human("alice", 2),
    });
    let ops = ops
        .iter()
        .map(|op| codec.encode(op).expect("encode").into())
        .collect();
    alice.submit(&id, &lease.token, 0, ops).await.expect("sent");
    alice.release(&id, &lease.token).await.expect("released");

    let (session, _) = Session::start(&url, login("alice", false), SessionConfig::new("alice"));
    until(&session, |vm| {
        matches!(vm.connection, ConnectionView::Online { .. })
    })
    .await;
    session.send(Command::OpenProject { id }).expect("sent");
    until(&session, |vm| vm.project.is_some()).await;
    session.send(Command::BeginEdit).expect("sent");
    let open = until(&session, |vm| {
        vm.project.as_ref().is_some_and(|p| p.mode == Mode::Editing)
    })
    .await;
    let tree = {
        let project = &open.project.as_ref().expect("open").snapshot;
        let (_, _, threat) = project
            .threat_scenarios()
            .find(|(_, _, t)| t.attack_tree().is_some())
            .expect("a threat with a tree");
        let idx = threat.attack_tree().expect("tree");
        project
            .attack_trees()
            .find(|(i, _, _)| *i == idx)
            .expect("tree")
            .1
    };
    let generate = || {
        session
            .send(Command::ReviewSuggestions {
                place: SuggestionPlace::Tree(tree),
                action: SuggestionAction::Generate {
                    selected_node: None,
                },
            })
            .expect("sent");
    };
    let rows = |vm: &ViewModel| vm.project.as_ref().expect("open").suggestions.clone();

    // The gateway is off: the built-in steps.
    generate();
    let vm = until(&session, |vm| !rows(vm).is_empty()).await;
    assert!(rows(&vm).iter().all(|r| r.kind == "Step"));

    let mock = MockLlm::start().await;
    admin.set_ai_gateway_enabled(true).await.expect("on");
    admin
        .set_ai_provider(pb::SetAiProviderRequest {
            id: "local-mock".into(),
            adapter: "openai_compatible".into(),
            base_url: mock.base_url.clone(),
            model: "local-model".into(),
            data_leaves_company: false,
            model_license: "Apache-2.0".into(),
            api_key: "sk-local".into(),
        })
        .await
        .expect("provider");
    admin
        .set_ai_policy(pb::SetAiPolicyRequest {
            classification: "restricted".into(),
            feature: "missed_paths".into(),
            allowed: true,
            provider_id: "local-mock".into(),
            allow_external_data: false,
        })
        .await
        .expect("policy");
    generate();
    let vm = until(&session, |vm| {
        rows(vm).iter().any(|r| r.label == "Clone a stolen key")
    })
    .await;
    let [row] = &rows(&vm)[..] else {
        panic!("one path: {:?}", rows(&vm))
    };
    assert_eq!(row.kind, "Sequential AND gate");
    assert!(row.detail.contains("Borrow the key"), "{}", row.detail);
    assert_eq!(row.reason, "Nobody notices a copy.");
    let review = |action| {
        let place = SuggestionPlace::Tree(tree);
        session
            .send(Command::ReviewSuggestions { place, action })
            .expect("sent");
    };

    // Asked again, the model looks elsewhere, and what waits stays.
    generate();
    let vm = until(&session, |vm| rows(vm).len() == 2).await;
    let both = rows(&vm);
    assert_eq!(both[0].label, "Pose as a service engineer");
    assert_eq!(both[1].id, row.id);
    // Rejected, it does not come back, and nothing else takes its place.
    review(SuggestionAction::Reject(both[0].id));
    until(&session, |vm| rows(vm).len() == 1).await;
    let refused = |log: &[AiAuditEntry]| {
        let failed = log.iter().filter(|e| e.decision == AiDecision::Failed);
        failed.count()
    };
    let before = refused(&gateway.audit_log().recent(20));
    generate();
    while refused(&gateway.audit_log().recent(20)) < before + 2 {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let vm = until(&session, |vm| {
        let last = vm.notices.last();
        last.is_some_and(|n| n.severity == Severity::Warning)
    })
    .await;
    assert_eq!(rows(&vm).len(), 1);

    review(SuggestionAction::Accept(row.id));
    until(&session, |vm| {
        let project = vm.project.as_ref().expect("open");
        project.suggestions.is_empty() && project.sync == SyncView::Synced
    })
    .await;
    // The decision is on its way in a call of its own.
    for _ in 0..50 {
        let log = gateway.audit_log().recent(20);
        let has = |decision| log.iter().any(|e| e.decision == decision);
        if has(AiDecision::Accepted) && has(AiDecision::Rejected) {
            server_handle.abort();
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("the decision is not in the log");
}

/// Waits until the view satisfies `ready`, or fails after five seconds.
async fn until(session: &Session, ready: impl Fn(&ViewModel) -> bool) -> Arc<ViewModel> {
    let mut rx = session.subscribe();
    tokio::time::timeout(Duration::from_secs(5), rx.wait_for(|vm| ready(vm)))
        .await
        .expect("in time")
        .expect("open")
        .clone()
}
