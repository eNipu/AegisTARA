//! Server-side AI gateway (AI-01 to AI-05, D12).
//!
//! Off by default. Admins configure providers with AES-256-GCM encrypted API
//! keys, a `data_leaves_company` flag, a `model_license` string, and one
//! [`ProviderAdapter`] enum covering OpenAI-compatible HTTP and Anthropic
//! Messages. Per-feature and per-classification policies govern access,
//! restricted projects cannot send data outside the company, context is limited
//! to what the caller may read, structured responses are schema- and
//! citation-checked, and every invocation is recorded in a bounded audit log.

pub mod audit;
pub mod context;
pub mod translate;
pub mod wave1;

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use aegis_auth::http::{HttpClient, HttpRequest, is_loopback_url};
use aegis_model::Project;
use ring::aead::{AES_256_GCM, Aad, LessSafeKey, NONCE_LEN, Nonce, UnboundKey};
use ring::rand::{SecureRandom as _, SystemRandom};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use thiserror::Error;

use crate::access::{Access, Permission};
use crate::auth::{AuthMethod, Principal};
use crate::golden::{Gate as GoldenGate, Version as GoldenVersion};
use crate::ids::ProjectId;

use audit::{AiAuditLog, AiAuditRetention, AiDecision};
use context::{OutputSchema, build_context, validate_output};

/// Maximum configured AI providers on one server.
pub const MAX_PROVIDERS: usize = 32;

/// AI gateway errors.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum AiGatewayError {
    /// Gateway is turned off (default state, AI-01).
    #[error("AI gateway is disabled")]
    Disabled,
    /// Caller lacks admin or project read permission.
    #[error("permission denied")]
    Forbidden,
    /// Invalid provider, URL, license, or key input.
    #[error("invalid AI gateway input: {0}")]
    InvalidInput(&'static str),
    /// Named provider does not exist.
    #[error("AI provider not found")]
    ProviderNotFound,
    /// Policy disables this feature for this project classification.
    #[error("AI feature is not enabled for this classification")]
    PolicyDenied,
    /// Restricted project or policy forbids sending data outside the company (AI-03).
    #[error("provider sends data outside the company, which is forbidden by policy")]
    DataEgressBlocked,
    /// Cryptographic error sealing/opening API key.
    #[error("API key encryption error")]
    Crypto,
    /// Provider capacity exceeded.
    #[error("provider capacity exceeded")]
    CapacityExceeded,
    /// Transport error talking to the AI provider.
    #[error("AI provider transport error: {0}")]
    Transport(String),
    /// Provider returned an unexpected HTTP status or payload.
    #[error("AI provider returned HTTP {status}: {detail}")]
    Remote {
        /// HTTP status code.
        status: u16,
        /// Short summary.
        detail: String,
    },
    /// Model output failed structured JSON schema validation (AI-04).
    #[error("AI output violated schema: {0}")]
    SchemaViolation(&'static str),
    /// Model output cited unknown element IDs not present in the readable context (AI-04).
    #[error("AI output contained unresolved citations: {0:?}")]
    InvalidCitations(Vec<String>),
    /// Golden-set evaluation gate blocked this (feature, prompt, model) version (AI-06).
    #[error("AI feature version has not passed the golden evaluation gate")]
    GoldenGateBlocked,
    /// Report summary stated a number that disagrees with the deterministic risk engine (AI-07).
    #[error("AI summary number disagrees with engine: {0}")]
    EngineNumberMismatch(String),
}

/// AI features governed by the gateway policy table (AI-01, AI-07, AI-09).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AiFeature {
    /// Draft damage scenario descriptions.
    DamageWriter,
    /// Suggest threat scenarios with citations.
    ThreatSuggestions,
    /// Draft feasibility/impact rating rationale.
    RatingRationale,
    /// Draft report summary wording.
    ReportSummary,
    /// Translate element text.
    Translation,
}

impl AiFeature {
    /// Canonical key used by policy logs and the golden-set gate.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::DamageWriter => "damage_writer",
            Self::ThreatSuggestions => "threat_suggestions",
            Self::RatingRationale => "rating_rationale",
            Self::ReportSummary => "report_summary",
            Self::Translation => "translation",
        }
    }
}

/// Security classification of a TARA project (AI-01, AI-03).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProjectClassification {
    /// Public / non-sensitive sample.
    Public,
    /// Internal company project.
    Internal,
    /// Confidential customer project.
    Confidential,
    /// Restricted project: may ONLY use providers where `data_leaves_company == false`.
    Restricted,
}

