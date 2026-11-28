//! `aegis report` end to end (RPT-07): a real server with password login,
//! the current project and a baseline, and the refusals.

use std::path::Path;
use std::sync::Arc;

use aegis_client::connection::{Connection, PasswordLogin, Public};
use aegis_client::report::headless::{self, Request};
use aegis_client::transport::TransportKind;
use aegis_server::accounts::service::{AccountsService, LoginOptions};
use aegis_server::accounts::{AccountBackend, Accounts, AccountsConfig, MemoryAccounts};
use aegis_server::auth_layer::{AuthLayer, PasswordAuthn};
use aegis_server::config::ServerConfig;
use aegis_server::methodologies::Methodologies;
use aegis_server::{AegisService, MemoryStore, Registry, server};
use tokio::net::TcpListener;
use tokio::sync::oneshot;
use tokio_stream::wrappers::TcpListenerStream;

const ADMIN_PASSWORD: &str = "a long admin password";

struct TestServer {
    url: String,
    stop: Option<oneshot::Sender<()>>,
    done: Option<tokio::task::JoinHandle<()>>,
}

impl TestServer {
    async fn start() -> Self {
        let registry = Arc::new(Registry::new(
            Arc::new(MemoryStore::new()),
            Arc::new(Methodologies::builtin().expect("builtin")),
            Arc::new(ServerConfig::default()),
        ));
        let accounts = Arc::new(
            Accounts::open(
                AccountBackend::Memory(MemoryAccounts::new()),
                AccountsConfig::default(),
            )
            .await
            .expect("accounts"),
        );
        accounts
            .bootstrap_admin("admin", ADMIN_PASSWORD)
            .await
            .expect("bootstrap");
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let url = format!("http://{}", listener.local_addr().expect("addr"));
        let service = AegisService::new(Arc::clone(&registry)).with_accounts(Arc::clone(&accounts));
        let public =
            AccountsService::new(Some(Arc::clone(&accounts)), LoginOptions::password("Test"));
        let auth = AuthLayer::new(Arc::new(PasswordAuthn(Arc::clone(&accounts))), "");
        let (stop, stopped) = oneshot::channel::<()>();
        let done = tokio::spawn(async move {
            server::router(service, public, auth)
                .serve_with_incoming_shutdown(TcpListenerStream::new(listener), async {
                    let _ = stopped.await;
                    registry.shutdown().await;
                })
                .await
                .expect("serve");
        });
        TestServer {
            url,
            stop: Some(stop),
            done: Some(done),
        }
    }

    async fn stop(mut self) {
        if let Some(s) = self.stop.take() {
            let _ = s.send(());
        }
        if let Some(d) = self.done.take() {
            let _ = d.await;
        }
    }
}

fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(|a| (*a).to_owned()).collect()
}

async fn report(url: &str, extra: &[&str], out: &Path, password: &str) -> Result<(), String> {
    let mut all = args(&["--server", url, "--out", out.to_str().expect("utf-8")]);
    all.extend(args(extra));
    headless::run(Request::parse(&all)?, "admin", password).await
}

