//! Jira Cloud (REST API v3) and Jira Data Center (REST API v2) connector
//! (INT-04, D18): push and link requirements/controls and pull issue statuses.

use std::sync::Arc;
use std::time::Duration;

use aegis_auth::http::{HttpClient, HttpRequest};
use aegis_model::{
    ControlId, ElementId, ElementKind, ElementRef, ExternalRef, ExternalSystem, Op, Project,
    Provenance,
};

const MAX_EXTERNAL_REFS: usize = 16;
const MAX_EXTERNAL_TITLE_CHARS: usize = 256;
use base64::Engine as _;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::accounts::AuditKind;
use crate::ids::ProjectId;

use super::queue::{AttemptOutcome, BoundedQueue, RetryPolicy, parse_retry_after};
use super::secret::ConnectorCredentials;
use super::{ConnectorConfig, ConnectorError, ConnectorKind, ConnectorRegistry, ProjectMapping};

/// Maximum Jira issue key length.
const MAX_ISSUE_KEY_LEN: usize = 64;

/// What to push to Jira.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PushTarget {
    /// A cybersecurity requirement (`ElementKind::Requirement`).
    Requirement(ElementId),
    /// A security control.
    Control(ControlId),
}

impl PushTarget {
    /// Converts this target into its [`ElementRef`].
    #[must_use]
    pub const fn as_element_ref(self) -> ElementRef {
        match self {
            Self::Requirement(id) => ElementRef::Element(id),
            Self::Control(id) => ElementRef::Control(id),
        }
    }
}

/// Result of pushing a requirement or control to Jira.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PushOutcome {
    /// Linked element in the AegisTARA project.
    pub target: ElementRef,
    /// Created Jira issue key (e.g. `SEC-42`).
    pub issue_key: String,
    /// Direct browse URL of the Jira issue.
    pub issue_url: String,
    /// The external reference written to the element.
    pub external_ref: ExternalRef,
    /// Ready-to-apply model op linking the issue to the element.
    pub op: Op,
}

/// One pulled Jira issue status.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IssueStatus {
    /// Linked element in the AegisTARA project.
    pub target: ElementRef,
    /// Jira issue key.
    pub issue_key: String,
    /// Current Jira summary.
    pub summary: String,
    /// Current Jira status name (e.g. `"In Progress"`).
    pub status: String,
    /// Pull timestamp in milliseconds since Unix epoch.
    pub synced_ms: u64,
}

/// Result of pulling Jira statuses for linked elements.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PullOutcome {
    /// Statuses fetched from Jira.
    pub statuses: Vec<IssueStatus>,
    /// Ready-to-apply `Op::SetExternalRefs` ops updating titles and `synced_ms`.
    pub ops: Vec<Op>,
}

/// Server-side Jira connector executing through a [`BoundedQueue`] and
/// [`HttpClient`].
#[derive(Clone)]
pub struct JiraConnector<H> {
    http: H,
    registry: ConnectorRegistry,
    queue: BoundedQueue,
}

impl<H: HttpClient> JiraConnector<H> {
    /// Creates a Jira connector backed by `http`, `registry`, and `queue`.
    #[must_use]
    pub fn new(http: H, registry: ConnectorRegistry, queue: BoundedQueue) -> Self {
        Self {
            http,
            registry,
            queue,
        }
    }

