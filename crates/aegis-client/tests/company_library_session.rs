use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::{Context, Poll};
use std::time::Duration;

use aegis_client::commands::{Command, Edit};
use aegis_client::connection::DevLogin;
use aegis_client::i18n::Language;
use aegis_client::library::{InsertMode, InsertOptions};
use aegis_client::session::{DrainOutcome, Session, SessionConfig};
use aegis_client::state::{CompanyLibraryLoad, ConnectionView, ProjectView, SyncView, ViewModel};
use aegis_model::TreeId;
use aegis_proto::CompanyLibraryState;
use aegis_server::auth_layer::{AuthLayer, DevAuthn};
use aegis_server::config::ServerConfig;
use aegis_server::methodologies::Methodologies;
use aegis_server::{AegisService, MemoryStore, Registry, server};
use serde_json::json;
use tokio::net::TcpListener;
use tokio::sync::{Notify, oneshot};
use tokio_stream::wrappers::TcpListenerStream;
use tower::{Layer, Service};

const TIMEOUT: Duration = Duration::from_secs(8);

#[derive(Clone, Default)]
struct SubmitGate {
    pause: Arc<AtomicBool>,
    started: Arc<Notify>,
    release: Arc<Notify>,
}

#[derive(Clone)]
struct Gated<S>(S, SubmitGate);

impl<S> Layer<S> for SubmitGate {
    type Service = Gated<S>;

    fn layer(&self, inner: S) -> Self::Service {
        Gated(inner, self.clone())
    }
}

impl<S, B> Service<http::Request<B>> for Gated<S>
where
    S: Service<http::Request<B>> + Clone + Send + 'static,
    S::Future: Send + 'static,
    B: Send + 'static,
{
    type Response = S::Response;
    type Error = S::Error;
    type Future = Pin<Box<dyn Future<Output = Result<S::Response, S::Error>> + Send>>;

    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        self.0.poll_ready(cx)
    }

    fn call(&mut self, request: http::Request<B>) -> Self::Future {
        if !request.uri().path().ends_with("/SubmitOps")
            || !self.1.pause.swap(false, Ordering::Relaxed)
        {
            return Box::pin(self.0.call(request));
        }
        let gate = self.1.clone();
        let clone = self.0.clone();
        let mut inner = std::mem::replace(&mut self.0, clone);
        Box::pin(async move {
            gate.started.notify_one();
            gate.release.notified().await;
            inner.call(request).await
        })
    }
}

async fn wait(session: &Session, ready: impl Fn(&ViewModel) -> bool) -> Arc<ViewModel> {
    let mut views = session.subscribe();
    tokio::time::timeout(TIMEOUT, async {
        loop {
            let view = views.borrow_and_update().clone();
            if ready(&view) {
                return view;
            }
            views.changed().await.expect("session running");
        }
    })
    .await
    .expect("expected session view")
}

fn project(view: &ViewModel) -> &ProjectView {
    view.project.as_ref().expect("project open")
}

async fn saved(session: &Session, seq: u64) -> Arc<ViewModel> {
    wait(session, |view| {
        let p = project(view);
        p.confirmed_seq > seq && p.sync == SyncView::Synced
    })
    .await
}

