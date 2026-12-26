//! Editing a server project in the workbench through the shared session:
//! edits, undo and reopen agree with the server, a second editor is named,
//! a broken lock rolls back, and read-only edits are never sent (job 225,
//! slice 225b).
#![cfg(any(target_os = "macos", target_os = "windows"))]

use std::fs;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use aegis_auth::http::HyperClient;
use aegis_client::commands::{Command, Edit};
use aegis_client::connection::{PasswordLogin, Public};
use aegis_client::explorer::{ExplorerKey, Folder, Owner};
use aegis_client::hosted::HostedStatus;
use aegis_client::i18n::{Catalog, Language};
use aegis_client::provider::memory_secrets;
use aegis_client::report::doc::{Block, Style};
use aegis_client::report::{ExportKind, ReportOptions};
use aegis_client::review::ReviewAction;
use aegis_client::session::{Session, SessionConfig};
use aegis_client::settings::Appearance;
use aegis_client::signin::{LoginForm, SignInView, Stage};
use aegis_client::state::{Mode, NumbersCheck, ViewModel};
use aegis_client::suggest::suggestion_rows;
use aegis_client::transport::TransportKind;
use aegis_client::view::Selection;
use aegis_client::workspace::Workspace;
use aegis_license::TrustedKeys;
use aegis_model::{
    AssetId, ElementKind, ElementRef, GhostPreview, NodeId, Project, ReviewTarget, TreeId,
};
use aegis_server::accounts::service::{AccountsService, LoginOptions};
use aegis_server::accounts::{AccountBackend, Accounts, AccountsConfig, MemoryAccounts};
use aegis_server::ai_gateway::audit::AiAuditRetention;
use aegis_server::ai_gateway::{
    AiFeature, AiGateway, GatewayKey, PolicyRule, ProjectClassification, ProviderAdapter,
    ProviderInput, prompt,
};
use aegis_server::auth::Principal;
use aegis_server::auth_layer::{AuthLayer, PasswordAuthn};
use aegis_server::config::ServerConfig;
use aegis_server::golden::Version;
use aegis_server::methodologies::Methodologies;
use aegis_server::{AegisService, MemoryStore, Registry, server};
use aegis_workbench::app::{
    ServerPane, ServerSetup, Shell, StartConfig, StatusSnapshot, Workbench, apply_appearance,
    bind_all,
};
use gpui::{App, AppContext as _, Entity, Modifiers, TestAppContext, VisualTestContext};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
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
    server_with(None).await
}

/// The same, with a language model behind `gateway`.
async fn server_with(
    gateway: Option<AiGateway<HyperClient>>,
) -> (String, tokio::sync::oneshot::Sender<()>, JoinHandle<()>) {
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
    let mut service = AegisService::new(Arc::clone(&registry)).with_accounts(Arc::clone(&accounts));
    if let Some(gateway) = gateway {
        service = service.with_ai_gateway(Arc::new(gateway));
    }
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

/// A gateway whose model, on this machine, always gives `answer`.
async fn gateway_saying(answer: serde_json::Value) -> AiGateway<HyperClient> {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let base_url = format!("http://{}", listener.local_addr().expect("addr"));
    tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            let message = serde_json::json!({ "message": { "content": answer.to_string() } });
            let body = serde_json::json!({ "choices": [message] }).to_string();
            let _ = sock.read(&mut vec![0; 64 * 1024]).await;
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = sock.write_all((head + &body).as_bytes()).await;
            let _ = sock.shutdown().await;
        }
    });
    let gate = AiFeature::ALL.into_iter().map(|feature| Version {
        feature: feature.as_str().into(),
        prompt: prompt::version(feature),
        model: "own/tuned".into(),
    });
    let gateway = AiGateway::new(
        HyperClient::new(),
        GatewayKey::generate().expect("key"),
        AiAuditRetention::default(),
    )
    .with_golden_gate(gate.collect());
    let admin = Principal::admin("admin");
    gateway.set_enabled(&admin, true).expect("on");
    let provider = ProviderInput {
        id: "own".into(),
        adapter: ProviderAdapter::OpenAiCompatible,
        base_url,
        model: "tuned".into(),
        data_leaves_company: false,
        model_license: "Apache-2.0".into(),
        api_key: "unused".into(),
    };
    gateway.set_provider(&admin, &provider).expect("provider");
    for feature in AiFeature::ALL {
        let rule = PolicyRule {
            enabled: true,
            provider_id: "own".into(),
            allow_external_data: false,
        };
        gateway
            .set_policy(&admin, feature, ProjectClassification::Restricted, rule)
            .expect("policy");
    }
    gateway
}

