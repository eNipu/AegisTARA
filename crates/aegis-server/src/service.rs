//! The gRPC service: requests in, actor calls out.
//!
//! This layer holds no project state. Each handler does the same four
//! things: read the caller's [`Principal`], parse and bound the request
//! (Q4), call the project's actor through the [`Registry`], and map the
//! result or [`ServerError`] to a response or status.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::Cursor;
use std::pin::Pin;
use std::sync::Arc;

use aegis_auth::http::HyperClient;
use aegis_model::{
    AssetId, AssumptionId, ClaimId, ComponentId, ConditionId, ControlId, DamageId, DataFlowId,
    ElementId, ElementRef, GoalId, InterfaceId, Op, OpCodec, PartyId, Project, ReviewTarget,
    SharedStepId, ThreatId, TreeId, TrustBoundaryId,
};
use bytes::Bytes;
use tokio_stream::Stream;
use tonic::{Request, Response, Status};

use crate::accounts::service::{no_event_log, password_login_off, user_info};
use crate::store::review::first_broken;
use crate::store::{ReviewDraft, ReviewEntry, ReviewKind, StoreFault};

/// Events returned when the request names no limit.
const DEFAULT_EVENTS: usize = 200;
use crate::access::{Access, Member, Permission, check_role};
use crate::accounts::{Accounts, AuditKind, EventLog, UserUpdate, bearer};
use crate::actor::{MAX_COMPANY_LIBRARY_USES, OpenData, RiskReport};
use crate::ai_gateway::audit::AiDecision;
use crate::ai_gateway::{
    AiFeature, AiGateway, AiGatewayError, AiRequest, PolicyRule, ProjectClassification,
    ProviderAdapter, ProviderInput, ProviderSummary,
    missed::{Missed, propose_missed},
    translate, wave1,
};
use crate::auth::{AuthMethod, Principal};
use crate::connector::jira::{JiraConnector, PushTarget};
use crate::connector::queue::{BoundedQueue, DEFAULT_MAX_INFLIGHT, RetryPolicy};
use crate::connector::secret::ConnectorCredentials;
use crate::connector::{ConnectorError, ConnectorKind, ConnectorRegistry, ProjectMapping};
use crate::error::ServerError;
use crate::ids::ProjectId;
use crate::lease::Grant;
use crate::license::LicenseGate;
use crate::pb;
use crate::registry::{Registry, missing};
use crate::service_accounts::{
    ServiceAccountError, ServiceAccountStore, ServiceTokenInfo, TokenScope,
};
use crate::store::{BaselineMeta, FigureMeta, ProjectMembership, ProjectMeta, ProjectStore};

mod company_library;

/// Largest gRPC message the server accepts. A `SubmitOps` batch has at most
/// 1024 ops (`max_batch_ops`); typical ops are a few hundred bytes, and this
/// cap bounds the whole request whatever the op sizes.
pub const MAX_REQUEST_BYTES: usize = 17 * 1024 * 1024;

/// Longest lease token the server reads, in bytes.
const MAX_TOKEN_BYTES: usize = 64;

/// Longest export kind recorded, in bytes.
const MAX_EXPORT_KIND_BYTES: usize = 64;

/// Longest export profile summary recorded, in bytes (RPT-03).
const MAX_EXPORT_DETAIL_BYTES: usize = 256;

/// The tonic service over a [`Registry`].
pub struct AegisService<S> {
    registry: Arc<Registry<S>>,
    /// Password accounts, when the server runs with `AEGIS_AUTH=password`.
    accounts: Option<Arc<Accounts>>,
    /// The company identity provider's issuer, when the server accepts
    /// company login.
    oidc_issuer: Option<Arc<str>>,
    /// The event log. Present with password accounts and, for company login
    /// or development servers, through [`with_event_log`](Self::with_event_log).
    events: Option<EventLog>,
    /// The role and membership table, rebuilt from the store before serving
    /// and kept current by the membership RPCs (`ACC-01`).
    access: Access,
    /// Server-side external connector registry and Jira client (`INT-03`, `INT-04`).
    connectors: Option<ConnectorRegistry>,
    jira: Option<Arc<JiraConnector<HyperClient>>>,
    /// Scoped service account tokens for external plugins (`INT-07`, D20).
    service_accounts: Option<ServiceAccountStore>,
    /// Server-side AI gateway (`AI-01..AI-09`).
    ai_gateway: Option<Arc<AiGateway<HyperClient>>>,
}

impl<S: ProjectStore> AegisService<S> {
    /// Wraps a registry.
    #[must_use]
    pub fn new(registry: Arc<Registry<S>>) -> Self {
        AegisService {
            registry,
            accounts: None,
            oidc_issuer: None,
            events: None,
            access: Access::new(),
            connectors: None,
            jira: None,
            service_accounts: None,
            ai_gateway: None,
        }
    }

    /// Enables server-side external connectors (`INT-03`, `INT-04`).
    #[must_use]
    pub fn with_connectors(mut self, connectors: ConnectorRegistry) -> Self {
        let queue = BoundedQueue::new(DEFAULT_MAX_INFLIGHT, RetryPolicy::default());
        let jira = Arc::new(JiraConnector::new(
            HyperClient::new(),
            connectors.clone(),
            queue,
        ));
        self.connectors = Some(connectors);
        self.jira = Some(jira);
        self
    }

    /// Enables scoped service account API tokens for external plugins (`INT-07`).
    #[must_use]
    pub fn with_service_accounts(mut self, store: ServiceAccountStore) -> Self {
        self.service_accounts = Some(store);
        self
    }

    /// Enables the server-side AI gateway (`AI-01..AI-09`).
    #[must_use]
    pub fn with_ai_gateway(mut self, gateway: Arc<AiGateway<HyperClient>>) -> Self {
        self.ai_gateway = Some(gateway);
        self
    }

    /// Adds password accounts: enables the user administration calls and
    /// `ChangePassword`, and puts logins and exports in their event log.
    #[must_use]
    pub fn with_accounts(mut self, accounts: Arc<Accounts>) -> Self {
        self.events = Some(accounts.event_log());
        self.accounts = Some(accounts);
        self
    }

    /// Says that company logins come from `issuer`, so a user added to a
    /// project by user ID gets the key that login is checked against.
    #[must_use]
    pub fn with_oidc_issuer(mut self, issuer: &str) -> Self {
        self.oidc_issuer = Some(Arc::from(issuer));
        self
    }

    /// The key a member is stored and checked under. The app sends a typed
    /// user name as `user:<name>`, but access is checked by qualified key
    /// ([`Principal::qualified_member_key`]): the password account of that
    /// name if there is one, else the company user ID (`sub`) of the one
    /// configured issuer. Only a development server matches `user:` keys.
    /// Never links the two by name: a password account wins, and the stored
    /// key says which it is.
    ///
    /// A `group:` key is matched against the groups in the company login's
    /// token, so a server with password accounts only refuses it: that
    /// member could never open the project.
    fn qualified_member(&self, member: Member) -> Result<Member, ServerError> {
        if member.as_str().starts_with("group:")
            && self.accounts.is_some()
            && self.oidc_issuer.is_none()
        {
            return Err(ServerError::InvalidRequest("groups need company login"));
        }
        let Some(name) = member.as_str().strip_prefix("user:") else {
            return Ok(member);
        };
        let key = if let Some(user) = self.accounts.as_ref().and_then(|a| a.username(name)) {
            format!("local:{user}")
        } else if let Some(issuer) = &self.oidc_issuer {
            format!("oidc:{issuer}:{}", name.trim())
        } else if self.accounts.is_some() {
            return Err(ServerError::InvalidRequest("no user has this name"));
        } else {
            return Ok(member);
        };
        Member::parse(&key).ok_or(ServerError::InvalidRequest("member"))
    }

    /// Gives a server without password accounts (company login only, or
    /// development login) an event log: exports, baselines and project
    /// deletions are recorded, and an administrator can read them.
    #[must_use]
    pub fn with_event_log(mut self, events: EventLog) -> Self {
        self.events = Some(events);
        self
    }

    /// The event log, if the server keeps one.
    #[must_use]
    pub fn event_log(&self) -> Option<&EventLog> {
        self.events.as_ref()
    }

    /// Loads every stored membership into the in-memory access table. Called
    /// once before serving, then the membership RPCs keep the table current.
    ///
    /// # Errors
    ///
    /// A storage failure.
    pub async fn load_access_cache(&mut self) -> Result<(), ServerError> {
        let rows = self.registry.store().all_memberships().await?;
        self.access.replace(rows);
        Ok(())
    }

    /// Whether `who` may `permission` on `project`. Development login is
    /// trusted (the server never runs it in a customer build), which keeps
    /// the dev servers and tests working without a membership table.
    fn access_allows(&self, project: ProjectId, who: &Principal, permission: Permission) -> bool {
        if who.method == AuthMethod::Development {
            return true;
        }
        self.access.allows(project, who, permission)
    }

    fn require_access<T>(
        &self,
        request: &Request<T>,
        project: ProjectId,
        permission: Permission,
    ) -> Result<Principal, Status> {
        let who = Principal::of(request)?.clone();
        if !self.access_allows(project, &who, permission) {
            return Err(ServerError::NotAuthorized.into());
        }
        Ok(who)
    }

    /// Whether `member` is the only owner `project` has.
    async fn is_last_owner(&self, project: ProjectId, member: &str) -> Result<bool, ServerError> {
        let rows = self.registry.store().project_memberships(project).await?;
        let mut owners = rows.iter().filter(|row| is_owner(&row.role));
        Ok(owners.next().is_some_and(|row| row.member == member) && owners.next().is_none())
    }

    async fn review_changes(
        &self,
        id: ProjectId,
        record: &[ReviewEntry],
    ) -> Option<(u64, HashMap<String, u64>)> {
        let notes: Vec<_> = record
            .iter()
            .filter(|note| note.entry.kind == ReviewKind::Note)
            .filter_map(|note| {
                let target = note.entry.target.parse::<ReviewTarget>().ok()?;
                Some((target, note.entry.op_seq))
            })
            .collect();
        if notes.is_empty() {
            return None;
        }
        let status = self
            .registry
            .with(id, |h| async move { h.status().await })
            .await
            .ok()?;
        let through = status.last_seq;
        let mut targets = HashMap::new();
        let mut removals = HashMap::new();
        let mut after = through;
        for (target, seq) in notes {
            if seq <= through {
                after = after.min(seq);
                targets.insert(target, 0);
                if let ReviewTarget::TreeNode(tree, _) = target {
                    removals.insert(tree, 0);
                }
            }
        }
        if after == through {
            return Some((through, HashMap::new()));
        }

        let hosted = self
            .registry
            .methodologies()
            .get_by_digest(&status.methodology_digest)
            .filter(|pack| pack.methodology.key() == status.methodology_key)?;
        let codec = OpCodec::new(Arc::clone(&hosted.methodology));
        let (targets, removals) = self
            .registry
            .store()
            .visit_review_ops(
                id,
                after,
                through,
                (targets, removals),
                move |state, stored| {
                    let op = codec
                        .decode(&stored.op)
                        .map_err(|error| StoreFault::Corrupt(error.to_string()))?;
                    op.visit_review_targets(|target| {
                        if let Some(seq) = state.0.get_mut(&target) {
                            *seq = stored.seq;
                        }
                    });
                    if let Op::RemoveAttackTree { id } = op
                        && let Some(seq) = state.1.get_mut(&id)
                    {
                        *seq = stored.seq;
                    }
                    Ok(())
                },
            )
            .await
            .ok()?;
        let changes = targets
            .into_iter()
            .filter_map(|(target, mut seq)| {
                if let ReviewTarget::TreeNode(tree, _) = target {
                    seq = seq.max(removals.get(&tree).copied().unwrap_or(0));
                }
                (seq > 0).then(|| (target.to_string(), seq))
            })
            .collect();
        Some((through, changes))
    }

