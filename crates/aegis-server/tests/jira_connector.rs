//! End-to-end tests for the Jira Cloud (v3) and Jira Data Center (v2)
//! connectors against a local loopback mock Jira HTTP server (INT-04, 094b).

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use aegis_auth::http::HyperClient;
use aegis_model::{
    ControlId, ElementId, ElementKind, ElementRef, ExternalSystem, Methodology, Op, Project,
    Provenance,
};
use aegis_server::accounts::{AccountBackend, AuditKind, EventLog, MemoryAccounts};
use aegis_server::auth::Principal;
use aegis_server::connector::jira::{JiraConnector, PushTarget};
use aegis_server::connector::queue::{BoundedQueue, RetryPolicy};
use aegis_server::connector::secret::{ConnectorCredentials, SecretKey};
use aegis_server::connector::{ConnectorError, ConnectorKind, ConnectorRegistry, ProjectMapping};
use aegis_server::ids::ProjectId;
use base64::Engine as _;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpListener;
use tokio::sync::Mutex;

#[derive(Clone, Debug)]
struct RecordedRequest {
    method: String,
    path: String,
    auth: Option<String>,
    body: String,
}

struct MockJira {
    base_url: String,
    requests: Arc<Mutex<Vec<RecordedRequest>>>,
    fail_429_once: Arc<AtomicUsize>,
    stall_ms: Arc<AtomicUsize>,
    handle: tokio::task::JoinHandle<()>,
}

impl Drop for MockJira {
    fn drop(&mut self) {
        self.handle.abort();
    }
}

impl MockJira {
    async fn start(next_status: &'static str) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let requests = Arc::new(Mutex::new(Vec::new()));
        let fail_429_once = Arc::new(AtomicUsize::new(0));
        let stall_ms = Arc::new(AtomicUsize::new(0));
        let counter = Arc::new(AtomicUsize::new(1));
        let issues: Arc<Mutex<BTreeMap<String, (String, String)>>> =
            Arc::new(Mutex::new(BTreeMap::new()));

        let reqs_ref = Arc::clone(&requests);
        let fail_ref = Arc::clone(&fail_429_once);
        let stall_ref = Arc::clone(&stall_ms);
        let handle = tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let reqs_ref = Arc::clone(&reqs_ref);
                let fail_ref = Arc::clone(&fail_ref);
                let stall_ref = Arc::clone(&stall_ref);
                let counter = Arc::clone(&counter);
                let issues = Arc::clone(&issues);
                tokio::spawn(async move {
                    let mut buf = vec![0_u8; 32 * 1024];
                    let Ok(n) = sock.read(&mut buf).await else {
                        return;
                    };
                    if n == 0 {
                        return;
                    }
                    let raw = String::from_utf8_lossy(&buf[..n]);
                    let (head, body) = raw.split_once("\r\n\r\n").unwrap_or((&raw, ""));
                    let mut lines = head.lines();
                    let first = lines.next().unwrap_or_default();
                    let mut parts = first.split_whitespace();
                    let method = parts.next().unwrap_or_default().to_owned();
                    let path = parts.next().unwrap_or_default().to_owned();
                    let mut auth = None;
                    for line in lines {
                        if let Some((k, v)) = line.split_once(':')
                            && k.eq_ignore_ascii_case("authorization")
                        {
                            auth = Some(v.trim().to_owned());
                        }
                    }
                    reqs_ref.lock().await.push(RecordedRequest {
                        method: method.clone(),
                        path: path.clone(),
                        auth,
                        body: body.to_owned(),
                    });

                    let delay = stall_ref.load(Ordering::SeqCst);
                    if delay > 0 {
                        tokio::time::sleep(Duration::from_millis(delay as u64)).await;
                    }

                    if fail_ref.fetch_sub(1, Ordering::SeqCst) > 0 {
                        let resp = "HTTP/1.1 429 Too Many Requests\r\nRetry-After: 0\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}";
                        let _ = sock.write_all(resp.as_bytes()).await;
                        return;
                    }
                    fail_ref.store(0, Ordering::SeqCst);

                    let (status_line, resp_body) = if method == "POST"
                        && (path == "/rest/api/3/issue" || path == "/rest/api/2/issue")
                    {
                        let parsed: Value = serde_json::from_str(body).unwrap_or(Value::Null);
                        let proj_key = parsed["fields"]["project"]["key"].as_str().unwrap_or("SEC");
                        let summary = parsed["fields"]["summary"]
                            .as_str()
                            .unwrap_or("Untitled")
                            .to_owned();
                        let num = counter.fetch_add(1, Ordering::SeqCst);
                        let key = format!("{proj_key}-{num}");
                        issues
                            .lock()
                            .await
                            .insert(key.clone(), (summary, next_status.to_owned()));
                        ("201 Created", json!({ "key": key }).to_string())
                    } else if method == "GET" && path.contains("/issue/") {
                        let without_q = path.split('?').next().unwrap_or(&path);
                        let key = without_q.rsplit('/').next().unwrap_or_default();
                        if let Some((summary, st)) = issues.lock().await.get(key).cloned() {
                            (
                                "200 OK",
                                json!({
                                    "key": key,
                                    "fields": {
                                        "summary": summary,
                                        "status": { "name": st }
                                    }
                                })
                                .to_string(),
                            )
                        } else {
                            ("404 Not Found", "{}".to_owned())
                        }
                    } else {
                        ("404 Not Found", "{}".to_owned())
                    };
                    let resp = format!(
                        "HTTP/1.1 {status_line}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{resp_body}",
                        resp_body.len()
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                });
            }
        });
        Self {
            base_url: format!("http://{addr}"),
            requests,
            fail_429_once,
            stall_ms,
            handle,
        }
    }
}