/// Supported model provider wire protocols as a single enum (AI-02).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderAdapter {
    /// OpenAI-compatible HTTP (`POST /v1/chat/completions`, `Authorization: Bearer`).
    OpenAiCompatible,
    /// Anthropic Messages API (`POST /v1/messages`, `x-api-key` + `anthropic-version`).
    AnthropicMessages,
}

/// 256-bit key encrypting provider API keys at rest.
#[derive(Clone)]
pub struct GatewayKey([u8; 32]);

impl GatewayKey {
    /// Generates a random 256-bit key from the OS CSPRNG.
    ///
    /// # Errors
    ///
    /// Returns [`AiGatewayError::Crypto`] if the CSPRNG fails.
    pub fn generate() -> Result<Self, AiGatewayError> {
        let mut bytes = [0_u8; 32];
        SystemRandom::new()
            .fill(&mut bytes)
            .map_err(|_| AiGatewayError::Crypto)?;
        Ok(Self(bytes))
    }

    /// Parses a 64-character hex string (e.g. from `AEGIS_SECRET_KEY`) into a 256-bit key.
    ///
    /// # Errors
    ///
    /// Returns [`AiGatewayError::InvalidInput`] if `hex` is not 64 valid hex digits.
    pub fn from_hex(hex: &str) -> Result<Self, AiGatewayError> {
        let s = hex.trim();
        if s.len() != 64 {
            return Err(AiGatewayError::InvalidInput(
                "gateway key must be 64 hex characters (32 bytes)",
            ));
        }
        let mut bytes = [0_u8; 32];
        for (i, chunk) in s.as_bytes().as_chunks::<2>().0.iter().enumerate() {
            let pair = std::str::from_utf8(chunk)
                .map_err(|_| AiGatewayError::InvalidInput("gateway key must be ASCII hex"))?;
            bytes[i] = u8::from_str_radix(pair, 16)
                .map_err(|_| AiGatewayError::InvalidInput("gateway key must be valid hex"))?;
        }
        Ok(Self(bytes))
    }

    /// Derives a domain-separated 256-bit key from a 64-character hex master
    /// secret using HKDF-SHA-256 (`ring::hkdf`), preventing key reuse across
    /// independent AES-256-GCM domains.
    ///
    /// # Errors
    ///
    /// Returns [`AiGatewayError::InvalidInput`] if `hex` is invalid, or
    /// [`AiGatewayError::Crypto`] if HKDF expansion fails.
    pub fn derive_from_master_hex(hex: &str, domain: &[u8]) -> Result<Self, AiGatewayError> {
        let master = Self::from_hex(hex)?;
        let salt = ring::hkdf::Salt::new(ring::hkdf::HKDF_SHA256, b"aegis-tara-master-kdf-v1");
        let prk = salt.extract(&master.0);
        let info = [domain];
        let okm = prk
            .expand(&info, ring::hkdf::HKDF_SHA256)
            .map_err(|_| AiGatewayError::Crypto)?;
        let mut derived = [0_u8; 32];
        okm.fill(&mut derived).map_err(|_| AiGatewayError::Crypto)?;
        Ok(Self(derived))
    }

    fn seal(&self, aad: &str, plaintext: &str) -> Result<SealedApiKey, AiGatewayError> {
        let mut nonce_bytes = [0_u8; NONCE_LEN];
        SystemRandom::new()
            .fill(&mut nonce_bytes)
            .map_err(|_| AiGatewayError::Crypto)?;
        let unbound = UnboundKey::new(&AES_256_GCM, &self.0).map_err(|_| AiGatewayError::Crypto)?;
        let key = LessSafeKey::new(unbound);
        let mut buf = plaintext.as_bytes().to_vec();
        key.seal_in_place_append_tag(
            Nonce::assume_unique_for_key(nonce_bytes),
            Aad::from(aad.as_bytes()),
            &mut buf,
        )
        .map_err(|_| AiGatewayError::Crypto)?;
        Ok(SealedApiKey {
            nonce: nonce_bytes,
            ciphertext: buf,
        })
    }

    fn open(&self, aad: &str, sealed: &SealedApiKey) -> Result<String, AiGatewayError> {
        let unbound = UnboundKey::new(&AES_256_GCM, &self.0).map_err(|_| AiGatewayError::Crypto)?;
        let key = LessSafeKey::new(unbound);
        let mut buf = sealed.ciphertext.clone();
        let plain = key
            .open_in_place(
                Nonce::assume_unique_for_key(sealed.nonce),
                Aad::from(aad.as_bytes()),
                &mut buf,
            )
            .map_err(|_| AiGatewayError::Crypto)?;
        String::from_utf8(plain.to_vec()).map_err(|_| AiGatewayError::Crypto)
    }
}