/// A second session, logged in as `bob`, outside any window.
fn bob_session(rt: &Runtime, url: &str) -> Session {
    let token = rt.block_on(async {
        let public = Public::connect(url, TransportKind::Grpc)
            .await
            .expect("connect");
        public
            .log_in("bob", "another long password", "test")
            .await
            .expect("bob logs in")
            .token
    });
    let login = PasswordLogin::new();
    login.set(url, Some(token)).expect("token");
    let _g = rt.enter();
    let (session, _task) = Session::start(url, Arc::new(login), SessionConfig::new("bob"));
    session
}

/// Waits up to 10 s for `ready` on the session's view.
fn wait(session: &Session, what: &str, ready: impl Fn(&ViewModel) -> bool) -> Arc<ViewModel> {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let vm = session.view();
        if ready(&vm) {
            return vm;
        }
        assert!(Instant::now() < deadline, "timed out waiting for: {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Opens project `id` in `session` and waits for its download.
fn open_in(session: &Session, id: &str) -> Arc<ViewModel> {
    wait(session, "bob online", |vm| !vm.projects.is_empty());
    session
        .send(Command::OpenProject { id: id.to_owned() })
        .expect("open");
    wait(session, "bob's download", |vm| {
        vm.project.as_ref().is_some_and(|p| p.entry.id == id)
    })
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
    let dir = std::env::temp_dir().join(format!("aegis-hosted-edit-{name}-{}", std::process::id()));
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
            if Instant::now() >= deadline {
                // The status note says why an export or edit did not land;
                // the sign-in view alone hid it on the first macOS CI run.
                let note = self.workbench().map(|wb| {
                    let notices = self.session().view().notices.clone();
                    let note = self
                        .cx
                        .update(|_, cx| wb.read(cx).note().map(str::to_owned));
                    (note, notices)
                });
                panic!(
                    "timed out waiting for: {what}; last view: {:?}; workbench note and session notices: {note:?}",
                    self.view()
                );
            }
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

#[gpui::test]
fn an_edit_reaches_the_server_and_undo_and_reopen_agree(cx: &mut TestAppContext) {
    let rt = runtime();
    let (url, stop, _task) = rt.block_on(password_server());
    let catalog = Catalog::load(Language::En);
    let mut w = open(cx, &rt, "edit");
    w.admin(&url);
    let id = w.create("Gateway");
    let shell = w.shell.clone();
    w.cx.update(|_, cx| assert!(shell.read(cx).app_settings().is_none()));
    w.run("project-management");
    w.cx.update(|_, cx| {
        let settings = shell
            .read(cx)
            .app_settings()
            .expect("project management window");
        assert_eq!(
            settings.read(cx).category(),
            aegis_client::app_settings::Category::Project
        );
        assert!(!settings.read(cx).can_rename());
    });
    w.begin_edit();

    assert!(w.apply(&add_asset("Hosted Asset")));
    assert!(
        w.shows("Hosted Asset"),
        "the replica shows the edit at once"
    );
    let session = w.session();
    w.until("saved and checked", |w| {
        w.status().saved()
            && session
                .view()
                .project
                .as_ref()
                .is_some_and(|p| p.numbers == NumbersCheck::Checked)
    });
    let vm = session.view();
    let p = vm.project.as_ref().expect("project");
    assert_eq!(p.numbers, NumbersCheck::Checked);
    assert_eq!(p.risks_verified_seq, Some(p.confirmed_seq));
    let location = w.wb(|w, cx| w.status_snapshot(cx).location);
    assert!(location.contains("Saved on"), "{location}");
    // The bottom panel shows a server project as saved there, not as a sample.
    let changes = w.wb(|w, cx| w.bottom_panel().read(cx).changes().clone());
    assert_eq!(changes.state_id(), "dock-state-server");
    assert_eq!(
        changes.server.as_deref(),
        Some(changes.location(&catalog).as_str())
    );
    assert_eq!(changes.current_seq, changes.saved_seq);

    let bob = bob_session(&rt, &url);
    let bvm = open_in(&bob, &id);
    let bp = bvm.project.as_ref().expect("bob's project");
    assert!(has(&bp.current.project, "Hosted Asset"));
    let fresh = Workspace::new(bp.current.project.clone(), bp.current.confirmed_seq);
    let expected =
        StatusSnapshot::build(&fresh, &catalog, None, false, None, None, None, None, &[])
            .risk_pills;
    let shown = w.wb(|w, cx| w.status_snapshot(cx).risk_pills);
    assert_eq!(shown, expected);

    w.run("undo");
    w.until("undo saved", |w| {
        w.status().saved() && !w.shows("Hosted Asset")
    });
    let confirmed = w.status().confirmed_seq;
    w.back_to_start();
    w.reopen(&id);
    assert!(!w.shows("Hosted Asset"), "the undo reached the server");
    assert_eq!(w.status().confirmed_seq, confirmed);

    let _ = bob.send(Command::Shutdown);
    let _ = stop.send(());
}

fn click_tree_control(w: &mut Window<'_>, selector: &str) {
    w.cx.update(|window, cx| window.draw(cx).clear(cx));
    let bounds =
        w.cx.debug_bounds(selector.to_owned().leak())
            .unwrap_or_else(|| panic!("missing {selector}"));
    w.cx.simulate_click(bounds.center(), Modifiers::default());
    w.cx.run_until_parked();
}

fn has_tree_node(project: &Project, tree: TreeId, node: NodeId) -> bool {
    project
        .attack_tree_idx(&tree)
        .and_then(|idx| project.attack_tree(idx))
        .is_some_and(|tree| tree.idx_of(&node).is_some())
}

/// The tables of threats and damage scenarios ask the company's model.
#[gpui::test]
fn a_missed_threat_is_shown_with_its_reason_and_accepted(cx: &mut TestAppContext) {
    let rt = runtime();
    let (url, stop, _task) = rt.block_on(async {
        let answer = serde_json::json!({ "threats": [{
            "key": "Telematics control unit / tampering",
            "name": "Command changed on the way",
            "story": "A thief changes the command between the server and the car.",
            "damage": "new",
            "why": "The unit does not check who sent it.",
        }] });
        server_with(Some(gateway_saying(answer).await)).await
    });
    let mut w = open(cx, &rt, "missed-threats");
    w.admin(&url);
    w.create("Missed threats");
    w.begin_edit();
    w.run("add-sample");
    w.until("sample saved", |w| {
        w.status().saved()
            && w.wb(|w, _| w.workspace().project().threat_scenarios().next().is_some())
    });
    let wb = w.workbench().expect("workbench");
    let threats = ExplorerKey::Folder(Owner::Project, Folder::Threats);
    w.cx.update(|window, cx| wb.update(cx, |w, cx| w.open(threats, window, cx)));
    w.cx.run_until_parked();
    click_tree_control(&mut w, "table-suggest-missed");
    w.until("idea mirrored", |w| {
        w.wb(|w, _| w.workspace().suggestions().is_some())
    });
    let row = w.wb(|w, _| suggestion_rows(w.workspace(), &Catalog::load(Language::En)).remove(0));
    assert_eq!(row.label, "Command changed on the way");
    assert_eq!(
        row.detail,
        "Telematics control unit / Tampering · A thief changes the command between the server and the car."
    );
    assert_eq!(row.reason, "The unit does not check who sent it.");

    let before = w.status().confirmed_seq;
    click_tree_control(&mut w, &format!("tree-suggestion-accept-{}", row.id));
    w.until("threat saved", |w| {
        let status = w.status();
        status.saved()
            && status.confirmed_seq > before
            && w.wb(|w, _| {
                let ws = w.workspace();
                let mut threats = ws.project().threat_scenarios();
                ws.suggestions().is_none()
                    && threats.any(|(_, _, t)| t.name() == "Command changed on the way")
            })
    });
    let _ = stop.send(());
}

/// A damage scenario the analyst wrote gets a reason: it is shown with what it
/// explains and goes into its rationale.
#[gpui::test]
fn a_reason_for_an_existing_damage_scenario_is_accepted(cx: &mut TestAppContext) {
    let rt = runtime();
    let why = "The car reports a wrong state, so the owner leaves it open.";
    let (url, stop, _task) = rt.block_on(async {
        let damage = "Unauthorized remote command reaches the vehicle";
        let answer = serde_json::json!({ "reasons": [{ "key": damage, "why": why }] });
        server_with(Some(gateway_saying(answer).await)).await
    });
    let mut w = open(cx, &rt, "reasons");
    w.admin(&url);
    w.create("Reasons");
    w.begin_edit();
    w.run("add-sample");
    w.until("sample saved", |w| {
        w.status().saved()
            && w.wb(|w, _| w.workspace().project().damage_scenarios().next().is_some())
    });
    let wb = w.workbench().expect("workbench");
    let damages = ExplorerKey::Folder(Owner::Project, Folder::Damage);
    w.cx.update(|window, cx| wb.update(cx, |w, cx| w.open(damages, window, cx)));
    w.cx.run_until_parked();
    click_tree_control(&mut w, "table-suggest-reasons");
    w.until("reason mirrored", |w| {
        w.wb(|w, _| w.workspace().suggestions().is_some())
    });
    let row = w.wb(|w, _| suggestion_rows(w.workspace(), &Catalog::load(Language::En)).remove(0));
    assert_eq!(row.reason, why);
    click_tree_control(&mut w, &format!("tree-suggestion-accept-{}", row.id));
    w.until("reason saved", |w| {
        w.status().saved()
            && w.wb(|w, _| {
                let ws = w.workspace();
                let mut damages = ws.project().damage_scenarios();
                ws.suggestions().is_none() && damages.any(|(_, _, d)| d.impact_rationale() == why)
            })
    });
    let _ = stop.send(());
}

#[gpui::test]
fn hosted_tree_review(cx: &mut TestAppContext) {
    let rt = runtime();
    let (url, stop, _task) = rt.block_on(password_server());
    let mut w = open(cx, &rt, "tree-review");
    w.admin(&url);
    let project = w.create("Tree review");
    w.begin_edit();
    w.run("add-sample");
    w.until("sample saved", |w| {
        w.status().saved() && w.wb(|w, _| w.workspace().project().attack_trees().next().is_some())
    });
    // This server has no model, so the tables offer none.
    let wb = w.workbench().expect("workbench");
    let threats = ExplorerKey::Folder(Owner::Project, Folder::Threats);
    w.cx.update(|window, cx| wb.update(cx, |w, cx| w.open(threats, window, cx)));
    w.cx.run_until_parked();
    w.cx.update(|window, cx| window.draw(cx).clear(cx));
    assert!(w.cx.debug_bounds("table-suggest-missed").is_none());
    let session = w.session();
    let before = session.view();
    let before = before.project.as_ref().expect("project");
    let tree = before
        .current
        .project
        .attack_trees()
        .next()
        .expect("sample tree")
        .1;
    let digest = before.current.project.snapshot_digest().expect("digest");
    let wb = w.workbench().expect("workbench");
    w.cx.update(|window, cx| {
        wb.update(cx, |w, cx| w.open_target(Selection::Tree(tree), window, cx));
    });
    w.cx.run_until_parked();

    let ws_seq = w.wb(|w, _| w.workspace().confirmed_seq());
    click_tree_control(&mut w, "tree-suggest-steps");
    w.until("previews mirrored", |w| {
        w.wb(|w, _| w.workspace().suggestions().is_some())
    });
    assert_eq!(
        session
            .view()
            .project
            .as_ref()
            .expect("project")
            .current_rev,
        before.current_rev
    );
    let (branch, rows) = w.wb(|w, _| {
        let ws = w.workspace();
        assert_eq!(ws.confirmed_seq(), ws_seq);
        assert_eq!(ws.project().snapshot_digest().expect("digest"), digest);
        let branch = ws.suggestions().expect("pending proposals");
        let rows: Vec<_> = branch
            .items()
            .iter()
            .map(|item| {
                let GhostPreview::TreeNode {
                    tree: target, id, ..
                } = item.preview()
                else {
                    panic!("expected tree proposal");
                };
                assert_eq!(*target, tree);
                (item.id(), *id)
            })
            .collect();
        (branch.id(), rows)
    });
    assert!(rows.len() >= 2);
    let (rejected, rejected_node) = rows[0];
    click_tree_control(&mut w, &format!("tree-suggestion-reject-{rejected}"));
    w.until("rejection mirrored", |w| {
        w.wb(|w, _| {
            w.workspace()
                .suggestions()
                .is_some_and(|b| b.len() == rows.len() - 1 && b.get(rejected).is_none())
        })
    });
    assert_eq!(
        session
            .view()
            .project
            .as_ref()
            .expect("project")
            .current_rev,
        before.current_rev
    );
    w.wb(|w, _| {
        assert_eq!(
            w.workspace().project().snapshot_digest().expect("digest"),
            digest
        )
    });

    click_tree_control(&mut w, &format!("tree-suggestion-accept-all-{branch}"));
    w.until("accepted nodes saved", |w| {
        let status = w.status();
        status.saved()
            && status.confirmed_seq > before.confirmed_seq
            && w.wb(|w, _| {
                w.workspace().suggestions().is_none()
                    && rows[1..]
                        .iter()
                        .all(|&(_, node)| has_tree_node(w.workspace().project(), tree, node))
            })
    });
    let bob = bob_session(&rt, &url);
    let view = open_in(&bob, &project);
    let saved = &view
        .project
        .as_ref()
        .expect("bob's project")
        .current
        .project;
    assert!(!has_tree_node(saved, tree, rejected_node));
    assert!(
        rows[1..]
            .iter()
            .all(|&(_, node)| has_tree_node(saved, tree, node))
    );

    let accepted_seq = w.status().confirmed_seq;
    w.run("undo");
    w.until("undo saved", |w| {
        let status = w.status();
        status.saved() && status.confirmed_seq > accepted_seq
    });
    w.back_to_start();
    w.reopen(&project);
    w.wb(|w, _| {
        let project = w.workspace().project();
        assert!(
            rows.iter()
                .all(|&(_, node)| !has_tree_node(project, tree, node))
        );
        assert!(w.workspace().suggestions().is_none());
    });
    let _ = bob.send(Command::Shutdown);
    let _ = stop.send(());
}

#[gpui::test]
fn a_second_editor_is_named_and_reload_shows_their_change(cx: &mut TestAppContext) {
    let rt = runtime();
    let (url, stop, _task) = rt.block_on(password_server());
    let mut w = open(cx, &rt, "second");
    w.admin(&url);
    let id = w.create("Gateway");
    w.back_to_start();

    let bob = bob_session(&rt, &url);
    open_in(&bob, &id);
    bob.send(Command::BeginEdit).expect("bob begins");
    let bvm = wait(&bob, "bob editing", |vm| {
        vm.project
            .as_ref()
            .is_some_and(|p| p.mode == Mode::Editing && p.lock_holder.is_some())
    });
    let holder = bvm
        .project
        .as_ref()
        .and_then(|p| p.lock_holder.clone())
        .expect("holder");
    assert!(!holder.is_empty());

    w.reopen(&id);
    let reason = w.read_only().expect("read-only");
    assert!(reason.contains(&holder), "{reason} names {holder}");
    w.run("begin-edit");
    w.until("refusal shown", |w| w.note().is_some_and(|n| !n.is_empty()));
    assert!(w.read_only().is_some(), "still read-only");

    bob.send(Command::Edit(add_asset("Bob Asset")))
        .expect("bob edits");
    bob.send(Command::EndEdit).expect("bob ends");
    wait(&bob, "bob saved", |vm| {
        vm.project.as_ref().is_some_and(|p| {
            HostedStatus::of(p).saved()
                && p.mode == Mode::ReadOnly
                && has(&p.current.project, "Bob Asset")
        })
    });
    w.run("reload-project");
    w.until("bob's asset shown", |w| w.shows("Bob Asset"));

    let _ = bob.send(Command::Shutdown);
    let _ = stop.send(());
}

#[gpui::test]
fn a_broken_lock_rolls_the_edit_back_and_goes_read_only(cx: &mut TestAppContext) {
    let rt = runtime();
    let (url, stop, _task) = rt.block_on(password_server());
    let mut w = open(cx, &rt, "broken");
    w.admin(&url);
    let id = w.create("Gateway");
    w.begin_edit();

    let bob = bob_session(&rt, &url);
    open_in(&bob, &id);
    bob.send(Command::BreakLock).expect("break");
    let done = wait(&bob, "lock broken", |vm| vm.admin_text.is_some());
    assert_eq!(
        done.admin_text.as_deref(),
        Some("Break the edit lock: done.")
    );

    w.apply(&add_asset("Lost Asset"));
    w.until("read-only again", |w| {
        w.read_only().is_some() && !w.shows("Lost Asset")
    });
    assert!(!w.shows("Lost Asset"));
    assert!(!w.status().can_undo);
    let note = w.note().unwrap_or_default();
    assert!(note.contains("edit lock"), "{note}");

    let _ = bob.send(Command::Shutdown);
    let _ = stop.send(());
}

#[gpui::test]
fn summary_tab_shows_and_updates_hosted_open_review_notes(cx: &mut TestAppContext) {
    let rt = runtime();
    let (url, stop, _task) = rt.block_on(password_server());
    let mut w = open(cx, &rt, "summary-reviews");
    w.admin(&url);
    w.create("Gateway");
    w.run("show-summary");

    let review_block = |w: &mut Window<'_>| {
        w.wb(|w, cx| {
            w.summary_tab()
                .expect("Summary open")
                .read(cx)
                .blocks()
                .windows(2)
                .find(|pair| matches!(&pair[0], Block::Heading(3, title) if title == "Open review notes"))
                .map(|pair| pair[1].clone())
        })
    };
    let empty = |w: &mut Window<'_>| {
        matches!(
            review_block(w),
            Some(Block::Paragraph(text, Style::Muted)) if text == "No open review threads."
        )
    };
    let has_note = |w: &mut Window<'_>, note: &str| matches!(review_block(w), Some(Block::Table { rows, .. }) if rows.iter().flatten().any(|cell| cell == note));
    w.until("empty review snapshot", empty);

    let wb = w.workbench().expect("workbench");
    let open_note = "Check power feed";
    let resolved_note = "Check firmware";
    for text in [open_note, resolved_note] {
        wb.update(w.cx, |w, cx| {
            w.append_review(
                ReviewAction::Start {
                    target: ReviewTarget::Element(ElementRef::Project),
                    text: text.into(),
                },
                cx,
            )
            .expect("submit review");
        });
        w.until(text, |w| {
            has_note(w, text) && w.wb(|w, _| w.can_add_review())
        });
    }

    let resolve = |w: &mut Window<'_>, text: &str| {
        wb.update(w.cx, |w, cx| {
            let thread_id = w
                .review_threads()
                .expect("hosted review threads")
                .iter()
                .filter_map(|thread| thread.notes.first())
                .find(|note| note.text == text)
                .expect("review note")
                .thread_id
                .clone();
            w.append_review(ReviewAction::Resolve { thread_id }, cx)
                .expect("resolve review");
        });
    };
    resolve(&mut w, resolved_note);
    w.until("only the open thread", |w| {
        has_note(w, open_note) && !has_note(w, resolved_note) && w.wb(|w, _| w.can_add_review())
    });
    resolve(&mut w, open_note);
    w.until("no open review threads", empty);

    let _ = stop.send(());
}