    fn accounts(&self) -> Result<&Accounts, Status> {
        self.accounts.as_deref().ok_or_else(password_login_off)
    }

    fn admin_accounts<T>(&self, request: &Request<T>) -> Result<(&Accounts, Principal), Status> {
        let who = Principal::of(request)?.clone();
        if !who.admin {
            return Err(ServerError::NotAdmin.into());
        }
        Ok((self.accounts()?, who))
    }

    /// The switch as clients see it. Without password accounts (company
    /// login only) password login is simply off.
    fn server_settings(&self) -> pb::ServerSettings {
        match &self.accounts {
            Some(a) => pb::ServerSettings {
                password_login_enabled: a.password_login_enabled(),
                company_login_available: a.company_login_available(),
            },
            None => pb::ServerSettings {
                password_login_enabled: false,
                company_login_available: true,
            },
        }
    }

    fn require_compatible_write<T>(&self, request: &Request<T>) -> Result<(), ServerError> {
        let md = request.metadata();
        let semantics = parse_u32_header(md, aegis_proto::ENGINE_SEMANTICS_HEADER)?;
        let protocol = parse_u32_header(md, aegis_proto::PROTOCOL_VERSION_HEADER)?;
        if semantics.is_none() && protocol.is_none() {
            tracing::debug!("legacy write request without engine compatibility headers");
        }
        aegis_model::check_server_write_compatibility(
            semantics,
            protocol,
            &self.registry.config().engine,
        )
        .map_err(|e| ServerError::IncompatibleClient(e.actionable_reason()))
    }

    async fn audit(&self, who: &Principal, kind: AuditKind, target: &str, detail: &str) {
        let actor = who.audit_actor();
        match &self.events {
            Some(log) => log.record(&actor, kind, target, detail).await,
            // Without an event log the event goes to the server log.
            None => tracing::info!(
                actor = %actor,
                kind = kind.as_str(),
                target,
                detail,
                "audit event"
            ),
        }
    }

    /// The service ready to mount on a tonic server, with the request size
    /// cap applied (R6).
    #[must_use]
    pub fn into_server(self) -> pb::aegis_server::AegisServer<Self> {
        pb::aegis_server::AegisServer::new(self).max_decoding_message_size(MAX_REQUEST_BYTES)
    }
}

fn parse_u32_header(
    md: &tonic::metadata::MetadataMap,
    name: &'static str,
) -> Result<Option<u32>, ServerError> {
    let Some(val) = md.get(name) else {
        return Ok(None);
    };
    let text = val
        .to_str()
        .map_err(|_| ServerError::IncompatibleClient(format!("invalid {name} header")))?;
    let parsed = text
        .trim()
        .parse::<u32>()
        .map_err(|_| ServerError::IncompatibleClient(format!("invalid {name} header")))?;
    if parsed == 0 {
        return Err(ServerError::IncompatibleClient(format!(
            "invalid {name} header"
        )));
    }
    Ok(Some(parsed))
}

/// Whether `role` counts as an owner of a project.
fn is_owner(role: &str) -> bool {
    matches!(role, "admin" | "project_owner")
}

fn project_id(text: &str) -> Result<ProjectId, ServerError> {
    text.parse().map_err(|_| ServerError::BadProjectId)
}

fn token(text: &str) -> Result<String, ServerError> {
    if text.is_empty() || text.len() > MAX_TOKEN_BYTES {
        return Err(ServerError::InvalidRequest("lock token"));
    }
    Ok(text.to_owned())
}

fn summary(meta: &ProjectMeta) -> pb::ProjectSummary {
    pb::ProjectSummary {
        project_id: meta.id.to_string(),
        name: meta.name.clone(),
        methodology_key: meta.methodology_key.clone(),
        methodology_version: meta.methodology_version.clone(),
        created_ms: meta.created_ms,
    }
}

fn lease(project: ProjectId, grant: &Grant) -> pb::Lease {
    pb::Lease {
        project_id: project.to_string(),
        token: grant.token.as_str().to_owned(),
        holder: grant.holder.to_string(),
        expires_in_ms: u64::try_from(grant.expires_in.as_millis()).unwrap_or(u64::MAX),
        last_seq: grant.last_seq,
    }
}

fn risk_entries(report: &RiskReport) -> Vec<pb::ThreatRiskEntry> {
    report
        .threats
        .iter()
        .map(|t| pb::ThreatRiskEntry {
            threat_id: t.threat.to_string(),
            inherent_risk: t.inherent.clone().unwrap_or_default(),
            residual_risk: t.residual.clone().unwrap_or_default(),
        })
        .collect()
}

fn baseline_info(b: &BaselineMeta) -> pb::BaselineInfo {
    pb::BaselineInfo {
        baseline_id: b.id.to_string(),
        project_id: b.project.to_string(),
        name: b.name.clone(),
        seq: b.seq,
        created_by: b.created_by.clone(),
        created_ms: b.created_ms,
        snapshot_bytes: b.snapshot_bytes,
        engine_version: b.engine_version.clone(),
        engine_semantics_version: b.engine_semantics,
        methodology_key: b.methodology_key.clone(),
        methodology_version: b.methodology_version.clone(),
        methodology_digest: b.methodology_digest.clone(),
    }
}

fn review_entry(stored: &ReviewEntry) -> pb::ReviewEntry {
    let e = &stored.entry;
    pb::ReviewEntry {
        ordinal: stored.ordinal,
        entry_id: e.id.to_string(),
        thread_id: e.thread.to_string(),
        kind: match e.kind {
            ReviewKind::Note => pb::ReviewKind::Note,
            ReviewKind::Resolve => pb::ReviewKind::Resolve,
            ReviewKind::Reopen => pb::ReviewKind::Reopen,
        }
        .into(),
        target: e.target.clone(),
        op_seq: e.op_seq,
        author: e.author.clone(),
        created_ms: e.created_ms,
        text: e.text.clone(),
    }
}

fn figure_info(f: &FigureMeta) -> pb::FigureInfo {
    pb::FigureInfo {
        figure_id: f.id.to_string(),
        project_id: f.project.to_string(),
        caption: f.caption.clone(),
        target: f.target.clone(),
        media_type: f.media_type.clone(),
        width: f.width,
        height: f.height,
        byte_len: f.byte_len,
        sha256: Bytes::copy_from_slice(&f.sha256),
        created_by: f.created_by.clone(),
        created_ms: f.created_ms,
    }
}

fn chunk_figure(
    info: pb::FigureInfo,
    data: &Bytes,
    chunk_bytes: usize,
) -> Vec<Result<pb::FigureChunk, Status>> {
    let chunk_bytes = chunk_bytes.max(1);
    let mut out = Vec::with_capacity(data.len() / chunk_bytes + 1);
    let mut info = Some(info);
    let mut offset = 0;
    loop {
        let end = (offset + chunk_bytes).min(data.len());
        out.push(Ok(pb::FigureChunk {
            info: info.take(),
            data: data.slice(offset..end),
        }));
        offset = end;
        if offset >= data.len() {
            return out;
        }
    }
}

/// The op kind of canonical op bytes (`{"op":"add_asset",...}`), in
/// `PascalCase` as the API reports it. Bounded by the op size (64 KiB).
fn op_kind(bytes: &[u8]) -> String {
    #[derive(serde::Deserialize)]
    struct Kind {
        op: String,
    }
    serde_json::from_slice::<Kind>(bytes).map_or_else(
        |_| "Unknown".to_owned(),
        |k| {
            k.op.split('_')
                .map(|w| {
                    let mut c = w.chars();
                    c.next()
                        .map(|f| f.to_ascii_uppercase().to_string() + c.as_str())
                        .unwrap_or_default()
                })
                .collect()
        },
    )
}

/// Splits a snapshot into chunks; the first carries the header. Slices share
/// the snapshot's buffer, so this copies nothing.
fn chunks(data: OpenData, chunk_bytes: usize) -> Vec<Result<pb::OpenProjectChunk, Status>> {
    let header = pb::OpenProjectHeader {
        project: Some(summary(&data.meta)),
        last_seq: data.last_seq,
        snapshot_bytes: data.snapshot.len() as u64,
        lock_holder: data.lock_holder.map(|h| h.to_string()).unwrap_or_default(),
    };
    chunk_snapshot(header, &data.snapshot, chunk_bytes)
}

fn chunk_snapshot(
    header: pb::OpenProjectHeader,
    snapshot: &Bytes,
    chunk_bytes: usize,
) -> Vec<Result<pb::OpenProjectChunk, Status>> {
    let chunk_bytes = chunk_bytes.max(1);
    let mut out = Vec::with_capacity(snapshot.len() / chunk_bytes + 1);
    let mut header = Some(header);
    let mut offset = 0;
    loop {
        let end = (offset + chunk_bytes).min(snapshot.len());
        out.push(Ok(pb::OpenProjectChunk {
            header: header.take(),
            data: snapshot.slice(offset..end),
        }));
        offset = end;
        if offset >= snapshot.len() {
            return out;
        }
    }
}

type BoxStream<T> = Pin<Box<dyn Stream<Item = Result<T, Status>> + Send>>;

#[tonic::async_trait]
impl<S: ProjectStore> pb::aegis_server::Aegis for AegisService<S> {
    type OpenProjectStream = BoxStream<pb::OpenProjectChunk>;
    type GetBaselineStream = BoxStream<pb::OpenProjectChunk>;
    type GetFigureStream = BoxStream<pb::FigureChunk>;

    async fn get_server_info(
        &self,
        request: Request<pb::GetServerInfoRequest>,
    ) -> Result<Response<pb::GetServerInfoResponse>, Status> {
        Principal::of(&request)?;
        let methodologies = self
            .registry
            .methodologies()
            .iter()
            .map(|h| pb::MethodologyInfo {
                key: h.methodology.key().to_owned(),
                version: h.methodology.version().to_owned(),
                label: h.methodology.label().to_owned(),
            })
            .collect();
        let engine = &self.registry.config().engine;
        Ok(Response::new(pb::GetServerInfoResponse {
            server_version: env!("CARGO_PKG_VERSION").to_owned(),
            engine_version: engine.engine_version.clone(),
            methodologies,
            lease_ms: u64::try_from(self.registry.config().lease.as_millis()).unwrap_or(u64::MAX),
            license: self.registry.license().map(LicenseGate::info),
            engine_semantics_version: engine.engine_semantics,
            protocol_version: engine.protocol_version,
            min_protocol_version: engine.min_protocol_version,
            ai_enabled: self.ai_gateway.as_ref().is_some_and(|gw| gw.is_enabled()),
        }))
    }

