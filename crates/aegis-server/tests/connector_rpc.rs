//! End-to-end gRPC service tests for external connectors (INT-03, INT-04, 094c).

use crate::common;

use std::collections::HashMap;
use std::io::Cursor;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use aegis_model::{
    ElementId, ElementKind, ElementRef, ExternalSystem, Methodology, Op, OpCodec, Project,
    Provenance,
};
use aegis_server::connector::ConnectorRegistry;
use aegis_server::connector::secret::SecretKey;
use aegis_server::methodologies::Methodologies;
use aegis_server::pb::aegis_server::Aegis as _;
use aegis_server::{AegisService, MemoryStore, Principal, Registry, pb};
use common::{METHODOLOGY, add_contract_headers, fast_config};
use serde_json::json;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpListener;
use tokio_stream::StreamExt as _;
use tonic::{Code, Request};

fn by<T>(who: &Principal, message: T) -> Request<T> {
    let mut contract = Request::new(());
    add_contract_headers(&mut contract);
    let mut request = Request::new(message);
    *request.metadata_mut() = contract.metadata().clone();
    request.extensions_mut().insert(who.clone());
    request
}

async fn start_mock_jira() -> (String, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    let seq = Arc::new(AtomicUsize::new(1));
    let handle = tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = listener.accept().await else {
                break;
            };
            let seq = Arc::clone(&seq);
            tokio::spawn(async move {
                let mut buf = vec![0_u8; 16 * 1024];
                let Ok(n) = sock.read(&mut buf).await else {
                    return;
                };
                if n == 0 {
                    return;
                }
                let raw = String::from_utf8_lossy(&buf[..n]);
                let first = raw.lines().next().unwrap_or_default();
                let mut parts = first.split_whitespace();
                let method = parts.next().unwrap_or_default();
                let path = parts.next().unwrap_or_default();
                let (status, body) = if method == "POST" && path == "/rest/api/3/issue" {
                    let k = format!("SEC-{}", seq.fetch_add(1, Ordering::SeqCst));
                    ("201 Created", json!({ "key": k }).to_string())
                } else if method == "GET" && path.starts_with("/rest/api/3/issue/") {
                    (
                        "200 OK",
                        json!({
                            "fields": {
                                "summary": "Verify boot signature",
                                "status": { "name": "Verified" }
                            }
                        })
                        .to_string(),
                    )
                } else {
                    ("404 Not Found", "{}".to_owned())
                };
                let resp = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            });
        }
    });
    (format!("http://{addr}"), handle)
}