#[gpui::test]
fn read_only_edits_are_refused_without_sending(cx: &mut TestAppContext) {
    let rt = runtime();
    let (url, stop, _task) = rt.block_on(password_server());
    let mut w = open(cx, &rt, "refused");
    w.admin(&url);
    w.create("Gateway");
    let session = w.session();
    let handled = session.view().handled;

    assert!(!w.apply(&add_asset("Refused Asset")));
    let reason = w.read_only().expect("read-only");
    assert_eq!(w.note(), Some(reason));
    assert!(!w.shows("Refused Asset"));
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(session.view().handled, handled, "nothing was sent");

    let _ = stop.send(());
}

/// A warning the session showed before a command, which the window has
/// not picked up yet, is not that command's answer.
#[gpui::test]
fn an_earlier_warning_is_not_the_next_commands_answer(cx: &mut TestAppContext) {
    let rt = runtime();
    let (url, stop, _task) = rt.block_on(password_server());
    let mut w = open(cx, &rt, "earlier-warning");
    w.admin(&url);
    let project_id = w.create("Gateway");
    w.begin_edit();
    let session = w.session();
    let seq = session
        .view()
        .project
        .as_ref()
        .expect("project")
        .confirmed_seq;
    let dir = scratch("earlier-warning-out");
    let after = session
        .send_and_wait(
            Command::ExportEvidence {
                kind: ExportKind::RiskRegister,
                path: dir.join("stale.csv"),
                profile: Box::default(),
                project_id,
                confirmed_seq: seq + 1,
            },
            Duration::from_secs(5),
        )
        .expect("stale export handled");
    assert!(
        after
            .notices
            .iter()
            .any(|n| n.text.contains("revision changed"))
    );

    assert!(w.apply(&add_asset("After the warning")), "{:?}", w.note());
    assert!(w.shows("After the warning"));
    assert_eq!(
        w.note(),
        None,
        "the earlier warning is not the edit's answer"
    );
    let _ = fs::remove_dir_all(&dir);
    let _ = stop.send(());
}

