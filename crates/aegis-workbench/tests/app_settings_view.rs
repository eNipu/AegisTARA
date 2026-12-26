//! The App settings window (job 213, slice 213b): opening it once from the
//! start screen and the workbench, the Accounts and License lines, changing
//! the password and signing out; Administration (slice 213c): users and the
//! password-login switch; slice 213d: sessions, the event log and Project
//! access.
#![cfg(any(target_os = "macos", target_os = "windows"))]

use std::fs;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use aegis_auth::http::HyperClient;
use aegis_client::app_settings::{Category, Confirm};
use aegis_client::audit::EventGroup;
use aegis_client::connection::Public;
use aegis_client::i18n::{Catalog, Language};
use aegis_client::provider::memory_secrets;
use aegis_client::settings::{Appearance, MAX_SETTINGS_BYTES, Settings};
use aegis_client::signin::{LoginForm, SignInView, Stage};
use aegis_client::state::{
    AiSettingsView, ConnectionView, MembershipRow, ServerSettingsView, UserRow,
};
use aegis_client::transport::TransportKind;
use aegis_license::TrustedKeys;
use aegis_server::accounts::service::{AccountsService, LoginOptions};
use aegis_server::accounts::{AccountBackend, Accounts, AccountsConfig, MemoryAccounts};
use aegis_server::ai_gateway::audit::AiAuditRetention;
use aegis_server::ai_gateway::{
    AiFeature, AiGateway, GatewayKey, ProviderAdapter, ProviderInput, prompt,
};
use aegis_server::auth_layer::{AuthLayer, PasswordAuthn};
use aegis_server::config::ServerConfig;
use aegis_server::golden::Version;
use aegis_server::methodologies::Methodologies;
use aegis_server::{AegisService, MemoryStore, Registry, server};
use aegis_workbench::app::{
    AppSettingsView, OpenAppSettings, ServerPane, ServerSetup, Shell, StartConfig, Workbench,
    apply_appearance, bind_all,
};
use gpui::{AppContext as _, Context, Entity, TestAppContext, VisualTestContext};
use gpui_component::ActiveTheme as _;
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

/// An in-process password server ("Test server") with one admin user.
/// A local model that has passed its golden run; switched off.
fn ai_gateway() -> AiGateway<HyperClient> {
    let feature = AiFeature::MissedThreats;
    let passed = Version {
        feature: feature.as_str().into(),
        prompt: prompt::version(feature),
        model: "assist-model/qwen4-35b-a3b".into(),
    };
    let gateway = AiGateway::new(
        HyperClient::new(),
        GatewayKey::generate().expect("key"),
        AiAuditRetention::default(),
    )
    .with_golden_gate([passed].into_iter().collect());
    gateway
        .use_local_model(&ProviderInput {
            id: "assist-model".into(),
            adapter: ProviderAdapter::OpenAiCompatible,
            base_url: "http://127.0.0.1:8080".into(),
            model: "qwen4-35b-a3b".into(),
            data_leaves_company: false,
            model_license: "Apache-2.0".into(),
            api_key: "sk-local".into(),
        })
        .expect("local model");
    gateway
}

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
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let url = format!("http://{}", listener.local_addr().expect("addr"));
    let service = AegisService::new(Arc::clone(&registry))
        .with_accounts(Arc::clone(&accounts))
        .with_ai_gateway(Arc::new(ai_gateway()));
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
        std::env::temp_dir().join(format!("aegis-app-settings-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    dir
}

struct Window<'a> {
    shell: Entity<Shell>,
    cx: &'a mut VisualTestContext,
    dir: PathBuf,
}

fn open<'a>(cx: &'a mut TestAppContext, rt: &Runtime, name: &str) -> Window<'a> {
    open_with_preferences(cx, rt, name, None)
}