    async fn get_methodology(
        &self,
        request: Request<pb::GetMethodologyRequest>,
    ) -> Result<Response<pb::GetMethodologyResponse>, Status> {
        Principal::of(&request)?;
        let key = &request.get_ref().key;
        let hosted = self
            .registry
            .methodologies()
            .get(key)
            .ok_or(ServerError::UnknownMethodology)?;
        Ok(Response::new(pb::GetMethodologyResponse {
            key: hosted.methodology.key().to_owned(),
            version: hosted.methodology.version().to_owned(),
            pack: Bytes::copy_from_slice(&hosted.pack),
        }))
    }

    async fn create_project(
        &self,
        request: Request<pb::CreateProjectRequest>,
    ) -> Result<Response<pb::CreateProjectResponse>, Status> {
        let who = Principal::of(&request)?.clone();
        self.require_compatible_write(&request)?;
        // No scope of a service token covers a new project.
        if who.token.is_some() {
            return Err(ServerError::NotAuthorized.into());
        }
        let req = request.get_ref();
        let meta = self
            .registry
            .create(&req.name, &req.methodology_key)
            .await?;
        let membership = ProjectMembership {
            project: meta.id,
            member: who.qualified_member_key(),
            role: "project_owner".to_owned(),
        };
        if let Err(error) = self.registry.store().set_membership(&membership).await {
            let _ = self.registry.delete(meta.id).await;
            return Err(ServerError::Store(error).into());
        }
        self.access.set(&membership);
        Ok(Response::new(pb::CreateProjectResponse {
            project: Some(summary(&meta)),
        }))
    }

    async fn list_projects(
        &self,
        request: Request<pb::ListProjectsRequest>,
    ) -> Result<Response<pb::ListProjectsResponse>, Status> {
        let who = Principal::of(&request)?.clone();
        let projects = self
            .registry
            .list()
            .await?
            .into_iter()
            .filter(|meta| self.access_allows(meta.id, &who, Permission::Read))
            .collect::<Vec<_>>();
        Ok(Response::new(pb::ListProjectsResponse {
            projects: projects.iter().map(summary).collect(),
        }))
    }

    async fn open_project(
        &self,
        request: Request<pb::OpenProjectRequest>,
    ) -> Result<Response<Self::OpenProjectStream>, Status> {
        let id = project_id(&request.get_ref().project_id)?;
        self.require_access(&request, id, Permission::Read)?;
        let data = self
            .registry
            .with(id, |h| async move { h.open().await })
            .await?;
        let items = chunks(data, self.registry.config().chunk_bytes);
        Ok(Response::new(Box::pin(tokio_stream::iter(items))))
    }

    async fn acquire_lock(
        &self,
        request: Request<pb::LockRequest>,
    ) -> Result<Response<pb::Lease>, Status> {
        self.require_compatible_write(&request)?;
        let id = project_id(&request.get_ref().project_id)?;
        let who = self.require_access(&request, id, Permission::Write)?;
        // Taking the lease is what uses a seat. Reading is never gated.
        if let Some(gate) = self.registry.license() {
            gate.admit_editor(&who.subject)?;
        }
        let grant = self
            .registry
            .with(id, |h| {
                let who = who.clone();
                async move { h.acquire(who).await }
            })
            .await?;
        Ok(Response::new(lease(id, &grant)))
    }

    async fn renew_lock(
        &self,
        request: Request<pb::RenewLockRequest>,
    ) -> Result<Response<pb::Lease>, Status> {
        self.require_compatible_write(&request)?;
        let id = project_id(&request.get_ref().project_id)?;
        let who = self.require_access(&request, id, Permission::Write)?;
        let tok = token(&request.get_ref().token)?;
        let grant = self
            .registry
            .with(id, |h| {
                let (who, tok) = (who.clone(), tok.clone());
                async move { h.renew(who, tok).await }
            })
            .await?;
        Ok(Response::new(lease(id, &grant)))
    }

    async fn release_lock(
        &self,
        request: Request<pb::ReleaseLockRequest>,
    ) -> Result<Response<pb::ReleaseLockResponse>, Status> {
        let id = project_id(&request.get_ref().project_id)?;
        let who = self.require_access(&request, id, Permission::Write)?;
        let tok = token(&request.get_ref().token)?;
        self.registry
            .with(id, |h| {
                let (who, tok) = (who.clone(), tok.clone());
                async move { h.release(who, tok).await }
            })
            .await?;
        Ok(Response::new(pb::ReleaseLockResponse {}))
    }

    async fn break_lock(
        &self,
        request: Request<pb::LockRequest>,
    ) -> Result<Response<pb::ReleaseLockResponse>, Status> {
        let who = Principal::of(&request)?.clone();
        if !who.admin {
            return Err(ServerError::NotAdmin.into());
        }
        let id = project_id(&request.get_ref().project_id)?;
        self.registry
            .with(id, |h| {
                let who = who.clone();
                async move { h.break_lock(who).await }
            })
            .await?;
        Ok(Response::new(pb::ReleaseLockResponse {}))
    }

    async fn submit_ops(
        &self,
        request: Request<pb::SubmitOpsRequest>,
    ) -> Result<Response<pb::SubmitOpsResponse>, Status> {
        self.require_compatible_write(&request)?;
        let id = project_id(&request.get_ref().project_id)?;
        let who = self.require_access(&request, id, Permission::Write)?;
        let req = request.into_inner();
        let tok = token(&req.lock_token)?;
        let uses = company_library_uses(&req.company_library_item_ids, req.ops.len())?;
        let has_uses = !uses.is_empty();
        let (base_seq, ops) = (req.base_seq, req.ops);
        let last_seq = self
            .registry
            .with(id, |h| {
                let (who, tok, ops, uses) = (who.clone(), tok.clone(), ops.clone(), uses.clone());
                async move {
                    h.submit_with_library_uses(who, tok, base_seq, ops, uses)
                        .await
                }
            })
            .await
            .map_err(|err| match err {
                ServerError::Store(StoreFault::Invalid(_)) if has_uses => {
                    Status::failed_precondition("company library item is unavailable")
                }
                other => other.into(),
            })?;
        Ok(Response::new(pb::SubmitOpsResponse { last_seq }))
    }

    async fn get_project_status(
        &self,
        request: Request<pb::GetProjectStatusRequest>,
    ) -> Result<Response<pb::ProjectStatus>, Status> {
        let id = project_id(&request.get_ref().project_id)?;
        self.require_access(&request, id, Permission::Read)?;
        let status = self
            .registry
            .with(id, |h| async move { h.status().await })
            .await?;
        Ok(Response::new(pb::ProjectStatus {
            last_seq: status.last_seq,
            lock_holder: status
                .lock_holder
                .map(|h| h.to_string())
                .unwrap_or_default(),
        }))
    }

    async fn verify_audit(
        &self,
        request: Request<pb::VerifyAuditRequest>,
    ) -> Result<Response<pb::VerifyAuditResponse>, Status> {
        if !Principal::of(&request)?.admin {
            return Err(ServerError::NotAdmin.into());
        }
        let raw_id = request.get_ref().project_id.trim();
        if raw_id.is_empty()
            && let Some(events) = &self.events
        {
            let report = events.verify_chain().await.map_err(ServerError::from)?;
            return Ok(Response::new(pb::VerifyAuditResponse {
                intact: report.is_intact(),
                verified_ops: report.verified,
                first_bad_seq: report.first_bad.unwrap_or(0),
                head_hash: Bytes::copy_from_slice(&report.head),
                first_bad_review_entry: 0,
            }));
        }
        let id = project_id(raw_id)?;
        let report = self.registry.verify_audit(id).await?;
        let notes = self
            .registry
            .store()
            .review_entries(id)
            .await
            .map_err(|e| missing(e, id))?;
        let bad_note = first_broken(id, &notes);
        let mut intact = report.is_intact() && bad_note.is_none();
        let mut first_bad_seq = report.first_bad.unwrap_or(0);
        if let Some(events) = &self.events {
            let event_report = events.verify_chain().await.map_err(ServerError::from)?;
            if let Some(bad) = event_report.first_bad {
                intact = false;
                if first_bad_seq == 0 {
                    first_bad_seq = bad;
                }
            }
        }
        Ok(Response::new(pb::VerifyAuditResponse {
            intact,
            verified_ops: report.verified,
            first_bad_seq,
            head_hash: Bytes::copy_from_slice(&report.head),
            first_bad_review_entry: bad_note.unwrap_or(0),
        }))
    }

    async fn get_risks(
        &self,
        request: Request<pb::GetRisksRequest>,
    ) -> Result<Response<pb::GetRisksResponse>, Status> {
        let id = project_id(&request.get_ref().project_id)?;
        self.require_access(&request, id, Permission::Read)?;
        let report = self
            .registry
            .with(id, |h| async move { h.risks().await })
            .await?;
        Ok(Response::new(pb::GetRisksResponse {
            as_of_seq: report.as_of_seq,
            threats: risk_entries(&report),
        }))
    }

    async fn who_am_i(
        &self,
        request: Request<pb::WhoAmIRequest>,
    ) -> Result<Response<pb::WhoAmIResponse>, Status> {
        let who = Principal::of(&request)?;
        let display_name = match (who.method, &self.accounts) {
            (AuthMethod::Password, Some(a)) => a.display_name(&who.subject),
            _ => None,
        }
        .unwrap_or_else(|| who.subject.to_string());
        Ok(Response::new(pb::WhoAmIResponse {
            subject: who.subject.to_string(),
            display_name,
            admin: who.admin,
            method: who.method.as_str().to_owned(),
        }))
    }

    async fn log_out(
        &self,
        request: Request<pb::LogOutRequest>,
    ) -> Result<Response<pb::LogOutResponse>, Status> {
        let who = Principal::of(&request)?;
        let headers = request.metadata().clone().into_headers();
        if who.method == AuthMethod::Password
            && let Some(accounts) = &self.accounts
            && let Some(token) = bearer(&headers)
        {
            accounts.log_out(token).await?;
        }
        Ok(Response::new(pb::LogOutResponse {}))
    }

    async fn change_password(
        &self,
        request: Request<pb::ChangePasswordRequest>,
    ) -> Result<Response<pb::ChangePasswordResponse>, Status> {
        let who = Principal::of(&request)?.clone();
        if who.method != AuthMethod::Password {
            return Err(password_login_off());
        }
        let accounts = self.accounts()?;
        let headers = request.metadata().clone().into_headers();
        let keep = bearer(&headers).map(str::to_owned);
        let req = request.into_inner();
        accounts
            .change_password(
                &who.subject,
                &req.current_password,
                &req.new_password,
                keep.as_deref(),
            )
            .await?;
        Ok(Response::new(pb::ChangePasswordResponse {}))
    }

    async fn get_server_settings(
        &self,
        request: Request<pb::GetServerSettingsRequest>,
    ) -> Result<Response<pb::ServerSettings>, Status> {
        Principal::of(&request)?;
        Ok(Response::new(self.server_settings()))
    }

    async fn set_password_login(
        &self,
        request: Request<pb::SetPasswordLoginRequest>,
    ) -> Result<Response<pb::ServerSettings>, Status> {
        let (accounts, who) = self.admin_accounts(&request)?;
        accounts
            .set_password_login(&who.subject, request.get_ref().enabled)
            .await?;
        Ok(Response::new(self.server_settings()))
    }