#[gpui::test]
fn exporting_a_server_project_is_recorded_on_the_server(cx: &mut TestAppContext) {
    let rt = runtime();
    let (url, stop, _task) = rt.block_on(password_server());
    let mut w = open(cx, &rt, "export");
    w.admin(&url);
    let project_id = w.create("Gateway");
    let wb = w.workbench().expect("workbench");
    let dir = scratch("export-out");
    fs::create_dir_all(&dir).expect("folder");
    let path = dir.join("register.csv");
    let opts = ReportOptions::default();

    // The local writer refuses, so nothing leaves without a record.
    let refused = w.cx.update(|_, cx| {
        wb.read(cx)
            .export_report_to_path(ExportKind::RiskRegister, &opts, &path)
    });
    assert!(refused.is_err());
    assert!(!path.exists());

    let session = w.session();
    let seq = session
        .view()
        .project
        .as_ref()
        .expect("project")
        .confirmed_seq;
    let stale = dir.join("stale.csv");
    let after_stale = session
        .send_and_wait(
            Command::ExportEvidence {
                kind: ExportKind::RiskRegister,
                path: stale.clone(),
                profile: Box::default(),
                project_id,
                confirmed_seq: seq + 1,
            },
            Duration::from_secs(5),
        )
        .expect("stale export handled");
    assert!(
        after_stale
            .notices
            .iter()
            .any(|n| n.text.contains("revision changed"))
    );
    assert!(!stale.exists());

    w.cx.update(|_, cx| {
        wb.update(cx, |w, cx| {
            w.export_hosted(ExportKind::RiskRegister, opts, path.clone(), cx);
        });
    });
    w.until("exported", |w| {
        w.note().is_some_and(|n| n.starts_with("Exported "))
    });
    let evidence = fs::read_to_string(&path).expect("evidence file");
    assert!(evidence.contains("Confirmed server sequence"));
    assert!(evidence.contains(&format!("\"\"{seq}\"\"")));
    let recorded = |vm: &ViewModel| {
        vm.events
            .iter()
            .any(|e| format!("{e:?}").contains("csv-risk-register"))
    };
    let deadline = Instant::now() + Duration::from_secs(10);
    while !recorded(&session.view()) {
        assert!(
            Instant::now() < deadline,
            "the export is not in the event log"
        );
        let _ = session.send(Command::LoadEvents);
        w.pump();
        std::thread::sleep(Duration::from_millis(20));
    }
    let _ = stop.send(());
}

