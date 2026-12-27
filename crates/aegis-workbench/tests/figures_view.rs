//! The Figures tab of a server project: it lists the server's figures and
//! follows an upload, fills the caption on select, offers the selected
//! element as a target, and a local project only gets a note (job 230,
//! slice 230b); Add, Save and Delete reach the server (slice 230c).
#![cfg(any(target_os = "macos", target_os = "windows"))]

use std::fs;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use aegis_client::commands::{Command, Edit};
use aegis_client::figures::FigureRow;
use aegis_client::i18n::{Catalog, Language};
use aegis_client::provider::memory_secrets;
use aegis_client::session::Session;
use aegis_client::settings::Appearance;
use aegis_client::signin::{LoginForm, SignInView, Stage};
use aegis_client::view::Selection;
use aegis_license::TrustedKeys;
use aegis_model::{AssetId, DamageId};
use aegis_server::accounts::service::{AccountsService, LoginOptions};
use aegis_server::accounts::{AccountBackend, Accounts, AccountsConfig, MemoryAccounts};
use aegis_server::auth_layer::{AuthLayer, PasswordAuthn};
use aegis_server::config::ServerConfig;
use aegis_server::methodologies::Methodologies;
use aegis_server::{AegisService, MemoryStore, Registry, server};
use aegis_workbench::app::{
    FiguresTab, ServerPane, ServerSetup, Shell, StartConfig, Workbench, apply_appearance, bind_all,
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
    let dir = std::env::temp_dir().join(format!("aegis-figures-{name}-{}", std::process::id()));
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

/// A PNG header of `w` by `h` pixels (the server reads only the IHDR).
fn png(w: u32, h: u32) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    out.extend_from_slice(&13u32.to_be_bytes());
    out.extend_from_slice(b"IHDR");
    out.extend_from_slice(&w.to_be_bytes());
    out.extend_from_slice(&h.to_be_bytes());
    out.extend_from_slice(&[8, 6, 0, 0, 0]);
    out.extend_from_slice(&0u32.to_be_bytes()); // CRC
    out.extend_from_slice(b"\x00\x00\x00\x00IEND\xae\x42\x60\x82");
    out
}

impl Window<'_> {
    /// The open Figures tab.
    fn tab(&mut self) -> Option<Entity<FiguresTab>> {
        self.wb(|w, _| w.figures_tab().cloned())
    }

    /// Reads the open Figures tab; panics when it is closed.
    fn read_tab<R>(&mut self, f: impl FnOnce(&FiguresTab, &App) -> R) -> R {
        let tab = self.tab().expect("figures tab");
        self.cx.update(|_, cx| f(tab.read(cx), cx))
    }

    fn rows(&mut self) -> Vec<FigureRow> {
        self.read_tab(|t, _| t.rows().to_vec())
    }

    fn target(&mut self) -> String {
        self.read_tab(|t, _| t.target().to_owned())
    }

    fn element(&mut self) -> Option<(String, String)> {
        self.read_tab(|t, _| t.element().cloned())
    }

    fn note(&mut self) -> Option<String> {
        self.wb(|w, _| w.note().map(str::to_owned))
    }

    /// The id of the server project open in the session.
    fn project_id(&mut self) -> String {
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

    /// Selects the figure `id` on the open tab.
    fn select_row(&mut self, id: &str) {
        let tab = self.tab().expect("figures tab");
        tab.update_in(self.cx, |t, window, cx| t.select(id, window, cx));
        self.cx.run_until_parked();
    }

    fn add(&mut self, file: &str, bytes: Vec<u8>) -> bool {
        let wb = self.workbench().expect("workbench");
        let sent = wb.update(self.cx, |w, cx| w.add_figure(file, bytes, cx));
        self.cx.run_until_parked();
        sent
    }

    fn save(&mut self) -> bool {
        let wb = self.workbench().expect("workbench");
        let sent = wb.update(self.cx, |w, cx| w.save_figure(cx));
        self.cx.run_until_parked();
        sent
    }

    fn ask_delete(&mut self) {
        let wb = self.workbench().expect("workbench");
        wb.update_in(self.cx, |w, window, cx| w.ask_delete_figure(window, cx));
        self.cx.run_until_parked();
    }

    fn answer(&mut self, button: &str) {
        self.cx.simulate_prompt_answer(button);
        self.cx.run_until_parked();
    }

    fn select(&mut self, sel: Option<Selection>) {
        let wb = self.workbench().expect("workbench");
        wb.update(self.cx, |w, cx| w.select_element(sel, cx));
        self.cx.run_until_parked();
    }
}