fn open_with_preferences<'a>(
    cx: &'a mut TestAppContext,
    rt: &Runtime,
    name: &str,
    preferences: Option<&Settings>,
) -> Window<'a> {
    cx.update(|cx| {
        gpui_component::init(cx);
        bind_all(cx);
    });
    let dir = scratch(name);
    let path = dir.join("settings.json");
    if let Some(preferences) = preferences {
        preferences.save(&path).expect("seed settings");
    }
    let config = StartConfig {
        catalog: Rc::new(Catalog::load(Language::En)),
        appearance: Appearance::Light,
        settings_path: Some(path),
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

    fn settings(&mut self) -> Option<Entity<AppSettingsView>> {
        let shell = self.shell.clone();
        self.cx
            .update(|_, cx| shell.read(cx).app_settings().cloned())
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

    fn signed_in_admin(&mut self, url: &str) {
        self.connect(url);
        self.until("password form", |w| {
            w.view().stage == Stage::LoginRequired && w.view().form == Some(LoginForm::Password)
        });
        self.log_in("admin", "a long admin password");
        self.until("online", |w| w.view().stage == Stage::Online);
    }

    fn open_settings(&mut self) {
        self.cx.dispatch_action(OpenAppSettings);
        self.cx.run_until_parked();
    }
}

#[gpui::test]
fn opens_once_from_the_start_screen_and_the_workbench(cx: &mut TestAppContext) {
    let rt = runtime();
    let mut w = open(cx, &rt, "once");
    assert!(w.settings().is_none());

    w.open_settings();
    let first = w.settings().expect("settings opened").entity_id();
    assert_eq!(w.cx.windows().len(), 2);
    w.open_settings();
    assert_eq!(w.settings().expect("settings").entity_id(), first);
    assert_eq!(w.cx.windows().len(), 2);

    let shell = w.shell.clone();
    let start = w.cx.update(|_, cx| shell.read(cx).start_screen().cloned());
    start
        .expect("start screen")
        .update(w.cx, |s, cx| s.open_sample(cx));
    w.cx.run_until_parked();
    assert!(w.workbench().is_some());
    w.run("app-settings");
    assert_eq!(w.settings().expect("settings").entity_id(), first);
    assert_eq!(w.cx.windows().len(), 2);

    // Closed, the workbench's own `run` arm must open a new window.
    w.with_settings(|_, window, _| window.remove_window());
    w.cx.run_until_parked();
    w.run("app-settings");
    let second = w.settings().expect("settings opened from the workbench");
    let second = second.entity_id();
    assert_ne!(second, first);
    assert_eq!(w.cx.windows().len(), 2);

    let (categories, accounts, license) =
        w.with_settings(|v, _, _| (v.categories(), v.account_lines(), v.license_lines()));
    assert_eq!(
        categories,
        vec![
            Category::Accounts,
            Category::License,
            Category::Updates,
            Category::Appearance,
            Category::Language,
            Category::Keymap,
            Category::Editor,
            Category::Developer,
        ]
    );
    assert_eq!(accounts[0], "Not signed in to a company server.");
    assert_eq!(license, vec!["No license file is open.".to_owned()]);
    let shown = w.with_settings(|v, window, cx| {
        v.set_query("seat", window, cx);
        v.shown(cx)
    });
    assert_eq!(shown, vec![Category::License]);

    w.with_settings(|_, window, _| window.remove_window());
    w.open_settings();
    assert_ne!(w.settings().expect("settings reopened").entity_id(), second);
    assert_eq!(w.cx.windows().len(), 2);
}

#[gpui::test]
fn preferences_preserve_other_changes_and_keep_launch_values(cx: &mut TestAppContext) {
    let rt = runtime();
    let initial = Settings {
        font_size: Some(18),
        language: "pseudo".into(),
        ..Settings::default()
    };
    let mut w = open_with_preferences(cx, &rt, "preferences", Some(&initial));
    let path = w.dir.join("settings.json");
    w.open_settings();
    assert_eq!(w.with_settings(|v, _, _| v.category()), Category::Accounts);
    assert_eq!(w.cx.update(|window, _| window.rem_size()), gpui::px(18.));

    Settings {
        update_url: "https://updates.example.com/manifest".into(),
        ..initial
    }
    .save(&path)
    .expect("independent update");
    w.with_settings(|v, _, cx| {
        v.select(Category::Appearance, cx);
        v.set_theme(Some(Appearance::Dark), cx);
        v.set_density(Some(true), cx);
        v.set_font_size(Some(20), cx);
    });
    let saved = Settings::load(&path);
    assert_eq!(saved.appearance, "dark");
    assert_eq!(saved.compact_density, Some(true));
    assert_eq!(saved.font_size, Some(20));
    assert_eq!(saved.language, "pseudo");
    assert_eq!(saved.update_url, "https://updates.example.com/manifest");
    assert!(w.cx.update(|_, cx| cx.theme().is_dark()));

    let shell = w.shell.clone();
    let start = w.cx.update(|_, cx| shell.read(cx).start_screen().cloned());
    start
        .expect("start screen")
        .update(w.cx, |s, cx| s.open_sample(cx));
    w.cx.run_until_parked();
    w.run("toggle-theme");
    assert_eq!(Settings::load(&path).appearance, "light");
    assert!(!w.cx.update(|_, cx| cx.theme().is_dark()));
    w.with_settings(|v, _, cx| v.set_theme(Some(Appearance::Dark), cx));
    assert!(w.cx.update(|_, cx| cx.theme().is_dark()));

    let backup = w.dir.join("saved.json");
    fs::rename(&path, &backup).expect("move settings aside");
    fs::create_dir(&path).expect("block settings write");
    w.with_settings(|v, _, cx| v.set_theme(Some(Appearance::Light), cx));
    w.run("toggle-theme");
    assert!(w.cx.update(|_, cx| cx.theme().is_dark()));
    fs::remove_dir(&path).expect("remove blocker");
    fs::rename(&backup, &path).expect("restore settings");
    assert_eq!(Settings::load(&path).appearance, "dark");

    // "light" is one byte longer than "dark" in the pretty JSON encoding.
    let saved = Settings::load(&path);
    let mut full = saved.clone();
    let bytes = serde_json::to_string_pretty(&full)
        .expect("serialize settings")
        .len();
    let limit = usize::try_from(MAX_SETTINGS_BYTES).expect("settings size limit");
    full.username = "x".repeat(limit - bytes);
    full.save(&path).expect("save at the size limit");
    assert_eq!(
        fs::metadata(&path).expect("settings metadata").len(),
        MAX_SETTINGS_BYTES
    );
    w.with_settings(|v, _, cx| v.set_theme(Some(Appearance::Light), cx));
    assert_eq!(Settings::load(&path), full);
    assert!(w.cx.update(|_, cx| cx.theme().is_dark()));
    saved.save(&path).expect("restore smaller settings");

    w.with_settings(|v, _, cx| {
        v.select(Category::Language, cx);
        v.set_ui_language(Some(Language::Ja), cx);
    });
    assert_eq!(Settings::load(&path).language, "ja");
    w.with_settings(|v, window, cx| {
        assert_eq!(window.rem_size(), gpui::px(18.));
        v.set_query("interface language", window, cx);
        assert_eq!(v.shown(cx), vec![Category::Language]);
        v.set_ui_language(None, cx);
        v.select(Category::Appearance, cx);
        v.set_theme(None, cx);
        v.set_density(None, cx);
        v.set_font_size(None, cx);
    });
    let reset = Settings::load(&path);
    assert_eq!(reset.appearance, "");
    assert_eq!(reset.language, "");
    assert_eq!(reset.font_size, None);
    assert_eq!(reset.compact_density, None);
    assert_eq!(reset.update_url, "https://updates.example.com/manifest");
}

#[gpui::test]
fn changes_the_password_and_signs_out(cx: &mut TestAppContext) {
    let rt = runtime();
    let (url, stop, _task) = rt.block_on(password_server());
    let mut w = open(cx, &rt, "password");
    w.signed_in_admin(&url);
    w.open_settings();
    w.until("method line", |w| {
        w.with_settings(|v, _, _| v.account_lines())
            .iter()
            .any(|l| l == "Sign-in method: user name and password")
    });
    let (categories, license) = w.with_settings(|v, _, _| (v.categories(), v.license_lines()));
    assert_eq!(
        categories,
        vec![
            Category::Accounts,
            Category::License,
            Category::Updates,
            Category::Appearance,
            Category::Language,
            Category::Keymap,
            Category::Editor,
            Category::Developer,
            Category::Administration
        ]
    );
    assert_eq!(license, vec!["This server reports no license.".to_owned()]);

    let change =
        |w: &mut Window, current: &'static str, new: &'static str, repeat: &'static str| {
            w.with_settings(move |v, window, cx| {
                v.set_password_fields(current, new, repeat, window, cx);
                v.change_password(window, cx);
            });
        };
    change(
        &mut w,
        "a long admin password",
        "one new long password",
        "another",
    );
    let error = w.with_settings(|v, _, _| v.form_error().map(str::to_owned));
    assert_eq!(error.as_deref(), Some("The new passwords differ."));

    change(
        &mut w,
        "wrong password",
        "one new long password",
        "one new long password",
    );
    w.until("refused", |w| {
        w.with_settings(|v, _, _| v.last_notice())
            .is_some_and(|n| n.starts_with("The password was not changed:"))
    });
    let error = w.with_settings(|v, _, _| v.form_error().map(str::to_owned));
    assert_eq!(error, None);

    change(
        &mut w,
        "a long admin password",
        "one new long password",
        "one new long password",
    );
    w.until("changed", |w| {
        w.with_settings(|v, _, _| v.last_notice()).as_deref()
            == Some("Your password was changed. Your other sessions were logged out.")
    });

    assert!(w.with_settings(|v, _, _| v.can_sign_out()));
    w.with_settings(|v, _, cx| v.sign_out(cx));
    w.until("signed out", |w| w.view().stage == Stage::LoginRequired);
    w.log_in("admin", "one new long password");
    w.until("online again", |w| w.view().stage == Stage::Online);
    let _ = stop.send(());
}