#[tokio::test]
async fn writes_reports_of_a_project_and_of_a_baseline() {
    let server = TestServer::start().await;
    let url = server.url.clone();
    let public = Public::connect(&url, TransportKind::Grpc)
        .await
        .expect("public");
    let session = public
        .log_in("admin", ADMIN_PASSWORD, "test")
        .await
        .expect("login");
    let login = Arc::new(PasswordLogin::new());
    login.set(&url, Some(session.token)).expect("bind login");
    let conn = Connection::connect(&url, login).await.expect("connect");
    let project = conn
        .create_project("Brake system", "iso21434-r155")
        .await
        .expect("create");
    let baseline = conn
        .create_baseline(&project.project_id, "release 1")
        .await
        .expect("baseline");
    conn.create_project("twin", "eu-cra").await.expect("create");
    conn.create_project("twin", "eu-cra").await.expect("create");

    let dir = std::env::temp_dir().join(format!("aegis-cli-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).expect("dir");
    let settings = dir.join("settings.json");
    std::fs::write(
        &settings,
        r#"{"report_profiles":[{"name":"Submission","filters":{"baseline":"release 1"}}]}"#,
    )
    .expect("settings");
    let settings = settings.to_str().expect("utf-8");

    for (format, magic) in [
        ("pdf", &b"%PDF"[..]),
        ("html", b"<!doctype html>"),
        ("xlsx", b"PK"),
        ("csv", b""),
    ] {
        let out = dir.join(format!("live.{format}"));
        report(
            &url,
            &[
                "--project",
                "Brake system",
                "--format",
                format,
                "--settings",
                settings,
                "--profile",
                "Submission",
            ],
            &out,
            ADMIN_PASSWORD,
        )
        .await
        .expect(format);
        let bytes = std::fs::read(&out).expect("written");
        assert!(
            !bytes.is_empty()
                && bytes
                    .to_ascii_lowercase()
                    .starts_with(&magic.to_ascii_lowercase()),
            "{format}"
        );
    }

    let out = dir.join("baseline.html");
    for wanted in ["release 1", baseline.baseline_id.as_str()] {
        report(
            &url,
            &[
                "--project",
                &project.project_id,
                "--baseline",
                wanted,
                "--format",
                "html",
                "--settings",
                settings,
            ],
            &out,
            ADMIN_PASSWORD,
        )
        .await
        .expect("baseline");
        let html = std::fs::read_to_string(&out).expect("written");
        assert!(html.contains("Brake system"));
    }
    let events = conn.events(100).await.expect("events");
    assert!(
        events
            .iter()
            .any(|e| format!("{e:?}").contains("profile=Submission")),
        "the export is in the event log: {events:?}"
    );

    let refused = dir.join("refused.html");
    for (extra, password, expected) in [
        (
            &["--project", "nope", "--format", "html"][..],
            ADMIN_PASSWORD,
            "no project named",
        ),
        (
            &["--project", "twin", "--format", "html"],
            ADMIN_PASSWORD,
            "give its ID",
        ),
        (
            &[
                "--project",
                "Brake system",
                "--format",
                "html",
                "--baseline",
                "nope",
            ],
            ADMIN_PASSWORD,
            "no baseline named",
        ),
        (
            &["--project", "Brake system", "--format", "html"],
            "wrong password here",
            "",
        ),
    ] {
        let error = report(&url, extra, &refused, password)
            .await
            .expect_err("refused");
        assert!(error.contains(expected), "{error}");
        assert!(!refused.exists());
    }
    std::fs::remove_dir_all(&dir).expect("clean up");
    server.stop().await;
}

#[test]
fn bad_arguments_are_refused() {
    let base = ["--server", "http://x", "--project", "p", "--out", "o"];
    for (extra, expected) in [
        (&[][..], "--format is required"),
        (&["--format", "doc"], "unknown format"),
        (&["--format"], "needs a value"),
        (&["--project", "q"], "given twice"),
        (&["--password", "secret"], "unknown option"),
        (
            &["--format", "pdf", "--settings", "/no/such/file"],
            "cannot read",
        ),
        (
            &["--format", "pdf", "--profile", "no such profile"],
            "no report profile named",
        ),
    ] {
        let mut all = args(&base);
        all.extend(args(extra));
        let error = Request::parse(&all).expect_err(expected);
        assert!(error.contains(expected), "{error}");
    }
}

#[tokio::test]
async fn review_notes_travel_to_the_server_and_back_as_threads() {
    use aegis_proto as pb;
    let server = TestServer::start().await;
    let url = server.url.clone();
    let public = Public::connect(&url, TransportKind::Grpc)
        .await
        .expect("public");
    let session = public
        .log_in("admin", ADMIN_PASSWORD, "test")
        .await
        .expect("login");
    let login = Arc::new(PasswordLogin::new());
    login.set(&url, Some(session.token)).expect("bind login");
    let conn = Connection::connect(&url, login).await.expect("connect");
    let project = conn
        .create_project("Brake system", "iso21434-r155")
        .await
        .expect("create")
        .project_id;
    let add = |thread: &str, kind: pb::ReviewKind, target: &str, text: &str| {
        conn.add_review_entry(pb::AddReviewEntryRequest {
            project_id: project.clone(),
            kind: kind.into(),
            thread_id: thread.into(),
            target: target.into(),
            op_seq: 0,
            text: text.into(),
        })
    };
    let first = add("", pb::ReviewKind::Note, "project", "Scope?")
        .await
        .expect("note");
    let second = add("", pb::ReviewKind::Note, "unknown-kind:1", "Odd")
        .await
        .expect("note");
    add(&first.thread_id, pb::ReviewKind::Note, "", "Added.")
        .await
        .expect("reply");
    add(&first.thread_id, pb::ReviewKind::Resolve, "", "")
        .await
        .expect("resolve");

    let record = conn.review_entries(&project).await.expect("list");
    assert!(record.intact);
    let threads = aegis_client::review::threads(&record.entries);
    assert_eq!(threads.len(), 2);
    assert_eq!(threads[0].element, Some(aegis_model::ElementRef::Project));
    assert!(!threads[0].open);
    assert_eq!(
        threads[0]
            .notes
            .iter()
            .map(|n| n.text.as_str())
            .collect::<Vec<_>>(),
        ["Scope?", "Added."]
    );
    assert_eq!(threads[1].element, None);
    assert!(threads[1].open);
    assert_eq!(threads[1].notes, [second]);

    // The report lists open notes only when its profile asks.
    add("", pb::ReviewKind::Note, "project", "Still open <here>.")
        .await
        .expect("note");
    let dir = std::env::temp_dir().join(format!("aegis-notes-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).expect("dir");
    let settings = dir.join("settings.json");
    std::fs::write(
        &settings,
        r#"{"report_profiles":[{"name":"With notes","review_notes":true}]}"#,
    )
    .expect("settings");
    let settings = settings.to_str().expect("utf-8");
    let out = dir.join("report.html");
    let base = ["--project", "Brake system", "--format", "html"];
    report(&url, &base, &out, ADMIN_PASSWORD)
        .await
        .expect("plain");
    let plain = std::fs::read_to_string(&out).expect("written");
    assert!(!plain.contains("Open review notes") && !plain.contains("Still open"));
    let asked = [
        &base[..],
        &["--settings", settings, "--profile", "With notes"],
    ]
    .concat();
    report(&url, &asked, &out, ADMIN_PASSWORD)
        .await
        .expect("with notes");
    let html = std::fs::read_to_string(&out).expect("written");
    assert!(html.contains("Open review notes"));
    assert!(html.contains("Still open &lt;here&gt;."));
    assert!(html.contains("Element no longer in the project"));
    assert!(!html.contains("Scope?"), "a resolved thread is left out");
    std::fs::remove_dir_all(&dir).expect("cleanup");
    server.stop().await;
}