impl fmt::Debug for GatewayKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("GatewayKey([REDACTED])")
    }
}

impl Drop for GatewayKey {
    fn drop(&mut self) {
        self.0.fill(0);
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct SealedApiKey {
    nonce: [u8; NONCE_LEN],
    ciphertext: Vec<u8>,
}

/// Admin input for configuring one AI provider.
#[derive(Clone)]
pub struct ProviderInput {
    /// Stable slug identifier, e.g. `"local-vllm"` or `"anthropic-prod"`.
    pub id: String,
    /// Adapter protocol.
    pub adapter: ProviderAdapter,
    /// Base URL (`https://...`, or loopback `http://` for local models / mocks).
    pub base_url: String,
    /// Model identifier sent in requests.
    pub model: String,
    /// Whether prompts leave the company network (AI-03).
    pub data_leaves_company: bool,
    /// Model license string (e.g. `"Apache-2.0"`, `"Commercial"`).
    pub model_license: String,
    /// Plaintext API key (encrypted immediately on save; never logged).
    pub api_key: String,
}

impl fmt::Debug for ProviderInput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProviderInput")
            .field("id", &self.id)
            .field("adapter", &self.adapter)
            .field("base_url", &self.base_url)
            .field("model", &self.model)
            .field("data_leaves_company", &self.data_leaves_company)
            .field("model_license", &self.model_license)
            .field("api_key", &"[REDACTED]")
            .finish()
    }
}

/// Redacted summary of a configured AI provider (safe to show to admins/UIs).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderSummary {
    /// Provider slug.
    pub id: String,
    /// Adapter protocol.
    pub adapter: ProviderAdapter,
    /// Base URL.
    pub base_url: String,
    /// Model identifier.
    pub model: String,
    /// Whether prompts leave the company network (AI-03).
    pub data_leaves_company: bool,
    /// Model license string.
    pub model_license: String,
}

#[derive(Clone, Serialize, Deserialize)]
struct StoredProvider {
    summary: ProviderSummary,
    sealed_key: SealedApiKey,
}

/// Policy rule for one `(AiFeature, ProjectClassification)` pair (AI-01, AI-03).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicyRule {
    /// Whether this feature is enabled for this classification.
    pub enabled: bool,
    /// Configured provider ID to use.
    pub provider_id: String,
    /// Whether providers with `data_leaves_company == true` are allowed.
    /// Always overridden to `false` for [`ProjectClassification::Restricted`].
    pub allow_external_data: bool,
}

/// Verified structured output returned by [`AiGateway::invoke`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiResponse {
    /// Audit log entry ID (used to record human accept/reject via `record_decision`).
    pub audit_id: u64,
    /// Provider slug that served the request.
    pub provider_id: String,
    /// Model identifier.
    pub model: String,
    /// Parsed, schema-verified JSON payload.
    pub output: Value,
    /// Verified citations present in the readable project context.
    pub citations: Vec<String>,
}

struct State {
    enabled: bool,
    providers: BTreeMap<String, StoredProvider>,
    policies: BTreeMap<(AiFeature, ProjectClassification), PolicyRule>,
    golden_gate: Option<GoldenGate>,
}

#[derive(Serialize, Deserialize)]
struct DiskPolicy {
    feature: AiFeature,
    classification: ProjectClassification,
    rule: PolicyRule,
}

#[derive(Serialize, Deserialize)]
struct DiskGatewayState {
    enabled: bool,
    providers: BTreeMap<String, StoredProvider>,
    policies: Vec<DiskPolicy>,
}

fn write_atomic_private(path: &Path, bytes: &[u8]) -> Result<(), AiGatewayError> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .map_err(|e| AiGatewayError::Transport(format!("create dir: {e}")))?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, bytes).map_err(|e| AiGatewayError::Transport(format!("write: {e}")))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
    }
    std::fs::rename(&tmp, path).map_err(|e| AiGatewayError::Transport(format!("rename: {e}")))?;
    Ok(())
}

/// Server-side AI gateway, **off by default** (AI-01 to AI-05).
#[derive(Clone)]
pub struct AiGateway<H> {
    http: H,
    key: Arc<GatewayKey>,
    state: Arc<RwLock<State>>,
    audit: AiAuditLog,
    backing_file: Option<Arc<PathBuf>>,
}