#[gpui::test]
fn a_server_project_adds_project_and_blocks_sign_out(cx: &mut TestAppContext) {
    let rt = runtime();
    let (url, stop, _task) = rt.block_on(password_server());
    let mut w = open(cx, &rt, "project");
    w.signed_in_admin(&url);

    let pane = w.pane();
    pane.update_in(w.cx, |p, window, cx| {
        p.set_new_name("Gateway", window, cx);
        p.create_project(window, cx);
    });
    w.until("workbench shown for Gateway", |w| w.workbench().is_some());
    w.open_settings();
    w.pump();

    let categories = w.with_settings(|v, _, _| v.categories());
    assert_eq!(categories.last(), Some(&Category::Project));
    assert!(!w.with_settings(|v, _, _| v.can_sign_out()));
    w.with_settings(|v, _, cx| v.sign_out(cx));
    w.pump();
    assert_eq!(w.view().stage, Stage::Online);
    let _ = stop.send(());
}

impl Window<'_> {
    fn users(&mut self) -> Vec<UserRow> {
        self.with_settings(|v, _, _| v.users())
    }

    fn user(&mut self, name: &str) -> Option<UserRow> {
        self.users().into_iter().find(|u| u.username == name)
    }

    fn admin_text(&mut self) -> Option<String> {
        self.with_settings(|v, _, _| v.admin_text())
    }

    fn create(&mut self, user: &'static str, display: &'static str, password: &'static str) {
        self.with_settings(move |v, window, cx| {
            v.set_new_user_fields(user, display, password, false, window, cx);
            v.create_user_from_fields(window, cx);
        });
    }

    fn administration(&mut self) {
        self.open_settings();
        self.with_settings(|v, _, cx| v.select(Category::Administration, cx));
        self.until("users and settings loaded", |w| {
            w.user("admin").is_some() && w.with_settings(|v, _, _| v.server_settings()).is_some()
        });
    }
}