#[tokio::test]
async fn company_lifecycle_and_confirmed_offers_through_hosted_session() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let url = format!("http://{}", listener.local_addr().expect("address"));
    let registry = Arc::new(Registry::new(
        Arc::new(MemoryStore::new()),
        Arc::new(Methodologies::builtin().expect("methodologies")),
        Arc::new(ServerConfig::default()),
    ));
    let gate = SubmitGate::default();
    let service_gate = gate.clone();
    let service = AegisService::new(registry.clone()).into_server();
    let auth = AuthLayer::new(Arc::new(DevAuthn), &url);
    let (stop, stopped) = oneshot::channel::<()>();
    let server = tokio::spawn(async move {
        server::builder()
            .layer(auth)
            .layer(service_gate)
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
    let send = |command| session.send(command).expect("send command");
    wait(&session, |vm| {
        matches!(vm.connection, ConnectionView::Online { .. })
    })
    .await;
    send(Command::CreateProject {
        name: "Company library trial".into(),
        methodology_key: "iso21434-r155".into(),
    });
    wait(&session, |vm| vm.project.is_some()).await;
    // A project keeps an owner, so somebody else has to be one first.
    send(Command::SetMembership {
        member: "user:lead".into(),
        role: "project_owner".into(),
    });
    wait(&session, |vm| vm.memberships.len() == 2).await;
    send(Command::SetMembership {
        member: "user:owner".into(),
        role: "methodology_owner".into(),
    });
    wait(&session, |vm| {
        vm.memberships.iter().any(|m| m.role == "methodology_owner")
    })
    .await;
    send(Command::LoadCompanyLibrary);
    wait(&session, |vm| {
        matches!(&project(vm).company_library.list, CompanyLibraryLoad::Ready(rows) if rows.is_empty())
    }).await;

    let draft = |confirm_internal_sharing| {
        Command::SaveCompanyLibraryDraft {
        item: Box::new(serde_json::from_value(json!({
            "id": "draft",
            "kind": "template",
            "name": "Reusable review",
            "tree": {
                "label": "Review {{part}}", "gate": "or",
                "children": [{"label": "One"}, {"label": "Two"}, {"label": "Three"}, {"label": "Four"}]
            }
        })).expect("template")),
        sources: "Internal design notes".into(),
        confirm_internal_sharing,
    }
    };
    send(draft(false));
    wait(&session, |vm| {
        matches!(project(vm).company_library.write_result, Some(Err(_)))
    })
    .await;
    send(draft(true));
    let drafted = wait(&session, |vm| matches!(
        &project(vm).company_library.list,
        CompanyLibraryLoad::Ready(rows) if rows.len() == 1 && rows[0].state() == CompanyLibraryState::Draft
    )).await;
    let summary = project(&drafted)
        .company_library
        .write_result
        .as_ref()
        .expect("write result")
        .as_ref()
        .expect("saved draft");
    assert!(summary.can_transition);
    let item_id = summary.item_id.clone();

    send(Command::SetCompanyLibraryState {
        item_id: item_id.clone(),
        state: CompanyLibraryState::Approved,
    });
    wait(&session, |vm| {
        matches!(
            &project(vm).company_library.list,
            CompanyLibraryLoad::Ready(rows) if rows[0].state() == CompanyLibraryState::Approved
        )
    })
    .await;
    send(Command::LoadCompanyLibraryItem {
        item_id: item_id.clone(),
    });
    wait(&session, |vm| {
        matches!(
            &project(vm).company_library.item,
            Some((id, CompanyLibraryLoad::Ready(_))) if id == &item_id
        )
    })
    .await;

    let tree = TreeId::new_v7();
    let insert = |tree, slots| Command::InsertCompanyLibrary {
        item_id: item_id.clone(),
        mode: InsertMode::NewTree {
            id: tree,
            threat: None,
        },
        // The server must find the item in the Japanese origin note too.
        options: InsertOptions {
            language: Language::Ja,
            ..InsertOptions::default()
        },
        slots,
    };
    let slots = || BTreeMap::from([("part".into(), "controller".into())]);
    let handled = session.view().handled;
    send(insert(tree, slots()));
    let blocked = wait(&session, |vm| vm.handled > handled).await;
    assert!(!project(&blocked).company_library.can_insert);
    assert!(
        project(&blocked)
            .current
            .project
            .attack_tree_idx(&tree)
            .is_none()
    );
    send(Command::BeginEdit);
    wait(&session, |vm| project(vm).company_library.can_insert).await;

    let handled = session.view().handled;
    send(insert(tree, BTreeMap::new()));
    let invalid = wait(&session, |vm| vm.handled > handled).await;
    let seq = project(&invalid).confirmed_seq;
    assert_eq!(project(&invalid).sync, SyncView::Synced);
    assert!(
        project(&invalid)
            .current
            .project
            .attack_tree_idx(&tree)
            .is_none()
    );

    gate.pause.store(true, Ordering::Relaxed);
    send(insert(tree, slots()));
    tokio::time::timeout(TIMEOUT, gate.started.notified())
        .await
        .expect("submit started");
    let pending = session.view();
    assert!(matches!(
        project(&pending).sync,
        SyncView::Syncing { pending: 1 }
    ));
    assert!(project(&pending).company_library_offer.is_none());
    let model = &project(&pending).current.project;
    let copied = model
        .attack_tree(model.attack_tree_idx(&tree).expect("optimistic copy"))
        .expect("tree");
    assert_eq!(
        copied.get(copied.root()).expect("root").label(),
        "Review controller"
    );

    gate.release.notify_one();
    let confirmed = saved(&session, seq).await;
    let offer = project(&confirmed)
        .company_library_offer
        .expect("confirmed offer");
    assert_eq!(offer.tree, tree);
    wait(&session, |vm| {
        matches!(
            &project(vm).company_library.list,
            CompanyLibraryLoad::Ready(rows) if rows.first().is_some_and(|row| row.uses == 1)
        )
    })
    .await;
    send(Command::Undo);
    let undone = saved(&session, project(&confirmed).confirmed_seq).await;
    assert!(
        project(&undone)
            .current
            .project
            .attack_tree_idx(&tree)
            .is_none()
    );
    assert_eq!(project(&undone).company_library_offer, Some(offer));
    send(Command::Redo);
    let redone = saved(&session, project(&undone).confirmed_seq).await;
    assert!(
        project(&redone)
            .current
            .project
            .attack_tree_idx(&tree)
            .is_some()
    );
    assert_eq!(project(&redone).company_library_offer, Some(offer));

    let model = &project(&redone).current.project;
    let copied = model
        .attack_tree(model.attack_tree_idx(&tree).expect("redone copy"))
        .expect("tree");
    let root = copied.root();
    let nodes: Vec<_> = std::iter::once(root)
        .chain(copied.children(root).iter().copied())
        .map(|index| copied.id_of(index).expect("node ID"))
        .collect();
    send(Command::Select {
        selection: aegis_client::view::Selection::Tree(tree),
        navigate: true,
    });
    let rename = |rename_root: bool, suffix: &str| {
        Edit::Batch(
            nodes
                .iter()
                .enumerate()
                .map(|(i, &node)| {
                    if i == 0 && !rename_root {
                        Edit::SetExternalRefs {
                            target: aegis_model::ElementRef::Tree(tree),
                            refs: Vec::new(),
                        }
                    } else {
                        Edit::RenameTreeNode {
                            tree,
                            node,
                            label: format!("Node {i} {suffix}"),
                        }
                    }
                })
                .collect(),
        )
    };
    send(Command::Edit(rename(false, "updated")));
    let pruned = saved(&session, project(&redone).confirmed_seq).await;
    assert_eq!(project(&pruned).company_library_offer, Some(offer));

    gate.pause.store(true, Ordering::Relaxed);
    send(Command::Edit(rename(true, "confirmed")));
    tokio::time::timeout(TIMEOUT, gate.started.notified())
        .await
        .expect("bulk submit started");
    assert_eq!(project(&session.view()).company_library_offer, Some(offer));
    gate.release.notify_one();
    let bulk = saved(&session, project(&pruned).confirmed_seq).await;
    let bulk_offer = project(&bulk)
        .company_library_offer
        .expect("confirmed bulk offer");
    assert_eq!(bulk_offer.tree, tree);
    assert!(bulk_offer.token > offer.token);

    let rejected_tree = TreeId::new_v7();
    gate.pause.store(true, Ordering::Relaxed);
    send(insert(rejected_tree, slots()));
    tokio::time::timeout(TIMEOUT, gate.started.notified())
        .await
        .expect("second insert started");
    send(Command::SetCompanyLibraryState {
        item_id,
        state: CompanyLibraryState::Deprecated,
    });
    let deprecated = wait(&session, |vm| {
        matches!(
            &project(vm).company_library.list,
            CompanyLibraryLoad::Ready(rows) if rows[0].state() == CompanyLibraryState::Deprecated
        )
    })
    .await;
    let CompanyLibraryLoad::Ready(rows) = &project(&deprecated).company_library.list else {
        panic!("list ready");
    };
    assert_eq!(rows[0].uses, 1);
    assert!(!rows[0].can_transition);
    assert_eq!(project(&deprecated).company_library_offer, Some(bulk_offer));
    gate.release.notify_one();
    let rejected = wait(&session, |vm| project(vm).sync == SyncView::Synced).await;
    let p = project(&rejected);
    assert!(p.current.project.attack_tree_idx(&rejected_tree).is_none());
    assert_eq!(p.confirmed_seq, project(&bulk).confirmed_seq);
    assert_eq!(p.company_library_offer, Some(bulk_offer));

    send(Command::CreateProject {
        name: "Another project".into(),
        methodology_key: "iso21434-r155".into(),
    });
    let another = wait(&session, |vm| {
        vm.project
            .as_ref()
            .is_some_and(|p| p.entry.name == "Another project")
    })
    .await;
    assert!(project(&another).company_library_offer.is_none());
    assert!(matches!(
        project(&another).company_library.list,
        CompanyLibraryLoad::Idle
    ));

    assert_eq!(
        session.drain_and_shutdown(Duration::from_secs(5)).await,
        DrainOutcome::Committed
    );
    actor.await.expect("session stopped");
    stop.send(()).expect("stop server");
    tokio::time::timeout(TIMEOUT, server)
        .await
        .expect("server stopped")
        .expect("server task");
}