impl<H: HttpClient> AiGateway<H> {
    /// Creates a new in-memory AI gateway, **disabled by default**.
    #[must_use]
    pub fn new(http: H, key: GatewayKey, retention: AiAuditRetention) -> Self {
        Self {
            http,
            key: Arc::new(key),
            state: Arc::new(RwLock::new(State {
                enabled: false,
                providers: BTreeMap::new(),
                policies: BTreeMap::new(),
                golden_gate: None,
            })),
            audit: AiAuditLog::new(retention),
            backing_file: None,
        }
    }

    /// Creates a file-backed AI gateway loading existing encrypted providers
    /// and policies from `path` (if present) and persisting every admin change.
    ///
    /// # Errors
    ///
    /// Returns [`AiGatewayError`] if an existing file cannot be read or parsed.
    pub fn with_backing_file(
        path: PathBuf,
        http: H,
        key: GatewayKey,
        retention: AiAuditRetention,
    ) -> Result<Self, AiGatewayError> {
        let mut state = State {
            enabled: false,
            providers: BTreeMap::new(),
            policies: BTreeMap::new(),
            golden_gate: None,
        };
        if path.exists() {
            let raw = std::fs::read(&path)
                .map_err(|e| AiGatewayError::Transport(format!("read state: {e}")))?;
            let disk: DiskGatewayState = serde_json::from_slice(&raw)
                .map_err(|_| AiGatewayError::InvalidInput("corrupt AI gateway state file"))?;
            state.enabled = disk.enabled;
            state.providers = disk.providers;
            for p in disk.policies {
                state.policies.insert((p.feature, p.classification), p.rule);
            }
        }
        Ok(Self {
            http,
            key: Arc::new(key),
            state: Arc::new(RwLock::new(state)),
            audit: AiAuditLog::new(retention),
            backing_file: Some(Arc::new(path)),
        })
    }

    fn persist_locked(&self, state: &State) -> Result<(), AiGatewayError> {
        let Some(path) = &self.backing_file else {
            return Ok(());
        };
        let disk = DiskGatewayState {
            enabled: state.enabled,
            providers: state.providers.clone(),
            policies: state
                .policies
                .iter()
                .map(|(&(feature, classification), rule)| DiskPolicy {
                    feature,
                    classification,
                    rule: rule.clone(),
                })
                .collect(),
        };
        let bytes = serde_json::to_vec_pretty(&disk).map_err(|_| AiGatewayError::Crypto)?;
        write_atomic_private(path, &bytes)
    }

    /// Returns whether the gateway is currently enabled.
    #[must_use]
    pub fn is_enabled(&self) -> bool {
        self.state
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .enabled
    }

    /// Returns the bounded AI audit log.
    #[must_use]
    pub fn audit_log(&self) -> &AiAuditLog {
        &self.audit
    }

    /// Enables or disables the AI gateway globally. Admin only.
    ///
    /// # Errors
    ///
    /// Returns [`AiGatewayError::Forbidden`] for non-admins.
    pub fn set_enabled(&self, principal: &Principal, enabled: bool) -> Result<(), AiGatewayError> {
        if !principal.admin {
            return Err(AiGatewayError::Forbidden);
        }
        let mut g = self
            .state
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        g.enabled = enabled;
        self.persist_locked(&g)?;
        Ok(())
    }