    async fn list_events(
        &self,
        request: Request<pb::ListEventsRequest>,
    ) -> Result<Response<pb::ListEventsResponse>, Status> {
        let who = Principal::of(&request)?.clone();
        if !who.admin {
            return Err(ServerError::NotAdmin.into());
        }
        let log = self.events.as_ref().ok_or_else(no_event_log)?;
        let limit = match request.get_ref().limit {
            0 => DEFAULT_EVENTS,
            n => usize::try_from(n).unwrap_or(usize::MAX),
        };
        let events = log
            .recent(limit)
            .await
            .map_err(crate::accounts::AccountError::from)?;
        Ok(Response::new(pb::ListEventsResponse {
            events: events
                .into_iter()
                .map(|e| pb::EventInfo {
                    at_ms: e.at_ms,
                    actor: e.actor,
                    kind: e.kind.as_str().to_owned(),
                    target: e.target,
                    detail: e.detail,
                })
                .collect(),
        }))
    }

    async fn list_sessions(
        &self,
        request: Request<pb::ListSessionsRequest>,
    ) -> Result<Response<pb::ListSessionsResponse>, Status> {
        let (accounts, _) = self.admin_accounts(&request)?;
        Ok(Response::new(pb::ListSessionsResponse {
            sessions: accounts
                .list_sessions()
                .iter()
                .map(|s| pb::SessionInfo {
                    id: s.key.id(),
                    username: s.username.clone(),
                    client_name: s.client_name.clone(),
                    created_ms: s.created_ms,
                    expires_ms: s.expires_ms,
                })
                .collect(),
        }))
    }

    async fn revoke_session(
        &self,
        request: Request<pb::RevokeSessionRequest>,
    ) -> Result<Response<pb::RevokeSessionResponse>, Status> {
        let (accounts, who) = self.admin_accounts(&request)?;
        accounts
            .revoke_session(&who.subject, &request.get_ref().id)
            .await?;
        Ok(Response::new(pb::RevokeSessionResponse {}))
    }

    async fn list_users(
        &self,
        request: Request<pb::ListUsersRequest>,
    ) -> Result<Response<pb::ListUsersResponse>, Status> {
        let (accounts, _) = self.admin_accounts(&request)?;
        Ok(Response::new(pb::ListUsersResponse {
            users: accounts
                .list_users()
                .iter()
                .map(|(u, n)| user_info(u, *n))
                .collect(),
        }))
    }

    async fn create_user(
        &self,
        request: Request<pb::CreateUserRequest>,
    ) -> Result<Response<pb::UserInfo>, Status> {
        let (accounts, who) = self.admin_accounts(&request)?;
        let req = request.get_ref();
        let user = accounts
            .create_user(
                &who.subject,
                &req.username,
                &req.display_name,
                &req.password,
                req.admin,
            )
            .await?;
        Ok(Response::new(user_info(&user, 0)))
    }

    async fn update_user(
        &self,
        request: Request<pb::UpdateUserRequest>,
    ) -> Result<Response<pb::UserInfo>, Status> {
        let (accounts, who) = self.admin_accounts(&request)?;
        let req = request.into_inner();
        let change = UserUpdate {
            display_name: req.display_name,
            admin: req.admin,
            disabled: req.disabled,
            password: req.password,
        };
        let user = accounts
            .update_user(&who.subject, &req.username, change)
            .await?;
        let sessions = accounts.user(&user.username).map_or(0, |(_, n)| n);
        Ok(Response::new(user_info(&user, sessions)))
    }

    async fn delete_user(
        &self,
        request: Request<pb::DeleteUserRequest>,
    ) -> Result<Response<pb::DeleteUserResponse>, Status> {
        let (accounts, who) = self.admin_accounts(&request)?;
        if crate::accounts::normalize_username(&request.get_ref().username)
            .is_ok_and(|u| *u == *who.subject)
        {
            return Err(Status::failed_precondition(
                "you cannot delete your own account",
            ));
        }
        accounts
            .delete_user(&who.subject, &request.get_ref().username)
            .await?;
        Ok(Response::new(pb::DeleteUserResponse {}))
    }

    async fn create_baseline(
        &self,
        request: Request<pb::CreateBaselineRequest>,
    ) -> Result<Response<pb::BaselineInfo>, Status> {
        self.require_compatible_write(&request)?;
        let req = request.get_ref();
        let id = project_id(&req.project_id)?;
        let who = self.require_access(&request, id, Permission::Write)?;
        let meta = self
            .registry
            .create_baseline(id, &req.name, &who.subject)
            .await?;
        self.audit(
            &who,
            AuditKind::BaselineCreated,
            &id.to_string(),
            &meta.id.to_string(),
        )
        .await;
        Ok(Response::new(baseline_info(&meta)))
    }

    async fn list_baselines(
        &self,
        request: Request<pb::ListBaselinesRequest>,
    ) -> Result<Response<pb::ListBaselinesResponse>, Status> {
        let id = project_id(&request.get_ref().project_id)?;
        self.require_access(&request, id, Permission::Read)?;
        let list = self
            .registry
            .store()
            .list_baselines(id)
            .await
            .map_err(|e| missing(e, id))?;
        Ok(Response::new(pb::ListBaselinesResponse {
            baselines: list.iter().map(baseline_info).collect(),
        }))
    }

    async fn get_baseline(
        &self,
        request: Request<pb::GetBaselineRequest>,
    ) -> Result<Response<Self::GetBaselineStream>, Status> {
        let req = request.get_ref();
        let id = project_id(&req.project_id)?;
        self.require_access(&request, id, Permission::Read)?;
        let baseline: uuid::Uuid = req
            .baseline_id
            .parse()
            .map_err(|_| ServerError::InvalidRequest("baseline id"))?;
        let (meta, snapshot) = self
            .registry
            .store()
            .load_baseline(id, baseline)
            .await
            .map_err(|e| missing(e, id))?
            .ok_or(ServerError::InvalidRequest("unknown baseline"))?;
        let header = pb::OpenProjectHeader {
            project: None,
            last_seq: meta.seq,
            snapshot_bytes: snapshot.len() as u64,
            lock_holder: String::new(),
        };
        let items = chunk_snapshot(
            header,
            &Bytes::from(snapshot),
            self.registry.config().chunk_bytes,
        );
        Ok(Response::new(Box::pin(tokio_stream::iter(items))))
    }

    async fn put_figure(
        &self,
        request: Request<pb::PutFigureRequest>,
    ) -> Result<Response<pb::FigureInfo>, Status> {
        self.require_compatible_write(&request)?;
        let id = project_id(&request.get_ref().project_id)?;
        let who = self.require_access(&request, id, Permission::Write)?;
        let req = request.into_inner();
        let tok = token(&req.lock_token)?;
        let max_bytes = self.registry.config().max_figure_bytes;
        let mut total = 0usize;
        for chunk in &req.chunks {
            total = total.saturating_add(chunk.len());
            if total > max_bytes {
                return Err(ServerError::QuotaExceeded(format!(
                    "figure exceeds maximum size of {max_bytes} bytes"
                ))
                .into());
            }
        }
        let mut raw = Vec::with_capacity(total);
        for chunk in &req.chunks {
            raw.extend_from_slice(chunk);
        }
        let meta = self
            .registry
            .put_figure(
                id,
                who,
                tok,
                &req.caption,
                &req.target,
                &req.media_type,
                &raw,
            )
            .await?;
        Ok(Response::new(figure_info(&meta)))
    }

    async fn list_figures(
        &self,
        request: Request<pb::ListFiguresRequest>,
    ) -> Result<Response<pb::ListFiguresResponse>, Status> {
        let id = project_id(&request.get_ref().project_id)?;
        self.require_access(&request, id, Permission::Read)?;
        let list = self
            .registry
            .store()
            .list_figures(id)
            .await
            .map_err(|e| missing(e, id))?;
        Ok(Response::new(pb::ListFiguresResponse {
            figures: list.iter().map(figure_info).collect(),
        }))
    }

    async fn get_figure(
        &self,
        request: Request<pb::GetFigureRequest>,
    ) -> Result<Response<Self::GetFigureStream>, Status> {
        let req = request.get_ref();
        let id = project_id(&req.project_id)?;
        self.require_access(&request, id, Permission::Read)?;
        let figure_id: uuid::Uuid = req
            .figure_id
            .parse()
            .map_err(|_| ServerError::InvalidRequest("figure id"))?;
        let (meta, bytes) = self
            .registry
            .store()
            .load_figure(id, figure_id)
            .await
            .map_err(|e| missing(e, id))?
            .ok_or(ServerError::InvalidRequest("unknown figure"))?;
        let items = chunk_figure(
            figure_info(&meta),
            &Bytes::from(bytes),
            self.registry.config().chunk_bytes,
        );
        Ok(Response::new(Box::pin(tokio_stream::iter(items))))
    }

    async fn update_figure(
        &self,
        request: Request<pb::UpdateFigureRequest>,
    ) -> Result<Response<pb::FigureInfo>, Status> {
        self.require_compatible_write(&request)?;
        let req = request.get_ref();
        let id = project_id(&req.project_id)?;
        let who = self.require_access(&request, id, Permission::Write)?;
        let tok = token(&req.lock_token)?;
        let figure_id: uuid::Uuid = req
            .figure_id
            .parse()
            .map_err(|_| ServerError::InvalidRequest("figure id"))?;
        let meta = self
            .registry
            .update_figure(id, who, tok, figure_id, &req.caption, &req.target)
            .await?;
        Ok(Response::new(figure_info(&meta)))
    }

    async fn delete_figure(
        &self,
        request: Request<pb::DeleteFigureRequest>,
    ) -> Result<Response<pb::DeleteFigureResponse>, Status> {
        self.require_compatible_write(&request)?;
        let req = request.get_ref();
        let id = project_id(&req.project_id)?;
        let who = self.require_access(&request, id, Permission::Write)?;
        let tok = token(&req.lock_token)?;
        let figure_id: uuid::Uuid = req
            .figure_id
            .parse()
            .map_err(|_| ServerError::InvalidRequest("figure id"))?;
        self.registry.delete_figure(id, who, tok, figure_id).await?;
        Ok(Response::new(pb::DeleteFigureResponse {}))
    }

    async fn rename_project(
        &self,
        request: Request<pb::RenameProjectRequest>,
    ) -> Result<Response<pb::ProjectSummary>, Status> {
        self.require_compatible_write(&request)?;
        let req = request.get_ref();
        let id = project_id(&req.project_id)?;
        let who = self.require_access(&request, id, Permission::Write)?;
        let tok = token(&req.lock_token)?;
        let name = self.registry.check_name(&req.name)?.to_owned();
        let meta = self
            .registry
            .with(id, |h| {
                let (who, tok, name) = (who.clone(), tok.clone(), name.clone());
                async move { h.rename(who, tok, name).await }
            })
            .await?;
        Ok(Response::new(summary(&meta)))
    }

    async fn delete_project(
        &self,
        request: Request<pb::DeleteProjectRequest>,
    ) -> Result<Response<pb::DeleteProjectResponse>, Status> {
        self.require_compatible_write(&request)?;
        let who = Principal::of(&request)?.clone();
        if !who.admin {
            return Err(ServerError::NotAdmin.into());
        }
        let id = project_id(&request.get_ref().project_id)?;
        self.registry.delete(id).await?;
        self.audit(&who, AuditKind::ProjectDeleted, &id.to_string(), "")
            .await;
        Ok(Response::new(pb::DeleteProjectResponse {}))
    }

