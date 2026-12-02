//! Renaming and deleting server projects from the desktop app (job 229,
//! slice 229a): rename needs the edit lock and reaches the server and the
//! window title; an administrator deletes the open project from App
//! settings or a listed one from the start screen, after a confirmation.
#![cfg(any(target_os = "macos", target_os = "windows"))]

use std::fs;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use aegis_client::app_settings::{Category, Confirm};
use aegis_client::commands::Command;
use aegis_client::i18n::{Catalog, Language};
use aegis_client::provider::memory_secrets;
use aegis_client::session::Session;
use aegis_client::settings::Appearance;
use aegis_client::signin::{LoginForm, SignInView, Stage};
use aegis_license::TrustedKeys;
use aegis_server::accounts::service::{AccountsService, LoginOptions};
use aegis_server::accounts::{AccountBackend, Accounts, AccountsConfig, MemoryAccounts};
use aegis_server::auth_layer::{AuthLayer, PasswordAuthn};
use aegis_server::config::ServerConfig;
use aegis_server::methodologies::Methodologies;
use aegis_server::{AegisService, MemoryStore, Registry, server};
use aegis_workbench::app::{
    AppSettingsView, OpenAppSettings, ServerPane, ServerSetup, Shell, StartConfig, Workbench,
    apply_appearance, bind_all,
};
use gpui::{App, AppContext as _, Context, Entity, TestAppContext, VisualTestContext};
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

/// An in-process password server ("Test server") with the admin `admin`
/// and the non-admin `carol`.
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
        .create_user("bootstrap", "carol", "", "carol long password", false)
        .await
        .expect("carol");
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
        "aegis-server-projects-{name}-{}",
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

    /// The window's own session.
    fn session(&mut self) -> Session {
        let pane = self.pane();
        self.cx
            .update(|_, cx| pane.read(cx).session().cloned())
            .expect("session")
    }

    /// Connects and logs in as `user`.
    fn sign_in(&mut self, url: &str, user: &str, password: &str) {
        self.connect(url);
        self.until("password form", |w| {
            w.view().stage == Stage::LoginRequired && w.view().form == Some(LoginForm::Password)
        });
        self.log_in(user, password);
        self.until("online", |w| w.view().stage == Stage::Online);
        self.until("me known", |w| w.session().view().me.is_some());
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

    fn back_to_start(&mut self) {
        self.run("back-to-start");
        self.until("back at start", |w| w.workbench().is_none());
    }

    fn begin_edit(&mut self) {
        self.run("begin-edit");
        self.until("editing", |w| w.read_only().is_none());
    }

    fn is_admin(&mut self) -> bool {
        let pane = self.pane();
        self.cx.update(|_, cx| pane.read(cx).is_admin())
    }

    /// Whether the start pane lists a project with `id`.
    fn listed(&mut self, id: &str) -> bool {
        self.view().projects.iter().any(|p| p.id == id)
    }

    /// Reloads the project list and waits for the session's answer.
    fn refresh(&mut self) {
        let session = self.session();
        let before = session.view().revision;
        let pane = self.pane();
        pane.update(self.cx, |p, cx| p.refresh(cx));
        self.until("list reloaded", |_| session.view().revision > before);
    }

    fn ask_delete(&mut self, id: &str) {
        let pane = self.pane();
        self.cx
            .update(|window, cx| pane.update(cx, |p, cx| p.ask_delete(id, window, cx)));
        self.cx.run_until_parked();
    }

    fn answer(&mut self, button: &str) {
        self.cx.simulate_prompt_answer(button);
        self.cx.run_until_parked();
    }

    fn with_settings<R>(
        &mut self,
        f: impl FnOnce(&mut AppSettingsView, &mut gpui::Window, &mut Context<AppSettingsView>) -> R,
    ) -> R {
        let shell = self.shell.clone();
        let (handle, view) = self.cx.update(|_, cx| {
            let s = shell.read(cx);
            (s.app_settings_window(), s.app_settings().cloned())
        });
        let (handle, view) = (
            handle.expect("settings window"),
            view.expect("settings view"),
        );
        let out = self
            .cx
            .update_window(handle, |_, window, cx| {
                view.update(cx, |v, cx| f(v, window, cx))
            })
            .expect("settings window open");
        self.cx.run_until_parked();
        out
    }

    fn open_settings(&mut self) {
        self.cx.dispatch_action(OpenAppSettings);
        self.cx.run_until_parked();
    }

    /// Opens App settings on the Project category.
    fn project_settings(&mut self) {
        self.open_settings();
        self.until("Project category", |w| {
            w.with_settings(|v, _, _| v.categories())
                .contains(&Category::Project)
        });
        self.with_settings(|v, _, cx| v.select(Category::Project, cx));
    }

    fn rename(&mut self, text: &str) -> Option<String> {
        let text = text.to_owned();
        self.with_settings(move |v, window, cx| {
            v.set_project_name_field(&text, window, cx);
            v.rename_project(window, cx);
            v.form_error().map(str::to_owned)
        })
    }
}