    /// Pushes a requirement or security control to Jira and returns the
    /// `Op::SetExternalRefs` needed to link it in the project.
    ///
    /// # Errors
    ///
    /// Returns [`ConnectorError::NotFound`] if the project has no mapping or the
    /// connector is missing, [`ConnectorError::Disabled`] if disabled,
    /// [`ConnectorError::TargetNotFound`] if the element does not exist, or
    /// queue/timeout/remote/rate-limit errors.
    pub async fn push_and_link(
        &self,
        project_id: ProjectId,
        project: &Project,
        target: PushTarget,
        actor: &str,
        now_ms: u64,
    ) -> Result<PushOutcome, ConnectorError> {
        let mapping = self
            .registry
            .project_mapping(project_id)
            .ok_or(ConnectorError::NotFound)?;
        let (config, creds) = self.registry.resolve_credentials(&mapping.connector_id)?;
        let (summary, description, issue_type) = read_target(project, target, &mapping)?;
        let payload =
            build_create_payload(config.kind, &mapping, issue_type, &summary, &description);
        let url = format!("{}{}/issue", config.base_url, api_prefix(config.kind));
        let auth = auth_header(&creds);
        let body = serde_json::to_vec(&payload).map_err(|_| ConnectorError::Crypto)?;

        let queue = self.queue_for(&config);
        let created: CreateIssueResponse =
            self.send_json(&queue, "POST", &url, &auth, body).await?;
        validate_issue_key(&created.key)?;

        let issue_url = format!("{}/browse/{}", config.base_url, created.key);
        let element_ref = target.as_element_ref();
        let ext_ref = ExternalRef {
            system: ExternalSystem::Jira,
            key: Arc::from(created.key.as_str()),
            title: Arc::from(truncate_chars(&summary, MAX_EXTERNAL_TITLE_CHARS)),
            url: Arc::from(issue_url.as_str()),
            synced_ms: Some(now_ms),
        };
        let refs = upsert_jira_ref(project.external_refs(element_ref), ext_ref.clone())?;
        let op = Op::SetExternalRefs {
            target: element_ref,
            refs,
            provenance: Provenance::human(actor, now_ms),
        };
        self.registry
            .record_sync_event(
                actor,
                AuditKind::ConnectorPushed,
                &created.key,
                &format!("project={project_id} connector={}", config.id),
            )
            .await;
        Ok(PushOutcome {
            target: element_ref,
            issue_key: created.key,
            issue_url,
            external_ref: ext_ref,
            op,
        })
    }

    /// Pulls current Jira statuses for the linked Jira issues on `targets`
    /// (or on all requirements and security controls in `project` when `targets`
    /// is empty).
    ///
    /// # Errors
    ///
    /// Returns [`ConnectorError`] on missing mapping/connector, disabled
    /// connector, timeout, rate limit, or remote API failure.
    pub async fn pull_statuses(
        &self,
        project_id: ProjectId,
        project: &Project,
        targets: &[ElementRef],
        actor: &str,
        now_ms: u64,
    ) -> Result<PullOutcome, ConnectorError> {
        let mapping = self
            .registry
            .project_mapping(project_id)
            .ok_or(ConnectorError::NotFound)?;
        let (config, creds) = self.registry.resolve_credentials(&mapping.connector_id)?;
        let auth = auth_header(&creds);
        let queue = self.queue_for(&config);
        let prefix = api_prefix(config.kind);

        let resolved_targets: Vec<ElementRef> = if targets.is_empty() {
            all_syncable_targets(project)
        } else {
            targets.to_vec()
        };

        let mut statuses = Vec::new();
        let mut ops = Vec::new();
        for target in resolved_targets {
            let existing = project.external_refs(target);
            if !existing.iter().any(|r| r.system == ExternalSystem::Jira) {
                continue;
            }
            let mut updated_refs = existing.to_vec();
            let mut changed = false;
            for r in &mut updated_refs {
                if r.system != ExternalSystem::Jira {
                    continue;
                }
                validate_issue_key(&r.key)?;
                let url = format!(
                    "{}{prefix}/issue/{}?fields=summary,status",
                    config.base_url, r.key
                );
                let issue: GetIssueResponse = self
                    .send_json(&queue, "GET", &url, &auth, Vec::new())
                    .await?;
                let status_name = issue.fields.status.map(|s| s.name).unwrap_or_default();
                let summary = issue.fields.summary.unwrap_or_default();
                let formatted = if status_name.is_empty() {
                    summary.clone()
                } else {
                    format!("[{status_name}] {summary}")
                };
                r.title = Arc::from(truncate_chars(&formatted, MAX_EXTERNAL_TITLE_CHARS));
                r.synced_ms = Some(now_ms);
                changed = true;
                statuses.push(IssueStatus {
                    target,
                    issue_key: r.key.to_string(),
                    summary,
                    status: status_name,
                    synced_ms: now_ms,
                });
            }
            if changed {
                ops.push(Op::SetExternalRefs {
                    target,
                    refs: Arc::from(updated_refs),
                    provenance: Provenance::human(actor, now_ms),
                });
            }
        }
        self.registry
            .record_sync_event(
                actor,
                AuditKind::ConnectorPulled,
                &config.id,
                &format!("project={project_id} pulled={}", statuses.len()),
            )
            .await;
        Ok(PullOutcome { statuses, ops })
    }