#[gpui::test]
fn administration_manages_users_and_the_login_switch(cx: &mut TestAppContext) {
    let rt = runtime();
    let (url, stop, _task) = rt.block_on(password_server());
    let mut w = open(cx, &rt, "admin");
    w.signed_in_admin(&url);
    w.administration();
    assert_eq!(
        w.with_settings(|v, _, _| v.server_settings()),
        Some(ServerSettingsView {
            password_login_enabled: true,
            company_login_available: false,
        })
    );

    // Create: an empty user name is refused, then bob is made.
    w.create("", "Nobody", "some long password");
    let error = w.with_settings(|v, _, _| v.form_error().map(str::to_owned));
    assert_eq!(error.as_deref(), Some("Type a user name."));
    w.create("bob", "Bob", "bobs long password");
    w.until("bob created", |w| {
        w.user("bob")
            .is_some_and(|u| u.display_name == "Bob" && !u.admin && !u.disabled)
    });
    assert_eq!(w.admin_text().as_deref(), Some("Create user bob: done."));
    assert_eq!(
        w.with_settings(|v, _, _| v.form_error().map(str::to_owned)),
        None
    );

    // Administrator rights, at once.
    w.with_settings(|v, _, cx| v.set_admin("bob", true, cx));
    w.until("bob admin", |w| w.user("bob").is_some_and(|u| u.admin));
    w.with_settings(|v, _, cx| v.set_admin("bob", false, cx));
    w.until("bob not admin", |w| w.user("bob").is_some_and(|u| !u.admin));

    // Disable asks first; enable does not.
    w.with_settings(|v, _, cx| v.ask_disable("bob", cx));
    let pending = w.with_settings(|v, _, _| v.pending().cloned());
    assert_eq!(
        pending,
        Some(Confirm::DisableUser {
            username: "bob".into()
        })
    );
    w.pump();
    assert!(w.user("bob").is_some_and(|u| !u.disabled));
    w.with_settings(|v, _, cx| v.confirm(cx));
    w.until("bob disabled", |w| {
        w.user("bob").is_some_and(|u| u.disabled)
    });
    w.with_settings(|v, _, cx| v.enable_user("bob", cx));
    w.until("bob enabled", |w| {
        w.user("bob").is_some_and(|u| !u.disabled)
    });

    // Reset password: empty is refused, then asked, confirmed and usable.
    w.with_settings(|v, window, cx| v.ask_reset_password("bob", window, cx));
    let (error, pending) =
        w.with_settings(|v, _, _| (v.form_error().map(str::to_owned), v.pending().cloned()));
    assert_eq!(error.as_deref(), Some("Type a new password."));
    assert_eq!(pending, None);
    w.with_settings(|v, window, cx| {
        v.set_reset_password_field("bobs second password", window, cx);
        v.ask_reset_password("bob", window, cx);
    });
    let pending = w.with_settings(|v, _, _| v.pending().cloned());
    assert_eq!(
        pending,
        Some(Confirm::ResetPassword {
            username: "bob".into(),
            password: "bobs second password".into()
        })
    );
    w.with_settings(|v, _, cx| v.confirm(cx));
    w.until("password set", |w| {
        w.admin_text().as_deref() == Some("Set a new password for bob: done.")
    });
    rt.block_on(async {
        let public = Public::connect(&url, TransportKind::Grpc)
            .await
            .expect("public");
        assert!(
            public
                .log_in("bob", "bobs second password", "test")
                .await
                .is_ok()
        );
        assert!(
            public
                .log_in("bob", "bobs long password", "test")
                .await
                .is_err()
        );
    });

    // Delete: cancel keeps bob, confirm removes him.
    w.with_settings(|v, _, cx| v.ask_delete("bob", cx));
    w.with_settings(|v, _, cx| v.cancel(cx));
    w.pump();
    assert!(w.user("bob").is_some());
    w.with_settings(|v, _, cx| v.ask_delete("bob", cx));
    w.with_settings(|v, _, cx| v.confirm(cx));
    w.until("bob gone", |w| w.user("bob").is_none());

    // Password login cannot be turned off without a company login.
    w.with_settings(|v, _, cx| v.set_password_login(false, cx));
    let pending = w.with_settings(|v, _, _| v.pending().cloned());
    assert_eq!(pending, Some(Confirm::PasswordLoginOff));
    w.with_settings(|v, _, cx| v.confirm(cx));
    w.until("login switch refused", |w| {
        w.admin_text().as_deref()
            == Some("Password login stays on: this server has no company login to use instead.")
    });
    let settings = w.with_settings(|v, _, _| v.server_settings());
    assert!(settings.is_some_and(|s| s.password_login_enabled));
    let _ = stop.send(());
}

#[gpui::test]
fn a_user_without_admin_rights_sees_no_administration(cx: &mut TestAppContext) {
    let rt = runtime();
    let (url, stop, _task) = rt.block_on(password_server());
    let mut w = open(cx, &rt, "non-admin");
    w.signed_in_admin(&url);
    w.administration();
    w.create("carol", "Carol", "carols long password");
    w.until("carol created", |w| {
        w.user("carol").is_some_and(|u| !u.admin)
    });
    w.with_settings(|v, _, cx| v.sign_out(cx));
    w.until("signed out", |w| w.view().stage == Stage::LoginRequired);
    w.log_in("carol", "carols long password");
    w.until("carol online", |w| {
        w.view().stage == Stage::Online
            && w.with_settings(|v, _, _| v.account_lines())
                .iter()
                .any(|l| l.contains("Carol"))
    });
    let categories = w.with_settings(|v, _, _| v.categories());
    assert_eq!(
        categories,
        vec![
            Category::Accounts,
            Category::License,
            Category::Updates,
            Category::Appearance,
            Category::Language,
            Category::Keymap,
            Category::Editor,
            Category::Developer,
        ]
    );
    let _ = stop.send(());
}

