//! Leaving a server project in the workbench goes through the session's
//! drain: offline edits are saved after a reconnect, Back to Start waits
//! for them, and the one dialog's Cancel, Don't save and Try again do what
//! they say (job 225, slice 225c).
#![cfg(any(target_os = "macos", target_os = "windows"))]

use std::fs;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use aegis_client::commands::Edit;
use aegis_client::hosted::HostedStatus;
use aegis_client::i18n::{Catalog, Language};
use aegis_client::provider::memory_secrets;
use aegis_client::session::Session;
use aegis_client::settings::Appearance;
use aegis_client::signin::{LoginForm, SignInView, Stage};
use aegis_client::state::{LeaveView, NumbersCheck};
use aegis_license::TrustedKeys;
use aegis_model::{AssetId, Project};
use aegis_server::accounts::service::{AccountsService, LoginOptions};
use aegis_server::accounts::{AccountBackend, Accounts, AccountsConfig, MemoryAccounts};
use aegis_server::auth_layer::{AuthLayer, Authn, PasswordAuthn, RequestInfo};
use aegis_server::config::ServerConfig;
use aegis_server::methodologies::Methodologies;
use aegis_server::{AegisService, MemoryStore, Principal, ProjectId, Registry, server};
use aegis_workbench::app::{
    ServerPane, ServerSetup, Shell, StartConfig, Workbench, apply_appearance, bind_all,
};
use gpui::{App, Entity, TestAppContext, VisualTestContext};
use tokio::net::TcpListener;
use tokio::runtime::{Builder, Runtime};
use tokio::task::JoinHandle;
use tokio_stream::StreamExt;
use tokio_stream::wrappers::TcpListenerStream;

fn runtime() -> Runtime {
    Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("runtime")
}

/// An in-process password server ("Test server") with one admin, `admin`,
/// that can stop listening and come back on the same address with the
/// same projects and accounts.
struct TestServer {
    registry: Arc<Registry<MemoryStore>>,
    accounts: Arc<Accounts>,
    addr: SocketAddr,
    saves: Arc<AtomicUsize>,
}

/// Shuts down every connection a run accepted when the run is aborted:
/// the server spawns each connection as its own task, which an abort of
/// the listening task alone would leave open.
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

/// Checks passwords and counts the calls that save changes.
struct Counting(PasswordAuthn, Arc<AtomicUsize>);

impl Authn for Counting {
    async fn authenticate(&self, request: &RequestInfo) -> Result<Principal, String> {
        if request.url.ends_with("/SubmitOps") {
            self.1.fetch_add(1, Ordering::Relaxed);
        }
        self.0.authenticate(request).await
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
            .bootstrap_admin("admin", "a long admin password")
            .await
            .expect("admin");
        let probe = std::net::TcpListener::bind("127.0.0.1:0").expect("probe");
        let addr = probe.local_addr().expect("addr");
        drop(probe);
        TestServer {
            registry,
            accounts,
            addr,
            saves: Arc::default(),
        }
    }

    fn url(&self) -> String {
        format!("http://{}", self.addr)
    }

    /// Listens on the address (retrying for up to 2 s while it is still in
    /// use) and serves until the returned task is aborted.
    fn serve(&self, rt: &Runtime) -> JoinHandle<()> {
        let (registry, accounts, addr, saves) = (
            Arc::clone(&self.registry),
            Arc::clone(&self.accounts),
            self.addr,
            Arc::clone(&self.saves),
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
            let service =
                AegisService::new(Arc::clone(&registry)).with_accounts(Arc::clone(&accounts));
            let public = AccountsService::new(
                Some(Arc::clone(&accounts)),
                LoginOptions::password("Test server"),
            );
            let auth = AuthLayer::new(
                Arc::new(Counting(PasswordAuthn(Arc::clone(&accounts)), saves)),
                "",
            );
            server::router(service, public, auth)
                .serve_with_incoming_shutdown(incoming, std::future::pending())
                .await
                .expect("serve");
        })
    }

    /// Breaks the edit lock of project `id` as an admin, in-process.
    fn break_lock(&self, rt: &Runtime, id: &str) {
        let id = id.parse::<ProjectId>().expect("project id");
        rt.block_on(self.registry.with(id, |h| {
            let who = Principal::admin("root");
            async move { h.break_lock(who).await }
        }))
        .expect("break lock");
    }
}