    async fn list_history(
        &self,
        request: Request<pb::ListHistoryRequest>,
    ) -> Result<Response<pb::ListHistoryResponse>, Status> {
        let req = request.get_ref();
        let id = project_id(&req.project_id)?;
        self.require_access(&request, id, Permission::Read)?;
        let max = self.registry.config().max_history;
        let limit = match req.limit {
            0 => max,
            n => (n as usize).min(max),
        };
        let ops = self
            .registry
            .store()
            .recent_ops(id, limit)
            .await
            .map_err(|e| missing(e, id))?;
        Ok(Response::new(pb::ListHistoryResponse {
            entries: ops
                .iter()
                .map(|o| pb::HistoryEntry {
                    seq: o.seq,
                    actor: o.actor.clone(),
                    timestamp_ms: o.timestamp_ms,
                    kind: op_kind(&o.op),
                })
                .collect(),
        }))
    }

    async fn add_review_entry(
        &self,
        request: Request<pb::AddReviewEntryRequest>,
    ) -> Result<Response<pb::ReviewEntry>, Status> {
        self.require_compatible_write(&request)?;
        let id = project_id(&request.get_ref().project_id)?;
        let who = self.require_access(&request, id, Permission::Review)?;
        if let Some(gate) = self.registry.license() {
            gate.allows_writing()?;
        }
        let req = request.into_inner();
        let kind = match pb::ReviewKind::try_from(req.kind) {
            Ok(pb::ReviewKind::Note) => ReviewKind::Note,
            Ok(pb::ReviewKind::Resolve) => ReviewKind::Resolve,
            Ok(pb::ReviewKind::Reopen) => ReviewKind::Reopen,
            _ => return Err(ServerError::InvalidRequest("review kind").into()),
        };
        let entry_id = uuid::Uuid::now_v7();
        let thread = if req.thread_id.is_empty() {
            entry_id
        } else {
            uuid::Uuid::parse_str(&req.thread_id)
                .map_err(|_| ServerError::InvalidRequest("thread id"))?
        };
        let status = self
            .registry
            .with(id, |h| async move { h.status().await })
            .await?;
        if req.op_seq > status.last_seq {
            return Err(ServerError::InvalidRequest("op sequence").into());
        }
        let draft = ReviewDraft {
            project: id,
            id: entry_id,
            thread,
            kind,
            target: req.target,
            op_seq: req.op_seq,
            author: who.subject.to_string(),
            created_ms: (self.registry.config().wall_clock)(),
            text: req.text.replace("\r\n", "\n"),
        };
        let stored =
            self.registry
                .store()
                .append_review(draft)
                .await
                .map_err(|fault| match fault {
                    StoreFault::Invalid(_) => ServerError::InvalidRequest("review entry"),
                    StoreFault::QuotaExceeded(why) => ServerError::QuotaExceeded(why),
                    other => missing(other, id),
                })?;
        Ok(Response::new(review_entry(&stored)))
    }

    async fn list_review_entries(
        &self,
        request: Request<pb::ListReviewEntriesRequest>,
    ) -> Result<Response<pb::ListReviewEntriesResponse>, Status> {
        let id = project_id(&request.get_ref().project_id)?;
        let who = self.require_access(&request, id, Permission::Read)?;
        let can_add = self.access_allows(id, &who, Permission::Review)
            && self
                .registry
                .license()
                .is_none_or(|gate| gate.allows_writing().is_ok());
        let record = self
            .registry
            .store()
            .review_entries(id)
            .await
            .map_err(|e| missing(e, id))?;
        let intact = first_broken(id, &record).is_none();
        let mut response = pb::ListReviewEntriesResponse {
            intact,
            can_add,
            entries: record.iter().map(review_entry).collect(),
            ..Default::default()
        };
        if intact
            && request.get_ref().include_change_status
            && let Some((through, changes)) = self.review_changes(id, &record).await
        {
            response.change_through_seq = Some(through);
            response.target_last_changed = changes;
        }
        Ok(Response::new(response))
    }

