//! "Add the sample TARA" on a server project: only an editor with an empty
//! project gets it, the server keeps it, and read-only and local projects
//! are refused with a note (job 229, slice 229b).
#![cfg(any(target_os = "macos", target_os = "windows"))]

use std::fs;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use aegis_client::i18n::{Catalog, Language};
use aegis_client::provider::memory_secrets;
use aegis_client::sample::sample_ops;
use aegis_client::session::Session;
use aegis_client::settings::Appearance;
use aegis_client::signin::{LoginForm, SignInView, Stage};
use aegis_client::workspace::{Origin, Workspace};
use aegis_license::TrustedKeys;
use aegis_model::Methodology;
use aegis_server::accounts::service::{AccountsService, LoginOptions};
use aegis_server::accounts::{AccountBackend, Accounts, AccountsConfig, MemoryAccounts};
use aegis_server::auth_layer::{AuthLayer, PasswordAuthn};
use aegis_server::config::ServerConfig;
use aegis_server::methodologies::Methodologies;
use aegis_server::{AegisService, MemoryStore, Registry, server};
use aegis_workbench::app::{
    ServerPane, ServerSetup, Shell, StartConfig, Workbench, apply_appearance, bind_all,
};
use gpui::{App, AppContext as _, Entity, TestAppContext, VisualTestContext};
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
    let dir =
        std::env::temp_dir().join(format!("aegis-server-sample-{name}-{}", std::process::id()));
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

    fn note(&mut self) -> Option<String> {
        self.wb(|w, _| w.note().map(str::to_owned))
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

/// The asset and attack tree counts of the sample, computed on a local
/// workspace.
fn expected_counts() -> (usize, usize) {
    let m = Arc::new(Methodology::iso21434_r155().expect("builtin"));
    let mut ws = Workspace::empty(Arc::clone(&m));
    ws.apply(sample_ops(&m, "x", 1).expect("sample"), Origin::Edit)
        .expect("sample applies");
    (ws.project().asset_count(), ws.project().attack_tree_count())
}

impl Window<'_> {
    fn counts(&mut self) -> (usize, usize) {
        self.wb(|w, _| {
            let p = w.workspace().project();
            (p.asset_count(), p.attack_tree_count())
        })
    }

    fn offered(&mut self) -> bool {
        self.wb(|w, cx| {
            w.overview_tab()
                .is_some_and(|t| t.read(cx).sample_offer() && w.sample_offer())
        })
    }
}

#[gpui::test]
fn the_sample_fills_an_empty_server_project(cx: &mut TestAppContext) {
    let rt = runtime();
    let (url, stop, _task) = rt.block_on(password_server());
    let expected = expected_counts();
    assert!(expected.0 > 0 && expected.1 > 0);
    let mut w = open(cx, &rt, "sample");
    w.admin(&url);
    let id = w.create("Demo");

    // Read-only: no offer, and the command only names the reason.
    assert!(!w.wb(|w, _| w.sample_offer()));
    assert!(!w.wb(|w, cx| w.overview_tab().is_some_and(|t| t.read(cx).sample_offer())));
    let reason = w.read_only().expect("read-only");
    w.run("add-sample");
    assert_eq!(w.note(), Some(reason));
    assert_eq!(w.counts().0, 0);

    w.begin_edit();
    w.until("offer shown", |w| w.offered());
    w.run("add-sample");
    w.until("sample added", |w| w.counts().0 > 0);
    assert_eq!(w.counts(), expected);
    w.until("offer withdrawn", |w| {
        !w.wb(|w, cx| w.overview_tab().is_some_and(|t| t.read(cx).sample_offer()))
    });

    w.run("add-sample");
    assert_eq!(
        w.note().as_deref(),
        Some("The sample TARA can be added only to a project without assets.")
    );
    assert_eq!(w.counts(), expected);

    w.run("end-edit");
    w.until("read-only again", |w| w.read_only().is_some());
    w.back_to_start();
    w.reopen(&id);
    assert_eq!(w.counts(), expected, "the server kept the sample");

    let _ = stop.send(());
}

#[gpui::test]
fn a_local_project_gets_a_note(cx: &mut TestAppContext) {
    cx.update(gpui_component::init);
    let dir = scratch("local");
    let _ = fs::create_dir_all(&dir);
    let catalog = Rc::new(Catalog::load(Language::En));
    let settings_path = dir.join("settings.json");
    let (wb, vcx) = cx.add_window_view(|window, cx| {
        Workbench::new(catalog, Appearance::Light, Some(settings_path), window, cx)
    });
    wb.update_in(vcx, |w, window, cx| w.run("add-sample", window, cx));
    let (note, offer) =
        vcx.read_entity(&wb, |w, _| (w.note().map(str::to_owned), w.sample_offer()));
    assert_eq!(
        note.as_deref(),
        Some("The sample TARA can be added to server projects only.")
    );
    assert!(!offer);
    let _ = fs::remove_dir_all(&dir);
}
