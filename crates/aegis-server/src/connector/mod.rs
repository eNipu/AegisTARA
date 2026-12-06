//! Server-side connector framework (INT-03, INT-04, D18).
//!
//! Connectors live only on the server so API tokens never reach desktop clients.
//! Admins configure encrypted credentials and per-project field mappings; users
//! trigger push-and-link and status pull through a bounded queue with timeouts,
//! `Retry-After` backoff, and audit logging.

pub mod jira;
pub mod queue;
pub mod secret;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use aegis_auth::http::is_loopback_url;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::accounts::{AuditKind, EventLog};
use crate::auth::Principal;
use crate::ids::ProjectId;
use secret::{ConnectorCredentials, SealedSecret, SecretKey, open_credentials, seal_credentials};

/// Maximum connectors registered on one server.
pub const MAX_CONNECTORS: usize = 64;

/// Maximum per-project connector mappings on one server.
pub const MAX_PROJECT_MAPPINGS: usize = 4_096;

/// Maximum extra custom field mappings on one project.
pub const MAX_EXTRA_FIELDS: usize = 32;

/// Maximum characters for short identifiers (connector ID, project key, issue type).
pub const MAX_SHORT_TEXT: usize = 64;

/// Maximum characters for field mapping values.
pub const MAX_FIELD_VALUE: usize = 256;

/// Minimum allowed request timeout in milliseconds.
pub const MIN_TIMEOUT_MS: u64 = 100;

/// Maximum allowed request timeout in milliseconds.
pub const MAX_TIMEOUT_MS: u64 = 30_000;

/// Errors returned by connector configuration and execution.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum ConnectorError {
    /// Caller lacks admin permission.
    #[error("admin permission required")]
    Forbidden,
    /// Invalid configuration, identifier, URL, or mapping input.
    #[error("invalid connector input: {0}")]
    InvalidInput(&'static str),
    /// Named connector or mapping does not exist.
    #[error("connector not found")]
    NotFound,
    /// Connector exists but is disabled.
    #[error("connector is disabled")]
    Disabled,
    /// Configured capacity limit was reached.
    #[error("connector capacity exceeded")]
    CapacityExceeded,
    /// Outbound queue is full.
    #[error("connector queue is full")]
    QueueFull,
    /// Request timed out.
    #[error("connector request timed out")]
    Timeout,
    /// Remote returned HTTP 429 and retries were exhausted.
    #[error("remote rate limit exceeded")]
    RateLimited {
        /// Suggested retry delay if provided.
        retry_after: Option<std::time::Duration>,
    },
    /// Cryptographic seal/open error.
    #[error("credential encryption error")]
    Crypto,
    /// Transport error talking to the remote host.
    #[error("connector transport error: {0}")]
    Transport(String),
    /// Remote API returned an unexpected HTTP status or payload.
    #[error("remote returned HTTP {status}: {detail}")]
    Remote {
        /// HTTP status code.
        status: u16,
        /// Short redacted error summary.
        detail: String,
    },
    /// Target element was missing or had an unsupported kind.
    #[error("target element not found or unsupported")]
    TargetNotFound,
}

/// Supported external connector families.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectorKind {
    /// Jira Cloud (REST API v3, Basic email + API token).
    JiraCloud,
    /// Jira Data Center / Server (REST API v2, Bearer PAT).
    JiraDataCenter,
}

impl ConnectorKind {
    /// Matches whether `creds` belong to this connector kind.
    #[must_use]
    pub const fn matches_credentials(self, creds: &ConnectorCredentials) -> bool {
        matches!(
            (self, creds),
            (Self::JiraCloud, ConnectorCredentials::JiraCloud { .. })
                | (
                    Self::JiraDataCenter,
                    ConnectorCredentials::JiraDataCenter { .. }
                )
        )
    }
}

/// Stored connector configuration with sealed credentials.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectorConfig {
    /// Stable slug identifier, e.g. `"jira-prod"`.
    pub id: String,
    /// Remote tool kind.
    pub kind: ConnectorKind,
    /// Base URL (`https://...`, or `http://` only for loopback test mocks).
    pub base_url: String,
    /// Per-request timeout in milliseconds.
    pub timeout_ms: u64,
    /// Whether outbound calls are permitted.
    pub enabled: bool,
    /// AES-256-GCM sealed credentials.
    pub credentials: SealedSecret,
}

/// Redacted connector view safe to return to admins and UIs (no secrets).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectorSummary {
    /// Connector identifier.
    pub id: String,
    /// Remote tool kind.
    pub kind: ConnectorKind,
    /// Base URL.
    pub base_url: String,
    /// Per-request timeout in milliseconds.
    pub timeout_ms: u64,
    /// Whether outbound calls are enabled.
    pub enabled: bool,
}

