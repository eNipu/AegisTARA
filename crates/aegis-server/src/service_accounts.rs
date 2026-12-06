//! Scoped service account API tokens for external plugins (INT-07, D20, D36).
//!
//! Admins issue high-entropy tokens prefixed with `aegis_sa_`, scoped to
//! `read`, `propose`, and/or `write` (and optionally restricted to specific
//! projects). Only the SHA-256 digest of each token is retained on the server.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use base64::Engine as _;
use ring::rand::{SecureRandom as _, SystemRandom};
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use thiserror::Error;
use uuid::Uuid;

use crate::accounts::{AuditKind, EventLog};
use crate::auth::{AuthMethod, Principal};
use crate::ids::ProjectId;

/// Prefix of every issued service account token.
pub const TOKEN_PREFIX: &str = "aegis_sa_";

/// Maximum active/stored service tokens per server.
pub const MAX_SERVICE_TOKENS: usize = 512;

/// Maximum characters for a service account name.
pub const MAX_NAME_CHARS: usize = 64;

/// Maximum explicit project restrictions on one token.
pub const MAX_ALLOWED_PROJECTS: usize = 64;

/// Permission scope granted to a service account token (D36).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TokenScope {
    /// Read project snapshots, status, risks, and history.
    Read,
    /// Propose edits onto a suggestion branch for human review.
    Propose,
    /// Apply edits directly to allowed projects.
    Write,
}

impl TokenScope {
    /// Wire name of this scope.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Propose => "propose",
            Self::Write => "write",
        }
    }

    /// Parses a scope from its wire name.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "read" => Some(Self::Read),
            "propose" => Some(Self::Propose),
            "write" => Some(Self::Write),
            _ => None,
        }
    }
}

/// Errors returned by service account token management and authentication.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum ServiceAccountError {
    /// Caller is not an administrator.
    #[error("admin permission required")]
    Forbidden,
    /// Invalid name, scope, or token format.
    #[error("invalid service account input: {0}")]
    InvalidInput(&'static str),
    /// Token ID was not found.
    #[error("service token not found")]
    NotFound,
    /// Server token cap was reached.
    #[error("service token capacity exceeded")]
    CapacityExceeded,
    /// Token is invalid, revoked, or expired.
    #[error("invalid or expired service token")]
    Unauthorized,
    /// Token lacks the required scope or project grant.
    #[error("service token lacks required scope")]
    InsufficientScope,
    /// CSPRNG failure.
    #[error("random generator error")]
    Random,
}

/// Redacted metadata for a stored service token (never contains the secret).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServiceTokenInfo {
    /// Stable token identifier (UUID).
    pub id: String,
    /// Human-readable service account name, e.g. `"github-bridge"`.
    pub name: String,
    /// Granted scopes.
    pub scopes: BTreeSet<TokenScope>,
    /// Allowed projects (empty means all projects).
    pub allowed_projects: Vec<ProjectId>,
    /// Creation timestamp (ms since Unix epoch).
    pub created_ms: u64,
    /// Optional expiration timestamp (ms since Unix epoch).
    pub expires_ms: Option<u64>,
    /// Whether the token has been revoked.
    pub revoked: bool,
}

/// Result of creating a token: the plaintext secret is returned once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IssuedServiceToken {
    /// Redacted token metadata.
    pub info: ServiceTokenInfo,
    /// Plaintext bearer token (`aegis_sa_...`), shown once to the admin.
    pub secret_token: String,
}

/// Authenticated caller context derived from a valid service account token.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServiceTokenAuth {
    /// Token metadata.
    pub info: ServiceTokenInfo,
    /// Non-admin [`Principal`] representing this service account.
    pub principal: Principal,
}

impl ServiceTokenAuth {
    /// Checks whether this token grants `scope` on `project_id`.
    ///
    /// # Errors
    ///
    /// Returns [`ServiceAccountError::InsufficientScope`] if denied.
    pub fn require(
        &self,
        scope: TokenScope,
        project_id: ProjectId,
    ) -> Result<(), ServiceAccountError> {
        let project_ok = self.info.allowed_projects.is_empty()
            || self.info.allowed_projects.contains(&project_id);
        let scope_ok = self.info.scopes.contains(&scope)
            || (scope == TokenScope::Read
                && (self.info.scopes.contains(&TokenScope::Propose)
                    || self.info.scopes.contains(&TokenScope::Write)));
        if project_ok && scope_ok {
            Ok(())
        } else {
            Err(ServiceAccountError::InsufficientScope)
        }
    }
}

struct StoredToken {
    info: ServiceTokenInfo,
    digest: [u8; 32],
}

#[derive(Serialize, Deserialize)]
struct DiskToken {
    id: String,
    name: String,
    scopes: Vec<String>,
    allowed_projects: Vec<String>,
    created_ms: u64,
    expires_ms: Option<u64>,
    revoked: bool,
    digest: [u8; 32],
}

