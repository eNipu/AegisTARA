//! The Versions tab of a server project: the server's baselines, each
//! confirmed at the server's change number with its identity, the changes
//! the server confirmed, a compare kept current by the session, and no
//! Save version or Restore (job 203, slice 203e).
#![cfg(any(target_os = "macos", target_os = "windows"))]

use std::fs;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use aegis_client::commands::Edit;
use aegis_client::i18n::{Catalog, Language};
use aegis_client::provider::memory_secrets;
use aegis_client::settings::Appearance;
use aegis_client::signin::{LoginForm, SignInView, Stage};
use aegis_license::TrustedKeys;
use aegis_model::AssetId;
use aegis_server::accounts::service::{AccountsService, LoginOptions};
use aegis_server::accounts::{AccountBackend, Accounts, AccountsConfig, MemoryAccounts};
use aegis_server::auth_layer::{AuthLayer, PasswordAuthn};
use aegis_server::config::ServerConfig;
use aegis_server::methodologies::Methodologies;
use aegis_server::{AegisService, MemoryStore, Registry, server};
use aegis_workbench::app::{
    ServerPane, ServerSetup, Shell, StartConfig, VersionsTab, Workbench, apply_appearance, bind_all,
};
use gpui::{App, Entity, TestAppContext, VisualTestContext};
use tokio::net::TcpListener;
use tokio::runtime::{Builder, Runtime};
use tokio::task::JoinHandle;
use tokio_stream::wrappers::TcpListenerStream;

fn runtime() -> Runtime {
    Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("runtime")
}

/// An in-process password server ("Test server") with two admins: `admin`
/// and `bob`.
async fn password_server() -> (String, tokio::sync::oneshot::Sender<()>, JoinHandle<()>) {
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
    accounts
        .create_user("bootstrap", "bob", "", "another long password", true)
        .await
        .expect("bob");
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let url = format!("http://{}", listener.local_addr().expect("addr"));
    let service = AegisService::new(Arc::clone(&registry)).with_accounts(Arc::clone(&accounts));
    let public = AccountsService::new(
        Some(Arc::clone(&accounts)),
        LoginOptions::password("Test server"),
    );
    let auth = AuthLayer::new(Arc::new(PasswordAuthn(Arc::clone(&accounts))), "");
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let task = tokio::spawn(async move {
        server::router(service, public, auth)
            .serve_with_incoming_shutdown(TcpListenerStream::new(listener), async {
                let _ = stopped.await;
                registry.shutdown().await;
            })
            .await
            .expect("serve");
    });
    (url, stop, task)
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "aegis-versions-hosted-{name}-{}",
        std::process::id()
    ));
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
        let deadline = Instant::now() + Duration::from_secs(10);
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

    fn read_only(&mut self) -> Option<String> {
        self.wb(|w, _| w.read_only().map(str::to_owned))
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

    /// Creates `name` on the server and waits for it in the workbench.
    fn create(&mut self, name: &str) {
        let pane = self.pane();
        let owned = name.to_owned();
        pane.update_in(self.cx, |p, window, cx| {
            p.set_new_name(&owned, window, cx);
            p.create_project(window, cx);
        });
        self.until("project shown", |w| {
            w.workbench().is_some() && w.wb(|w, _| w.hosted_status().is_some())
        });
    }

    fn begin_edit(&mut self) {
        self.run("begin-edit");
        self.until("editing", |w| w.read_only().is_none());
    }
}

impl Window<'_> {
    /// The open Versions tab.
    fn tab(&mut self) -> Option<Entity<VersionsTab>> {
        self.wb(|w, _| w.versions_tab().cloned())
    }

    /// Reads the open Versions tab; panics when it is closed.
    fn read_tab<R>(&mut self, f: impl FnOnce(&VersionsTab, &App) -> R) -> R {
        let tab = self.tab().expect("versions tab");
        self.cx.update(|_, cx| f(tab.read(cx), cx))
    }

    fn note(&mut self) -> Option<String> {
        self.wb(|w, _| w.note().map(str::to_owned))
    }

    fn apply(&mut self, edit: &Edit) -> bool {
        let wb = self.workbench().expect("workbench");
        wb.update(self.cx, |w, cx| w.apply_edit(edit, cx))
    }

    fn pending(&mut self) -> Option<usize> {
        self.wb(|w, _| w.hosted_status().map(|s| s.pending))
    }

    fn show_versions(&mut self) {
        let wb = self.workbench().expect("workbench");
        wb.update_in(self.cx, |w, window, cx| w.show_versions(window, cx));
        self.cx.run_until_parked();
    }
}