/// Stops listening and drops every open connection.
fn disconnect(handle: &JoinHandle<()>) {
    handle.abort();
    std::thread::sleep(Duration::from_millis(100));
}

/// Takes the free `addr` and lets new connections wait without an answer
/// until it is dropped, as an interrupted network does.
fn unanswered(rt: &Runtime, addr: SocketAddr) -> (TcpListener, Vec<std::net::TcpStream>) {
    let _in = rt.enter();
    let socket = tokio::net::TcpSocket::new_v4().expect("socket");
    socket.set_reuseaddr(true).expect("reuse");
    socket.bind(addr).expect("bind");
    let listener = socket.listen(1).expect("listen");
    let mut waiting = Vec::new();
    while let Ok(c) = std::net::TcpStream::connect_timeout(&addr, Duration::from_millis(50)) {
        waiting.push(c);
    }
    (listener, waiting)
}

fn has(project: &Project, name: &str) -> bool {
    project.assets().any(|(_, _, a)| a.name() == name)
}

fn add_asset(name: &str) -> Edit {
    Edit::AddAsset {
        id: AssetId::new_v7(),
        name: name.into(),
        properties: vec![0],
    }
}

fn scratch(name: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("aegis-hosted-leave-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    dir
}

struct Window<'a> {
    shell: Entity<Shell>,
    cx: &'a mut VisualTestContext,
    dir: PathBuf,
}

fn open<'a>(cx: &'a mut TestAppContext, rt: &Runtime, name: &str) -> Window<'a> {
    cx.update(|cx| {
        gpui_component::init(cx);
        bind_all(cx);
    });
    let dir = scratch(name);
    let config = StartConfig {
        catalog: Rc::new(Catalog::load(Language::En)),
        appearance: Appearance::Light,
        settings_path: Some(dir.join("settings.json")),
        keys: TrustedKeys::vendor(),
        server: Some(ServerSetup {
            runtime: rt.handle().clone(),
            secrets: memory_secrets(),
            keep: None,
        }),
    };
    let (shell, cx) = cx.add_window_view(|window, cx| {
        apply_appearance(Appearance::Light, window, cx);
        Shell::new(config, window, cx)
    });
    cx.update(|window, cx| window.draw(cx).clear(cx));
    Window { shell, cx, dir }
}

impl Drop for Window<'_> {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