    /// Creates or updates a provider with an encrypted API key. Admin only.
    ///
    /// # Errors
    ///
    /// Returns [`AiGatewayError::Forbidden`], [`AiGatewayError::InvalidInput`],
    /// [`AiGatewayError::CapacityExceeded`], or [`AiGatewayError::Crypto`].
    pub fn set_provider(
        &self,
        principal: &Principal,
        input: &ProviderInput,
    ) -> Result<ProviderSummary, AiGatewayError> {
        if !principal.admin {
            return Err(AiGatewayError::Forbidden);
        }
        let id = input.id.trim();
        if id.is_empty()
            || id.len() > 64
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return Err(AiGatewayError::InvalidInput("invalid provider id"));
        }
        let base_url = input.base_url.trim().trim_end_matches('/');
        let url_ok = (base_url.starts_with("https://") && base_url.len() > "https://".len())
            || (base_url.starts_with("http://") && is_loopback_url(base_url));
        if !url_ok {
            return Err(AiGatewayError::InvalidInput(
                "provider URL must use https:// (or loopback http://)",
            ));
        }
        if input.model.trim().is_empty()
            || input.model_license.trim().is_empty()
            || input.api_key.trim().is_empty()
        {
            return Err(AiGatewayError::InvalidInput(
                "model, model_license, and api_key are required",
            ));
        }
        let sealed_key = self.key.seal(id, &input.api_key)?;
        let summary = ProviderSummary {
            id: id.to_owned(),
            adapter: input.adapter,
            base_url: base_url.to_owned(),
            model: input.model.trim().to_owned(),
            data_leaves_company: input.data_leaves_company,
            model_license: input.model_license.trim().to_owned(),
        };
        let mut g = self
            .state
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !g.providers.contains_key(id) && g.providers.len() >= MAX_PROVIDERS {
            return Err(AiGatewayError::CapacityExceeded);
        }
        g.providers.insert(
            id.to_owned(),
            StoredProvider {
                summary: summary.clone(),
                sealed_key,
            },
        );
        self.persist_locked(&g)?;
        Ok(summary)
    }

    /// Lists redacted summaries of all configured providers. Admin only.
    ///
    /// # Errors
    ///
    /// Returns [`AiGatewayError::Forbidden`] for non-admins.
    pub fn list_providers(
        &self,
        principal: &Principal,
    ) -> Result<Vec<ProviderSummary>, AiGatewayError> {
        if !principal.admin {
            return Err(AiGatewayError::Forbidden);
        }
        let g = self
            .state
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        Ok(g.providers.values().map(|p| p.summary.clone()).collect())
    }

    /// Sets the policy rule for `(feature, classification)`. Admin only.
    ///
    /// # Errors
    ///
    /// Returns [`AiGatewayError::Forbidden`] or [`AiGatewayError::ProviderNotFound`].
    pub fn set_policy(
        &self,
        principal: &Principal,
        feature: AiFeature,
        classification: ProjectClassification,
        rule: PolicyRule,
    ) -> Result<(), AiGatewayError> {
        if !principal.admin {
            return Err(AiGatewayError::Forbidden);
        }
        let mut g = self
            .state
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !g.providers.contains_key(&rule.provider_id) {
            return Err(AiGatewayError::ProviderNotFound);
        }
        g.policies.insert((feature, classification), rule);
        self.persist_locked(&g)?;
        Ok(())
    }

    /// Attaches or removes the optional golden-set evaluation gate (AI-06, 090).
    /// Admin only. Off by default (`None`).
    ///
    /// # Errors
    ///
    /// Returns [`AiGatewayError::Forbidden`] for non-admins.
    pub fn set_golden_gate(
        &self,
        principal: &Principal,
        gate: Option<GoldenGate>,
    ) -> Result<(), AiGatewayError> {
        if !principal.admin {
            return Err(AiGatewayError::Forbidden);
        }
        self.state
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .golden_gate = gate;
        Ok(())
    }

    /// Records the human accept or reject decision on a prior AI audit entry.
    pub fn record_decision(&self, audit_id: u64, decision: AiDecision) -> bool {
        self.audit.set_decision(audit_id, decision)
    }

    /// Invokes the AI gateway for `feature` on `project`, enforcing:
    /// global enable flag, caller read permission, policy table, egress rules,
    /// bounded context building, structured JSON schema & citation checks, and
    /// audit logging.
    ///
    /// # Errors
    ///
    /// Returns [`AiGatewayError`] on any policy, permission, transport, schema,
    /// or citation failure.
    #[allow(clippy::too_many_arguments)]
    pub async fn invoke(
        &self,
        principal: &Principal,
        project_id: ProjectId,
        classification: ProjectClassification,
        feature: AiFeature,
        project: &Project,
        access: &Access,
        user_prompt: &str,
        schema: &OutputSchema,
        now_ms: u64,
    ) -> Result<AiResponse, AiGatewayError> {
        self.invoke_with_prompt_version(
            principal,
            project_id,
            classification,
            feature,
            project,
            access,
            user_prompt,
            "default",
            schema,
            now_ms,
        )
        .await
    }

    /// Same as [`invoke`](Self::invoke), tagging the request with an explicit
    /// `prompt_version` checked against the golden-set gate when enabled (AI-06).
    ///
    /// # Errors
    ///
    /// Returns [`AiGatewayError`] on any policy, golden-gate, permission,
    /// transport, schema, or citation failure.
    #[allow(clippy::too_many_arguments)]
    pub async fn invoke_with_prompt_version(
        &self,
        principal: &Principal,
        project_id: ProjectId,
        classification: ProjectClassification,
        feature: AiFeature,
        project: &Project,
        access: &Access,
        user_prompt: &str,
        prompt_version: &str,
        schema: &OutputSchema,
        now_ms: u64,
    ) -> Result<AiResponse, AiGatewayError> {
        if principal.method != AuthMethod::Development
            && !access.allows(project_id, principal, Permission::Read)
        {
            let _ = self.audit.record(
                now_ms,
                &principal.subject,
                feature,
                "",
                "",
                Vec::new(),
                "forbidden: caller lacks project read permission",
                AiDecision::Denied,
            );
            return Err(AiGatewayError::Forbidden);
        }

        let (provider, api_key) = {
            let g = self
                .state
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if !g.enabled {
                return Err(AiGatewayError::Disabled);
            }
            let rule = g
                .policies
                .get(&(feature, classification))
                .filter(|r| r.enabled)
                .ok_or(AiGatewayError::PolicyDenied)?;
            let stored = g
                .providers
                .get(&rule.provider_id)
                .ok_or(AiGatewayError::ProviderNotFound)?;
            let external_allowed =
                rule.allow_external_data && classification != ProjectClassification::Restricted;
            if stored.summary.data_leaves_company && !external_allowed {
                let _ = self.audit.record(
                    now_ms,
                    &principal.subject,
                    feature,
                    &stored.summary.id,
                    &stored.summary.model,
                    Vec::new(),
                    "blocked: provider sends data outside company",
                    AiDecision::Denied,
                );
                return Err(AiGatewayError::DataEgressBlocked);
            }
            if let Some(gate) = &g.golden_gate {
                let ver = GoldenVersion {
                    feature: feature.as_str().to_owned(),
                    prompt: prompt_version.to_owned(),
                    model: format!("{}/{}", stored.summary.id, stored.summary.model),
                };
                if !gate.allows(&ver) {
                    let _ = self.audit.record(
                        now_ms,
                        &principal.subject,
                        feature,
                        &stored.summary.id,
                        &stored.summary.model,
                        Vec::new(),
                        "blocked: golden evaluation gate not passed",
                        AiDecision::Denied,
                    );
                    return Err(AiGatewayError::GoldenGateBlocked);
                }
            }
            let api_key = self.key.open(&stored.summary.id, &stored.sealed_key)?;
            (stored.summary.clone(), api_key)
        };

        let ctx = build_context(project);
        let ctx_refs: Vec<String> = ctx.allowed_citations.iter().cloned().collect();
        let req = build_provider_request(&provider, &api_key, user_prompt, &ctx.rendered)?;
        let resp = self.http.send(req).await.map_err(|e| {
            let msg = e.to_string();
            let _ = self.audit.record(
                now_ms,
                &principal.subject,
                feature,
                &provider.id,
                &provider.model,
                ctx_refs.clone(),
                &msg,
                AiDecision::Failed,
            );
            AiGatewayError::Transport(msg)
        })?;
        if !(200..300).contains(&resp.status) {
            let detail = format!("provider HTTP {}", resp.status);
            let _ = self.audit.record(
                now_ms,
                &principal.subject,
                feature,
                &provider.id,
                &provider.model,
                ctx_refs,
                &detail,
                AiDecision::Failed,
            );
            return Err(AiGatewayError::Remote {
                status: resp.status,
                detail,
            });
        }

        let content = extract_adapter_text(provider.adapter, &resp.body).inspect_err(|err| {
            let _ = self.audit.record(
                now_ms,
                &principal.subject,
                feature,
                &provider.id,
                &provider.model,
                ctx_refs.clone(),
                &err.to_string(),
                AiDecision::Failed,
            );
        })?;
        let parsed: Value = serde_json::from_str(&content).map_err(|_| {
            let err = AiGatewayError::SchemaViolation("model output is not valid JSON");
            let _ = self.audit.record(
                now_ms,
                &principal.subject,
                feature,
                &provider.id,
                &provider.model,
                ctx_refs.clone(),
                &err.to_string(),
                AiDecision::Failed,
            );
            err
        })?;
        let citations =
            validate_output(&parsed, schema, &ctx.allowed_citations).inspect_err(|err| {
                let _ = self.audit.record(
                    now_ms,
                    &principal.subject,
                    feature,
                    &provider.id,
                    &provider.model,
                    ctx_refs.clone(),
                    &err.to_string(),
                    AiDecision::Failed,
                );
            })?;

        let audit_id = self.audit.record(
            now_ms,
            &principal.subject,
            feature,
            &provider.id,
            &provider.model,
            ctx_refs,
            &content,
            AiDecision::Proposed,
        );
        Ok(AiResponse {
            audit_id,
            provider_id: provider.id,
            model: provider.model,
            output: parsed,
            citations,
        })
    }
}