impl From<&ConnectorConfig> for ConnectorSummary {
    fn from(c: &ConnectorConfig) -> Self {
        Self {
            id: c.id.clone(),
            kind: c.kind,
            base_url: c.base_url.clone(),
            timeout_ms: c.timeout_ms,
            enabled: c.enabled,
        }
    }
}

/// Per-project field mapping for pushing requirements and controls.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectMapping {
    /// AegisTARA project ID.
    pub project_id: ProjectId,
    /// Target connector ID.
    pub connector_id: String,
    /// Remote project key, e.g. `"SEC"`.
    pub remote_project_key: String,
    /// Issue type used when pushing a cybersecurity requirement.
    pub requirement_issue_type: String,
    /// Issue type used when pushing a security control.
    pub control_issue_type: String,
    /// Optional additional static field key/value pairs sent on issue creation.
    pub extra_fields: BTreeMap<String, String>,
}

/// Validates a short slug identifier (ASCII alphanumeric, `-`, `_`).
fn check_slug(s: &str, err: &'static str) -> Result<(), ConnectorError> {
    if s.is_empty()
        || s.len() > MAX_SHORT_TEXT
        || !s
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(ConnectorError::InvalidInput(err));
    }
    Ok(())
}

/// Validates a non-empty single-line string without control characters.
fn check_line(s: &str, max: usize, err: &'static str) -> Result<(), ConnectorError> {
    if s.trim().is_empty() || s.chars().count() > max || s.chars().any(char::is_control) {
        return Err(ConnectorError::InvalidInput(err));
    }
    Ok(())
}

/// Validates and normalizes a connector base URL (strips trailing `/`).
///
/// Requires `https://`, or `http://` only for loopback hosts (for mock tests).
pub(crate) fn normalize_base_url(raw: &str) -> Result<String, ConnectorError> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() || trimmed.len() > 1024 || !trimmed.bytes().all(|b| b.is_ascii_graphic())
    {
        return Err(ConnectorError::InvalidInput("invalid connector base URL"));
    }
    let https = trimmed.starts_with("https://") && trimmed.len() > "https://".len();
    let http_loopback = trimmed.starts_with("http://")
        && trimmed.len() > "http://".len()
        && is_loopback_url(trimmed);
    if !https && !http_loopback {
        return Err(ConnectorError::InvalidInput(
            "connector URL must use https:// (http:// is allowed only for loopback)",
        ));
    }
    Ok(trimmed.to_owned())
}

impl ProjectMapping {
    /// Validates all fields and bounds of the mapping.
    ///
    /// # Errors
    ///
    /// Returns [`ConnectorError::InvalidInput`] if any field is empty, too long,
    /// or contains control characters.
    pub fn validate(&self) -> Result<(), ConnectorError> {
        check_slug(&self.connector_id, "invalid connector_id")?;
        check_slug(&self.remote_project_key, "invalid remote_project_key")?;
        check_line(
            &self.requirement_issue_type,
            MAX_SHORT_TEXT,
            "invalid requirement_issue_type",
        )?;
        check_line(
            &self.control_issue_type,
            MAX_SHORT_TEXT,
            "invalid control_issue_type",
        )?;
        if self.extra_fields.len() > MAX_EXTRA_FIELDS {
            return Err(ConnectorError::InvalidInput("too many extra fields"));
        }
        for (k, v) in &self.extra_fields {
            check_line(k, MAX_SHORT_TEXT, "invalid extra field key")?;
            check_line(v, MAX_FIELD_VALUE, "invalid extra field value")?;
        }
        Ok(())
    }
}

#[derive(Default)]
struct State {
    connectors: BTreeMap<String, ConnectorConfig>,
    mappings: BTreeMap<ProjectId, ProjectMapping>,
}

#[derive(Serialize, Deserialize)]
struct DiskMapping {
    project_id: String,
    connector_id: String,
    remote_project_key: String,
    requirement_issue_type: String,
    control_issue_type: String,
    extra_fields: BTreeMap<String, String>,
}

#[derive(Serialize, Deserialize)]
struct DiskState {
    connectors: BTreeMap<String, ConnectorConfig>,
    mappings: Vec<DiskMapping>,
}

fn write_atomic_private(path: &Path, bytes: &[u8]) -> Result<(), ConnectorError> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .map_err(|e| ConnectorError::Transport(format!("create dir: {e}")))?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, bytes).map_err(|e| ConnectorError::Transport(format!("write: {e}")))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
    }
    std::fs::rename(&tmp, path).map_err(|e| ConnectorError::Transport(format!("rename: {e}")))?;
    Ok(())
}

