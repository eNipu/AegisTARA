//! Shared harness: a real gRPC server on a loopback port and clients.
#![allow(dead_code)]

use std::sync::Arc;
use std::time::Duration;

use aegis_model::{
    AssetId, AttackTree, DamageId, GateKind, Methodology, Node, NodeId, Op, OpCodec, Project,
    Provenance, ThreatId, TreeId,
};
use aegis_server::auth::{DEV_ADMIN_HEADER, DEV_USER_HEADER, dev_interceptor};
use aegis_server::config::ServerConfig;
use aegis_server::methodologies::Methodologies;
use aegis_server::pb::aegis_client::AegisClient;
use aegis_server::{AegisService, MemoryStore, ProjectStore, Registry, pb, server};
use bytes::Bytes;
use tokio::net::TcpListener;
use tokio::sync::oneshot;
use tokio_stream::wrappers::TcpListenerStream;
use tonic::service::Interceptor;
use tonic::service::interceptor::InterceptedService;
use tonic::transport::{Channel, Endpoint};
use tonic::{Request, Status};

pub const METHODOLOGY: &str = "iso21434-r155";

/// Adds the development identity headers to every call.
#[derive(Clone)]
pub struct DevUser {
    user: String,
    admin: bool,
}

impl Interceptor for DevUser {
    fn call(&mut self, mut request: Request<()>) -> Result<Request<()>, Status> {
        let md = request.metadata_mut();
        md.insert(DEV_USER_HEADER, self.user.parse().expect("ascii"));
        if self.admin {
            md.insert(DEV_ADMIN_HEADER, "1".parse().expect("ascii"));
        }
        add_contract_headers(&mut request);
        Ok(request)
    }
}

/// Test clients speak the current protocol, like the real client.
pub fn add_contract_headers(request: &mut Request<()>) {
    let md = request.metadata_mut();
    md.insert(
        pb::ENGINE_SEMANTICS_HEADER,
        aegis_model::ENGINE_SEMANTICS_VERSION
            .to_string()
            .parse()
            .expect("ascii"),
    );
    md.insert(
        pb::PROTOCOL_VERSION_HEADER,
        aegis_model::PROTOCOL_VERSION
            .to_string()
            .parse()
            .expect("ascii"),
    );
}

pub struct CurrentContract;

impl Interceptor for CurrentContract {
    fn call(&mut self, mut request: Request<()>) -> Result<Request<()>, Status> {
        add_contract_headers(&mut request);
        Ok(request)
    }
}

pub type Client = AegisClient<InterceptedService<Channel, DevUser>>;

pub struct TestServer<S: ProjectStore = MemoryStore> {
    pub addr: std::net::SocketAddr,
    pub registry: Arc<Registry<S>>,
    pub store: Arc<S>,
    stop: Option<oneshot::Sender<()>>,
    done: Option<tokio::task::JoinHandle<()>>,
}

impl TestServer<MemoryStore> {
    pub async fn start(config: ServerConfig) -> Self {
        Self::start_on(Arc::new(MemoryStore::new()), config).await
    }

    /// A server behind a license gate.
    pub async fn start_licensed(
        config: ServerConfig,
        gate: Arc<aegis_server::LicenseGate>,
    ) -> Self {
        Self::start_with(Arc::new(MemoryStore::new()), config, Some(gate), None).await
    }

    /// A development-login server that keeps an event log, like a server
    /// with company login only (job 052).
    pub async fn start_with_event_log(
        config: ServerConfig,
        events: aegis_server::accounts::EventLog,
    ) -> Self {
        Self::start_with(Arc::new(MemoryStore::new()), config, None, Some(events)).await
    }
}

impl<S: ProjectStore> TestServer<S> {
    /// Starts a server over an existing store (to test restarts).
    pub async fn start_on(store: Arc<S>, config: ServerConfig) -> Self {
        Self::start_with(store, config, None, None).await
    }