fn build_provider_request(
    provider: &ProviderSummary,
    api_key: &str,
    user_prompt: &str,
    context_text: &str,
) -> Result<HttpRequest, AiGatewayError> {
    let system_msg = format!(
        "You are a TARA assistant. Respond with strict JSON only and cite only element IDs present in this context:\n{context_text}"
    );
    match provider.adapter {
        ProviderAdapter::OpenAiCompatible => {
            let body = serde_json::to_vec(&json!({
                "model": provider.model,
                "response_format": { "type": "json_object" },
                "messages": [
                    { "role": "system", "content": system_msg },
                    { "role": "user", "content": user_prompt }
                ]
            }))
            .map_err(|_| AiGatewayError::Crypto)?;
            Ok(HttpRequest {
                method: "POST",
                url: format!("{}/v1/chat/completions", provider.base_url),
                headers: vec![
                    ("accept", "application/json".to_owned()),
                    ("content-type", "application/json".to_owned()),
                    ("authorization", format!("Bearer {api_key}")),
                ],
                body,
            })
        }
        ProviderAdapter::AnthropicMessages => {
            let body = serde_json::to_vec(&json!({
                "model": provider.model,
                "max_tokens": 1024,
                "system": system_msg,
                "messages": [
                    { "role": "user", "content": user_prompt }
                ]
            }))
            .map_err(|_| AiGatewayError::Crypto)?;
            Ok(HttpRequest {
                method: "POST",
                url: format!("{}/v1/messages", provider.base_url),
                headers: vec![
                    ("accept", "application/json".to_owned()),
                    ("content-type", "application/json".to_owned()),
                    ("x-api-key", api_key.to_owned()),
                    ("anthropic-version", "2023-06-01".to_owned()),
                ],
                body,
            })
        }
    }
}