fn sample_project() -> (Project, ElementId, ControlId) {
    let m = Arc::new(Methodology::iso21434_r155().expect("builtin"));
    let mut project = Project::new(m);
    let prov = Provenance::human("alice", 1_700_000_000_000);
    let req_id = ElementId::new_v7();
    let ctrl_id = ControlId::new_v7();
    for op in [
        Op::AddElement {
            id: req_id,
            kind: ElementKind::Requirement,
            name: "Verify firmware signature".into(),
            provenance: prov.clone(),
        },
        Op::SetDescription {
            target: ElementRef::Element(req_id),
            text: "Bootloader must verify Ed25519 signatures.".into(),
            provenance: prov.clone(),
        },
        Op::AddSecurityControl {
            id: ctrl_id,
            name: "Secure Boot".into(),
            provenance: prov.clone(),
        },
        Op::SetDescription {
            target: ElementRef::Control(ctrl_id),
            text: "Hardware root of trust verifies flash image.".into(),
            provenance: prov,
        },
    ] {
        project.apply(op).expect("setup op");
    }
    (project, req_id, ctrl_id)
}

#[tokio::test]
async fn jira_cloud_v3_push_link_and_status_pull_with_retry_after() {
    let mock = MockJira::start("In Progress").await;
    mock.fail_429_once.store(1, Ordering::SeqCst);

    let events = EventLog::standalone(AccountBackend::Memory(MemoryAccounts::new()));
    let reg = ConnectorRegistry::new(SecretKey::generate().expect("key"), Some(events.clone()));
    let admin = Principal::admin("admin");
    let token = "cloud-secret-token-xyz";
    reg.set_connector(
        &admin,
        "jira-cloud",
        ConnectorKind::JiraCloud,
        &mock.base_url,
        5_000,
        true,
        &ConnectorCredentials::JiraCloud {
            email: "tara@example.com".into(),
            api_token: token.into(),
        },
    )
    .await
    .expect("set connector");

    let project_id = ProjectId::new_v7();
    reg.set_project_mapping(
        &admin,
        ProjectMapping {
            project_id,
            connector_id: "jira-cloud".into(),
            remote_project_key: "SEC".into(),
            requirement_issue_type: "Requirement".into(),
            control_issue_type: "Control".into(),
            extra_fields: BTreeMap::from([("customfield_1001".into(), "ISO21434".into())]),
        },
    )
    .await
    .expect("set mapping");

    let queue = BoundedQueue::new(
        4,
        RetryPolicy {
            max_attempts: 3,
            base_backoff: Duration::from_millis(5),
            max_retry_after: Duration::from_secs(1),
            request_timeout: Duration::from_secs(5),
        },
    );
    let jira = JiraConnector::new(HyperClient::new(), reg, queue);
    let (mut project, req_id, ctrl_id) = sample_project();

    // Push requirement (first attempt hits 429 + Retry-After: 0, second succeeds).
    let req_out = jira
        .push_and_link(
            project_id,
            &project,
            PushTarget::Requirement(req_id),
            "alice",
            1_700_000_010_000,
        )
        .await
        .expect("push requirement");
    assert_eq!(req_out.issue_key, "SEC-1");
    assert_eq!(req_out.issue_url, format!("{}/browse/SEC-1", mock.base_url));
    project.apply(req_out.op).expect("link requirement");

    // Push security control.
    let ctrl_out = jira
        .push_and_link(
            project_id,
            &project,
            PushTarget::Control(ctrl_id),
            "alice",
            1_700_000_011_000,
        )
        .await
        .expect("push control");
    assert_eq!(ctrl_out.issue_key, "SEC-2");
    project.apply(ctrl_out.op).expect("link control");

    // Verify Basic auth, v3 path, ADF description, and custom field on mock.
    let expected_basic = format!(
        "Basic {}",
        base64::engine::general_purpose::STANDARD.encode(format!("tara@example.com:{token}"))
    );
    let reqs = mock.requests.lock().await.clone();
    assert_eq!(reqs.len(), 3, "1 retried 429 + 2 successful creates");
    assert_eq!(reqs[1].method, "POST");
    assert_eq!(reqs[1].path, "/rest/api/3/issue");
    assert_eq!(reqs[1].auth.as_deref(), Some(expected_basic.as_str()));
    let body: Value = serde_json::from_str(&reqs[1].body).expect("json");
    assert_eq!(body["fields"]["issuetype"]["name"], "Requirement");
    assert_eq!(body["fields"]["description"]["type"], "doc");
    assert_eq!(body["fields"]["customfield_1001"], "ISO21434");

    // Pull statuses for all linked elements and apply returned ops.
    let pulled = jira
        .pull_statuses(project_id, &project, &[], "alice", 1_700_000_020_000)
        .await
        .expect("pull statuses");
    assert_eq!(pulled.statuses.len(), 2);
    assert!(pulled.statuses.iter().all(|s| s.status == "In Progress"));
    for op in pulled.ops {
        project.apply(op).expect("apply pull op");
    }
    let req_refs = project.external_refs(ElementRef::Element(req_id));
    assert_eq!(req_refs.len(), 1);
    assert_eq!(req_refs[0].system, ExternalSystem::Jira);
    assert!(req_refs[0].title.starts_with("[In Progress] "));
    assert_eq!(req_refs[0].synced_ms, Some(1_700_000_020_000));

    // Audit log recorded push and pull events and never leaked the token.
    let logged = events.recent(20).await.expect("events");
    let kinds: Vec<AuditKind> = logged.iter().map(|e| e.kind).collect();
    assert!(kinds.contains(&AuditKind::ConnectorPushed));
    assert!(kinds.contains(&AuditKind::ConnectorPulled));
    for ev in &logged {
        assert!(!ev.detail.contains(token));
        assert!(!ev.target.contains(token));
    }
}

