//! The release test against a server (job 241): the TARA of the workbench
//! release test (`aegis-workbench/tests/release_e2e.rs`), built by one user
//! on a local `aegis-server` with password login, checked and edited by a
//! second user, edited through a lost connection, reopened, and exported as
//! evidence PDF and Excel in English and Japanese. Every step is a command
//! the workbench sends to its session (`Session::send_and_wait`), so this
//! half runs on Linux CI, where the window does not.

#[path = "common/release_tara.rs"]
mod release_tara;

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use aegis_client::commands::{Command, Edit};
use aegis_client::connection::{PasswordLogin, Public};
use aegis_client::report::{ExportKind, ReportLanguage, ReportProfile};
use aegis_client::session::{Session, SessionConfig};
use aegis_client::state::{ConnectionView, Mode, NumbersCheck, ProjectView, SyncView, ViewModel};
use aegis_client::transport::TransportKind;
use aegis_model::{ControlStatus, ElementRef, Project};
use aegis_server::accounts::service::{AccountsService, LoginOptions};
use aegis_server::accounts::{AccountBackend, Accounts, AccountsConfig, MemoryAccounts};
use aegis_server::auth_layer::{AuthLayer, PasswordAuthn};
use aegis_server::config::ServerConfig;
use aegis_server::methodologies::Methodologies;
use aegis_server::{AegisService, MemoryStore, Registry, server};
use release_tara::Driver;
use tokio::net::TcpListener;
use tokio::runtime::{Builder, Runtime};
use tokio::task::JoinHandle;
use tokio_stream::StreamExt;
use tokio_stream::wrappers::TcpListenerStream;

const MIRA: (&str, &str) = ("mira", "a long admin password");
const BOB: (&str, &str) = ("bob", "another long password");
const NAME: &str = "Telematics TARA";
const OFFLINE_NOTE: &str = "Bootloader verifies the image signature before every start.";
/// How long the workbench waits for its session to echo a command.
const ECHO: Duration = Duration::from_secs(10);

fn runtime() -> Runtime {
    Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("runtime")
}

/// An in-process password server with an admin (`mira`) and a user
/// (`bob`) that can stop listening and come back on the same address with
/// the same projects, accounts and sessions.
struct TestServer {
    registry: Arc<Registry<MemoryStore>>,
    accounts: Arc<Accounts>,
    addr: SocketAddr,
}

/// Shuts down every connection a run accepted when the run is aborted: the
/// server spawns each connection as its own task, which an abort of the
/// listening task alone would leave open.
struct Connections(Arc<Mutex<Vec<std::net::TcpStream>>>);

impl Drop for Connections {
    fn drop(&mut self) {
        if let Ok(conns) = self.0.lock() {
            for c in conns.iter() {
                let _ = c.shutdown(std::net::Shutdown::Both);
            }
        }
    }
}

impl TestServer {
    async fn new() -> Self {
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
            .bootstrap_admin(MIRA.0, MIRA.1)
            .await
            .expect("admin");
        accounts
            .create_user(MIRA.0, BOB.0, "Bob", BOB.1, false)
            .await
            .expect("bob");
        let probe = std::net::TcpListener::bind("127.0.0.1:0").expect("probe");
        let addr = probe.local_addr().expect("addr");
        drop(probe);
        TestServer {
            registry,
            accounts,
            addr,
        }
    }

    fn url(&self) -> String {
        format!("http://{}", self.addr)
    }