fn extract_adapter_text(adapter: ProviderAdapter, body: &[u8]) -> Result<String, AiGatewayError> {
    let val: Value = serde_json::from_slice(body).map_err(|_| AiGatewayError::Remote {
        status: 200,
        detail: "provider response was not valid JSON".into(),
    })?;
    let text = match adapter {
        ProviderAdapter::OpenAiCompatible => val
            .pointer("/choices/0/message/content")
            .and_then(Value::as_str),
        ProviderAdapter::AnthropicMessages => {
            val.pointer("/content/0/text").and_then(Value::as_str)
        }
    };
    text.map(str::to_owned)
        .ok_or_else(|| AiGatewayError::Remote {
            status: 200,
            detail: "provider response missing text content".into(),
        })
}

#[cfg(test)]
mod tests {
    use std::future::Future;

    use aegis_auth::error::AuthError;
    use aegis_auth::http::{HttpClient, HttpRequest, HttpResponse};
    use aegis_model::{AssetId, ComponentId, Methodology, Op, Project, Provenance};

    use super::context::{FieldType, OutputSchema};
    use super::*;
    use crate::golden::{Score, Thresholds};

    #[derive(Clone)]
    struct StubOpenAiHttp {
        content_json: String,
    }

    impl HttpClient for StubOpenAiHttp {
        fn send(
            &self,
            req: HttpRequest,
        ) -> impl Future<Output = Result<HttpResponse, AuthError>> + Send {
            let content = self.content_json.clone();
            async move {
                assert!(
                    req.url.ends_with("/v1/chat/completions"),
                    "unexpected URL: {}",
                    req.url
                );
                let body = serde_json::to_vec(&json!({
                    "choices": [{
                        "message": { "content": content }
                    }]
                }))
                .expect("serialize stub response");
                Ok(HttpResponse {
                    status: 200,
                    headers: vec![("content-type".into(), "application/json".into())],
                    body,
                })
            }
        }
    }

    fn restricted_project_and_asset_vid() -> (Project, String) {
        let m = Arc::new(Methodology::iso21434_r155().expect("builtin methodology"));
        let props = m.all_properties();
        let mut p = Project::new(m);
        let prov = Provenance::human("alice", 1_700_000_000_000);
        let comp = ComponentId::new_v7();
        let asset = AssetId::new_v7();
        p.apply(Op::AddComponent {
            id: comp,
            name: "Brake ECU".into(),
            parent: None,
            provenance: prov.clone(),
        })
        .expect("add component");
        p.apply(Op::AddAsset {
            id: asset,
            name: "CAN-FD Braking Command".into(),
            properties: props,
            provenance: prov,
        })
        .expect("add asset");
        let vid = p
            .asset_visual_id(p.asset_idx(&asset).expect("asset idx"))
            .expect("asset visual id");
        (p, vid)
    }