#[gpui::test]
fn an_excel_import_reaches_the_server_as_one_undo_step(cx: &mut TestAppContext) {
    let rt = runtime();
    let (url, stop, _task) = rt.block_on(password_server());
    let bytes =
        aegis_client::report::report_workbook_xlsx(&aegis_workbench::sample::workbench_sample());
    let threats = |w: &Workbench| w.workspace().project().threat_scenario_count();
    let mut w = open(cx, &rt, "excel-import");
    w.admin(&url);
    let id = w.create("Import");

    let wb = w.workbench().expect("workbench");
    let opened = wb.update_in(w.cx, |w, window, cx| {
        w.open_excel_import("tara.xlsx", bytes.clone(), window, cx)
    });
    assert!(opened);
    let reason = w.read_only().expect("read-only before editing");
    let applied = wb.update_in(w.cx, |w, window, cx| w.apply_excel_import(window, cx));
    w.cx.run_until_parked();
    assert!(!applied);
    assert_eq!(w.note(), Some(reason));
    assert_eq!(w.wb(|w, _| threats(w)), 0);

    w.begin_edit();
    let wb = w.workbench().expect("workbench");
    let opened = wb.update_in(w.cx, |w, window, cx| {
        w.open_excel_import("tara.xlsx", bytes.clone(), window, cx)
    });
    assert!(opened);
    let t = w.wb(|w, cx| {
        w.excel_import_tab()
            .expect("excel import tab")
            .read(cx)
            .screen()
            .preview()
            .expect("preview")
            .threats_to_add
    });
    assert!(t > 0);
    let applied = wb.update_in(w.cx, |w, window, cx| w.apply_excel_import(window, cx));
    w.cx.run_until_parked();
    assert!(applied);
    w.until("import saved", |w| {
        w.status().saved() && w.wb(|w, _| threats(w)) == t
    });

    let bob = bob_session(&rt, &url);
    let bvm = open_in(&bob, &id);
    let bp = bvm.project.as_ref().expect("bob's project");
    assert_eq!(bp.current.project.threat_scenario_count(), t);

    w.run("undo");
    w.until("undo saved", |w| {
        w.status().saved() && w.wb(|w, _| threats(w)) == 0
    });
    w.back_to_start();
    w.reopen(&id);
    assert_eq!(w.wb(|w, _| threats(w)), 0, "one undo removed the import");

    let _ = bob.send(Command::Shutdown);
    let _ = stop.send(());
}