    fn queue_for(&self, config: &ConnectorConfig) -> BoundedQueue {
        let base = self.queue.policy();
        let policy = RetryPolicy {
            request_timeout: base
                .request_timeout
                .min(Duration::from_millis(config.timeout_ms)),
            ..base
        };
        if policy == base {
            self.queue.clone()
        } else {
            BoundedQueue::new(super::queue::DEFAULT_MAX_INFLIGHT, policy)
        }
    }

    async fn send_json<R: for<'de> Deserialize<'de>>(
        &self,
        queue: &BoundedQueue,
        method: &'static str,
        url: &str,
        auth: &str,
        body: Vec<u8>,
    ) -> Result<R, ConnectorError> {
        let max_retry_after = queue.policy().max_retry_after;
        queue
            .execute(|_| {
                let mut headers = vec![
                    ("accept", "application/json".to_owned()),
                    ("authorization", auth.to_owned()),
                ];
                if method == "POST" {
                    headers.push(("content-type", "application/json".to_owned()));
                }
                let req = HttpRequest {
                    method,
                    url: url.to_owned(),
                    headers,
                    body: body.clone(),
                };
                async move {
                    let resp = match self.http.send(req).await {
                        Ok(r) => r,
                        Err(e) => {
                            return AttemptOutcome::Fatal(ConnectorError::Transport(e.to_string()));
                        }
                    };
                    if resp.status == 429 || resp.status == 503 {
                        return AttemptOutcome::Retry {
                            retry_after: parse_retry_after(
                                resp.header("retry-after"),
                                max_retry_after,
                            ),
                            status: Some(resp.status),
                            detail: format!("HTTP {}", resp.status),
                        };
                    }
                    if !(200..300).contains(&resp.status) {
                        return AttemptOutcome::Fatal(ConnectorError::Remote {
                            status: resp.status,
                            detail: format!("Jira rejected request with HTTP {}", resp.status),
                        });
                    }
                    match serde_json::from_slice::<R>(&resp.body) {
                        Ok(parsed) => AttemptOutcome::Done(parsed),
                        Err(_) => AttemptOutcome::Fatal(ConnectorError::Remote {
                            status: resp.status,
                            detail: "invalid JSON response from Jira".into(),
                        }),
                    }
                }
            })
            .await
    }
}

fn api_prefix(kind: ConnectorKind) -> &'static str {
    match kind {
        ConnectorKind::JiraCloud => "/rest/api/3",
        ConnectorKind::JiraDataCenter => "/rest/api/2",
    }
}

fn auth_header(creds: &ConnectorCredentials) -> String {
    match creds {
        ConnectorCredentials::JiraCloud { email, api_token } => {
            let encoded =
                base64::engine::general_purpose::STANDARD.encode(format!("{email}:{api_token}"));
            format!("Basic {encoded}")
        }
        ConnectorCredentials::JiraDataCenter {
            personal_access_token,
        } => format!("Bearer {personal_access_token}"),
    }
}