impl Window<'_> {
    fn pane(&mut self) -> Entity<ServerPane> {
        let shell = self.shell.clone();
        self.cx
            .update(|_, cx| shell.read(cx).server_pane().cloned())
            .expect("server pane")
    }

    fn view(&mut self) -> SignInView {
        let pane = self.pane();
        self.cx.update(|_, cx| pane.read(cx).view())
    }

    fn workbench(&mut self) -> Option<Entity<Workbench>> {
        let shell = self.shell.clone();
        self.cx.update(|_, cx| shell.read(cx).workbench().cloned())
    }

    fn pump(&mut self) {
        let shell = self.shell.clone();
        shell.update_in(self.cx, |s, window, cx| s.pump(window, cx));
        self.cx.run_until_parked();
    }

    fn until(&mut self, what: &str, ready: impl Fn(&mut Self) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            self.pump();
            if ready(self) {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "timed out waiting for: {what}; last view: {:?}",
                self.view()
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn connect(&mut self, url: &str) {
        let pane = self.pane();
        pane.update_in(self.cx, |p, window, cx| {
            p.set_address(url, window, cx);
            p.connect(cx);
        });
        self.cx.run_until_parked();
    }

    fn log_in(&mut self, user: &str, password: &str) {
        let pane = self.pane();
        pane.update_in(self.cx, |p, window, cx| {
            p.set_user(user, window, cx);
            p.set_password(password, window, cx);
            p.log_in(window, cx);
        });
        self.cx.run_until_parked();
    }

    fn run(&mut self, id: &str) {
        let wb = self.workbench().expect("workbench");
        wb.update_in(self.cx, |w, window, cx| w.run(id, window, cx));
        self.cx.run_until_parked();
    }

    /// Reads the shown workbench; panics when none is shown.
    fn wb<R>(&mut self, f: impl FnOnce(&Workbench, &App) -> R) -> R {
        let wb = self.workbench().expect("workbench");
        self.cx.update(|_, cx| f(wb.read(cx), cx))
    }

    fn shows(&mut self, name: &str) -> bool {
        self.wb(|w, _| has(w.workspace().project(), name))
    }

    fn status(&mut self) -> HostedStatus {
        self.wb(|w, _| w.hosted_status()).expect("hosted status")
    }

    fn read_only(&mut self) -> Option<String> {
        self.wb(|w, _| w.read_only().map(str::to_owned))
    }

    fn note(&mut self) -> Option<String> {
        self.wb(|w, _| w.note().map(str::to_owned))
    }

    fn apply(&mut self, edit: &Edit) -> bool {
        let wb = self.workbench().expect("workbench");
        wb.update(self.cx, |w, cx| w.apply_edit(edit, cx))
    }

    /// The window's own session.
    fn session(&mut self) -> Session {
        let pane = self.pane();
        self.cx
            .update(|_, cx| pane.read(cx).session().cloned())
            .expect("session")
    }

    /// Connects and logs in as `admin`.
    fn admin(&mut self, url: &str) {
        self.connect(url);
        self.until("password form", |w| {
            w.view().stage == Stage::LoginRequired && w.view().form == Some(LoginForm::Password)
        });
        self.log_in("admin", "a long admin password");
        self.until("online", |w| w.view().stage == Stage::Online);
    }

    /// Creates `name` on the server and waits for it in the workbench;
    /// returns its id.
    fn create(&mut self, name: &str) -> String {
        let pane = self.pane();
        let owned = name.to_owned();
        pane.update_in(self.cx, |p, window, cx| {
            p.set_new_name(&owned, window, cx);
            p.create_project(window, cx);
        });
        self.until("project shown", |w| {
            w.workbench().is_some() && w.wb(|w, _| w.hosted_status().is_some())
        });
        self.session()
            .view()
            .project
            .as_ref()
            .expect("open project")
            .entry
            .id
            .clone()
    }

    /// Opens project `id` from the start screen.
    fn reopen(&mut self, id: &str) {
        let pane = self.pane();
        pane.update(self.cx, |p, cx| p.open_project(id, cx));
        self.until("project reopened", |w| {
            w.workbench().is_some() && w.wb(|w, _| w.hosted_status().is_some())
        });
    }

    fn back_to_start(&mut self) {
        self.run("back-to-start");
        self.until("back at start", |w| w.workbench().is_none());
    }

    fn begin_edit(&mut self) {
        self.run("begin-edit");
        self.until("editing", |w| w.read_only().is_none());
    }
}

impl Window<'_> {
    fn has_unsaved(&mut self) -> bool {
        self.wb(|w, _| w.has_unsaved_changes())
    }

    fn set_leave_timeout(&mut self, timeout: Duration) {
        let wb = self.workbench().expect("workbench");
        wb.update(self.cx, |w, _| w.set_hosted_leave_timeout(timeout));
    }

    fn saved(&mut self) -> bool {
        self.workbench().is_some() && self.status().saved()
    }

    fn prompt(&mut self) -> bool {
        self.cx.has_pending_prompt()
    }

    fn answer(&mut self, button: &str) {
        self.cx.simulate_prompt_answer(button);
        self.cx.run_until_parked();
    }

    fn leaving(&mut self) -> LeaveView {
        self.session()
            .view()
            .project
            .as_ref()
            .expect("open project")
            .leaving
            .clone()
    }
}

/// Logs in, creates "Gateway", begins editing and waits until saved;
/// returns the project id.
fn editing(w: &mut Window<'_>, url: &str) -> String {
    w.admin(url);
    let id = w.create("Gateway");
    w.begin_edit();
    w.until("saved", Window::saved);
    id
}

#[gpui::test]
fn edits_made_offline_are_saved_after_reconnect(cx: &mut TestAppContext) {
    let rt = runtime();
    let srv = rt.block_on(TestServer::new());
    let task = srv.serve(&rt);
    let mut w = open(cx, &rt, "offline");
    let id = editing(&mut w, &srv.url());

    disconnect(&task);
    assert!(w.apply(&add_asset("Offline Asset")));
    std::thread::sleep(Duration::from_millis(500));
    w.pump();
    assert!(w.status().pending >= 1);
    let location = w.wb(|w, cx| w.status_snapshot(cx).location);
    assert!(location.contains("Saving"), "{location}");
    assert!(w.has_unsaved());

    let task = srv.serve(&rt);
    let session = w.session();
    w.until("saved after reconnect", |w| {
        w.saved()
            && session
                .view()
                .project
                .as_ref()
                .is_some_and(|p| p.numbers == NumbersCheck::Checked)
    });
    w.back_to_start();
    w.reopen(&id);
    assert!(w.shows("Offline Asset"));
    task.abort();
}