    async fn start_with(
        store: Arc<S>,
        config: ServerConfig,
        gate: Option<Arc<aegis_server::LicenseGate>>,
        events: Option<aegis_server::accounts::EventLog>,
    ) -> Self {
        let registry = Registry::new(
            Arc::clone(&store),
            Arc::new(Methodologies::builtin().expect("builtin")),
            Arc::new(config),
        );
        let registry = Arc::new(match gate {
            Some(gate) => registry.with_license(gate),
            None => registry,
        });
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let (stop, stopped) = oneshot::channel::<()>();
        let mut service = AegisService::new(Arc::clone(&registry));
        if let Some(events) = events {
            service = service.with_event_log(events);
        }
        let service = service.into_server();
        let reg = Arc::clone(&registry);
        let done = tokio::spawn(async move {
            // Unload the projects first: that writes their snapshots before
            // the graceful drain of the connections finishes.
            server::builder()
                .layer(tonic::service::InterceptorLayer::new(dev_interceptor))
                .add_service(service)
                .serve_with_incoming_shutdown(TcpListenerStream::new(listener), async {
                    let _ = stopped.await;
                    reg.shutdown().await;
                })
                .await
                .expect("serve");
        });
        TestServer {
            addr,
            registry,
            store,
            stop: Some(stop),
            done: Some(done),
        }
    }

    pub async fn client(&self, user: &str) -> Client {
        self.client_as(user, false).await
    }

    pub async fn admin(&self, user: &str) -> Client {
        self.client_as(user, true).await
    }

    async fn client_as(&self, user: &str, admin: bool) -> Client {
        let channel = Endpoint::from_shared(format!("http://{}", self.addr))
            .expect("uri")
            .connect_timeout(Duration::from_secs(5))
            .connect()
            .await
            .expect("connect");
        AegisClient::with_interceptor(
            channel,
            DevUser {
                user: user.to_owned(),
                admin,
            },
        )
    }

    /// Stops the server and waits until every project is snapshotted.
    pub async fn stop(mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        if let Some(done) = self.done.take() {
            done.await.expect("server task");
        }
    }
}

pub fn fast_config() -> ServerConfig {
    ServerConfig {
        lease: Duration::from_secs(60),
        wall_clock: || 1_700_000_000_000,
        ..ServerConfig::default()
    }
}

pub async fn create_project(client: &mut Client, name: &str) -> String {
    client
        .create_project(pb::CreateProjectRequest {
            name: name.into(),
            methodology_key: METHODOLOGY.into(),
        })
        .await
        .expect("create")
        .into_inner()
        .project
        .expect("summary")
        .project_id
}

pub async fn lock(client: &mut Client, project: &str) -> pb::Lease {
    client
        .acquire_lock(pb::LockRequest {
            project_id: project.into(),
        })
        .await
        .expect("lock")
        .into_inner()
}

pub async fn submit(
    client: &mut Client,
    project: &str,
    lease: &pb::Lease,
    base_seq: u64,
    ops: &[Op],
    codec: &OpCodec,
) -> Result<u64, Status> {
    let ops: Vec<Bytes> = ops
        .iter()
        .map(|op| Bytes::from(codec.encode(op).expect("encodes")))
        .collect();
    client
        .submit_ops(pb::SubmitOpsRequest {
            project_id: project.into(),
            lock_token: lease.token.clone(),
            base_seq,
            ops,
            company_library_item_ids: Vec::new(),
        })
        .await
        .map(|r| r.into_inner().last_seq)
}

/// Opens a project and returns `(last_seq, loaded project)`.
pub async fn open(client: &mut Client, project: &str, m: &Arc<Methodology>) -> (u64, Project) {
    let mut stream = client
        .open_project(pb::OpenProjectRequest {
            project_id: project.into(),
        })
        .await
        .expect("open")
        .into_inner();
    let mut bytes = Vec::new();
    let mut header = None;
    while let Some(chunk) = stream.message().await.expect("chunk") {
        if let Some(h) = chunk.header {
            assert!(header.is_none(), "header only on the first chunk");
            header = Some(h);
        }
        bytes.extend_from_slice(&chunk.data);
    }
    let header = header.expect("header");
    assert_eq!(header.snapshot_bytes as usize, bytes.len());
    (
        header.last_seq,
        Project::load(bytes.as_slice(), Arc::clone(m)).expect("snapshot loads"),
    )
}

pub fn methodology() -> Arc<Methodology> {
    Arc::new(Methodology::iso21434_r155().expect("builtin"))
}

/// Ops that build one asset, damage scenario, threat, and a rated tree.
pub struct Fixture {
    pub asset: AssetId,
    pub damage: DamageId,
    pub threat: ThreatId,
    pub tree: TreeId,
    pub ops: Vec<Op>,
}

