//! Company library behavior through the hosted Workbench and tree drawer.
#![cfg(any(target_os = "macos", target_os = "windows"))]

use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use aegis_client::commands::Command;
use aegis_client::connection::DevLogin;
use aegis_client::folder::WorkspaceFolder;
use aegis_client::i18n::{Catalog, Language};
use aegis_client::session::{Session, SessionConfig};
use aegis_client::settings::Appearance;
use aegis_client::state::{CompanyLibraryLoad, ConnectionView, Mode, SyncView};
use aegis_client::view::Selection;
use aegis_model::library::Facet;
use aegis_model::{NodeId, Project, TreeId};
use aegis_server::auth_layer::{AuthLayer, DevAuthn};
use aegis_server::config::ServerConfig;
use aegis_server::methodologies::Methodologies;
use aegis_server::pb::CompanyLibraryState as State;
use aegis_server::{AegisService, MemoryStore, Registry, server};
use aegis_workbench::app::{Workbench, apply_appearance, bind_all};
use gpui::{Entity, TestAppContext, VisualTestContext};
use tokio::net::TcpListener;
use tokio_stream::wrappers::TcpListenerStream;

fn until(mut ready: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !ready() {
        assert!(
            Instant::now() < deadline,
            "company library state did not arrive"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn pump(
    wb: &Entity<Workbench>,
    cx: &mut VisualTestContext,
    mut ready: impl FnMut(&mut VisualTestContext) -> bool,
) {
    fn show(wb: &Entity<Workbench>, cx: &mut VisualTestContext) {
        wb.update_in(cx, |w, window, cx| w.pump_hosted(window, cx));
        cx.run_until_parked();
    }
    until(|| {
        show(wb, cx);
        ready(cx)
    });
    // `ready` may have asked a session that is ahead of the window.
    show(wb, cx);
}

fn gate(project: &Project) -> (TreeId, NodeId) {
    let (_, id, tree) = project
        .attack_trees()
        .find(|(_, _, tree)| {
            tree.get(tree.root())
                .is_some_and(|node| node.gate_kind().is_some())
        })
        .expect("sample gate");
    (id, tree.id_of(tree.root()).expect("root"))
}

#[gpui::test]
fn company_drawer_reviews_saves_and_copies_with_confirmed_offer(cx: &mut TestAppContext) {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("runtime");
    let (session, actor, stop, task) = rt.block_on(async {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let url = format!("http://{}", listener.local_addr().expect("address"));
        let registry = Arc::new(Registry::new(
            Arc::new(MemoryStore::new()),
            Arc::new(Methodologies::builtin().expect("methodologies")),
            Arc::new(ServerConfig::default()),
        ));
        let service = AegisService::new(registry.clone()).into_server();
        let auth = AuthLayer::new(Arc::new(DevAuthn), &url);
        let (stop, stopped) = tokio::sync::oneshot::channel();
        let task = tokio::spawn(async move {
            server::builder()
                .layer(auth)
                .add_service(service)
                .serve_with_incoming_shutdown(TcpListenerStream::new(listener), async {
                    let _ = stopped.await;
                    registry.shutdown().await;
                })
                .await
                .expect("serve");
        });
        let (session, actor) = Session::start(
            &url,
            Arc::new(DevLogin::new("owner", true)),
            SessionConfig::new("owner"),
        );
        (session, actor, stop, task)
    });
    let send = |command| session.send(command).expect("session queue");
    until(|| matches!(session.view().connection, ConnectionView::Online { .. }));
    send(Command::CreateProject {
        name: "Library trial".into(),
        methodology_key: "iso21434-r155".into(),
    });
    until(|| session.view().project.is_some());
    send(Command::BeginEdit);
    until(|| {
        session
            .view()
            .project
            .as_ref()
            .is_some_and(|p| p.mode == Mode::Editing)
    });
    send(Command::CreateSample);
    until(|| {
        session.view().project.as_ref().is_some_and(|p| {
            p.sync == SyncView::Synced && p.current.project.attack_trees().next().is_some()
        })
    });
    let vm = session.view();
    let project = vm.project.as_ref().expect("project");
    let (tree_id, root) = gate(&project.current.project);
    let catalog = Rc::new(Catalog::load(Language::En));
    cx.update(|cx| {
        gpui_component::init(cx);
        bind_all(cx);
    });
    let folder_path = std::env::temp_dir().join(format!("company-drawer-{}", TreeId::new_v7()));
    drop(WorkspaceFolder::create(&folder_path, &project.current.project).expect("create folder"));
    let (wb, cx) = cx.add_window_view(|window, cx| {
        apply_appearance(Appearance::Light, window, cx);
        Workbench::new(catalog, Appearance::Light, None, window, cx)
    });
    wb.update_in(cx, |w, window, cx| {
        w.open_folder(&folder_path, window, cx)
            .expect("open folder");
        w.open_target(Selection::Tree(tree_id), window, cx);
    });
    cx.run_until_parked();
    let local = cx
        .update(|_, cx| wb.read(cx).active_tree_tab(cx))
        .expect("folder tree");
    local.update(cx, |tree, cx| {
        tree.toggle_library(cx);
        tree.show_company_library(cx);
        assert!(!tree.company_available());
        assert!(tree.library().is_some());
    });
    wb.update_in(cx, |w, window, cx| {
        w.show_hosted(
            session.clone(),
            "Library trial",
            "Test server".into(),
            window,
            cx,
        );
        w.open_target(Selection::Tree(tree_id), window, cx);
        w.pump_hosted(window, cx);
    });
    cx.run_until_parked();
    let tree = cx
        .update(|_, cx| wb.read(cx).active_tree_tab(cx))
        .expect("hosted tree");
    tree.update(cx, |t, cx| {
        assert!(t.company_available());
        t.set_selected(Some(root), cx);
        t.show_company_library(cx);
    });
    pump(&wb, cx, |_| {
        matches!(
            &session.view().project.as_ref().expect("project").company_library.list,
            CompanyLibraryLoad::Ready(rows) if rows.is_empty()
        )
    });
    tree.update_in(cx, |t, window, cx| t.review_company_draft(window, cx));
    let root_input = cx
        .update(|_, cx| tree.read(cx).company_draft_root().cloned())
        .expect("review form");
    root_input.update_in(cx, |input, window, cx| {
        input.set_value("Reusable {{part}}", window, cx)
    });
    tree.update(cx, |t, cx| assert!(!t.submit_company_draft(cx)));
    assert!(
        session
            .view()
            .project
            .as_ref()
            .expect("project")
            .company_library
            .write_result
            .is_none()
    );
    tree.update(cx, |t, cx| {
        t.confirm_company_sharing(true, cx);
        assert!(t.submit_company_draft(cx));
    });
    let row = |state| match &session.view().project.as_ref()?.company_library.list {
        CompanyLibraryLoad::Ready(rows) => rows.iter().find(|r| r.state() == state).cloned(),
        _ => None,
    };
    pump(&wb, cx, |_| row(State::Draft).is_some());
    let id = row(State::Draft).expect("saved draft").item_id;
    tree.update(cx, |t, cx| {
        t.company_pick(id.clone(), cx);
        assert_eq!(
            t.company_transition(),
            None,
            "author has no owner grant yet"
        );
        assert!(t.company_slots().is_none());
    });
    // A project keeps an owner, so somebody else has to be one first.
    send(Command::SetMembership {
        member: "user:lead".into(),
        role: "project_owner".into(),
    });
    until(|| session.view().memberships.len() == 2);
    send(Command::SetMembership {
        member: "user:owner".into(),
        role: "methodology_owner".into(),
    });
    until(|| {
        session
            .view()
            .memberships
            .iter()
            .any(|m| m.role == "methodology_owner")
    });
    tree.update(cx, |t, cx| t.show_company_library(cx));
    pump(&wb, cx, |_| {
        row(State::Draft).is_some_and(|r| r.can_transition)
    });
    tree.update(cx, |t, cx| {
        assert_eq!(t.company_transition(), Some(State::Approved));
        assert!(t.transition_company_item(cx));
    });
    pump(&wb, cx, |cx| {
        cx.update(|_, cx| {
            tree.read(cx)
                .company_suggestions()
                .first()
                .is_some_and(|s| {
                    s.item_id == id
                        && s.matches
                            .contains(&(Facet::Asset, "telematics control unit".into()))
                })
        })
    });
    tree.update(cx, |t, cx| {
        assert_eq!(t.company_transition(), Some(State::Deprecated));
        t.company_pick(id.clone(), cx);
    });
    pump(&wb, cx, |cx| {
        cx.update(|_, cx| tree.read(cx).company_slots().is_some())
    });
    tree.update(cx, |t, cx| {
        assert_eq!(t.company_slots().expect("slots"), ["part"]);
        assert!(!t.insert_company_item(BTreeMap::new(), cx));
        assert!(!t.company_save_offered());
        assert!(t.insert_company_item(BTreeMap::from([("part".into(), "Steering".into())]), cx));
    });
    pump(&wb, cx, |cx| {
        cx.update(|_, cx| tree.read(cx).company_save_offered())
    });
    let current = session.view();
    let p = current.project.as_ref().expect("project");
    let inserted = p
        .current
        .project
        .attack_tree(
            p.current
                .project
                .attack_tree_idx(&tree_id)
                .expect("tree index"),
        )
        .expect("tree");
    assert!(
        inserted
            .iter()
            .any(|(_, _, n)| n.label() == "Reusable Steering")
    );
    tree.update(cx, |t, cx| t.dismiss_company_offer(cx));
    session
        .send_and_wait(Command::LoadCompanyLibrary, Duration::from_secs(5))
        .expect("refresh");
    pump(&wb, cx, |_| {
        row(State::Approved).is_some_and(|r| r.uses == 1)
    });
    cx.update(|_, cx| assert!(!tree.read(cx).company_save_offered()));
    assert!(
        row(State::Draft).is_none(),
        "a confirmed offer did not save a second draft"
    );
    let seq = p.confirmed_seq;
    send(Command::Undo);
    pump(&wb, cx, |_| {
        session
            .view()
            .project
            .as_ref()
            .is_some_and(|p| p.confirmed_seq > seq && p.sync == SyncView::Synced)
    });
    cx.update(|_, cx| {
        let w = wb.read(cx);
        let p = w.workspace().project();
        let restored = p
            .attack_tree(p.attack_tree_idx(&tree_id).expect("tree index"))
            .expect("tree");
        assert!(
            !restored
                .iter()
                .any(|(_, _, n)| n.label() == "Reusable Steering")
        );
    });
    drop(local);
    let _ = std::fs::remove_dir_all(folder_path);
    actor.abort();
    rt.block_on(async {
        let _ = actor.await;
        let _ = stop.send(());
        tokio::time::timeout(Duration::from_secs(10), task)
            .await
            .expect("server stop")
            .expect("server task");
    });
}