#[gpui::test]
fn glossary_documents_follows_lease_and_reaches_second_session(cx: &mut TestAppContext) {
    use aegis_client::commands::ProjectListField;
    use aegis_client::pages::{ProjectListKind, project_list_rows};

    let rt = runtime();
    let (url, stop, _task) = rt.block_on(password_server());
    let mut w = open(cx, &rt, "glossary-hosted");
    w.admin(&url);
    let id = w.create("Gateway");

    // Open the real tab before taking the edit lease.
    w.run("show-glossary-documents");
    let tab = w
        .wb(|w, _| w.glossary_documents_tab().cloned())
        .expect("glossary and documents tab");
    assert!(w.cx.read_entity(&tab, |t, _| t.read_only()));

    // Attempted mutation before taking the lease is refused without sending.
    let session = w.session();
    let handled = session.view().handled;
    let reason = w.read_only().expect("read-only before lease");
    assert!(!tab.update_in(w.cx, |t, window, cx| t.begin_add(window, cx)));
    assert_eq!(w.note(), Some(reason));
    assert_eq!(session.view().handled, handled);

    // Take the lease with the tab still open; permission refreshes in place.
    w.begin_edit();
    assert!(!w.cx.read_entity(&tab, |t, _| t.read_only()));

    // Submit a glossary row and description through the tab's shared handlers.
    assert!(tab.update_in(w.cx, |t, window, cx| t.begin_add(window, cx)));
    tab.update_in(w.cx, |t, window, cx| t.set_draft_text("HSM", window, cx));
    assert!(tab.update(w.cx, |t, cx| t.apply_draft(cx)));
    let term_id = w.cx.read_entity(&tab, |t, _| {
        assert_eq!(t.active_rows().len(), 1);
        t.active_rows()[0].0
    });
    assert!(tab.update_in(w.cx, |t, window, cx| {
        t.begin_edit(term_id, ProjectListField::Description, window, cx)
    }));
    tab.update_in(w.cx, |t, window, cx| {
        t.set_draft_text("Hardware security module", window, cx)
    });
    assert!(tab.update(w.cx, |t, cx| t.apply_draft(cx)));

    // Switch to Related documents and submit a document row and link.
    tab.update(w.cx, |t, cx| t.set_active(ProjectListKind::Documents, cx));
    assert!(tab.update_in(w.cx, |t, window, cx| t.begin_add(window, cx)));
    tab.update_in(w.cx, |t, window, cx| {
        t.set_draft_text("UN R155", window, cx)
    });
    assert!(tab.update(w.cx, |t, cx| t.apply_draft(cx)));
    let doc_id = w.cx.read_entity(&tab, |t, _| {
        assert_eq!(t.active_rows().len(), 1);
        t.active_rows()[0].0
    });
    assert!(tab.update_in(w.cx, |t, window, cx| {
        t.begin_edit(doc_id, ProjectListField::Link, window, cx)
    }));
    tab.update_in(w.cx, |t, window, cx| {
        t.set_draft_text("https://unece.org/r155", window, cx)
    });
    assert!(tab.update(w.cx, |t, cx| t.apply_draft(cx)));

    w.until("glossary and documents saved", |w| w.status().saved());

    // Confirm both rows and edited fields through a second independent session.
    let bob = bob_session(&rt, &url);
    let bvm = open_in(&bob, &id);
    let bp = bvm.project.as_ref().expect("bob's project");
    let bob_ws = Workspace::new(bp.current.project.clone(), bp.current.confirmed_seq);
    let glossary = project_list_rows(&bob_ws, ProjectListKind::Glossary);
    assert_eq!(glossary.len(), 1);
    assert_eq!(glossary[0].0, term_id);
    assert_eq!(glossary[0].1[0], "HSM");
    assert_eq!(glossary[0].1[1], "Hardware security module");
    let documents = project_list_rows(&bob_ws, ProjectListKind::Documents);
    assert_eq!(documents.len(), 1);
    assert_eq!(documents[0].0, doc_id);
    assert_eq!(documents[0].1[0], "UN R155");
    assert_eq!(documents[0].1[3], "https://unece.org/r155");

    // Opening an unapplied draft and releasing the lease makes the open tab
    // read-only, discards the draft, and refuses new mutations.
    assert!(tab.update_in(w.cx, |t, window, cx| t.begin_add(window, cx)));
    tab.update_in(w.cx, |t, window, cx| {
        t.set_draft_text("Unapplied", window, cx)
    });
    assert!(w.cx.read_entity(&tab, |t, _| t.has_draft()));
    w.run("end-edit");
    w.until("read-only after lease release", |w| w.read_only().is_some());
    assert!(w.cx.read_entity(&tab, |t, _| t.read_only()));
    assert!(!w.cx.read_entity(&tab, |t, _| t.has_draft()));
    let after_release = session.view().handled;
    let locked_reason = w.read_only().expect("read-only reason after release");
    assert!(!tab.update_in(w.cx, |t, window, cx| t.begin_add(window, cx)));
    assert_eq!(w.note(), Some(locked_reason));
    assert_eq!(session.view().handled, after_release);

    let _ = bob.send(Command::Shutdown);
    let _ = stop.send(());
}