    /// Listens on the address (retrying for up to 2 s while it is still in
    /// use) and serves until the returned task is aborted, like a restarted
    /// server process with the same database.
    fn serve(&self, rt: &Runtime) -> JoinHandle<()> {
        let (registry, accounts, addr) = (
            Arc::clone(&self.registry),
            Arc::clone(&self.accounts),
            self.addr,
        );
        let listener = rt.block_on(async move {
            let deadline = Instant::now() + Duration::from_secs(2);
            loop {
                match TcpListener::bind(addr).await {
                    Ok(l) => return l,
                    Err(e)
                        if e.kind() == std::io::ErrorKind::AddrInUse
                            && Instant::now() < deadline =>
                    {
                        tokio::time::sleep(Duration::from_millis(50)).await;
                    }
                    Err(e) => panic!("bind {addr}: {e}"),
                }
            }
        });
        rt.spawn(async move {
            let open = Arc::new(Mutex::new(Vec::new()));
            let _guard = Connections(Arc::clone(&open));
            let incoming = TcpListenerStream::new(listener).map(move |conn| {
                let std = conn?.into_std()?;
                if let (Ok(copy), Ok(mut list)) = (std.try_clone(), open.lock()) {
                    list.push(copy);
                }
                tokio::net::TcpStream::from_std(std)
            });
            // As `main.rs` starts it: the stored memberships first.
            let mut service =
                AegisService::new(Arc::clone(&registry)).with_accounts(Arc::clone(&accounts));
            service.load_access_cache().await.expect("memberships");
            let public = AccountsService::new(
                Some(Arc::clone(&accounts)),
                LoginOptions::password("Release test server"),
            );
            let auth = AuthLayer::new(Arc::new(PasswordAuthn(Arc::clone(&accounts))), "");
            server::router(service, public, auth)
                .serve_with_incoming_shutdown(incoming, std::future::pending())
                .await
                .expect("serve");
        })
    }
}

/// Stops listening and drops every open connection.
fn disconnect(handle: &JoinHandle<()>) {
    handle.abort();
    std::thread::sleep(Duration::from_millis(100));
}

/// A user's session, stopped when the test is done.
struct User(Session);

impl Drop for User {
    fn drop(&mut self) {
        let _ = self.0.send(Command::Shutdown);
    }
}

impl User {
    /// Logs in with a password, as the sign-in screen does, and waits until
    /// the session is online.
    fn log_in(rt: &Runtime, url: &str, (name, password): (&str, &str)) -> Self {
        let token = rt.block_on(async {
            let public = Public::connect(url, TransportKind::Grpc)
                .await
                .expect("connect");
            public
                .log_in(name, password, "release test")
                .await
                .expect("log in")
                .token
        });
        let login = PasswordLogin::new();
        login.set(url, Some(token)).expect("token");
        let _g = rt.enter();
        // The window checks for a newer version every 30 s; the test
        // cannot wait that long.
        let config = SessionConfig {
            version_check: Duration::from_millis(250),
            ..SessionConfig::new(name)
        };
        let (session, _task) = Session::start(url, Arc::new(login), config);
        let user = User(session);
        user.wait("online", online);
        user
    }

