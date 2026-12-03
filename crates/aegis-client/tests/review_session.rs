use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::Duration;

use aegis_client::commands::{Command, Edit};
use aegis_client::connection::DevLogin;
use aegis_client::review::{ReviewAction, ReviewChange, ReviewSnapshot};
use aegis_client::session::{Session, SessionConfig};
use aegis_client::state::{ConnectionView, Mode, ProjectView, ViewModel};
use aegis_model::{ElementRef, ReviewTarget};
use aegis_server::auth_layer::{AuthLayer, DevAuthn};
use aegis_server::config::ServerConfig;
use aegis_server::methodologies::Methodologies;
use aegis_server::{AegisService, MemoryStore, Registry, server};
use tokio::net::TcpListener;
use tokio::sync::{Notify, oneshot};
use tokio_stream::wrappers::TcpListenerStream;
use tower::{Layer, Service};

#[derive(Clone, Default)]
struct Gate {
    submit_started: Arc<Notify>,
    submit_release: Arc<Notify>,
    second_append_started: Arc<Notify>,
    second_append_release: Arc<Notify>,
    append_count: Arc<std::sync::atomic::AtomicUsize>,
}

#[derive(Clone)]
struct Gated<S>(S, Gate);

impl<S> Layer<S> for Gate {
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
        use std::sync::atomic::Ordering;
        let gate = self.1.clone();
        let path = request.uri().path();
        let wait = if path.ends_with("/SubmitOps") {
            Some((gate.submit_started, gate.submit_release))
        } else if path.ends_with("/AddReviewEntry")
            && gate.append_count.fetch_add(1, Ordering::Relaxed) == 1
        {
            Some((gate.second_append_started, gate.second_append_release))
        } else {
            None
        };
        let clone = self.0.clone();
        let mut inner = std::mem::replace(&mut self.0, clone);
        Box::pin(async move {
            if let Some((started, release)) = wait {
                started.notify_one();
                release.notified().await;
            }
            inner.call(request).await
        })
    }
}

async fn wait(session: &Session, predicate: impl Fn(&ViewModel) -> bool) -> Arc<ViewModel> {
    let mut views = session.subscribe();
    tokio::time::timeout(Duration::from_secs(8), async {
        loop {
            let view = views.borrow_and_update().clone();
            if predicate(&view) {
                return view;
            }
            views.changed().await.expect("session still running");
        }
    })
    .await
    .expect("expected session view")
}

fn project(vm: &ViewModel) -> &ProjectView {
    vm.project.as_ref().expect("open project")
}

fn snapshot(view: &ProjectView) -> Option<&ReviewSnapshot> {
    view.reviews.as_ref()?.as_ref().ok().map(Arc::as_ref)
}

fn note(text: &str) -> ReviewAction {
    ReviewAction::Start {
        target: ReviewTarget::Element(ElementRef::Project),
        text: text.into(),
    }
}

async fn create(session: &Session, name: &str) -> String {
    session
        .send(Command::CreateProject {
            name: name.into(),
            methodology_key: "iso21434-r155".into(),
        })
        .expect("create");
    let view = wait(session, |vm| {
        vm.project
            .as_ref()
            .is_some_and(|p| p.entry.name == name && p.can_append_review)
    })
    .await;
    project(&view).entry.id.clone()
}

async fn started(signal: &Notify) {
    tokio::time::timeout(Duration::from_secs(8), signal.notified())
        .await
        .expect("RPC started");
}