    async fn record_export(
        &self,
        request: Request<pb::RecordExportRequest>,
    ) -> Result<Response<pb::RecordExportResponse>, Status> {
        let req = request.get_ref();
        let id = project_id(&req.project_id)?;
        let who = self.require_access(&request, id, Permission::Read)?;
        let kind = req.kind.as_str();
        if kind.is_empty()
            || kind.len() > MAX_EXPORT_KIND_BYTES
            || !kind.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return Err(ServerError::InvalidRequest("export kind").into());
        }
        let detail = req.detail.as_str();
        if !detail.is_empty()
            && (detail.len() > MAX_EXPORT_DETAIL_BYTES
                || !detail.bytes().all(|b| b.is_ascii_graphic() || b == b' '))
        {
            return Err(ServerError::InvalidRequest("export detail").into());
        }
        let recorded = if detail.is_empty() {
            kind.to_owned()
        } else {
            format!("{kind} ({detail})")
        };
        self.audit(&who, AuditKind::Export, &id.to_string(), &recorded)
            .await;
        Ok(Response::new(pb::RecordExportResponse {}))
    }

    async fn list_company_library(
        &self,
        request: Request<pb::ListCompanyLibraryRequest>,
    ) -> Result<Response<pb::ListCompanyLibraryResponse>, Status> {
        self.company_list(&request).await.map(Response::new)
    }

    async fn get_company_library_item(
        &self,
        request: Request<pb::GetCompanyLibraryItemRequest>,
    ) -> Result<Response<pb::GetCompanyLibraryItemResponse>, Status> {
        self.company_get(&request).await.map(Response::new)
    }

    async fn create_company_library_draft(
        &self,
        request: Request<pb::CreateCompanyLibraryDraftRequest>,
    ) -> Result<Response<pb::CompanyLibrarySummary>, Status> {
        self.company_create(&request).await.map(Response::new)
    }

    async fn set_company_library_state(
        &self,
        request: Request<pb::SetCompanyLibraryStateRequest>,
    ) -> Result<Response<pb::CompanyLibrarySummary>, Status> {
        self.company_set_state(&request).await.map(Response::new)
    }

    async fn list_memberships(
        &self,
        request: Request<pb::ListMembershipsRequest>,
    ) -> Result<Response<pb::ListMembershipsResponse>, Status> {
        let req = request.get_ref();
        let id = project_id(&req.project_id)?;
        self.require_access(&request, id, Permission::Read)?;
        let rows = self
            .registry
            .store()
            .project_memberships(id)
            .await
            .map_err(ServerError::from)?;
        Ok(Response::new(pb::ListMembershipsResponse {
            memberships: rows
                .iter()
                .map(|row| pb::MembershipInfo {
                    member: row.member.clone(),
                    role: row.role.clone(),
                })
                .collect(),
        }))
    }

    async fn set_membership(
        &self,
        request: Request<pb::SetMembershipRequest>,
    ) -> Result<Response<pb::MembershipInfo>, Status> {
        let who = Principal::of(&request)?.clone();
        let req = request.get_ref();
        let id = project_id(&req.project_id)?;
        if !self.access_allows(id, &who, Permission::Manage) {
            return Err(ServerError::NotAuthorized.into());
        }
        let member = Member::parse(&req.member).ok_or(ServerError::InvalidRequest("member"))?;
        let member = self.qualified_member(member)?;
        if !check_role(&req.role) {
            return Err(ServerError::InvalidRequest("role").into());
        }
        // Assigning the admin or methodology-owner role is a server-admin
        // act, so a project owner cannot escalate a member to it.
        if (req.role == "admin" || req.role == "methodology_owner") && !who.admin {
            return Err(ServerError::NotAuthorized.into());
        }
        if !is_owner(&req.role) && self.is_last_owner(id, member.as_str()).await? {
            return Err(ServerError::InvalidRequest("the last owner must stay an owner").into());
        }
        let membership = ProjectMembership {
            project: id,
            member: member.as_str().to_owned(),
            role: req.role.clone(),
        };
        self.registry
            .store()
            .set_membership(&membership)
            .await
            .map_err(ServerError::from)?;
        self.access.set(&membership);
        self.audit(
            &who,
            AuditKind::MembershipChanged,
            &id.to_string(),
            &format!("{}:{}", membership.member, membership.role),
        )
        .await;
        Ok(Response::new(pb::MembershipInfo {
            member: membership.member,
            role: membership.role,
        }))
    }

    async fn remove_membership(
        &self,
        request: Request<pb::RemoveMembershipRequest>,
    ) -> Result<Response<pb::RemoveMembershipResponse>, Status> {
        let who = Principal::of(&request)?.clone();
        let req = request.get_ref();
        let id = project_id(&req.project_id)?;
        if !self.access_allows(id, &who, Permission::Manage) {
            return Err(ServerError::NotAuthorized.into());
        }
        let member = Member::parse(&req.member).ok_or(ServerError::InvalidRequest("member"))?;
        if self.is_last_owner(id, member.as_str()).await? {
            return Err(ServerError::InvalidRequest("last owner cannot be removed").into());
        }
        let removed = self
            .registry
            .store()
            .remove_membership(id, member.as_str())
            .await
            .map_err(ServerError::from)?;
        if !removed {
            return Err(ServerError::InvalidRequest("unknown member").into());
        }
        self.access.remove(id, member.as_str());
        self.audit(
            &who,
            AuditKind::MembershipRemoved,
            &id.to_string(),
            member.as_str(),
        )
        .await;
        Ok(Response::new(pb::RemoveMembershipResponse {}))
    }

    async fn set_connector(
        &self,
        request: Request<pb::SetConnectorRequest>,
    ) -> Result<Response<pb::ConnectorInfo>, Status> {
        let who = Principal::of(&request)?.clone();
        let reg = self
            .connectors
            .as_ref()
            .ok_or_else(|| Status::failed_precondition("connectors not enabled"))?;
        let req = request.into_inner();
        let (kind, creds) = match req.kind.as_str() {
            "jira_cloud" => (
                ConnectorKind::JiraCloud,
                ConnectorCredentials::JiraCloud {
                    email: req.email,
                    api_token: req.secret_token,
                },
            ),
            "jira_data_center" => (
                ConnectorKind::JiraDataCenter,
                ConnectorCredentials::JiraDataCenter {
                    personal_access_token: req.secret_token,
                },
            ),
            _ => return Err(Status::invalid_argument("unknown connector kind")),
        };
        let summary = reg
            .set_connector(
                &who,
                &req.id,
                kind,
                &req.base_url,
                req.timeout_ms,
                req.enabled,
                &creds,
            )
            .await
            .map_err(connector_status)?;
        Ok(Response::new(connector_info(summary)))
    }

    async fn remove_connector(
        &self,
        request: Request<pb::RemoveConnectorRequest>,
    ) -> Result<Response<pb::RemoveConnectorResponse>, Status> {
        let who = Principal::of(&request)?.clone();
        let reg = self
            .connectors
            .as_ref()
            .ok_or_else(|| Status::failed_precondition("connectors not enabled"))?;
        reg.remove_connector(&who, &request.into_inner().id)
            .await
            .map_err(connector_status)?;
        Ok(Response::new(pb::RemoveConnectorResponse {}))
    }

    async fn list_connectors(
        &self,
        request: Request<pb::ListConnectorsRequest>,
    ) -> Result<Response<pb::ListConnectorsResponse>, Status> {
        let who = Principal::of(&request)?;
        if !who.admin {
            return Err(Status::permission_denied("admin permission required"));
        }
        let reg = self
            .connectors
            .as_ref()
            .ok_or_else(|| Status::failed_precondition("connectors not enabled"))?;
        let connectors = reg
            .list_connectors()
            .into_iter()
            .map(connector_info)
            .collect();
        Ok(Response::new(pb::ListConnectorsResponse { connectors }))
    }

    async fn set_project_connector_mapping(
        &self,
        request: Request<pb::SetProjectConnectorMappingRequest>,
    ) -> Result<Response<pb::SetProjectConnectorMappingResponse>, Status> {
        let who = Principal::of(&request)?.clone();
        let reg = self
            .connectors
            .as_ref()
            .ok_or_else(|| Status::failed_precondition("connectors not enabled"))?;
        let req = request.into_inner();
        let id = project_id(&req.project_id)?;
        let extra_fields: BTreeMap<String, String> = req.extra_fields.into_iter().collect();
        reg.set_project_mapping(
            &who,
            ProjectMapping {
                project_id: id,
                connector_id: req.connector_id,
                remote_project_key: req.remote_project_key,
                requirement_issue_type: req.requirement_issue_type,
                control_issue_type: req.control_issue_type,
                extra_fields,
            },
        )
        .await
        .map_err(connector_status)?;
        Ok(Response::new(pb::SetProjectConnectorMappingResponse {}))
    }

    async fn push_connector_item(
        &self,
        request: Request<pb::PushConnectorItemRequest>,
    ) -> Result<Response<pb::PushConnectorItemResponse>, Status> {
        self.require_compatible_write(&request)?;
        let id = project_id(&request.get_ref().project_id)?;
        let who = self.require_access(&request, id, Permission::Write)?;
        let jira = self
            .jira
            .as_ref()
            .ok_or_else(|| Status::failed_precondition("connectors not enabled"))?
            .clone();
        let req = request.into_inner();
        let tok = token(&req.lock_token)?;
        let target = parse_push_target(&req.target_kind, &req.target_id)?;

        let open = self
            .registry
            .with(id, |h| async move { h.open().await })
            .await?;
        let meth = Arc::clone(
            &self
                .registry
                .methodologies()
                .get(&open.meta.methodology_key)
                .ok_or_else(|| Status::internal("unknown project methodology"))?
                .methodology,
        );
        let project = Project::load(Cursor::new(&open.snapshot), Arc::clone(&meth))
            .map_err(|e| Status::internal(e.to_string()))?;

        let now_ms = crate::config::system_clock_ms();
        let outcome = jira
            .push_and_link(id, &project, target, &who.subject, now_ms)
            .await
            .map_err(connector_status)?;
        let codec = OpCodec::new(meth);
        let encoded = Bytes::from(
            codec
                .encode(&outcome.op)
                .map_err(|e| Status::internal(e.to_string()))?,
        );
        let last_seq = self
            .registry
            .with(id, |h| {
                let (who, tok, ops) = (who.clone(), tok.clone(), vec![encoded.clone()]);
                async move { h.submit(who, tok, open.last_seq, ops).await }
            })
            .await?;
        Ok(Response::new(pb::PushConnectorItemResponse {
            issue_key: outcome.issue_key,
            issue_url: outcome.issue_url,
            last_seq,
        }))
    }

    async fn pull_connector_statuses(
        &self,
        request: Request<pb::PullConnectorStatusesRequest>,
    ) -> Result<Response<pb::PullConnectorStatusesResponse>, Status> {
        self.require_compatible_write(&request)?;
        let id = project_id(&request.get_ref().project_id)?;
        let who = self.require_access(&request, id, Permission::Write)?;
        let jira = self
            .jira
            .as_ref()
            .ok_or_else(|| Status::failed_precondition("connectors not enabled"))?
            .clone();
        let req = request.into_inner();
        let tok = token(&req.lock_token)?;

        let open = self
            .registry
            .with(id, |h| async move { h.open().await })
            .await?;
        let meth = Arc::clone(
            &self
                .registry
                .methodologies()
                .get(&open.meta.methodology_key)
                .ok_or_else(|| Status::internal("unknown project methodology"))?
                .methodology,
        );
        let project = Project::load(Cursor::new(&open.snapshot), Arc::clone(&meth))
            .map_err(|e| Status::internal(e.to_string()))?;

        let now_ms = crate::config::system_clock_ms();
        let outcome = jira
            .pull_statuses(id, &project, &[], &who.subject, now_ms)
            .await
            .map_err(connector_status)?;
        let last_seq = if outcome.ops.is_empty() {
            open.last_seq
        } else {
            let codec = OpCodec::new(meth);
            let encoded: Vec<Bytes> = outcome
                .ops
                .iter()
                .map(|op| {
                    codec
                        .encode(op)
                        .map(Bytes::from)
                        .map_err(|e| Status::internal(e.to_string()))
                })
                .collect::<Result<_, _>>()?;
            self.registry
                .with(id, |h| {
                    let (who, tok, ops) = (who.clone(), tok.clone(), encoded.clone());
                    async move { h.submit(who, tok, open.last_seq, ops).await }
                })
                .await?
        };
        let statuses = outcome
            .statuses
            .into_iter()
            .map(|s| pb::PulledIssueStatus {
                issue_key: s.issue_key,
                summary: s.summary,
                status: s.status,
                synced_ms: s.synced_ms,
            })
            .collect();
        Ok(Response::new(pb::PullConnectorStatusesResponse {
            statuses,
            last_seq,
        }))
    }

    async fn create_service_token(
        &self,
        request: Request<pb::CreateServiceTokenRequest>,
    ) -> Result<Response<pb::CreateServiceTokenResponse>, Status> {
        let who = Principal::of(&request)?.clone();
        let store = self
            .service_accounts
            .as_ref()
            .ok_or_else(|| Status::failed_precondition("service accounts not enabled"))?;
        let req = request.into_inner();
        let mut scopes = BTreeSet::new();
        for s in &req.scopes {
            let scope = TokenScope::parse(s)
                .ok_or_else(|| Status::invalid_argument("unknown token scope"))?;
            scopes.insert(scope);
        }
        let mut allowed = Vec::with_capacity(req.allowed_project_ids.len());
        for raw in &req.allowed_project_ids {
            allowed.push(project_id(raw)?);
        }
        let expires = (req.expires_ms > 0).then_some(req.expires_ms);
        let issued = store
            .create_token(
                &who,
                &req.name,
                scopes,
                allowed,
                crate::config::system_clock_ms(),
                expires,
            )
            .await
            .map_err(sa_status)?;
        Ok(Response::new(pb::CreateServiceTokenResponse {
            info: Some(sa_info(issued.info)),
            secret_token: issued.secret_token,
        }))
    }

    async fn list_service_tokens(
        &self,
        request: Request<pb::ListServiceTokensRequest>,
    ) -> Result<Response<pb::ListServiceTokensResponse>, Status> {
        let who = Principal::of(&request)?;
        let store = self
            .service_accounts
            .as_ref()
            .ok_or_else(|| Status::failed_precondition("service accounts not enabled"))?;
        let tokens = store
            .list_tokens(who)
            .map_err(sa_status)?
            .into_iter()
            .map(sa_info)
            .collect();
        Ok(Response::new(pb::ListServiceTokensResponse { tokens }))
    }

    async fn revoke_service_token(
        &self,
        request: Request<pb::RevokeServiceTokenRequest>,
    ) -> Result<Response<pb::RevokeServiceTokenResponse>, Status> {
        let who = Principal::of(&request)?.clone();
        let store = self
            .service_accounts
            .as_ref()
            .ok_or_else(|| Status::failed_precondition("service accounts not enabled"))?;
        store
            .revoke_token(&who, &request.into_inner().id)
            .await
            .map_err(sa_status)?;
        Ok(Response::new(pb::RevokeServiceTokenResponse {}))
    }

    async fn set_ai_gateway_enabled(
        &self,
        request: Request<pb::SetAiGatewayEnabledRequest>,
    ) -> Result<Response<pb::SetAiGatewayEnabledResponse>, Status> {
        let who = Principal::of(&request)?.clone();
        let gw = self
            .ai_gateway
            .as_ref()
            .ok_or_else(|| Status::failed_precondition("AI gateway not configured"))?;
        let enabled = request.into_inner().enabled;
        gw.set_enabled(&who, enabled).map_err(ai_status)?;
        let detail = if enabled { "on" } else { "off" };
        self.audit(&who, AuditKind::AiSwitched, "", detail).await;
        Ok(Response::new(pb::SetAiGatewayEnabledResponse { enabled }))
    }

    async fn set_ai_provider(
        &self,
        request: Request<pb::SetAiProviderRequest>,
    ) -> Result<Response<pb::AiProviderInfo>, Status> {
        let who = Principal::of(&request)?.clone();
        let gw = self
            .ai_gateway
            .as_ref()
            .ok_or_else(|| Status::failed_precondition("AI gateway not configured"))?;
        let req = request.into_inner();
        let adapter = parse_ai_adapter(&req.adapter)?;
        let summary = gw
            .set_provider(
                &who,
                &ProviderInput {
                    id: req.id,
                    adapter,
                    base_url: req.base_url,
                    model: req.model,
                    data_leaves_company: req.data_leaves_company,
                    model_license: req.model_license,
                    api_key: req.api_key,
                },
            )
            .map_err(ai_status)?;
        let leaves = if summary.data_leaves_company {
            "yes"
        } else {
            "no"
        };
        let detail = format!(
            "url={} model={} data_leaves_company={leaves}",
            summary.base_url, summary.model
        );
        self.audit(&who, AuditKind::AiProviderSet, &summary.id, &detail)
            .await;
        Ok(Response::new(ai_provider_info(summary)))
    }

    async fn list_ai_providers(
        &self,
        request: Request<pb::ListAiProvidersRequest>,
    ) -> Result<Response<pb::ListAiProvidersResponse>, Status> {
        let who = Principal::of(&request)?;
        let gw = self
            .ai_gateway
            .as_ref()
            .ok_or_else(|| Status::failed_precondition("AI gateway not configured"))?;
        let providers = gw
            .list_providers(who)
            .map_err(ai_status)?
            .into_iter()
            .map(ai_provider_info)
            .collect();
        Ok(Response::new(pb::ListAiProvidersResponse {
            enabled: gw.is_enabled(),
            providers,
            ready: gw.is_ready(),
        }))
    }

    async fn set_ai_policy(
        &self,
        request: Request<pb::SetAiPolicyRequest>,
    ) -> Result<Response<pb::SetAiPolicyResponse>, Status> {
        let who = Principal::of(&request)?.clone();
        let gw = self
            .ai_gateway
            .as_ref()
            .ok_or_else(|| Status::failed_precondition("AI gateway not configured"))?;
        let req = request.into_inner();
        let classification = parse_ai_classification(&req.classification)?;
        let feature = parse_ai_feature(&req.feature)?;
        let detail = format!(
            "{} projects: allowed={} provider={} external={}",
            req.classification, req.allowed, req.provider_id, req.allow_external_data
        );
        gw.set_policy(
            &who,
            feature,
            classification,
            PolicyRule {
                enabled: req.allowed,
                provider_id: req.provider_id,
                allow_external_data: req.allow_external_data,
            },
        )
        .map_err(ai_status)?;
        self.audit(&who, AuditKind::AiPolicySet, feature.as_str(), &detail)
            .await;
        Ok(Response::new(pb::SetAiPolicyResponse {}))
    }

    async fn set_ai_classification(
        &self,
        request: Request<pb::SetAiClassificationRequest>,
    ) -> Result<Response<pb::SetAiClassificationResponse>, Status> {
        let id = project_id(&request.get_ref().project_id)?;
        let who = self.require_access(&request, id, Permission::Read)?;
        let gw = self
            .ai_gateway
            .as_ref()
            .ok_or_else(|| Status::failed_precondition("AI gateway not configured"))?;
        let req = request.into_inner();
        let classification = parse_ai_classification(&req.classification)?;
        gw.set_classification(&who, id, classification)
            .map_err(ai_status)?;
        let detail = format!("classification={}", req.classification);
        self.audit(&who, AuditKind::AiPolicySet, &id.to_string(), &detail)
            .await;
        Ok(Response::new(pb::SetAiClassificationResponse {}))
    }

    async fn draft_ai_damage(
        &self,
        request: Request<pb::DraftAiDamageRequest>,
    ) -> Result<Response<pb::DraftAiDamageResponse>, Status> {
        let id = project_id(&request.get_ref().project_id)?;
        let who = self.require_access(&request, id, Permission::Read)?;
        let gw = self
            .ai_gateway
            .as_ref()
            .ok_or_else(|| Status::failed_precondition("AI gateway not configured"))?
            .clone();
        let req = request.into_inner();
        let (project, meth) = self.load_project_snapshot(id).await?;
        let draft = wave1::draft_damage_scenario(
            &gw,
            AiRequest {
                principal: &who,
                project_id: id,
                project: &project,
                access: &self.access,
                now_ms: crate::config::system_clock_ms(),
            },
            &req.asset_name,
            &req.hint,
        )
        .await
        .map_err(ai_status)?;
        let codec = OpCodec::new(meth);
        Ok(Response::new(pb::DraftAiDamageResponse {
            encoded_ops: encode_ops(&codec, &draft.value.ops)?,
            title: draft.value.title,
            description: draft.value.description,
            citations: draft.citations,
            audit_id: draft.audit_id,
        }))
    }

    async fn suggest_ai_threats(
        &self,
        request: Request<pb::SuggestAiThreatsRequest>,
    ) -> Result<Response<pb::SuggestAiThreatsResponse>, Status> {
        let id = project_id(&request.get_ref().project_id)?;
        let who = self.require_access(&request, id, Permission::Read)?;
        let gw = self
            .ai_gateway
            .as_ref()
            .ok_or_else(|| Status::failed_precondition("AI gateway not configured"))?
            .clone();
        let req = request.into_inner();
        let (project, meth) = self.load_project_snapshot(id).await?;
        let draft = wave1::suggest_threats(
            &gw,
            AiRequest {
                principal: &who,
                project_id: id,
                project: &project,
                access: &self.access,
                now_ms: crate::config::system_clock_ms(),
            },
            &req.scope_hint,
        )
        .await
        .map_err(ai_status)?;
        let codec = OpCodec::new(meth);
        let still_open = wave1::still_open(&project, &draft.value);
        Ok(Response::new(pb::SuggestAiThreatsResponse {
            still_open: u32::try_from(still_open).unwrap_or(u32::MAX),
            suggestions: draft
                .value
                .into_iter()
                .map(|s| {
                    Ok(pb::AiThreatSuggestion {
                        encoded_ops: encode_ops(&codec, &s.ops)?,
                        name: s.name,
                        stride_category: s.category,
                        rationale: s.rationale,
                        asset_id: s.asset.to_string(),
                        asset_name: s.asset_name,
                    })
                })
                .collect::<Result<_, Status>>()?,
            citations: draft.citations,
            audit_id: draft.audit_id,
        }))
    }

    async fn propose_ai_missed(
        &self,
        request: Request<pb::ProposeAiMissedRequest>,
    ) -> Result<Response<pb::ProposeAiMissedResponse>, Status> {
        let id = project_id(&request.get_ref().project_id)?;
        let who = self.require_access(&request, id, Permission::Read)?;
        let gw = self
            .ai_gateway
            .as_ref()
            .ok_or_else(|| Status::failed_precondition("AI gateway not configured"))?
            .clone();
        let req = request.into_inner();
        let what = match &*req.kind {
            "threats" => Missed::Threats,
            "damages" => Missed::Damages,
            "threat_reasons" => Missed::ThreatReasons,
            "damage_reasons" => Missed::DamageReasons,
            "paths" => {
                let invalid = || Status::invalid_argument("invalid threat_id");
                let uuid = uuid::Uuid::parse_str(&req.threat_id).map_err(|_| invalid())?;
                Missed::Paths(ThreatId::from_uuid(uuid).map_err(|_| invalid())?)
            }
            _ => return Err(Status::invalid_argument("unknown kind of proposal")),
        };
        let (project, meth) = self.load_project_snapshot(id).await?;
        let found = propose_missed(
            &gw,
            AiRequest {
                principal: &who,
                project_id: id,
                project: &project,
                access: &self.access,
                now_ms: crate::config::system_clock_ms(),
            },
            what,
            &req.seen,
        )
        .await
        .map_err(ai_status)?;
        let codec = OpCodec::new(meth);
        Ok(Response::new(pb::ProposeAiMissedResponse {
            setup_ops: encode_ops(&codec, &found.value.setup)?,
            ideas: found
                .value
                .ideas
                .into_iter()
                .map(|idea| {
                    Ok(pb::AiIdea {
                        encoded_ops: encode_ops(&codec, &idea.ops)?,
                        title: idea.title,
                        about: idea.about,
                        story: idea.story,
                        reason: idea.reason,
                    })
                })
                .collect::<Result<_, Status>>()?,
            audit_id: found.audit_id,
        }))
    }

    async fn draft_ai_rating_rationale(
        &self,
        request: Request<pb::DraftAiRatingRationaleRequest>,
    ) -> Result<Response<pb::DraftAiRatingRationaleResponse>, Status> {
        let id = project_id(&request.get_ref().project_id)?;
        let who = self.require_access(&request, id, Permission::Read)?;
        let gw = self
            .ai_gateway
            .as_ref()
            .ok_or_else(|| Status::failed_precondition("AI gateway not configured"))?
            .clone();
        let req = request.into_inner();
        let (project, _) = self.load_project_snapshot(id).await?;
        let draft = wave1::draft_rating_rationale(
            &gw,
            AiRequest {
                principal: &who,
                project_id: id,
                project: &project,
                access: &self.access,
                now_ms: crate::config::system_clock_ms(),
            },
            &req.subject_name,
            &req.rating_summary,
        )
        .await
        .map_err(ai_status)?;
        Ok(Response::new(pb::DraftAiRatingRationaleResponse {
            rationale: draft.value,
            citations: draft.citations,
            audit_id: draft.audit_id,
        }))
    }

    async fn draft_ai_report_summary(
        &self,
        request: Request<pb::DraftAiReportSummaryRequest>,
    ) -> Result<Response<pb::DraftAiReportSummaryResponse>, Status> {
        let id = project_id(&request.get_ref().project_id)?;
        let who = self.require_access(&request, id, Permission::Read)?;
        let gw = self
            .ai_gateway
            .as_ref()
            .ok_or_else(|| Status::failed_precondition("AI gateway not configured"))?
            .clone();
        let (project, _) = self.load_project_snapshot(id).await?;
        let draft = wave1::draft_report_summary(
            &gw,
            AiRequest {
                principal: &who,
                project_id: id,
                project: &project,
                access: &self.access,
                now_ms: crate::config::system_clock_ms(),
            },
        )
        .await
        .map_err(ai_status)?;
        Ok(Response::new(pb::DraftAiReportSummaryResponse {
            summary: draft.value.summary,
            engine_counts: Some(pb::AiEngineCounts {
                components: draft.value.engine_counts.components as u64,
                assets: draft.value.engine_counts.assets as u64,
                damage_scenarios: draft.value.engine_counts.damage_scenarios as u64,
                threat_scenarios: draft.value.engine_counts.threat_scenarios as u64,
                controls: draft.value.engine_counts.controls as u64,
                requirements: draft.value.engine_counts.requirements as u64,
            }),
            citations: draft.citations,
            audit_id: draft.audit_id,
        }))
    }

    async fn translate_ai_description(
        &self,
        request: Request<pb::TranslateAiDescriptionRequest>,
    ) -> Result<Response<pb::TranslateAiDescriptionResponse>, Status> {
        let id = project_id(&request.get_ref().project_id)?;
        let who = self.require_access(&request, id, Permission::Read)?;
        let gw = self
            .ai_gateway
            .as_ref()
            .ok_or_else(|| Status::failed_precondition("AI gateway not configured"))?
            .clone();
        let req = request.into_inner();
        let target = parse_element_ref(&req.target_kind, &req.target_id)?;
        let (project, meth) = self.load_project_snapshot(id).await?;
        let proposal = translate::translate_element_description(
            &gw,
            AiRequest {
                principal: &who,
                project_id: id,
                project: &project,
                access: &self.access,
                now_ms: crate::config::system_clock_ms(),
            },
            target,
            &req.target_lang,
        )
        .await
        .map_err(ai_status)?;
        let codec = OpCodec::new(meth);
        Ok(Response::new(pb::TranslateAiDescriptionResponse {
            encoded_op: encode_op(&codec, &proposal.value.op)?,
            target_lang: proposal.value.lang,
            translated_text: proposal.value.translated_text,
            audit_id: proposal.audit_id,
        }))
    }

    async fn record_ai_decision(
        &self,
        request: Request<pb::RecordAiDecisionRequest>,
    ) -> Result<Response<pb::RecordAiDecisionResponse>, Status> {
        let who = Principal::of(&request)?.clone();
        let gw = self
            .ai_gateway
            .as_ref()
            .ok_or_else(|| Status::failed_precondition("AI gateway not configured"))?;
        let req = request.into_inner();
        let decision = if req.accepted {
            AiDecision::Accepted
        } else {
            AiDecision::Rejected
        };
        if !gw.record_decision(&who, req.audit_id, decision) {
            return Err(Status::not_found("AI audit entry not found"));
        }
        Ok(Response::new(pb::RecordAiDecisionResponse {}))
    }
}