pub fn fixture(m: &Methodology) -> Fixture {
    let integrity = m.property("integrity").expect("property");
    let tampering = m.threat_category("tampering").expect("category");
    let safety = m.impact_category("safety").expect("category");
    let severe = m.level(safety, "severe").expect("level");
    let low = m.feasibility_level("low").expect("feasibility");
    let (asset, damage, threat, tree) = (
        AssetId::new_v7(),
        DamageId::new_v7(),
        ThreatId::new_v7(),
        TreeId::new_v7(),
    );
    let root = NodeId::new_v7();
    let step = NodeId::new_v7();
    let mut t = AttackTree::new(root, Node::gate(GateKind::Or, "Compromise ECU")).expect("tree");
    t.add_child(t.root(), step, Node::step("Flash modified firmware"))
        .expect("child");
    let ops = vec![
        Op::AddAsset {
            id: asset,
            name: "Brake ECU".into(),
            properties: [integrity].into_iter().collect(),
            provenance: Provenance::default(),
        },
        Op::AddDamageScenario {
            id: damage,
            name: "Vehicle cannot brake".into(),
            impacts: vec![(safety, severe)],
            provenance: Provenance::default(),
        },
        Op::AddThreatScenario {
            id: threat,
            name: "Modify brake firmware".into(),
            asset,
            category: tampering,
            catalog_refs: vec![],
            damages: vec![damage],
            provenance: Provenance::default(),
        },
        Op::AddAttackTree {
            role: Default::default(),
            id: tree,
            tree: t,
            step_feasibility: vec![(step, low)],
            provenance: Provenance::default(),
        },
        Op::SetThreatAttackTree {
            threat,
            tree: Some(tree),
            provenance: Provenance::default(),
        },
    ];
    Fixture {
        asset,
        damage,
        threat,
        tree,
        ops,
    }
}

/// Applies `ops` to a fresh project: what a correct server must end up with.
pub fn expected_project(m: &Arc<Methodology>, ops: &[Op]) -> Project {
    let mut p = Project::new(Arc::clone(m));
    for op in ops {
        p.apply(op.clone()).expect("applies");
    }
    p
}

/// The restart scenario: ops accepted by one server process are all there,
/// identically, in the next process over the same storage.
pub async fn restart_keeps_every_project_identical<S: ProjectStore>(store: Arc<S>) {
    let m = methodology();
    let codec = OpCodec::new(m.clone());
    let fx = fixture(&m);

    let first = TestServer::start_on(Arc::clone(&store), fast_config()).await;
    let mut alice = first.client("alice").await;
    let id = create_project(&mut alice, "p").await;
    let lease = lock(&mut alice, &id).await;
    submit(&mut alice, &id, &lease, 0, &fx.ops, &codec)
        .await
        .expect("accepted");
    let (_, before) = open(&mut alice, &id, &m).await;
    first.stop().await;

    let second = TestServer::start_on(store, fast_config()).await;
    let mut alice = second.client("alice").await;
    let (seq, after) = open(&mut alice, &id, &m).await;
    assert_eq!(seq, fx.ops.len() as u64);
    assert_eq!(after, before);
    assert_eq!(after, expected_project(&m, &fx.ops));
    let lease = lock(&mut alice, &id).await;
    let more = Op::RenameAsset {
        id: fx.asset,
        name: "Brake control unit".into(),
        provenance: Provenance::default(),
    };
    let last = submit(&mut alice, &id, &lease, seq, &[more], &codec)
        .await
        .expect("accepted");
    assert_eq!(last, seq + 1);
    second.stop().await;
}

/// The audit scenario: admins verify an intact chain over gRPC; others may not.
pub async fn audit_is_verifiable_by_admins_only<S: ProjectStore>(store: Arc<S>) {
    let m = methodology();
    let codec = OpCodec::new(m.clone());
    let fx = fixture(&m);
    let server = TestServer::start_on(store, fast_config()).await;
    let mut alice = server.client("alice").await;
    let mut root = server.admin("root").await;
    let id = create_project(&mut alice, "p").await;
    let lease = lock(&mut alice, &id).await;
    submit(&mut alice, &id, &lease, 0, &fx.ops, &codec)
        .await
        .expect("accepted");

    let err = alice
        .verify_audit(pb::VerifyAuditRequest {
            project_id: id.clone(),
        })
        .await
        .expect_err("not admin");
    assert_eq!(err.code(), tonic::Code::PermissionDenied);
    let report = root
        .verify_audit(pb::VerifyAuditRequest {
            project_id: id.clone(),
        })
        .await
        .expect("verifies")
        .into_inner();
    assert!(report.intact);
    assert_eq!(report.verified_ops, fx.ops.len() as u64);
    assert_eq!(report.first_bad_seq, 0);
    assert_eq!(report.head_hash.len(), 32);
    server.stop().await;
}