fn write_atomic_private(path: &Path, bytes: &[u8]) -> Result<(), ServiceAccountError> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .map_err(|_| ServiceAccountError::InvalidInput("cannot create token state dir"))?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, bytes)
        .map_err(|_| ServiceAccountError::InvalidInput("cannot write token state"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
    }
    std::fs::rename(&tmp, path)
        .map_err(|_| ServiceAccountError::InvalidInput("cannot rename token state"))?;
    Ok(())
}

/// Store for service account API tokens with audit logging and optional atomic
/// file persistence (retaining SHA-256 digests only, never plaintext tokens).
#[derive(Clone)]
pub struct ServiceAccountStore {
    tokens: Arc<RwLock<BTreeMap<String, StoredToken>>>,
    events: Option<EventLog>,
    backing_file: Option<Arc<PathBuf>>,
}

impl ServiceAccountStore {
    /// Creates an empty in-memory store, optionally logging events to `events`.
    #[must_use]
    pub fn new(events: Option<EventLog>) -> Self {
        Self {
            tokens: Arc::new(RwLock::new(BTreeMap::new())),
            events,
            backing_file: None,
        }
    }

    /// Creates a file-backed store loading existing token digests from `path`.
    ///
    /// # Errors
    ///
    /// Returns [`ServiceAccountError::InvalidInput`] if an existing file is unreadable or corrupt.
    pub fn with_backing_file(
        path: PathBuf,
        events: Option<EventLog>,
    ) -> Result<Self, ServiceAccountError> {
        let mut map = BTreeMap::new();
        if path.exists() {
            let raw = std::fs::read(&path)
                .map_err(|_| ServiceAccountError::InvalidInput("cannot read token state"))?;
            let items: Vec<DiskToken> = serde_json::from_slice(&raw)
                .map_err(|_| ServiceAccountError::InvalidInput("corrupt token state"))?;
            for item in items {
                let mut scopes = BTreeSet::new();
                for s in &item.scopes {
                    let sc = TokenScope::parse(s)
                        .ok_or(ServiceAccountError::InvalidInput("corrupt token scope"))?;
                    scopes.insert(sc);
                }
                let mut allowed = Vec::with_capacity(item.allowed_projects.len());
                for p in &item.allowed_projects {
                    let u = uuid::Uuid::parse_str(p)
                        .map_err(|_| ServiceAccountError::InvalidInput("corrupt project id"))?;
                    allowed.push(ProjectId::from_uuid(u));
                }
                map.insert(
                    item.id.clone(),
                    StoredToken {
                        info: ServiceTokenInfo {
                            id: item.id,
                            name: item.name,
                            scopes,
                            allowed_projects: allowed,
                            created_ms: item.created_ms,
                            expires_ms: item.expires_ms,
                            revoked: item.revoked,
                        },
                        digest: item.digest,
                    },
                );
            }
        }
        Ok(Self {
            tokens: Arc::new(RwLock::new(map)),
            events,
            backing_file: Some(Arc::new(path)),
        })
    }

    fn persist_locked(
        &self,
        map: &BTreeMap<String, StoredToken>,
    ) -> Result<(), ServiceAccountError> {
        let Some(path) = &self.backing_file else {
            return Ok(());
        };
        let items: Vec<DiskToken> = map
            .values()
            .map(|s| DiskToken {
                id: s.info.id.clone(),
                name: s.info.name.clone(),
                scopes: s.info.scopes.iter().map(|sc| sc.as_str().into()).collect(),
                allowed_projects: s
                    .info
                    .allowed_projects
                    .iter()
                    .map(ToString::to_string)
                    .collect(),
                created_ms: s.info.created_ms,
                expires_ms: s.info.expires_ms,
                revoked: s.info.revoked,
                digest: s.digest,
            })
            .collect();
        let bytes = serde_json::to_vec_pretty(&items)
            .map_err(|_| ServiceAccountError::InvalidInput("serialize token state"))?;
        write_atomic_private(path, &bytes)
    }

    async fn audit(&self, actor: &str, kind: AuditKind, target: &str, detail: &str) {
        if let Some(log) = &self.events {
            let _ = log.try_record(actor, kind, target, detail).await;
        }
    }