    /// Waits up to 20 s for `ready`; the panic shows the connection and the
    /// notices.
    fn wait(&self, what: &str, ready: impl Fn(&ViewModel) -> bool) -> Arc<ViewModel> {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let vm = self.0.view();
            if ready(&vm) {
                return vm;
            }
            if Instant::now() >= deadline {
                let notices: Vec<_> = vm.notices.iter().map(|n| n.text.clone()).collect();
                panic!(
                    "{}: timed out waiting for {what}; connection {:?}; notices {notices:?}",
                    vm.user, vm.connection
                );
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Sends `command` and waits until the session has handled it.
    fn send(&self, command: Command) -> Arc<ViewModel> {
        self.0.send_and_wait(command, ECHO).expect("queued")
    }

    fn open(&self, id: &str) -> Arc<ViewModel> {
        self.send(Command::OpenProject { id: id.to_owned() });
        self.wait("the download", |vm| {
            vm.project
                .as_ref()
                .is_some_and(|p| p.entry.id == id && p.numbers == NumbersCheck::Checked)
        })
    }

    fn begin_edit(&self) {
        self.send(Command::BeginEdit);
        self.wait("the edit lock", |vm| {
            vm.project.as_ref().is_some_and(|p| p.mode == Mode::Editing)
        });
    }

    fn end_edit(&self) {
        self.send(Command::EndEdit);
        self.wait("read-only", |vm| {
            vm.project
                .as_ref()
                .is_some_and(|p| p.mode == Mode::ReadOnly)
        });
    }

    /// As a read-only viewer: waits for the newer-version offer, takes it
    /// (`reload-project` in the workbench) and waits for `ready`.
    fn reload_until(&self, what: &str, ready: impl Fn(&ViewModel) -> bool) -> Arc<ViewModel> {
        self.wait("the newer-version offer", |vm| {
            ready(vm) || vm.project.as_ref().is_some_and(|p| p.newer_version)
        });
        self.send(Command::Reload);
        self.wait(what, ready)
    }

    /// Waits until every edit is saved and the server's risk numbers equal
    /// this computer's.
    fn saved(&self) -> Arc<ViewModel> {
        self.wait("saved and checked", |vm| {
            vm.project.as_ref().is_some_and(saved)
        })
    }

    fn current(&self) -> Project {
        project(&self.0.view()).current.project.clone()
    }
}

/// Edits as the workbench does on a server project.
impl Driver for &User {
    fn edit(&mut self, edit: Edit) {
        let before = project(&self.0.view()).current_rev;
        let shown = format!("{edit:?}");
        let vm = self.send(Command::Edit(edit));
        let p = project(&vm);
        let notices: Vec<_> = vm.notices.iter().map(|n| &n.text).collect();
        assert_ne!(p.current_rev, before, "{shown} was refused: {notices:?}");
    }

    fn project(&mut self) -> Project {
        self.current()
    }
}

fn online(vm: &ViewModel) -> bool {
    matches!(vm.connection, ConnectionView::Online { .. })
}

fn project(vm: &ViewModel) -> &ProjectView {
    vm.project.as_ref().expect("an open project")
}

fn saved(p: &ProjectView) -> bool {
    p.sync == SyncView::Synced
        && p.numbers == NumbersCheck::Checked
        && p.risks_verified_seq == Some(p.confirmed_seq)
}

fn digest(p: &Project) -> String {
    p.snapshot_digest().expect("digest")
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("aegis-release-e2e-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("dir");
    dir
}

#[test]
fn one_tara_on_a_server_with_two_users_a_lost_connection_and_a_reopen() {
    let rt = runtime();
    let srv = rt.block_on(TestServer::new());
    let task = srv.serve(&rt);
    let url = srv.url();
    let dir = scratch("server");

    // Mira, an admin, creates the project and builds the whole TARA.
    let mira = User::log_in(&rt, &url, MIRA);
    mira.send(Command::CreateProject {
        name: NAME.into(),
        methodology_key: "iso21434-r155".into(),
    });
    let vm = mira.wait("the new project", |vm| {
        vm.project.as_ref().is_some_and(|p| p.entry.name == NAME)
    });
    let id = project(&vm).entry.id.clone();
    mira.begin_edit();
    let tara = release_tara::build(&mut &mira);
    mira.saved();
    let built = mira.current();
    release_tara::check(&built, &tara);

    // Mira makes Bob an analyst of the project. The project screen's form
    // writes `user:bob` (`app_settings::member_key`), which a password
    // account never matches, so the test writes the key the server checks:
    // workaround, backlog 241a-member-keys.
    mira.send(Command::SetMembership {
        member: format!("local:{}", BOB.0),
        role: "analyst".into(),
    });
    mira.wait("Bob's membership", |vm| {
        vm.memberships.iter().any(|m| m.role == "analyst")
    });

    // Bob sees the same project and the same risks, read-only while Mira
    // holds the edit lock.
    let bob = User::log_in(&rt, &url, BOB);
    bob.wait("the project in Bob's list", |vm| {
        vm.projects.iter().any(|p| p.id == id)
    });
    let vm = bob.open(&id);
    let seen = &project(&vm).current.project;
    release_tara::check(seen, &tara);
    assert_eq!(digest(seen), digest(&built));
    assert_eq!(project(&vm).mode, Mode::ReadOnly);
    bob.send(Command::BeginEdit);
    let vm = bob.wait("the refusal: Mira holds the lock", |vm| {
        vm.notices.iter().any(|n| n.text.contains("locked by mira"))
    });
    assert_eq!(project(&vm).mode, Mode::ReadOnly);
    mira.end_edit();
    bob.begin_edit();

    // Bob records that the planned control is built: the spoofing risk now
    // drops in the initial column too, for both users.
    let [(initial, residual), flash] = release_tara::risks(&built, &tara);
    (&bob).edit(Edit::SetControlStatus {
        control: tara.secoc,
        status: ControlStatus::Implemented,
    });
    bob.saved();
    let implemented = bob.current();
    assert_eq!(
        release_tara::risks(&implemented, &tara),
        [(residual, residual), flash]
    );
    assert!(residual < initial);
    mira.reload_until("Bob's edit at Mira", |vm| {
        vm.project.as_ref().is_some_and(|p| {
            release_tara::control_status(&p.current.project, tara.secoc)
                == ControlStatus::Implemented
        })
    });

    // The connection drops while Bob edits; the edit waits on his computer
    // and is saved when the server is back.
    disconnect(&task);
    let note = Edit::SetDescription {
        target: ElementRef::Control(tara.secure_boot),
        text: OFFLINE_NOTE.into(),
    };
    (&bob).edit(note);
    std::thread::sleep(Duration::from_millis(500));
    let offline = bob.0.view();
    assert!(
        matches!(project(&offline).sync, SyncView::Syncing { pending } if pending >= 1),
        "the edit waits: {:?}",
        project(&offline).sync
    );
    let task = srv.serve(&rt);
    let vm = bob.saved();
    let last = project(&vm).current.project.clone();
    assert_eq!(
        last.description(ElementRef::Control(tara.secure_boot)),
        Some(OFFLINE_NOTE)
    );
    mira.reload_until("Mira back online with Bob's edit", |vm| {
        online(vm)
            && vm
                .project
                .as_ref()
                .is_some_and(|p| digest(&p.current.project) == digest(&last))
    });
    bob.end_edit();

    // Mira closes the project and opens it again: the same project, risks
    // checked by the server.
    mira.send(Command::CloseProject);
    mira.wait("closed", |vm| vm.project.is_none());
    let vm = mira.open(&id);
    let reopened = &project(&vm).current.project;
    release_tara::check(reopened, &tara);
    assert_eq!(digest(reopened), digest(&last));
    assert_eq!(
        release_tara::risks(reopened, &tara),
        release_tara::risks(&last, &tara)
    );

    // Evidence reports from the server, PDF and Excel, in English and
    // Japanese; the server's event log records each export.
    let mut files = Vec::new();
    for (language, tag) in [
        (ReportLanguage::English, "en"),
        (ReportLanguage::Japanese, "ja"),
    ] {
        let profile = ReportProfile {
            language,
            ..ReportProfile::default()
        };
        let mut pair = Vec::new();
        for kind in [ExportKind::ReportPdf, ExportKind::ReportXlsx] {
            let path = dir.join(format!("tara-{tag}.{}", kind.extension()));
            let confirmed_seq = project(&mira.0.view()).confirmed_seq;
            mira.send(Command::ExportEvidence {
                kind,
                path: path.clone(),
                profile: Box::new(profile.clone()),
                project_id: id.clone(),
                confirmed_seq,
            });
            let shown = path.display().to_string();
            mira.wait("the export", |vm| {
                project(vm).last_export.as_deref() == Some(shown.as_str())
            });
            pair.push(std::fs::read(&path).expect("exported file"));
        }
        files.push(pair);
    }
    let need_text = std::env::var_os("CI").is_some();
    release_tara::check_reports(
        (&files[0][0], &files[0][1]),
        (&files[1][0], &files[1][1]),
        need_text,
    );
    mira.send(Command::LoadEvents);
    mira.wait("four exports in the event log", |vm| {
        vm.events
            .iter()
            .filter(|e| e.what.starts_with("Exported"))
            .count()
            >= 4
    });

    drop((bob, mira));
    task.abort();
    let _ = std::fs::remove_dir_all(&dir);
}