impl<S: ProjectStore> AegisService<S> {
    async fn load_project_snapshot(
        &self,
        id: ProjectId,
    ) -> Result<(Project, Arc<aegis_model::Methodology>), Status> {
        let open = self
            .registry
            .with(id, |h| async move { h.open().await })
            .await?;
        let meth = Arc::clone(
            &self
                .registry
                .methodologies()
                .get(&open.meta.methodology_key)
                .ok_or_else(|| Status::internal("unknown project methodology"))?
                .methodology,
        );
        let project = Project::load(Cursor::new(&open.snapshot), Arc::clone(&meth))
            .map_err(|e| Status::internal(e.to_string()))?;
        Ok((project, meth))
    }
}

fn encode_op(codec: &OpCodec, op: &Op) -> Result<bytes::Bytes, Status> {
    codec
        .encode(op)
        .map(Into::into)
        .map_err(|e| Status::internal(e.to_string()))
}

fn encode_ops(codec: &OpCodec, ops: &[Op]) -> Result<Vec<bytes::Bytes>, Status> {
    ops.iter().map(|op| encode_op(codec, op)).collect()
}

fn ai_provider_info(s: ProviderSummary) -> pb::AiProviderInfo {
    pb::AiProviderInfo {
        id: s.id,
        adapter: match s.adapter {
            ProviderAdapter::OpenAiCompatible => "openai_compatible".into(),
            ProviderAdapter::AnthropicMessages => "anthropic_messages".into(),
        },
        base_url: s.base_url,
        model: s.model,
        data_leaves_company: s.data_leaves_company,
        model_license: s.model_license,
    }
}