#[gpui::test]
fn rename_needs_the_lock_and_reaches_server_and_window(cx: &mut TestAppContext) {
    let rt = runtime();
    let (url, stop, _task) = rt.block_on(password_server());
    let mut w = open(cx, &rt, "rename");
    w.sign_in(&url, "admin", "a long admin password");
    let id = w.create("Gateway");
    w.project_settings();

    assert!(!w.with_settings(|v, _, _| v.can_rename()));
    let error = w.rename("Body");
    assert_eq!(
        error.as_deref(),
        Some("Press Edit in the project window to take the edit lock first.")
    );
    let names: Vec<String> = w.view().projects.into_iter().map(|p| p.name).collect();
    assert_eq!(names, vec!["Gateway".to_owned()]);

    w.begin_edit();
    w.until("can rename", |w| w.with_settings(|v, _, _| v.can_rename()));
    assert_eq!(w.rename("   ").as_deref(), Some("Type a project name."));
    assert_eq!(w.rename("Body ECU"), None);
    w.until("window follows the rename", |w| {
        w.wb(|w, _| w.project_name() == "Body ECU")
    });
    let listed = w.view().projects;
    assert!(
        listed.iter().any(|p| p.id == id && p.name == "Body ECU"),
        "{listed:?}"
    );

    let session = w.session();
    session.send(Command::Refresh).expect("refresh");
    w.until("server list renamed", |_| {
        let vm = session.view();
        vm.projects.iter().any(|p| p.name == "Body ECU")
            && !vm.projects.iter().any(|p| p.name == "Gateway")
    });
    let _ = stop.send(());
}

#[gpui::test]
fn delete_the_open_project_from_app_settings(cx: &mut TestAppContext) {
    let rt = runtime();
    let (url, stop, _task) = rt.block_on(password_server());
    let mut w = open(cx, &rt, "delete-open");
    w.sign_in(&url, "admin", "a long admin password");
    let id = w.create("Old");
    w.project_settings();

    w.with_settings(|v, _, cx| v.ask_delete_project(cx));
    let pending = w.with_settings(|v, _, _| v.pending().cloned());
    assert_eq!(
        pending,
        Some(Confirm::DeleteProject {
            id: id.clone(),
            project: "Old".into(),
        })
    );
    w.with_settings(|v, _, cx| v.confirm(cx));
    w.until("start screen back", |w| w.workbench().is_none());
    w.refresh();
    w.until("deleted on the server", |w| !w.listed(&id));
    let _ = stop.send(());
}

#[gpui::test]
fn delete_from_the_start_screen_asks_first(cx: &mut TestAppContext) {
    let rt = runtime();
    let (url, stop, _task) = rt.block_on(password_server());
    let mut w = open(cx, &rt, "delete-start");
    w.sign_in(&url, "admin", "a long admin password");
    assert!(w.is_admin());
    let id = w.create("Spare");
    w.back_to_start();

    w.ask_delete(&id);
    assert!(w.cx.has_pending_prompt());
    w.answer("Cancel");
    assert!(!w.cx.has_pending_prompt());
    w.refresh();
    assert!(w.listed(&id), "Cancel keeps the project");

    w.ask_delete(&id);
    assert!(w.cx.has_pending_prompt());
    w.answer("Delete project");
    w.until("deleted", |w| !w.listed(&id));
    w.refresh();
    assert!(!w.listed(&id));
    drop(w);

    // A non-admin sees no Delete button; the server refuses her anyway.
    let mut w = open(cx, &rt, "delete-carol");
    w.sign_in(&url, "carol", "carol long password");
    assert!(!w.is_admin());
    let own = w.create("Carol's");
    w.back_to_start();
    w.ask_delete(&own);
    assert!(w.cx.has_pending_prompt());
    w.answer("Delete project");
    let session = w.session();
    w.until("refusal shown", |_| {
        session
            .view()
            .notices
            .iter()
            .any(|n| n.text.starts_with("Could not delete the project"))
    });
    w.refresh();
    assert!(w.listed(&own), "the server keeps carol's project");
    let _ = stop.send(());
}
