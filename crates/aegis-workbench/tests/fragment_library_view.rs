//! Saving a live shared fragment to the hosted company library from the tree
//! tab, and verifying ordinary trees, cancel, duplicate-submit protection,
//! rating opt-in, and project snapshot immutability (144b).
#![cfg(any(target_os = "macos", target_os = "windows"))]

use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use aegis_client::commands::{Command, Edit};
use aegis_client::connection::DevLogin;
use aegis_client::i18n::{Catalog, Language};
use aegis_client::session::{Session, SessionConfig};
use aegis_client::settings::Appearance;
use aegis_client::state::{CompanyLibraryLoad, ConnectionView, Mode, SyncView};
use aegis_client::view::Selection;
use aegis_model::{Project, TreeId};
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
        assert!(Instant::now() < deadline, "timed out waiting for state");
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

fn saved_bytes(project: &Project) -> Vec<u8> {
    let mut out = Vec::new();
    project.save(&mut out).expect("save");
    out
}

#[gpui::test]
fn save_fragment_to_company_library_preserves_project_and_rejects_ordinary_and_duplicate() {
    let mut app_cx = TestAppContext::single();
    let cx = &mut app_cx;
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

    let send = |cmd| session.send(cmd).expect("send");
    until(|| matches!(session.view().connection, ConnectionView::Online { .. }));
    send(Command::CreateProject {
        name: "Fragment Library Trial".into(),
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

    // Add a live shared fragment.
    let frag_id = TreeId::new_v7();
    send(Command::Edit(Edit::NewFragment {
        id: frag_id,
        root: "Secure Boot Bypass".into(),
    }));
    until(|| {
        session.view().project.as_ref().is_some_and(|p| {
            p.sync == SyncView::Synced && p.current.project.attack_tree_idx(&frag_id).is_some()
        })
    });

    let ordinary_id = session
        .view()
        .project
        .as_ref()
        .expect("project")
        .current
        .project
        .attack_trees()
        .find(|(_, id, _)| *id != frag_id)
        .expect("ordinary tree")
        .1;

    let catalog = Rc::new(Catalog::load(Language::En));
    cx.update(|cx| {
        gpui_component::init(cx);
        bind_all(cx);
    });
    let (wb, cx) = cx.add_window_view(|window, cx| {
        apply_appearance(Appearance::Light, window, cx);
        Workbench::new(catalog, Appearance::Light, None, window, cx)
    });
    wb.update_in(cx, |w, window, cx| {
        w.show_hosted(
            session.clone(),
            "Fragment Library Trial",
            "Test server".into(),
            window,
            cx,
        );
        w.open_target(Selection::Tree(ordinary_id), window, cx);
        w.pump_hosted(window, cx);
    });
    cx.run_until_parked();

    // Ordinary tree must NOT offer Save fragment to library.
    let ord_tab = cx
        .update(|_, cx| wb.read(cx).active_tree_tab(cx))
        .expect("ordinary tab");
    ord_tab.update(cx, |t, cx| {
        assert!(!t.can_save_fragment_to_library());
        t.open_save_fragment_prompt(cx);
        assert!(!t.confirm_save_fragment(cx));
    });

    // Open the fragment tab.
    wb.update_in(cx, |w, window, cx| {
        w.open_target(Selection::Tree(frag_id), window, cx);
        w.pump_hosted(window, cx);
    });
    cx.run_until_parked();
    let frag_tab = cx
        .update(|_, cx| wb.read(cx).active_tree_tab(cx))
        .expect("fragment tab");

    let snap_before = saved_bytes(&session.view().project.as_ref().expect("p").current.project);

    // Cancel clears the prompt without saving.
    frag_tab.update(cx, |t, cx| {
        assert!(t.can_save_fragment_to_library());
        t.open_save_fragment_prompt(cx);
        t.cancel_save_fragment(cx);
        assert!(!t.confirm_save_fragment(cx));
    });
    assert_eq!(
        saved_bytes(&session.view().project.as_ref().expect("p").current.project),
        snap_before
    );

    // Confirm saves one draft; immediate duplicate submit returns false.
    frag_tab.update(cx, |t, cx| {
        t.open_save_fragment_prompt(cx);
        t.set_save_fragment_ratings(true, cx);
        assert!(t.confirm_save_fragment(cx));
        assert!(!t.confirm_save_fragment(cx), "duplicate submit blocked");
    });

    let drafts = || match &session.view().project.as_ref()?.company_library.list {
        CompanyLibraryLoad::Ready(rows) => Some(
            rows.iter()
                .filter(|r| r.state() == State::Draft && r.name == "Secure Boot Bypass")
                .cloned()
                .collect::<Vec<_>>(),
        ),
        _ => None,
    };
    pump(&wb, cx, |_| drafts().is_some_and(|rows| rows.len() == 1));
    assert_eq!(
        drafts().expect("drafts").len(),
        1,
        "exactly one draft persisted"
    );
    assert_eq!(
        saved_bytes(&session.view().project.as_ref().expect("p").current.project),
        snap_before,
        "saving to library must not modify the project"
    );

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