#[tokio::test]
async fn connector_rpcs_configure_push_and_pull_into_project_snapshot() {
    let (mock_url, mock_handle) = start_mock_jira().await;

    let registry = Arc::new(Registry::new(
        Arc::new(MemoryStore::new()),
        Arc::new(Methodologies::builtin().expect("builtin")),
        Arc::new(fast_config()),
    ));
    let connectors = ConnectorRegistry::new(SecretKey::generate().expect("key"), None);
    let svc = AegisService::new(Arc::clone(&registry)).with_connectors(connectors);
    let admin = Principal::admin("admin");
    let user = Principal::user("alice");

    // Non-admin cannot configure or list connectors.
    let err = svc
        .list_connectors(by(&user, pb::ListConnectorsRequest {}))
        .await
        .expect_err("non-admin refused");
    assert_eq!(err.code(), Code::PermissionDenied);

    // Admin configures Jira Cloud connector.
    let info = svc
        .set_connector(by(
            &admin,
            pb::SetConnectorRequest {
                id: "jira-main".into(),
                kind: "jira_cloud".into(),
                base_url: mock_url.clone(),
                timeout_ms: 5_000,
                enabled: true,
                email: "sec@example.com".into(),
                secret_token: "rpc-secret-token".into(),
            },
        ))
        .await
        .expect("set connector")
        .into_inner();
    assert_eq!(info.id, "jira-main");
    assert_eq!(info.kind, "jira_cloud");

    let listed = svc
        .list_connectors(by(&admin, pb::ListConnectorsRequest {}))
        .await
        .expect("list")
        .into_inner();
    assert_eq!(listed.connectors.len(), 1);

    // Create project, add a requirement, map project to connector.
    let created = svc
        .create_project(by(
            &admin,
            pb::CreateProjectRequest {
                name: "Braking ECU".into(),
                methodology_key: METHODOLOGY.into(),
            },
        ))
        .await
        .expect("create project")
        .into_inner();
    let project_id = created.project.expect("summary").project_id;

    let lease = svc
        .acquire_lock(by(
            &user,
            pb::LockRequest {
                project_id: project_id.clone(),
            },
        ))
        .await
        .expect("lock")
        .into_inner();

    let req_id = ElementId::new_v7();
    let add_req = Op::AddElement {
        id: req_id,
        kind: ElementKind::Requirement,
        name: "Verify boot signature".into(),
        provenance: Provenance::human("alice", 1_700_000_000_000),
    };
    let meth = Arc::new(Methodology::iso21434_r155().expect("builtin"));
    let codec = OpCodec::new(Arc::clone(&meth));
    svc.submit_ops(by(
        &user,
        pb::SubmitOpsRequest {
            project_id: project_id.clone(),
            lock_token: lease.token.clone(),
            base_seq: 0,
            ops: vec![codec.encode(&add_req).expect("encode").into()],
            company_library_item_ids: Vec::new(),
        },
    ))
    .await
    .expect("submit requirement");

    svc.set_project_connector_mapping(by(
        &admin,
        pb::SetProjectConnectorMappingRequest {
            project_id: project_id.clone(),
            connector_id: "jira-main".into(),
            remote_project_key: "SEC".into(),
            requirement_issue_type: "Requirement".into(),
            control_issue_type: "Control".into(),
            extra_fields: HashMap::new(),
        },
    ))
    .await
    .expect("set mapping");

    // Push requirement -> creates SEC-1 and writes Op::SetExternalRefs to project.
    let pushed = svc
        .push_connector_item(by(
            &user,
            pb::PushConnectorItemRequest {
                project_id: project_id.clone(),
                lock_token: lease.token.clone(),
                target_kind: "requirement".into(),
                target_id: req_id.to_string(),
            },
        ))
        .await
        .expect("push")
        .into_inner();
    assert_eq!(pushed.issue_key, "SEC-1");
    assert_eq!(pushed.last_seq, 2);

    // Pull statuses -> fetches "Verified" and updates external ref in project.
    let pulled = svc
        .pull_connector_statuses(by(
            &user,
            pb::PullConnectorStatusesRequest {
                project_id: project_id.clone(),
                lock_token: lease.token.clone(),
            },
        ))
        .await
        .expect("pull")
        .into_inner();
    assert_eq!(pulled.statuses.len(), 1);
    assert_eq!(pulled.statuses[0].status, "Verified");
    assert_eq!(pulled.last_seq, 3);

    // Reopen project snapshot and verify the Jira external ref persisted.
    let mut stream = svc
        .open_project(by(
            &user,
            pb::OpenProjectRequest {
                project_id: project_id.clone(),
            },
        ))
        .await
        .expect("open")
        .into_inner();
    let mut bytes = Vec::new();
    while let Some(chunk) = stream.next().await {
        bytes.extend_from_slice(&chunk.expect("chunk").data);
    }
    let meth = Arc::new(Methodology::iso21434_r155().expect("builtin"));
    let project = Project::load(Cursor::new(&bytes), meth).expect("load");
    let refs = project.external_refs(ElementRef::Element(req_id));
    assert_eq!(refs.len(), 1);
    assert_eq!(refs[0].system, ExternalSystem::Jira);
    assert_eq!(refs[0].key.as_ref(), "SEC-1");
    assert!(refs[0].title.starts_with("[Verified] "));

    mock_handle.abort();
}