/// Server-side registry of encrypted connector configs and per-project mappings.
#[derive(Clone)]
pub struct ConnectorRegistry {
    key: Arc<SecretKey>,
    state: Arc<RwLock<State>>,
    events: Option<EventLog>,
    backing_file: Option<Arc<PathBuf>>,
}

impl ConnectorRegistry {
    /// Creates an empty in-memory registry sealed with `key`, optionally
    /// recording audit events to `events`.
    #[must_use]
    pub fn new(key: SecretKey, events: Option<EventLog>) -> Self {
        Self {
            key: Arc::new(key),
            state: Arc::new(RwLock::new(State::default())),
            events,
            backing_file: None,
        }
    }

    /// Creates a file-backed registry that loads existing encrypted connectors
    /// and mappings from `path` (if present) and persists every change atomically.
    ///
    /// # Errors
    ///
    /// Returns [`ConnectorError`] if an existing file cannot be read or parsed.
    pub fn with_backing_file(
        path: PathBuf,
        key: SecretKey,
        events: Option<EventLog>,
    ) -> Result<Self, ConnectorError> {
        let mut state = State::default();
        if path.exists() {
            let raw = std::fs::read(&path)
                .map_err(|e| ConnectorError::Transport(format!("read state: {e}")))?;
            let disk: DiskState = serde_json::from_slice(&raw)
                .map_err(|_| ConnectorError::InvalidInput("corrupt connector state file"))?;
            state.connectors = disk.connectors;
            for m in disk.mappings {
                let uuid = uuid::Uuid::parse_str(&m.project_id)
                    .map_err(|_| ConnectorError::InvalidInput("corrupt project_id in state"))?;
                let pid = ProjectId::from_uuid(uuid);
                state.mappings.insert(
                    pid,
                    ProjectMapping {
                        project_id: pid,
                        connector_id: m.connector_id,
                        remote_project_key: m.remote_project_key,
                        requirement_issue_type: m.requirement_issue_type,
                        control_issue_type: m.control_issue_type,
                        extra_fields: m.extra_fields,
                    },
                );
            }
        }
        Ok(Self {
            key: Arc::new(key),
            state: Arc::new(RwLock::new(state)),
            events,
            backing_file: Some(Arc::new(path)),
        })
    }

    fn persist_locked(&self, state: &State) -> Result<(), ConnectorError> {
        let Some(path) = &self.backing_file else {
            return Ok(());
        };
        let disk = DiskState {
            connectors: state.connectors.clone(),
            mappings: state
                .mappings
                .values()
                .map(|m| DiskMapping {
                    project_id: m.project_id.to_string(),
                    connector_id: m.connector_id.clone(),
                    remote_project_key: m.remote_project_key.clone(),
                    requirement_issue_type: m.requirement_issue_type.clone(),
                    control_issue_type: m.control_issue_type.clone(),
                    extra_fields: m.extra_fields.clone(),
                })
                .collect(),
        };
        let bytes = serde_json::to_vec_pretty(&disk).map_err(|_| ConnectorError::Crypto)?;
        write_atomic_private(path, &bytes)
    }

    fn require_admin(principal: &Principal) -> Result<(), ConnectorError> {
        if !principal.admin {
            return Err(ConnectorError::Forbidden);
        }
        Ok(())
    }

    async fn audit(&self, actor: &str, kind: AuditKind, target: &str, detail: &str) {
        if let Some(log) = &self.events {
            let _ = log.try_record(actor, kind, target, detail).await;
        }
    }

    /// Creates or updates a connector with encrypted credentials. Admin only.
    ///
    /// # Errors
    ///
    /// Returns [`ConnectorError::Forbidden`] for non-admins,
    /// [`ConnectorError::InvalidInput`] on invalid URL/kind/credentials/timeout,
    /// or [`ConnectorError::CapacityExceeded`] if the connector cap is reached.
    #[allow(clippy::too_many_arguments)]
    pub async fn set_connector(
        &self,
        principal: &Principal,
        id: &str,
        kind: ConnectorKind,
        base_url: &str,
        timeout_ms: u64,
        enabled: bool,
        credentials: &ConnectorCredentials,
    ) -> Result<ConnectorSummary, ConnectorError> {
        Self::require_admin(principal)?;
        check_slug(id, "invalid connector id")?;
        let base_url = normalize_base_url(base_url)?;
        if !(MIN_TIMEOUT_MS..=MAX_TIMEOUT_MS).contains(&timeout_ms) {
            return Err(ConnectorError::InvalidInput("timeout_ms out of bounds"));
        }
        if !kind.matches_credentials(credentials) {
            return Err(ConnectorError::InvalidInput(
                "credentials kind does not match connector kind",
            ));
        }
        let sealed = seal_credentials(&self.key, id, credentials)?;
        let config = ConnectorConfig {
            id: id.to_owned(),
            kind,
            base_url,
            timeout_ms,
            enabled,
            credentials: sealed,
        };
        let summary = ConnectorSummary::from(&config);
        {
            let mut guard = self
                .state
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if !guard.connectors.contains_key(id) && guard.connectors.len() >= MAX_CONNECTORS {
                return Err(ConnectorError::CapacityExceeded);
            }
            guard.connectors.insert(id.to_owned(), config);
            self.persist_locked(&guard)?;
        }
        self.audit(
            &principal.subject,
            AuditKind::ConnectorConfigured,
            id,
            &format!("kind={kind:?} enabled={enabled} url={}", summary.base_url),
        )
        .await;
        Ok(summary)
    }