#[gpui::test]
fn back_to_start_waits_for_pending_edits(cx: &mut TestAppContext) {
    let rt = runtime();
    let srv = rt.block_on(TestServer::new());
    let task = srv.serve(&rt);
    let mut w = open(cx, &rt, "waits");
    let id = editing(&mut w, &srv.url());

    disconnect(&task);
    assert!(w.apply(&add_asset("Waiting Asset")));
    w.run("back-to-start");
    w.pump();
    assert!(w.workbench().is_some(), "still shown while saving");
    let note = w.note().unwrap_or_default();
    assert!(note.contains("Closing"), "{note}");
    assert!(!w.prompt());
    assert!(
        !w.apply(&add_asset("Refused Asset")),
        "no edits while closing"
    );

    let task = srv.serve(&rt);
    w.until("back at start", |w| w.workbench().is_none());
    w.reopen(&id);
    assert!(w.shows("Waiting Asset"));
    assert!(!w.shows("Refused Asset"));
    task.abort();
}

#[gpui::test]
fn cancel_keeps_the_project_open_and_saves_later(cx: &mut TestAppContext) {
    let rt = runtime();
    let srv = rt.block_on(TestServer::new());
    let task = srv.serve(&rt);
    let mut w = open(cx, &rt, "cancel");
    let id = editing(&mut w, &srv.url());
    w.set_leave_timeout(Duration::from_millis(200));

    disconnect(&task);
    assert!(w.apply(&add_asset("Kept Asset")));
    w.run("back-to-start");
    w.until("asked", Window::prompt);
    w.answer("Cancel");
    w.pump();
    assert!(w.workbench().is_some(), "still shown after Cancel");
    // The session gets the cancel as a message, so its view follows later.
    w.until("staying", |w| w.leaving() == LeaveView::Staying);
    assert!(w.apply(&add_asset("Second Asset")), "editing again");

    let task = srv.serve(&rt);
    w.until("saved later", Window::saved);
    w.back_to_start();
    w.reopen(&id);
    assert!(w.shows("Kept Asset"));
    assert!(w.shows("Second Asset"));
    task.abort();
}

#[gpui::test]
fn dont_save_discards_what_the_server_has_not_confirmed(cx: &mut TestAppContext) {
    let rt = runtime();
    let srv = rt.block_on(TestServer::new());
    let task = srv.serve(&rt);
    let mut w = open(cx, &rt, "discard");
    let id = editing(&mut w, &srv.url());
    assert!(w.apply(&add_asset("Saved Asset")));
    w.until("first edit saved", Window::saved);
    w.set_leave_timeout(Duration::from_millis(200));

    disconnect(&task);
    let network = unanswered(&rt, srv.addr);
    assert!(w.apply(&add_asset("Dropped Asset")));
    w.run("back-to-start");
    w.until("asked", Window::prompt);
    w.answer("Don't save");
    w.until("back at start", |w| w.workbench().is_none());

    drop(network);
    let task = srv.serve(&rt);
    w.until("online again", |w| w.view().stage == Stage::Online);
    // The save was still waiting for an answer; it must not get through now.
    std::thread::sleep(Duration::from_secs(2));
    assert_eq!(srv.saves.load(Ordering::Relaxed), 1, "only the first edit");
    w.reopen(&id);
    assert!(w.shows("Saved Asset"), "confirmed edits stay");
    assert!(!w.shows("Dropped Asset"));
    task.abort();
}

#[gpui::test]
fn a_lock_broken_while_closing_offers_try_again_and_cancel_keeps_it_read_only(
    cx: &mut TestAppContext,
) {
    let rt = runtime();
    let srv = rt.block_on(TestServer::new());
    let task = srv.serve(&rt);
    let mut w = open(cx, &rt, "broken");
    let id = editing(&mut w, &srv.url());

    disconnect(&task);
    assert!(w.apply(&add_asset("Late Asset")));
    w.run("back-to-start");
    srv.break_lock(&rt, &id);
    let task = srv.serve(&rt);
    w.until("asked after the failed drain", Window::prompt);
    w.answer("Cancel");
    w.pump();
    assert!(w.workbench().is_some(), "still shown after Cancel");
    assert!(w.read_only().is_some());
    assert!(!w.shows("Late Asset"));

    w.back_to_start();
    task.abort();
}