#[gpui::test]
fn figures_follow_the_server(cx: &mut TestAppContext) {
    let rt = runtime();
    let (url, stop, _task) = rt.block_on(password_server());
    let mut w = open(cx, &rt, "follow");
    w.admin(&url);
    w.create("Figures");

    let wb = w.workbench().expect("workbench");
    wb.update_in(w.cx, |w, window, cx| w.show_figures(window, cx));
    w.cx.run_until_parked();
    assert!(w.tab().is_some(), "the tab opens on a server project");
    assert!(w.rows().is_empty());
    assert!(
        w.read_tab(|t, _| t.read_only().is_some()),
        "read-only shown"
    );

    w.begin_edit();
    w.session()
        .send(Command::PutFigure {
            caption: "Gateway".into(),
            target: "project".into(),
            data: png(640, 480),
        })
        .expect("send");
    w.until("figure listed", |w| w.rows().len() == 1);
    let row = w.rows().remove(0);
    assert_eq!(row.caption, "Gateway");
    assert_eq!(row.target, "project");
    assert_eq!(row.target_label, "Project");
    assert_eq!(row.format, "PNG");
    assert_eq!(row.dimensions, "640 × 480");
    w.until("editing shown", |w| {
        w.read_tab(|t, _| t.read_only().is_none())
    });

    let tab = w.tab().expect("figures tab");
    tab.update_in(w.cx, |t, window, cx| t.select(&row.figure_id, window, cx));
    w.cx.run_until_parked();
    assert_eq!(w.read_tab(|t, cx| t.caption_text(cx)), "Gateway");
    assert_eq!(
        w.read_tab(|t, _| t.selected().map(|r| r.figure_id.clone())),
        Some(row.figure_id.clone())
    );
    assert_eq!(w.target(), "project");

    let id = AssetId::new_v7();
    let added = wb.update(w.cx, |w, cx| {
        w.apply_edit(
            &Edit::AddAsset {
                id,
                name: "Gateway key".into(),
                properties: vec![0],
            },
            cx,
        )
    });
    assert!(added, "the asset is added");
    w.until("asset in the workspace", |w| {
        w.wb(|w, _| w.workspace().project().asset_count() == 1)
    });
    w.select(Some(Selection::Asset(id)));
    let wire = format!("asset:{id}");
    assert_eq!(w.element(), Some((wire.clone(), "Asset A00".to_owned())));
    tab.update(w.cx, |t, cx| t.choose_target(&wire, cx));
    assert_eq!(w.target(), wire);

    // A damage scenario is not offered; the asset chip goes, and with it
    // the chosen target, which falls back to the selected row's own.
    w.select(Some(Selection::Damage(DamageId::new_v7())));
    assert_eq!(w.element(), None);
    assert_eq!(w.target(), "project");

    w.run("close-tab");
    assert!(w.tab().is_none(), "close-tab closes the Figures tab");

    let _ = stop.send(());
}