    #[tokio::test]
    async fn assist_model_restricted_project_enforces_egress_and_golden_gate() {
        let (project, asset_vid) = restricted_project_and_asset_vid();
        let stub = StubOpenAiHttp {
            content_json: json!({
                "summary": "CAN-FD braking command spoofing threat",
                "citations": [asset_vid]
            })
            .to_string(),
        };
        let gw = AiGateway::new(
            stub,
            GatewayKey::generate().expect("key"),
            AiAuditRetention::default(),
        );
        let admin = Principal::admin("admin");
        let project_id = ProjectId::new_v7();
        let access = Access::default();
        let schema = OutputSchema {
            required_fields: vec![("summary".into(), FieldType::NonEmptyString)],
            require_citations: true,
        };

        gw.set_enabled(&admin, true).expect("enable gateway");
        let local_provider = ProviderInput {
            id: "assist-model".into(),
            adapter: ProviderAdapter::OpenAiCompatible,
            base_url: "http://127.0.0.1:8080".into(),
            model: "qwen3-1.7b-tara-lora".into(),
            data_leaves_company: false,
            model_license: "Apache-2.0".into(),
            api_key: "local-assist-internal-key".into(),
        };
        let summary = gw
            .set_provider(&admin, &local_provider)
            .expect("register assist-model");
        assert!(!summary.data_leaves_company);
        assert_eq!(summary.model_license, "Apache-2.0");
        assert_eq!(summary.adapter, ProviderAdapter::OpenAiCompatible);

        gw.set_policy(
            &admin,
            AiFeature::ThreatSuggestions,
            ProjectClassification::Restricted,
            PolicyRule {
                enabled: true,
                provider_id: "assist-model".into(),
                allow_external_data: false,
            },
        )
        .expect("set policy");

        // 1. Blocked when the golden gate is attached and has not passed yet.
        gw.set_golden_gate(&admin, Some(GoldenGate::default()))
            .expect("attach empty gate");
        let blocked_gate = gw
            .invoke_with_prompt_version(
                &admin,
                project_id,
                ProjectClassification::Restricted,
                AiFeature::ThreatSuggestions,
                &project,
                &access,
                "Suggest threats for Brake ECU.",
                "v1",
                &schema,
                1_700_000_000_001,
            )
            .await;
        assert_eq!(blocked_gate, Err(AiGatewayError::GoldenGateBlocked));

        // 2. Accepted on Restricted project once the golden gate passes for this version.
        let mut passed_gate = GoldenGate::default();
        let shortfalls = passed_gate.record(
            GoldenVersion {
                feature: AiFeature::ThreatSuggestions.as_str().into(),
                prompt: "v1".into(),
                model: "assist-model/qwen3-1.7b-tara-lora".into(),
            },
            Score {
                expected: 3,
                produced: 3,
                matched: 3,
                rated: 3,
                agreed: 3,
                unresolved: 0,
            },
            Thresholds {
                recall: 667,
                precision: 667,
                rating_agreement: 667,
            },
        );
        assert!(shortfalls.is_empty());
        gw.set_golden_gate(&admin, Some(passed_gate))
            .expect("attach passing gate");

        let ok = gw
            .invoke_with_prompt_version(
                &admin,
                project_id,
                ProjectClassification::Restricted,
                AiFeature::ThreatSuggestions,
                &project,
                &access,
                "Suggest threats for Brake ECU.",
                "v1",
                &schema,
                1_700_000_000_002,
            )
            .await
            .expect("local Apache-2.0 assist-model with passing gate should succeed");
        assert_eq!(ok.provider_id, "assist-model");
        assert_eq!(ok.model, "qwen3-1.7b-tara-lora");
        assert_eq!(ok.citations, vec![asset_vid]);

        // 3. Blocked on Restricted project when data_leaves_company is true (even if policy tries to allow external data).
        let external_provider = ProviderInput {
            data_leaves_company: true,
            ..local_provider
        };
        gw.set_provider(&admin, &external_provider)
            .expect("update provider to external");
        gw.set_policy(
            &admin,
            AiFeature::ThreatSuggestions,
            ProjectClassification::Restricted,
            PolicyRule {
                enabled: true,
                provider_id: "assist-model".into(),
                allow_external_data: true,
            },
        )
        .expect("update policy");

        let blocked_egress = gw
            .invoke_with_prompt_version(
                &admin,
                project_id,
                ProjectClassification::Restricted,
                AiFeature::ThreatSuggestions,
                &project,
                &access,
                "Suggest threats for Brake ECU.",
                "v1",
                &schema,
                1_700_000_000_003,
            )
            .await;
        assert_eq!(blocked_egress, Err(AiGatewayError::DataEgressBlocked));
    }
}