#[tokio::test]
async fn jira_data_center_v2_push_pull_and_timeout() {
    let mock = MockJira::start("Done").await;
    let reg = ConnectorRegistry::new(SecretKey::generate().expect("key"), None);
    let admin = Principal::admin("admin");
    let pat = "dc-pat-secret-456";
    reg.set_connector(
        &admin,
        "jira-dc",
        ConnectorKind::JiraDataCenter,
        &mock.base_url,
        5_000,
        true,
        &ConnectorCredentials::JiraDataCenter {
            personal_access_token: pat.into(),
        },
    )
    .await
    .expect("set connector");

    let project_id = ProjectId::new_v7();
    reg.set_project_mapping(
        &admin,
        ProjectMapping {
            project_id,
            connector_id: "jira-dc".into(),
            remote_project_key: "AUTO".into(),
            requirement_issue_type: "Story".into(),
            control_issue_type: "Task".into(),
            extra_fields: BTreeMap::new(),
        },
    )
    .await
    .expect("set mapping");

    let queue = BoundedQueue::new(
        4,
        RetryPolicy {
            max_attempts: 1,
            base_backoff: Duration::from_millis(5),
            max_retry_after: Duration::from_secs(1),
            request_timeout: Duration::from_millis(250),
        },
    );
    let jira = JiraConnector::new(HyperClient::new(), reg, queue);
    let (mut project, req_id, _) = sample_project();

    let out = jira
        .push_and_link(
            project_id,
            &project,
            PushTarget::Requirement(req_id),
            "bob",
            1_700_000_030_000,
        )
        .await
        .expect("push dc");
    assert_eq!(out.issue_key, "AUTO-1");
    project.apply(out.op).expect("link");

    let reqs = mock.requests.lock().await.clone();
    assert_eq!(reqs[0].path, "/rest/api/2/issue");
    assert_eq!(reqs[0].auth.as_deref(), Some("Bearer dc-pat-secret-456"));
    let body: Value = serde_json::from_str(&reqs[0].body).expect("json");
    assert!(body["fields"]["description"].is_string());

    let pulled = jira
        .pull_statuses(
            project_id,
            &project,
            &[ElementRef::Element(req_id)],
            "bob",
            1_700_000_040_000,
        )
        .await
        .expect("pull dc");
    assert_eq!(pulled.statuses.len(), 1);
    assert_eq!(pulled.statuses[0].status, "Done");

    // Stalled server triggers Timeout.
    mock.stall_ms.store(600, Ordering::SeqCst);
    let err = jira
        .pull_statuses(
            project_id,
            &project,
            &[ElementRef::Element(req_id)],
            "bob",
            1_700_000_050_000,
        )
        .await
        .expect_err("should time out");
    assert_eq!(err, ConnectorError::Timeout);
}