fn read_target<'a>(
    project: &Project,
    target: PushTarget,
    mapping: &'a ProjectMapping,
) -> Result<(String, String, &'a str), ConnectorError> {
    match target {
        PushTarget::Requirement(id) => {
            let el = project.element(id).ok_or(ConnectorError::TargetNotFound)?;
            if el.kind() != ElementKind::Requirement {
                return Err(ConnectorError::TargetNotFound);
            }
            let vid = project.element_visual_id(id).unwrap_or_default();
            let summary = if vid.is_empty() {
                el.name().to_owned()
            } else {
                format!("{vid}: {}", el.name())
            };
            let desc = project
                .description(ElementRef::Element(id))
                .unwrap_or_default()
                .to_owned();
            Ok((summary, desc, mapping.requirement_issue_type.as_str()))
        }
        PushTarget::Control(id) => {
            let idx = project
                .security_control_idx(&id)
                .ok_or(ConnectorError::TargetNotFound)?;
            let ctrl = project
                .security_control(idx)
                .ok_or(ConnectorError::TargetNotFound)?;
            let vid = project.security_control_visual_id(idx).unwrap_or_default();
            let summary = if vid.is_empty() {
                ctrl.name().to_owned()
            } else {
                format!("{vid}: {}", ctrl.name())
            };
            let desc = project
                .description(ElementRef::Control(id))
                .unwrap_or_default()
                .to_owned();
            Ok((summary, desc, mapping.control_issue_type.as_str()))
        }
    }
}

fn build_create_payload(
    kind: ConnectorKind,
    mapping: &ProjectMapping,
    issue_type: &str,
    summary: &str,
    description: &str,
) -> Value {
    let mut fields = Map::new();
    fields.insert(
        "project".into(),
        json!({ "key": mapping.remote_project_key }),
    );
    fields.insert("issuetype".into(), json!({ "name": issue_type }));
    fields.insert("summary".into(), Value::String(summary.to_owned()));
    if !description.is_empty() {
        let desc_value = match kind {
            ConnectorKind::JiraCloud => json!({
                "type": "doc",
                "version": 1,
                "content": [{
                    "type": "paragraph",
                    "content": [{ "type": "text", "text": description }]
                }]
            }),
            ConnectorKind::JiraDataCenter => Value::String(description.to_owned()),
        };
        fields.insert("description".into(), desc_value);
    }
    for (k, v) in &mapping.extra_fields {
        fields.insert(k.clone(), Value::String(v.clone()));
    }
    json!({ "fields": fields })
}

fn validate_issue_key(key: &str) -> Result<(), ConnectorError> {
    if key.is_empty()
        || key.len() > MAX_ISSUE_KEY_LEN
        || !key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(ConnectorError::InvalidInput("invalid Jira issue key"));
    }
    Ok(())
}

fn truncate_chars(text: &str, max: usize) -> String {
    text.chars().filter(|c| !c.is_control()).take(max).collect()
}

fn upsert_jira_ref(
    existing: &[ExternalRef],
    new_ref: ExternalRef,
) -> Result<Arc<[ExternalRef]>, ConnectorError> {
    let mut out = existing.to_vec();
    if let Some(slot) = out
        .iter_mut()
        .find(|r| r.system == new_ref.system && r.key == new_ref.key)
    {
        *slot = new_ref;
    } else {
        if out.len() >= MAX_EXTERNAL_REFS {
            return Err(ConnectorError::CapacityExceeded);
        }
        out.push(new_ref);
    }
    Ok(Arc::from(out))
}

fn all_syncable_targets(project: &Project) -> Vec<ElementRef> {
    let mut out = Vec::new();
    for (id, _) in project.elements(ElementKind::Requirement) {
        out.push(ElementRef::Element(id));
    }
    for (_, id, _) in project.security_controls() {
        out.push(ElementRef::Control(id));
    }
    out
}

#[derive(Deserialize)]
struct CreateIssueResponse {
    key: String,
}

#[derive(Deserialize)]
struct GetIssueResponse {
    fields: IssueFields,
}

#[derive(Deserialize)]
struct IssueFields {
    summary: Option<String>,
    status: Option<IssueStatusField>,
}

#[derive(Deserialize)]
struct IssueStatusField {
    name: String,
}