#[tokio::test]
async fn reviewer_appends_and_stale_completion_stays_with_its_project() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let url = format!("http://{}", listener.local_addr().expect("address"));
    let registry = Arc::new(Registry::new(
        Arc::new(MemoryStore::new()),
        Arc::new(Methodologies::builtin().expect("methodologies")),
        Arc::new(ServerConfig::default()),
    ));
    let gate = Gate::default();
    let service = AegisService::new(Arc::clone(&registry)).into_server();
    let service_gate = gate.clone();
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

    let (owner, owner_task) = Session::start(
        &url,
        Arc::new(DevLogin::new("owner", true)),
        SessionConfig::new("owner"),
    );
    wait(&owner, |vm| {
        matches!(vm.connection, ConnectionView::Online { .. })
    })
    .await;
    let second = create(&owner, "Second").await;
    let first = create(&owner, "First").await;
    for id in [&first, &second] {
        if project(&owner.view()).entry.id != *id {
            owner
                .send(Command::OpenProject { id: id.to_string() })
                .expect("open");
            wait(&owner, |vm| {
                vm.project
                    .as_ref()
                    .is_some_and(|p| &p.entry.id == id && p.can_append_review)
            })
            .await;
        }
        owner
            .send(Command::SetMembership {
                member: "user:reviewer".into(),
                role: "reviewer".into(),
            })
            .expect("grant reviewer");
        wait(&owner, |vm| {
            vm.memberships
                .iter()
                .any(|member| member.member == "user:reviewer")
        })
        .await;
    }

    let (reviewer, reviewer_task) = Session::start(
        &url,
        Arc::new(DevLogin::new("reviewer", false)),
        SessionConfig::new("reviewer"),
    );
    wait(&reviewer, |vm| {
        matches!(vm.connection, ConnectionView::Online { .. })
    })
    .await;
    reviewer
        .send(Command::OpenProject { id: first.clone() })
        .expect("open");
    let ready = wait(&reviewer, |vm| {
        vm.project.as_ref().is_some_and(|p| p.can_append_review)
    })
    .await;
    assert_eq!(project(&ready).mode, Mode::ReadOnly);
    reviewer
        .send(Command::AppendReview {
            request_id: 1,
            action: note("first note"),
        })
        .expect("append");
    let reflected = wait(&reviewer, |vm| {
        let p = project(vm);
        p.review_write_result == Some((1, Ok(())))
            && snapshot(p).is_some_and(|s| s.threads.len() == 1)
    })
    .await;
    let p = project(&reflected);
    let s = snapshot(p).expect("record");
    let posted = &s.threads[0].notes[0];
    assert_eq!(posted.text, "first note");
    assert_eq!(posted.op_seq, p.confirmed_seq);
    assert_eq!(
        s.change_at(posted, p.confirmed_seq),
        ReviewChange::Unchanged
    );

    reviewer
        .send(Command::AppendReview {
            request_id: 2,
            action: note("old project"),
        })
        .expect("append");
    started(&gate.second_append_started).await;
    reviewer
        .send(Command::OpenProject { id: second.clone() })
        .expect("switch");
    wait(&reviewer, |vm| {
        vm.project
            .as_ref()
            .is_some_and(|p| p.entry.id == second && p.can_append_review)
    })
    .await;
    gate.second_append_release.notify_one();

    // Wait until an independent read has observed the delayed write on First.
    owner
        .send(Command::OpenProject { id: first.clone() })
        .expect("open first");
    wait(&owner, |vm| {
        vm.project
            .as_ref()
            .is_some_and(|p| p.entry.id == first && p.can_append_review)
    })
    .await;
    tokio::time::timeout(Duration::from_secs(8), async {
        loop {
            let view = owner.view();
            if snapshot(project(&view)).is_some_and(|s| s.threads.len() == 2) {
                break;
            }
            owner.send(Command::LoadReviews).expect("refresh first");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("delayed note on First");
    let second_view = reviewer.view();
    assert!(
        snapshot(project(&second_view))
            .expect("record")
            .threads
            .is_empty()
    );
    assert_eq!(project(&second_view).review_write_result, None);

    owner.send(Command::BeginEdit).expect("edit");
    wait(&owner, |vm| project(vm).mode == Mode::Editing).await;
    owner
        .send(Command::Edit(Edit::AddAsset {
            id: aegis_model::AssetId::new_v7(),
            name: "Pending asset".into(),
            properties: (0..6).collect(),
        }))
        .expect("queue edit");
    started(&gate.submit_started).await;
    owner
        .send(Command::AppendReview {
            request_id: 3,
            action: note("must be rejected"),
        })
        .expect("queue append");
    let rejected = wait(&owner, |vm| {
        project(vm)
            .review_write_result
            .as_ref()
            .is_some_and(|(id, _)| *id == 3)
    })
    .await;
    assert!(
        project(&rejected)
            .review_write_result
            .as_ref()
            .expect("result")
            .1
            .as_ref()
            .expect_err("pending edit prevents append")
            .contains("pending edits")
    );
    gate.submit_release.notify_one();
    let seq = project(&rejected).confirmed_seq;
    wait(&owner, |vm| {
        let p = project(vm);
        p.confirmed_seq > seq
            && snapshot(p).is_some_and(|s| s.change_through_seq == Some(p.confirmed_seq))
    })
    .await;

    reviewer
        .send(Command::AppendReview {
            request_id: 4,
            action: note(""),
        })
        .expect("queue invalid append");
    let failed = wait(&reviewer, |vm| {
        matches!(project(vm).review_write_result, Some((4, Err(_))))
    })
    .await;
    assert!(
        snapshot(project(&failed))
            .expect("preserved record")
            .threads
            .is_empty()
    );

    let _ = reviewer.drain_and_shutdown(Duration::from_secs(5)).await;
    let _ = owner.drain_and_shutdown(Duration::from_secs(5)).await;
    reviewer_task.await.expect("reviewer task");
    owner_task.await.expect("owner task");
    stop.send(()).expect("stop server");
    tokio::time::timeout(Duration::from_secs(5), server)
        .await
        .expect("server stopped")
        .expect("server task");
}