    /// Removes a connector. Admin only.
    ///
    /// # Errors
    ///
    /// Returns [`ConnectorError::Forbidden`] or [`ConnectorError::NotFound`].
    pub async fn remove_connector(
        &self,
        principal: &Principal,
        id: &str,
    ) -> Result<(), ConnectorError> {
        Self::require_admin(principal)?;
        let removed = {
            let mut guard = self
                .state
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let removed = guard.connectors.remove(id).is_some();
            if removed {
                self.persist_locked(&guard)?;
            }
            removed
        };
        if !removed {
            return Err(ConnectorError::NotFound);
        }
        self.audit(
            &principal.subject,
            AuditKind::ConnectorRemoved,
            id,
            "removed",
        )
        .await;
        Ok(())
    }

    /// Lists redacted summaries of all configured connectors.
    #[must_use]
    pub fn list_connectors(&self) -> Vec<ConnectorSummary> {
        let guard = self
            .state
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        guard
            .connectors
            .values()
            .map(ConnectorSummary::from)
            .collect()
    }

    /// Sets a project's field mapping to a configured connector. Admin only.
    ///
    /// # Errors
    ///
    /// Returns [`ConnectorError::Forbidden`], [`ConnectorError::InvalidInput`],
    /// [`ConnectorError::NotFound`] if the named connector does not exist, or
    /// [`ConnectorError::CapacityExceeded`].
    pub async fn set_project_mapping(
        &self,
        principal: &Principal,
        mapping: ProjectMapping,
    ) -> Result<(), ConnectorError> {
        Self::require_admin(principal)?;
        mapping.validate()?;
        let target = format!("{}->{}", mapping.project_id, mapping.connector_id);
        let detail = format!(
            "remote_project={} req_type={} ctrl_type={}",
            mapping.remote_project_key, mapping.requirement_issue_type, mapping.control_issue_type
        );
        {
            let mut guard = self
                .state
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if !guard.connectors.contains_key(&mapping.connector_id) {
                return Err(ConnectorError::NotFound);
            }
            if !guard.mappings.contains_key(&mapping.project_id)
                && guard.mappings.len() >= MAX_PROJECT_MAPPINGS
            {
                return Err(ConnectorError::CapacityExceeded);
            }
            guard.mappings.insert(mapping.project_id, mapping);
            self.persist_locked(&guard)?;
        }
        self.audit(
            &principal.subject,
            AuditKind::ConnectorMapped,
            &target,
            &detail,
        )
        .await;
        Ok(())
    }

    /// Looks up a project's mapping.
    #[must_use]
    pub fn project_mapping(&self, project_id: ProjectId) -> Option<ProjectMapping> {
        let guard = self
            .state
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.mappings.get(&project_id).cloned()
    }

    /// Resolves a connector's config and decrypts its credentials for outbound use.
    ///
    /// # Errors
    ///
    /// Returns [`ConnectorError::NotFound`], [`ConnectorError::Disabled`], or
    /// [`ConnectorError::Crypto`].
    pub fn resolve_credentials(
        &self,
        connector_id: &str,
    ) -> Result<(ConnectorConfig, ConnectorCredentials), ConnectorError> {
        let config = {
            let guard = self
                .state
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            guard
                .connectors
                .get(connector_id)
                .cloned()
                .ok_or(ConnectorError::NotFound)?
        };
        if !config.enabled {
            return Err(ConnectorError::Disabled);
        }
        let creds = open_credentials(&self.key, &config.id, &config.credentials)?;
        Ok((config, creds))
    }

    /// Records a connector push or pull audit event.
    pub async fn record_sync_event(
        &self,
        actor: &str,
        kind: AuditKind,
        target: &str,
        detail: &str,
    ) {
        self.audit(actor, kind, target, detail).await;
    }
}
