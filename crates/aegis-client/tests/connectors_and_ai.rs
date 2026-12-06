//! End-to-end gRPC integration tests for `aegis_client::connection::Connection`
//! calling Connectors, Service Accounts, and AI Gateway RPCs on `aegis-server`.

use std::sync::Arc;

use aegis_auth::http::HyperClient;
use aegis_client::connection::{Connection, DevLogin};
use aegis_model::{AssetId, ElementRef, Methodology, Op, OpCodec, Project, Provenance};
use aegis_proto as pb;
use aegis_server::accounts::service::{AccountsService, LoginOptions};
use aegis_server::ai_gateway::audit::AiAuditRetention;
use aegis_server::ai_gateway::{AiGateway, GatewayKey};
use aegis_server::auth_layer::{AuthLayer, DevAuthn, WithServiceTokens};
use aegis_server::config::ServerConfig;
use aegis_server::connector::ConnectorRegistry;
use aegis_server::connector::secret::SecretKey;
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
    async fn start(asset_cite: String) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let handle = tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let asset_cite = asset_cite.clone();
                tokio::spawn(async move {
                    let mut buf = vec![0_u8; 64 * 1024];
                    let Ok(n) = sock.read(&mut buf).await else {
                        return;
                    };
                    if n == 0 {
                        return;
                    }
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let content = if req.contains("Translate the following") {
                        json!({
                            "translated_text": "ECUブートローダー署名鍵"
                        })
                    } else {
                        json!({
                            "summary": "Executive summary covering 1 asset.",
                            "citations": [asset_cite],
                            "counts": {
                                "components": 0,
                                "assets": 1,
                                "damage_scenarios": 0,
                                "threat_scenarios": 0,
                                "controls": 0,
                                "requirements": 0
                            }
                        })
                    };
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

async fn start_test_server() -> (String, tokio::task::JoinHandle<()>) {
    let store = Arc::new(MemoryStore::new());
    let meths = Arc::new(Methodologies::builtin().expect("builtin"));
    let registry = Arc::new(Registry::new(
        store,
        meths,
        Arc::new(ServerConfig::default()),
    ));
    let connectors = ConnectorRegistry::new(SecretKey::generate().expect("key"), None);
    let service_accounts = ServiceAccountStore::new(None);
    let gateway = Arc::new(AiGateway::new(
        HyperClient::new(),
        GatewayKey::generate().expect("key"),
        AiAuditRetention::default(),
    ));
    let service = AegisService::new(registry)
        .with_connectors(connectors)
        .with_service_accounts(service_accounts.clone())
        .with_ai_gateway(gateway);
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
    (format!("http://{addr}"), handle)
}

#[tokio::test]
async fn client_connection_drives_connectors_service_tokens_and_ai_gateway() {
    let (url, server_handle) = start_test_server().await;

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
    let mut local = Project::new(Arc::clone(&meth));
    local.apply(add_op.clone()).expect("apply");
    let (asset_idx, _, _) = local.assets().next().expect("asset");
    let asset_cite = local.asset_visual_id(asset_idx).expect("vid");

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

    let mock = MockLlm::start(asset_cite.clone()).await;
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

    for feature in ["report_summary", "translation"] {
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

    let summary = author
        .draft_ai_report_summary(&proj.project_id, "internal")
        .await
        .expect("draft_ai_report_summary");
    assert_eq!(summary.citations, vec![asset_cite]);
    assert_eq!(summary.engine_counts.expect("counts").assets, 1);

    let tr = author
        .translate_ai_description(
            &proj.project_id,
            "internal",
            "asset",
            &asset_id.to_string(),
            "ja",
        )
        .await
        .expect("translate_ai_description");
    assert_eq!(tr.target_lang, "ja");
    assert_eq!(tr.translated_text, "ECUブートローダー署名鍵");
    assert!(!tr.encoded_op.is_empty());

    author
        .record_ai_decision(tr.audit_id, true)
        .await
        .expect("record_ai_decision");

    server_handle.abort();
}