#[gpui::test]
fn a_findings_import_reaches_the_server_as_one_undo_step(cx: &mut TestAppContext) {
    let rt = runtime();
    let (url, stop, _task) = rt.block_on(password_server());
    let report = b"ID,Title,Status\nF-1,Old command works,Open\nF-2,Debug port open,Fixed\n";
    let records = |p: &Project| p.elements(ElementKind::Verification).count();
    let mut w = open(cx, &rt, "findings-import");
    w.admin(&url);
    let id = w.create("Findings");

    w.begin_edit();
    let wb = w.workbench().expect("workbench");
    let applied = wb.update_in(w.cx, |w, window, cx| {
        w.open_findings("report.csv", report, window, cx) && w.apply_findings(window, cx)
    });
    w.cx.run_until_parked();
    assert!(applied);
    w.until("import saved", |w| {
        w.status().saved() && w.wb(|w, _| records(w.workspace().project())) == 2
    });

    let bob = bob_session(&rt, &url);
    let bvm = open_in(&bob, &id);
    let bp = bvm.project.as_ref().expect("bob's project");
    assert_eq!(records(&bp.current.project), 2);

    w.run("undo");
    w.until("undo saved", |w| {
        w.status().saved() && w.wb(|w, _| records(w.workspace().project())) == 0
    });

    let _ = bob.send(Command::Shutdown);
    let _ = stop.send(());
}