#[gpui::test]
fn sessions_event_log_and_project_access(cx: &mut TestAppContext) {
    let rt = runtime();
    let (url, stop, _task) = rt.block_on(password_server());
    let mut w = open(cx, &rt, "access");
    w.signed_in_admin(&url);
    w.administration();
    w.create("bob", "Bob", "bobs long password");
    w.until("bob created", |w| w.user("bob").is_some());
    rt.block_on(async {
        let public = Public::connect(&url, TransportKind::Grpc)
            .await
            .expect("public");
        assert!(
            public
                .log_in("bob", "bobs long password", "test")
                .await
                .is_ok()
        );
    });

    // (a) Sessions: ending bob's asks first, admin's stays.
    w.with_settings(|v, _, cx| {
        v.select(Category::Administration, cx);
        v.refresh_admin(cx);
    });
    w.until("bob's session", |w| {
        w.with_settings(|v, _, _| v.sessions())
            .iter()
            .any(|s| s.user == "bob")
    });
    let sessions = w.with_settings(|v, _, _| v.sessions());
    let id = sessions
        .iter()
        .find(|s| s.user == "bob")
        .map(|s| s.id.clone())
        .expect("bob's session");
    let asked = id.clone();
    w.with_settings(move |v, _, cx| v.ask_revoke(&asked, cx));
    let pending = w.with_settings(|v, _, _| v.pending().cloned());
    assert_eq!(
        pending,
        Some(Confirm::RevokeSession {
            id,
            username: "bob".into()
        })
    );
    w.with_settings(|v, _, cx| v.confirm(cx));
    w.until("bob's session ended", |w| {
        let sessions = w.with_settings(|v, _, _| v.sessions());
        !sessions.iter().any(|s| s.user == "bob") && sessions.iter().any(|s| s.user == "admin")
    });

    // (b) The event log and its filter.
    w.until("events loaded", |w| {
        !w.with_settings(|v, _, _| v.events()).is_empty()
    });
    let logins = w.with_settings(|v, _, cx| {
        v.set_event_group(Some(EventGroup::Logins), cx);
        v.events()
    });
    assert!(!logins.is_empty());
    assert!(logins.iter().all(|e| e.group == EventGroup::Logins));
    assert!(logins.iter().any(|e| e.who == "admin"));
    let exports = w.with_settings(|v, _, cx| {
        v.set_event_group(Some(EventGroup::Exports), cx);
        v.events()
    });
    assert!(exports.is_empty());
    let all = w.with_settings(|v, _, cx| {
        v.set_event_group(None, cx);
        v.events()
    });
    assert!(all.len() >= logins.len());

    // (c) Project access on a server project.
    let pane = w.pane();
    pane.update_in(w.cx, |p, window, cx| {
        p.set_new_name("Gateway", window, cx);
        p.create_project(window, cx);
    });
    w.until("workbench shown for Gateway", |w| w.workbench().is_some());
    w.until("Project category", |w| {
        w.with_settings(|v, _, _| v.categories()).last() == Some(&Category::Project)
    });
    w.with_settings(|v, _, cx| v.select(Category::Project, cx));
    w.with_settings(|v, window, cx| v.add_member(window, cx));
    let error = w.with_settings(|v, _, _| v.form_error().map(str::to_owned));
    assert_eq!(error.as_deref(), Some("Type a user or group name."));
    let member = |w: &mut Window| -> Option<MembershipRow> {
        let members = w.with_settings(|v, _, _| v.members());
        members.into_iter().find(|m| m.member == "local:bob")
    };
    w.with_settings(|v, window, cx| {
        v.set_member_fields("bob", false, 1, window, cx);
        v.add_member(window, cx);
    });
    w.until("bob a reviewer", |w| {
        member(w)
            == Some(MembershipRow {
                member: "local:bob".into(),
                name: "bob".into(),
                role: "reviewer".into(),
            })
    });
    w.with_settings(|v, _, cx| v.set_member_role("local:bob", "analyst", cx));
    w.until("bob an analyst", |w| {
        member(w).is_some_and(|m| m.role == "analyst")
    });
    w.with_settings(|v, _, cx| v.remove_member("local:bob", cx));
    w.until("bob no member", |w| member(w).is_none());
    w.with_settings(|v, _, cx| v.check_audit(cx));
    w.until("audit intact", |w| {
        w.admin_text()
            .is_some_and(|t| t.starts_with("The audit chain is intact:"))
    });
    w.with_settings(|v, _, cx| v.ask_break_lock(cx));
    let pending = w.with_settings(|v, _, _| v.pending().cloned());
    assert_eq!(
        pending,
        Some(Confirm::BreakLock {
            project: "Gateway".into()
        })
    );
    w.with_settings(|v, _, cx| v.confirm(cx));
    w.until("lock broken", |w| {
        w.admin_text()
            .is_some_and(|t| t.starts_with("Break the edit lock:"))
    });

    // (d) Back to start: Project goes away.
    w.run("back-to-start");
    w.until("no Project category", |w| {
        let (categories, category) = w.with_settings(|v, _, _| (v.categories(), v.category()));
        !categories.contains(&Category::Project) && category != Category::Project
    });
    let _ = stop.send(());
}