/// The review record behaves the same in every store (REV-01).
pub async fn review_record_is_kept<S: ProjectStore>(store: &S) {
    use aegis_server::ProjectId;
    use aegis_server::store::review::{MAX_REVIEW_TEXT_CHARS, first_broken};
    use aegis_server::store::{ProjectMeta, ReviewDraft, ReviewKind, StoreFault};
    use uuid::Uuid;

    let meta = ProjectMeta {
        id: ProjectId::new_v7(),
        name: "Brake".into(),
        methodology_key: "iso21434-r155".into(),
        methodology_version: "0.1.0".into(),
        created_ms: 1,
    };
    let project = meta.id;
    assert!(matches!(
        store.review_entries(project).await,
        Err(StoreFault::Missing)
    ));
    store.create(&meta, b"snap").await.expect("create");
    assert!(
        store
            .review_entries(project)
            .await
            .expect("list")
            .is_empty()
    );

    let root = Uuid::now_v7();
    let draft = |id: Uuid, thread: Uuid, kind, target: &str, text: &str| ReviewDraft {
        project,
        id,
        thread,
        kind,
        target: target.into(),
        op_seq: 3,
        author: "rika".into(),
        created_ms: 10,
        text: text.into(),
    };
    let first = draft(root, root, ReviewKind::Note, "threat:t1", "Why high?\n鍵");
    store.append_review(first.clone()).await.expect("note");
    let reply = store
        .append_review(draft(
            Uuid::now_v7(),
            root,
            ReviewKind::Note,
            "asset:ignored",
            "See the analysis.",
        ))
        .await
        .expect("reply");
    assert_eq!(reply.ordinal, 2);
    assert_eq!(reply.entry.target, "threat:t1", "a reply keeps the element");
    for kind in [ReviewKind::Resolve, ReviewKind::Reopen] {
        store
            .append_review(draft(Uuid::now_v7(), root, kind, "", ""))
            .await
            .expect("state");
    }

    let long = "x".repeat(MAX_REVIEW_TEXT_CHARS + 1);
    let fresh = Uuid::now_v7();
    for bad in [
        draft(fresh, fresh, ReviewKind::Note, "", "no element"),
        draft(fresh, fresh, ReviewKind::Note, "threat: t", "a space"),
        draft(fresh, fresh, ReviewKind::Note, "threat:t1", "  "),
        draft(fresh, fresh, ReviewKind::Note, "threat:t1", &long),
        draft(fresh, fresh, ReviewKind::Note, "threat:t1", "bell \u{7}"),
        draft(fresh, Uuid::now_v7(), ReviewKind::Note, "", "no thread"),
        draft(
            fresh,
            reply.entry.id,
            ReviewKind::Note,
            "",
            "reply to a reply",
        ),
        draft(fresh, root, ReviewKind::Resolve, "", "text"),
        draft(fresh, fresh, ReviewKind::Resolve, "", ""),
    ] {
        assert!(
            matches!(
                store.append_review(bad.clone()).await,
                Err(StoreFault::Invalid(_))
            ),
            "{bad:?}"
        );
    }
    assert!(matches!(
        store.append_review(first.clone()).await,
        Err(StoreFault::Exists)
    ));

    let record = store.review_entries(project).await.expect("list");
    assert_eq!(record.len(), 4);
    assert_eq!(record[0].entry, first);
    assert_eq!(first_broken(project, &record), None);
    let mut changed = record.clone();
    changed[1].entry.text.push('!');
    assert_eq!(first_broken(project, &changed), Some(2));
    let mut removed = record.clone();
    removed.remove(1);
    assert_eq!(first_broken(project, &removed), Some(2));

    // Notes are no part of the project's history.
    let loaded = store.load(project).await.expect("load").expect("exists");
    assert!(loaded.ops.is_empty());
    assert_eq!(loaded.snapshot.bytes, b"snap");

    store.delete(project).await.expect("delete");
    assert!(matches!(
        store.review_entries(project).await,
        Err(StoreFault::Missing)
    ));
}