fn parse_ai_adapter(raw: &str) -> Result<ProviderAdapter, Status> {
    match raw {
        "openai_compatible" => Ok(ProviderAdapter::OpenAiCompatible),
        "anthropic_messages" | "anthropic" => Ok(ProviderAdapter::AnthropicMessages),
        _ => Err(Status::invalid_argument("unknown AI provider adapter")),
    }
}

fn parse_ai_classification(raw: &str) -> Result<ProjectClassification, Status> {
    match raw {
        "public" => Ok(ProjectClassification::Public),
        "internal" => Ok(ProjectClassification::Internal),
        "confidential" => Ok(ProjectClassification::Confidential),
        "restricted" => Ok(ProjectClassification::Restricted),
        _ => Err(Status::invalid_argument("unknown project classification")),
    }
}

fn parse_ai_feature(raw: &str) -> Result<AiFeature, Status> {
    AiFeature::ALL
        .into_iter()
        .find(|f| f.as_str() == raw)
        .ok_or_else(|| Status::invalid_argument("unknown AI feature"))
}

fn parse_element_ref(kind: &str, id_str: &str) -> Result<ElementRef, Status> {
    match kind {
        "project" => return Ok(ElementRef::Project),
        "item_description" => return Ok(ElementRef::ItemDescription),
        "item_scope" => return Ok(ElementRef::ItemScope),
        _ => {}
    }
    let uuid = uuid::Uuid::parse_str(id_str)
        .map_err(|_| Status::invalid_argument("invalid target_id UUID"))?;
    let map_err = |_| Status::invalid_argument("invalid target_id");
    match kind {
        "asset" => Ok(ElementRef::Asset(
            AssetId::from_uuid(uuid).map_err(map_err)?,
        )),
        "damage" => Ok(ElementRef::Damage(
            DamageId::from_uuid(uuid).map_err(map_err)?,
        )),
        "threat" => Ok(ElementRef::Threat(
            ThreatId::from_uuid(uuid).map_err(map_err)?,
        )),
        "tree" => Ok(ElementRef::Tree(TreeId::from_uuid(uuid).map_err(map_err)?)),
        "control" => Ok(ElementRef::Control(
            ControlId::from_uuid(uuid).map_err(map_err)?,
        )),
        "goal" => Ok(ElementRef::Goal(GoalId::from_uuid(uuid).map_err(map_err)?)),
        "claim" => Ok(ElementRef::Claim(
            ClaimId::from_uuid(uuid).map_err(map_err)?,
        )),
        "assumption" => Ok(ElementRef::Assumption(
            AssumptionId::from_uuid(uuid).map_err(map_err)?,
        )),
        "shared_step" => Ok(ElementRef::SharedStep(
            SharedStepId::from_uuid(uuid).map_err(map_err)?,
        )),
        "component" => Ok(ElementRef::Component(
            ComponentId::from_uuid(uuid).map_err(map_err)?,
        )),
        "interface" => Ok(ElementRef::Interface(
            InterfaceId::from_uuid(uuid).map_err(map_err)?,
        )),
        "data_flow" => Ok(ElementRef::DataFlow(
            DataFlowId::from_uuid(uuid).map_err(map_err)?,
        )),
        "trust_boundary" => Ok(ElementRef::TrustBoundary(
            TrustBoundaryId::from_uuid(uuid).map_err(map_err)?,
        )),
        "element" => Ok(ElementRef::Element(
            ElementId::from_uuid(uuid).map_err(map_err)?,
        )),
        "condition" => Ok(ElementRef::Condition(
            ConditionId::from_uuid(uuid).map_err(map_err)?,
        )),
        "party" => Ok(ElementRef::Party(
            PartyId::from_uuid(uuid).map_err(map_err)?,
        )),
        _ => Err(Status::invalid_argument("unknown target_kind")),
    }
}

fn ai_status(err: AiGatewayError) -> Status {
    match err {
        AiGatewayError::Disabled
        | AiGatewayError::GoldenGateBlocked
        | AiGatewayError::NothingToDraft(_) => Status::failed_precondition(err.to_string()),
        AiGatewayError::Forbidden
        | AiGatewayError::PolicyDenied
        | AiGatewayError::DataEgressBlocked => Status::permission_denied(err.to_string()),
        AiGatewayError::InvalidInput(_) => Status::invalid_argument(err.to_string()),
        AiGatewayError::ProviderNotFound => Status::not_found(err.to_string()),
        AiGatewayError::CapacityExceeded => Status::resource_exhausted(err.to_string()),
        AiGatewayError::Crypto | AiGatewayError::Transport(_) | AiGatewayError::Remote { .. } => {
            Status::unavailable(err.to_string())
        }
        AiGatewayError::SchemaViolation(_)
        | AiGatewayError::UnsupportedFact(_)
        | AiGatewayError::OffTopic(_)
        | AiGatewayError::LostInTranslation(_) => Status::data_loss(err.to_string()),
    }
}

fn connector_info(s: crate::connector::ConnectorSummary) -> pb::ConnectorInfo {
    pb::ConnectorInfo {
        id: s.id,
        kind: match s.kind {
            ConnectorKind::JiraCloud => "jira_cloud".into(),
            ConnectorKind::JiraDataCenter => "jira_data_center".into(),
        },
        base_url: s.base_url,
        timeout_ms: s.timeout_ms,
        enabled: s.enabled,
    }
}

fn parse_push_target(kind: &str, id_str: &str) -> Result<PushTarget, Status> {
    let uuid = uuid::Uuid::parse_str(id_str)
        .map_err(|_| Status::invalid_argument("invalid target_id UUID"))?;
    match kind {
        "requirement" => Ok(PushTarget::Requirement(
            ElementId::from_uuid(uuid)
                .map_err(|_| Status::invalid_argument("invalid requirement ID"))?,
        )),
        "control" => Ok(PushTarget::Control(
            ControlId::from_uuid(uuid)
                .map_err(|_| Status::invalid_argument("invalid control ID"))?,
        )),
        _ => Err(Status::invalid_argument("unknown target_kind")),
    }
}

fn connector_status(err: ConnectorError) -> Status {
    match err {
        ConnectorError::Forbidden => Status::permission_denied(err.to_string()),
        ConnectorError::InvalidInput(_) => Status::invalid_argument(err.to_string()),
        ConnectorError::NotFound | ConnectorError::TargetNotFound => {
            Status::not_found(err.to_string())
        }
        ConnectorError::Disabled => Status::failed_precondition(err.to_string()),
        ConnectorError::CapacityExceeded | ConnectorError::QueueFull => {
            Status::resource_exhausted(err.to_string())
        }
        ConnectorError::Timeout => Status::deadline_exceeded(err.to_string()),
        ConnectorError::RateLimited { .. } => Status::resource_exhausted(err.to_string()),
        ConnectorError::Crypto | ConnectorError::Transport(_) | ConnectorError::Remote { .. } => {
            Status::unavailable(err.to_string())
        }
    }
}

fn company_library_uses(raw: &[String], op_count: usize) -> Result<Vec<uuid::Uuid>, ServerError> {
    if raw.is_empty() {
        return Ok(Vec::new());
    }
    if raw.len() > MAX_COMPANY_LIBRARY_USES {
        return Err(ServerError::InvalidRequest("too many company library uses"));
    }
    if op_count == 0 {
        return Err(ServerError::InvalidRequest(
            "company library uses require ops",
        ));
    }
    if raw.len() > op_count {
        return Err(ServerError::InvalidRequest(
            "more company library uses than ops",
        ));
    }
    let mut out = Vec::with_capacity(raw.len());
    for value in raw {
        let id = uuid::Uuid::parse_str(value)
            .map_err(|_| ServerError::InvalidRequest("company_library_item_ids"))?;
        if id.to_string() != *value {
            return Err(ServerError::InvalidRequest("company_library_item_ids"));
        }
        out.push(id);
    }
    Ok(out)
}

fn sa_info(info: ServiceTokenInfo) -> pb::ServiceTokenInfo {
    pb::ServiceTokenInfo {
        id: info.id,
        name: info.name,
        scopes: info.scopes.into_iter().map(|s| s.as_str().into()).collect(),
        allowed_project_ids: info
            .allowed_projects
            .into_iter()
            .map(|p| p.to_string())
            .collect(),
        created_ms: info.created_ms,
        expires_ms: info.expires_ms.unwrap_or(0),
        revoked: info.revoked,
    }
}

fn sa_status(err: ServiceAccountError) -> Status {
    match err {
        ServiceAccountError::Forbidden | ServiceAccountError::InsufficientScope => {
            Status::permission_denied(err.to_string())
        }
        ServiceAccountError::InvalidInput(_) => Status::invalid_argument(err.to_string()),
        ServiceAccountError::NotFound => Status::not_found(err.to_string()),
        ServiceAccountError::CapacityExceeded => Status::resource_exhausted(err.to_string()),
        ServiceAccountError::Unauthorized => Status::unauthenticated(err.to_string()),
        ServiceAccountError::Random => Status::internal(err.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunks_cover_the_snapshot_and_put_the_header_first() {
        let meta = ProjectMeta {
            id: ProjectId::new_v7(),
            name: "p".into(),
            methodology_key: "k".into(),
            methodology_version: "1".into(),
            created_ms: 0,
        };
        for len in [0usize, 1, 9, 10, 11, 100] {
            let data = OpenData {
                meta: meta.clone(),
                last_seq: 7,
                snapshot: Bytes::from(vec![b'x'; len]),
                lock_holder: None,
            };
            let items = chunks(data, 10);
            let parts: Vec<_> = items.into_iter().map(|c| c.expect("ok")).collect();
            assert!(parts[0].header.as_ref().is_some_and(|h| h.last_seq == 7));
            assert!(parts[1..].iter().all(|c| c.header.is_none()));
            assert_eq!(parts.iter().map(|c| c.data.len()).sum::<usize>(), len);
            assert!(parts.iter().all(|c| c.data.len() <= 10));
        }
    }

    #[test]
    fn tokens_and_ids_are_bounded() {
        assert!(token("").is_err());
        assert!(token(&"x".repeat(MAX_TOKEN_BYTES + 1)).is_err());
        assert!(token("abc").is_ok());
        assert!(project_id("zzz").is_err());
    }
}