#[gpui::test]
fn shortcuts_save_reject_and_reset_through_settings(cx: &mut TestAppContext) {
    let rt = runtime();
    let mac = cfg!(target_os = "macos");
    let mut initial = Settings::default();
    let (other, other_chord, edit, canonical, collision, original, recovery) = if mac {
        (
            &mut initial.other_keymap,
            "ctrl-alt-8",
            "alt-cmd-7",
            "cmd-alt-7",
            "alt-cmd-b",
            "cmd-k",
            "cmd-,",
        )
    } else {
        (
            &mut initial.mac_keymap,
            "cmd-alt-8",
            "alt-ctrl-7",
            "ctrl-alt-7",
            "alt-ctrl-b",
            "ctrl-k",
            "ctrl-,",
        )
    };
    other.insert("palette".into(), other_chord.into());

    let mut w = open_with_preferences(cx, &rt, "keymap", Some(&initial));
    let path = w.dir.join("settings.json");
    w.open_settings();
    w.with_settings(|v, window, cx| {
        v.select(Category::Keymap, cx);
        v.edit_shortcut("palette", window, cx);
        v.set_shortcut_text(edit, window, cx);
        v.save_shortcut(cx);
        assert_eq!(v.shortcut_error(), None);
        assert_eq!(v.next_keymap().keys_for("palette"), Some(canonical));
        assert_eq!(v.next_keymap().keys_for("app-settings"), Some(recovery));
    });
    let saved = fs::read(&path).expect("saved settings");
    let settings = Settings::load(&path);
    let (active, inactive, initial_inactive) = if mac {
        (
            &settings.mac_keymap,
            &settings.other_keymap,
            &initial.other_keymap,
        )
    } else {
        (
            &settings.other_keymap,
            &settings.mac_keymap,
            &initial.mac_keymap,
        )
    };
    assert_eq!(active.get("palette").map(String::as_str), Some(canonical));
    assert_eq!(inactive, initial_inactive);
    w.with_settings(|v, window, cx| {
        v.set_shortcut_text(collision, window, cx);
        v.save_shortcut(cx);
        let feedback = v.shortcut_error().expect("collision feedback");
        assert!(feedback.contains("palette") && feedback.contains("toggle-inspector"));
        assert_eq!(v.next_keymap().keys_for("palette"), Some(canonical));
    });
    assert_eq!(fs::read(&path).expect("settings after rejection"), saved);

    let mut invalid = settings;
    let active = if mac {
        &mut invalid.mac_keymap
    } else {
        &mut invalid.other_keymap
    };
    active.insert("app-settings".into(), edit.into());
    active.insert("grid-paste".into(), "malformed".into());
    invalid.save(&path).expect("preexisting invalid settings");
    w.with_settings(|v, _, cx| {
        v.reset_shortcut("app-settings", cx);
        assert_eq!(v.next_keymap().keys_for("palette"), Some(original));
        assert_eq!(v.next_keymap().keys_for("app-settings"), Some(recovery));
        v.reset_shortcut("grid-paste", cx);
        assert_eq!(v.next_keymap().keys_for("palette"), Some(canonical));
        v.reset_shortcut("palette", cx);
        assert_eq!(v.next_keymap().keys_for("palette"), Some(original));
    });
    assert_eq!(Settings::load(&path), initial);
}