fn add_asset(name: &str) -> Edit {
    Edit::AddAsset {
        id: AssetId::new_v7(),
        name: name.into(),
        properties: vec![0],
    }
}

#[gpui::test]
fn a_server_baseline_is_confirmed_and_compared(cx: &mut TestAppContext) {
    let rt = runtime();
    let (url, stop, _task) = rt.block_on(password_server());
    let mut w = open(cx, &rt, "baseline");
    w.admin(&url);
    w.create("Versions");
    w.begin_edit();
    assert!(w.apply(&add_asset("Brake ECU")));
    w.until("asset confirmed", |w| w.pending() == Some(0));
    // The session's own number before the baseline; a baseline is not an
    // op and does not move it.
    let seq = w
        .wb(|w, _| w.hosted_status().map(|s| s.confirmed_seq))
        .expect("hosted");

    w.show_versions();
    assert!(w.read_tab(|t, _| t.hosted()), "the tab shows the server");
    let wb = w.workbench().expect("workbench");
    let marked = wb.update(w.cx, |w, cx| w.mark_baseline("Release 1", cx));
    w.cx.run_until_parked();
    assert!(marked, "the baseline is asked for");
    w.until("one baseline", |w| w.read_tab(|t, _| t.rows().len() == 1));
    let row = w.read_tab(|t, _| t.rows()[0].clone());
    assert_eq!(row.name, "Release 1");
    assert_eq!(
        row.status,
        format!("Confirmed by the server at change {seq}")
    );
    assert!(row.identity.contains("iso21434-r155"), "{}", row.identity);
    assert!(row.can_compare, "{:?}", row.why_not);
    assert!(!row.can_restore);
    w.until("confirmed changes", |w| {
        w.read_tab(|t, _| !t.changes().is_empty())
    });

    assert!(w.apply(&add_asset("Spare ECU")));
    w.until("second asset confirmed", |w| w.pending() == Some(0));
    w.run("show-traceability");
    let trace = w
        .wb(|w, _| w.trace_tab().cloned())
        .expect("traceability tab");
    trace.update(w.cx, |t, cx| t.set_graph_mode(true, cx));
    assert!(w.wb(|_, cx| trace.read(cx).baseline_name().is_none()));
    let wb = w.workbench().expect("workbench");
    let id = row.id.clone();
    let compared = wb.update(w.cx, |w, cx| w.compare_version(&id, cx));
    w.cx.run_until_parked();
    assert!(compared, "the compare is asked for");
    w.until("added asset compared", |w| {
        w.read_tab(|t, _| {
            t.comparison().is_some_and(|c| {
                c.lines
                    .iter()
                    .any(|l| l.kind == "Added" && l.text.contains("Spare ECU"))
            })
        })
    });
    assert!(w.wb(|_, cx| trace.read(cx).baseline_name() == Some("Release 1")));

    let wb = w.workbench().expect("workbench");
    wb.update(w.cx, |w, cx| w.stop_comparing(cx));
    w.until("comparison stopped", |w| {
        w.read_tab(|t, _| t.comparison().is_none())
    });
    assert!(w.wb(|_, cx| trace.read(cx).baseline_name().is_none()));
    let _ = stop.send(());
}

#[gpui::test]
fn save_and_restore_are_not_offered_on_a_server(cx: &mut TestAppContext) {
    let rt = runtime();
    let (url, stop, _task) = rt.block_on(password_server());
    let mut w = open(cx, &rt, "refused");
    w.admin(&url);
    w.create("No restore");

    let wb = w.workbench().expect("workbench");
    let saved = wb.update(w.cx, |w, cx| w.save_version("x", cx));
    w.cx.run_until_parked();
    assert!(!saved);
    assert_eq!(
        w.note().as_deref(),
        Some("The server keeps every change it confirms; use Mark baseline to name one.")
    );

    let wb = w.workbench().expect("workbench");
    let restored = wb.update_in(w.cx, |w, window, cx| w.restore_version("any", window, cx));
    w.cx.run_until_parked();
    assert!(!restored);
    assert_eq!(
        w.note().as_deref(),
        Some(
            "A server baseline cannot be restored here yet. Compare it and make the changes again."
        )
    );
    let _ = stop.send(());
}

#[test]
fn every_new_message_is_translated() {
    for lang in Language::all() {
        let catalog = Catalog::load(lang);
        for id in ["versions-server-changes", "versions-server-no-restore"] {
            let text = catalog.tr(id);
            assert!(!text.starts_with('['), "{lang:?} {id}: {text}");
        }
    }
}