    /// Issues a new scoped service account token. Admin only.
    ///
    /// # Errors
    ///
    /// Returns [`ServiceAccountError::Forbidden`] for non-admins,
    /// [`ServiceAccountError::InvalidInput`] for invalid name/scopes/expiry, or
    /// [`ServiceAccountError::CapacityExceeded`].
    pub async fn create_token(
        &self,
        principal: &Principal,
        name: &str,
        scopes: BTreeSet<TokenScope>,
        allowed_projects: Vec<ProjectId>,
        now_ms: u64,
        expires_ms: Option<u64>,
    ) -> Result<IssuedServiceToken, ServiceAccountError> {
        if !principal.admin {
            return Err(ServiceAccountError::Forbidden);
        }
        let name = name.trim();
        if name.is_empty()
            || name.chars().count() > MAX_NAME_CHARS
            || name.chars().any(char::is_control)
        {
            return Err(ServiceAccountError::InvalidInput(
                "invalid service account name",
            ));
        }
        if scopes.is_empty() {
            return Err(ServiceAccountError::InvalidInput(
                "at least one scope is required",
            ));
        }
        if allowed_projects.len() > MAX_ALLOWED_PROJECTS {
            return Err(ServiceAccountError::InvalidInput(
                "too many allowed projects",
            ));
        }
        if let Some(exp) = expires_ms
            && exp <= now_ms
        {
            return Err(ServiceAccountError::InvalidInput(
                "expires_ms must be in the future",
            ));
        }

        let mut raw = [0_u8; 32];
        SystemRandom::new()
            .fill(&mut raw)
            .map_err(|_| ServiceAccountError::Random)?;
        let secret_token = format!(
            "{TOKEN_PREFIX}{}",
            base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(raw)
        );
        let digest = sha256_bytes(secret_token.as_bytes());
        let id = Uuid::new_v4().to_string();
        let info = ServiceTokenInfo {
            id: id.clone(),
            name: name.to_owned(),
            scopes,
            allowed_projects,
            created_ms: now_ms,
            expires_ms,
            revoked: false,
        };
        {
            let mut guard = self
                .tokens
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if guard.len() >= MAX_SERVICE_TOKENS {
                return Err(ServiceAccountError::CapacityExceeded);
            }
            guard.insert(
                id.clone(),
                StoredToken {
                    info: info.clone(),
                    digest,
                },
            );
            self.persist_locked(&guard)?;
        }
        let scope_list: Vec<&str> = info.scopes.iter().map(|s| s.as_str()).collect();
        self.audit(
            &principal.subject,
            AuditKind::ServiceTokenCreated,
            &id,
            &format!("name={} scopes={}", info.name, scope_list.join(",")),
        )
        .await;
        Ok(IssuedServiceToken { info, secret_token })
    }

    /// Lists all service tokens (redacted metadata only). Admin only.
    ///
    /// # Errors
    ///
    /// Returns [`ServiceAccountError::Forbidden`] for non-admins.
    pub fn list_tokens(
        &self,
        principal: &Principal,
    ) -> Result<Vec<ServiceTokenInfo>, ServiceAccountError> {
        if !principal.admin {
            return Err(ServiceAccountError::Forbidden);
        }
        let guard = self
            .tokens
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        Ok(guard.values().map(|s| s.info.clone()).collect())
    }

    /// Revokes a service token by ID. Admin only.
    ///
    /// # Errors
    ///
    /// Returns [`ServiceAccountError::Forbidden`] or [`ServiceAccountError::NotFound`].
    pub async fn revoke_token(
        &self,
        principal: &Principal,
        id: &str,
    ) -> Result<(), ServiceAccountError> {
        if !principal.admin {
            return Err(ServiceAccountError::Forbidden);
        }
        let name = {
            let mut guard = self
                .tokens
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let entry = guard.get_mut(id).ok_or(ServiceAccountError::NotFound)?;
            entry.info.revoked = true;
            let name = entry.info.name.clone();
            self.persist_locked(&guard)?;
            name
        };
        self.audit(
            &principal.subject,
            AuditKind::ServiceTokenRevoked,
            id,
            &format!("name={name}"),
        )
        .await;
        Ok(())
    }

    /// Authenticates a bearer token at `now_ms`, returning its scoped principal.
    ///
    /// # Errors
    ///
    /// Returns [`ServiceAccountError::Unauthorized`] if unknown, revoked, or expired.
    pub fn authenticate(
        &self,
        bearer_token: &str,
        now_ms: u64,
    ) -> Result<ServiceTokenAuth, ServiceAccountError> {
        if !bearer_token.starts_with(TOKEN_PREFIX) {
            return Err(ServiceAccountError::Unauthorized);
        }
        let candidate = sha256_bytes(bearer_token.as_bytes());
        let guard = self
            .tokens
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut matched: Option<ServiceTokenInfo> = None;
        for stored in guard.values() {
            if ct_eq(&stored.digest, &candidate) {
                matched = Some(stored.info.clone());
            }
        }
        let info = matched.ok_or(ServiceAccountError::Unauthorized)?;
        if info.revoked || info.expires_ms.is_some_and(|exp| now_ms >= exp) {
            return Err(ServiceAccountError::Unauthorized);
        }
        let mut principal = Principal::user(&format!("sa:{}", info.name));
        principal.method = AuthMethod::Password;
        Ok(ServiceTokenAuth { info, principal })
    }
}

fn ct_eq(a: &[u8; 32], b: &[u8; 32]) -> bool {
    a.iter().zip(b).fold(0_u8, |acc, (&x, &y)| acc | (x ^ y)) == 0
}

fn sha256_bytes(input: &[u8]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(input);
    hasher.finalize().into()
}