#[gpui::test]
fn figures_are_added_captioned_and_deleted(cx: &mut TestAppContext) {
    let rt = runtime();
    let (url, stop, _task) = rt.block_on(password_server());
    let mut w = open(cx, &rt, "add");
    w.admin(&url);
    w.create("Figures");
    let project_id = w.project_id();
    w.run("show-figures");
    assert!(w.tab().is_some(), "show-figures opens the tab");

    assert!(!w.add("a.png", png(640, 480)), "read-only refuses");
    let reason = w.read_only();
    assert!(reason.is_some());
    assert_eq!(w.note(), reason);

    w.begin_edit();
    assert!(
        !w.add("notes.txt", b"hello".to_vec()),
        "a text file is refused"
    );
    assert_eq!(
        w.note().as_deref(),
        Some("notes.txt is not a PNG, JPEG or SVG picture.")
    );
    assert!(w.rows().is_empty());

    assert!(
        w.add("System diagram.png", png(640, 480)),
        "the figure is sent"
    );
    w.until("figure listed", |w| w.rows().len() == 1);
    let row = w.rows().remove(0);
    assert_eq!(row.caption, "System diagram");
    assert_eq!(row.target, "project");

    let id = AssetId::new_v7();
    let wb = w.workbench().expect("workbench");
    let added = wb.update(w.cx, |w, cx| {
        w.apply_edit(
            &Edit::AddAsset {
                id,
                name: "ECU".into(),
                properties: vec![0],
            },
            cx,
        )
    });
    assert!(added, "the asset is added");
    w.until("asset in the workspace", |w| {
        w.wb(|w, _| w.workspace().project().asset_count() == 1)
    });
    w.select(Some(Selection::Asset(id)));
    w.select_row(&row.figure_id);
    let tab = w.tab().expect("figures tab");
    tab.update_in(w.cx, |t, window, cx| {
        t.set_caption("Gateway architecture", window, cx);
        t.choose_target(&format!("asset:{id}"), cx);
    });
    w.cx.run_until_parked();
    assert!(w.save(), "the new caption and target are sent");
    w.until("figure updated", |w| {
        w.rows()
            .first()
            .is_some_and(|r| r.caption == "Gateway architecture" && r.target_label == "Asset A00")
    });
    assert!(!w.save(), "nothing changed");
    // The texts about the item are always on offer.
    for (wire, label) in [
        ("item_description", "Description of the item"),
        ("item_scope", "Scope of the analysis"),
        (format!("asset:{id}").as_str(), "Asset A00"),
    ] {
        tab.update(w.cx, |t, cx| t.choose_target(wire, cx));
        assert!(w.save(), "{wire}");
        w.until("figure moved", |w| {
            w.rows().first().is_some_and(|r| r.target_label == label)
        });
    }

    w.run("end-edit");
    w.until("read-only", |w| w.read_only().is_some());
    w.back_to_start();
    w.reopen(&project_id);
    w.run("show-figures");
    w.until("the server kept the figure", |w| {
        w.tab().is_some() && w.rows().len() == 1 && w.rows()[0].caption == "Gateway architecture"
    });

    w.begin_edit();
    let row_id = w.rows()[0].figure_id.clone();
    w.select_row(&row_id);
    w.ask_delete();
    assert!(w.cx.has_pending_prompt(), "Delete asks first");
    w.answer("Cancel");
    assert!(!w.cx.has_pending_prompt());
    for _ in 0..50 {
        w.pump();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(w.rows().len(), 1, "Cancel keeps the figure");
    w.ask_delete();
    assert!(w.cx.has_pending_prompt());
    w.answer("Delete figure");
    w.until("figure deleted", |w| w.rows().is_empty());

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
    wb.update_in(vcx, |w, window, cx| w.show_figures(window, cx));
    let (note, open) = vcx.read_entity(&wb, |w, _| {
        (w.note().map(str::to_owned), w.figures_tab().is_some())
    });
    assert_eq!(
        note.as_deref(),
        Some("Figures can be attached to server projects only.")
    );
    assert!(!open);
    let _ = fs::remove_dir_all(&dir);
}