#[gpui::test]
fn editor_preferences_apply_to_existing_tabs_and_save_only_accepted_commits(
    cx: &mut TestAppContext,
) {
    use aegis_client::commands::Edit;
    use aegis_client::explorer::{ExplorerKey, Folder, Owner};
    use aegis_client::folder::WorkspaceFolder;
    use aegis_model::{AssetId, ElementRef, Methodology};
    use aegis_workbench::app::{EntryView, ItemPage};

    fn copy_folder(from: &std::path::Path, to: &std::path::Path) {
        fs::create_dir(to).expect("create snapshot folder");
        for entry in fs::read_dir(from).expect("read project folder") {
            let entry = entry.expect("folder entry");
            let dest = to.join(entry.file_name());
            if entry.file_type().expect("file type").is_dir() {
                copy_folder(&entry.path(), &dest);
            } else if entry.file_name() != ".aegis.lock" {
                fs::copy(entry.path(), dest).expect("copy saved project file");
            }
        }
    }

    let rt = runtime();
    let initial = Settings {
        compact_density: Some(true),
        ..Settings::default()
    };
    let mut w = open_with_preferences(cx, &rt, "editor", Some(&initial));
    let path = w.dir.join("settings.json");
    let folder = w.dir.join("project");
    let snapshot = w.dir.join("snapshot");
    let target = ElementRef::ItemDescription;
    let key = ExplorerKey::Folder(Owner::Project, Folder::ItemDefinition);

    w.open_settings();
    let start = w.cx.read_entity(&w.shell, |s, _| s.start_screen().cloned());
    start
        .expect("start screen")
        .update(w.cx, |s, cx| s.open_sample(cx));
    w.cx.run_until_parked();
    let wb = w.workbench().expect("workbench");
    wb.update_in(w.cx, |w, window, cx| {
        w.save_as(&folder, window, cx).expect("create folder");
        w.open(key, window, cx);
    });
    let tab =
        w.cx.read_entity(&wb, |w, _| w.item_tab(key).cloned())
            .expect("item tab");
    tab.update(w.cx, |t, cx| t.set_page(ItemPage::Text, cx));
    let editor =
        w.cx.read_entity(&tab, |t, _| t.text_editors())
            .into_iter()
            .find(|(at, _)| *at == target)
            .expect("description editor")
            .1;
    let disk_text = || {
        // Reopen a copy while the workbench still owns the original folder lock.
        copy_folder(&folder, &snapshot);
        let methodology = Arc::new(Methodology::iso21434_r155().expect("builtin methodology"));
        let (handle, project) = WorkspaceFolder::open(&snapshot, methodology).expect("reopen");
        let text = project.description(target).map(str::to_owned);
        drop(handle);
        fs::remove_dir_all(&snapshot).expect("remove copy");
        text
    };
    let begin = |cx: &mut VisualTestContext, text: &str| {
        editor.update_in(cx, |e, window, cx| {
            assert!(e.begin_edit(window, cx));
            e.set_draft(text, window, cx);
        });
    };
    let commit = |cx: &mut VisualTestContext| {
        assert!(editor.update(cx, |e, cx| e.commit(cx)));
        cx.run_until_parked();
    };

    let original = disk_text();
    begin(w.cx, "Manual Markdown");
    commit(w.cx);
    assert_eq!(disk_text(), original);
    assert!(w.cx.read_entity(&wb, |w, _| w.has_unsaved_changes()));
    w.run("save");
    assert_eq!(disk_text().as_deref(), Some("Manual Markdown"));

    w.with_settings(|v, _, cx| {
        v.select(Category::Editor, cx);
        v.set_editor_source_default(Some(true), cx);
        v.set_editor_autosave(Some(true), cx);
        v.set_editor_spell_check(Some(true), cx);
    });
    begin(w.cx, "**Autosaved Markdown**");
    assert!(w.cx.read_entity(&editor, |e, cx| e.offers_spell_check(cx)));
    assert_eq!(Settings::load(&path).editor_spell_check, Some(true));
    assert!(w.cx.read_entity(&editor, |e, _| e.is_source()));
    w.with_settings(|v, _, cx| v.set_editor_source_default(None, cx));
    assert_eq!(
        w.cx.read_entity(&editor, |e, cx| e.draft(cx)).as_deref(),
        Some("**Autosaved Markdown**")
    );
    let saved = Settings::load(&path);
    assert_eq!(saved.editor_source_default, None);
    assert_eq!(saved.editor_autosave, Some(true));
    assert_eq!(saved.compact_density, Some(true));
    commit(w.cx);
    assert!(w.cx.read_entity(&editor, |e, _| e.is_editing()));
    assert_eq!(disk_text().as_deref(), Some("**Autosaved Markdown**"));
    assert!(!w.cx.read_entity(&wb, |w, _| w.has_unsaved_changes()));
    editor.update(w.cx, |e, cx| e.cancel(cx));

    // Make a separate accepted edit dirty before the rejected Markdown commit.
    wb.update(w.cx, |w, cx| {
        assert!(w.apply_edit(
            &Edit::SetDescription {
                target,
                text: "Dirty workspace".into()
            },
            cx,
        ));
    });
    let missing = AssetId::new_v7();
    tab.update(w.cx, |t, cx| {
        t.set_entries(
            vec![EntryView {
                target: ElementRef::Asset(missing),
                label: "Missing entry".into(),
                name: "Missing entry".into(),
                text: String::new(),
                display: String::new(),
            }],
            Vec::new(),
            false,
            cx,
        );
    });
    let missing_editor = w.cx.read_entity(&tab, |t, _| t.entry_editors()).remove(0).1;
    missing_editor.update_in(w.cx, |e, window, cx| {
        assert!(e.begin_edit(window, cx));
        e.set_draft("Rejected Markdown", window, cx);
    });
    w.with_settings(|v, _, cx| {
        v.set_editor_spell_check(Some(false), cx);
        v.set_editor_spell_check(Some(true), cx);
    });
    assert!(w.cx.read_entity(&missing_editor, |e, cx| e.offers_spell_check(cx)));
    w.with_settings(|v, _, cx| v.set_editor_spell_check(None, cx));
    assert!(w.cx.read_entity(&missing_editor, |e, _| e.is_editing()));
    assert!(
        !w.cx
            .read_entity(&missing_editor, |e, cx| e.offers_spell_check(cx))
    );
    assert!(missing_editor.update(w.cx, |e, cx| e.commit(cx)));
    w.cx.run_until_parked();
    assert_eq!(disk_text().as_deref(), Some("**Autosaved Markdown**"));
    assert!(w.cx.read_entity(&wb, |w, _| w.has_unsaved_changes()));
    assert!(w.cx.read_entity(&wb, |w, _| {
        w.note().is_some_and(|note| {
            note.contains("the asset is not in the project any more")
                && !note.contains(&missing.to_string())
        })
    }));
    w.with_settings(|v, _, cx| {
        v.set_editor_source_default(Some(true), cx);
        v.set_editor_autosave(None, cx);
    });
    let saved = Settings::load(&path);
    assert_eq!(saved.editor_spell_check, None);
    assert_eq!(saved.editor_source_default, Some(true));
    assert_eq!(saved.editor_autosave, None);
    assert_eq!(saved.compact_density, Some(true));
    begin(w.cx, "After reset");
    assert!(w.cx.read_entity(&editor, |e, _| e.is_source()));
    commit(w.cx);
    assert_eq!(disk_text().as_deref(), Some("**Autosaved Markdown**"));
    assert!(w.cx.read_entity(&wb, |w, _| w.has_unsaved_changes()));
    w.run("save");
    assert_eq!(disk_text().as_deref(), Some("After reset"));
}

#[gpui::test]
fn developer_settings_follow_the_open_workbench(cx: &mut TestAppContext) {
    use aegis_client::explorer::{ExplorerKey, Folder, Owner};
    use aegis_workbench::app::BottomTab;

    let rt = runtime();
    let mut w = open(cx, &rt, "developer");
    let path = w.dir.join("settings.json");
    w.open_settings();
    w.with_settings(|v, _, cx| {
        v.select(Category::Developer, cx);
        assert!(!v.developer_source_view());
        assert!(!v.can_open_problems());
        v.open_problems(cx);
    });

    let start = w.cx.read_entity(&w.shell, |s, _| s.start_screen().cloned());
    start
        .expect("start screen")
        .update(w.cx, |s, cx| s.open_sample(cx));
    w.cx.run_until_parked();
    let wb = w.workbench().expect("workbench");
    let key = ExplorerKey::Folder(Owner::Project, Folder::Assets);
    wb.update_in(w.cx, |w, window, cx| w.open(key, window, cx));
    let table =
        w.cx.read_entity(&wb, |w, _| w.table_tab(key))
            .expect("assets table");
    assert!(!w.cx.read_entity(&wb, |w, _| w.developer_source_view()));
    table.update(w.cx, |t, cx| {
        t.set_source_mode(true, || panic!("source is opt-in"), cx);
    });

    let bottom = w.cx.read_entity(&wb, |w, _| w.bottom_panel());
    bottom.update(w.cx, |b, cx| b.set_tab(BottomTab::Changes, cx));
    w.with_settings(|v, _, cx| {
        assert!(v.can_open_problems());
        assert!(!v.categories().contains(&Category::Project));
        v.open_problems(cx);
        v.set_developer_source_view(Some(true), cx);
    });
    assert_eq!(
        w.cx.read_entity(&bottom, |b, _| b.active_tab()),
        BottomTab::Problems
    );
    assert!(Settings::load(&path).developer_source_view);
    table.update(w.cx, |t, cx| {
        t.set_source_mode(true, || "{}".to_owned(), cx);
    });
    assert!(w.cx.read_entity(&table, |t, _| t.is_source_mode()));

    w.with_settings(|v, _, cx| v.set_developer_source_view(None, cx));
    assert!(!Settings::load(&path).developer_source_view);
    assert!(!w.cx.read_entity(&wb, |w, _| w.developer_source_view()));
    assert!(!w.cx.read_entity(&table, |t, _| t.is_source_mode()));
    table.update(w.cx, |t, cx| {
        t.set_source_mode(true, || panic!("reset disabled source controls"), cx);
    });

    w.run("toggle-developer-source");
    assert!(w.with_settings(|v, _, _| v.developer_source_view()));
    assert!(Settings::load(&path).developer_source_view);

    fs::write(&path, "invalid settings").expect("make the settings unreadable");
    w.with_settings(|v, _, cx| v.set_developer_source_view(None, cx));
    w.run("toggle-developer-source");
    assert!(w.with_settings(|v, _, _| v.developer_source_view()));
    assert!(w.cx.read_entity(&wb, |w, _| w.developer_source_view()));
    assert_eq!(
        fs::read_to_string(&path).expect("settings file"),
        "invalid settings"
    );

    w.run("back-to-start");
    assert!(w.workbench().is_none());
    w.with_settings(|v, _, cx| {
        assert!(!v.can_open_problems());
        v.open_problems(cx);
    });
}

#[gpui::test]
fn an_administrator_switches_the_ai_suggestions_on_and_off(cx: &mut TestAppContext) {
    let rt = runtime();
    let (url, stop, _task) = rt.block_on(password_server());
    let mut w = open(cx, &rt, "ai-switch");
    w.signed_in_admin(&url);
    w.administration();
    w.until("the model is listed", |w| {
        w.with_settings(|v, _, _| v.ai_settings())
            == Some(AiSettingsView {
                enabled: false,
                ready: true,
                models: vec!["qwen4-35b-a3b".into()],
            })
    });
    for on in [true, false] {
        w.with_settings(|v, _, cx| v.set_ai(on, cx));
        w.until("switched", |w| {
            // The buttons follow the connection, the switch the settings.
            w.with_settings(|v, _, _| v.view_model()).is_some_and(|vm| {
                matches!(vm.connection, ConnectionView::Online { ai_enabled, .. } if ai_enabled == on)
                    && vm.ai.as_ref().is_some_and(|ai| ai.enabled == on)
            })
        });
    }
    w.with_settings(|v, _, cx| v.refresh_admin(cx));
    w.until("both are in the event log", |w| {
        let events = w.with_settings(|v, _, _| v.events());
        [
            "Turned the AI suggestions on",
            "Turned the AI suggestions off",
        ]
        .iter()
        .all(|what| events.iter().any(|e| e.what == *what))
    });
    let _ = stop.send(());
}
