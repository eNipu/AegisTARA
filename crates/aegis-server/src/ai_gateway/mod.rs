//! Server-side AI gateway (AI-01 to AI-05, D12).
//!
//! Off by default. Admins configure providers with AES-256-GCM encrypted API
//! keys, a `data_leaves_company` flag, a `model_license` string, and one
//! [`ProviderAdapter`] enum covering OpenAI-compatible HTTP and Anthropic
//! Messages. Per-feature and per-classification policies govern access,
//! restricted projects cannot send data outside the company, context is limited
//! to what the caller may read, and every invocation is recorded in a bounded
//! audit log.
//!
//! The engine owns the facts and the model writes wording around them (see
//! [`prompt`]). Every answer is constrained to a JSON schema at the provider,
//! checked again here, asked for once more when it fails, and refused when it
//! fails twice. A feature runs only with a prompt and model that passed the
//! golden set ([`crate::golden::Gate`]); before the first passing run every
//! feature is refused.

pub mod audit;
pub mod context;
pub mod missed;
pub mod prompt;
pub mod translate;
pub mod wave1;

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use std::time::Duration;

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
use context::{ContextBundle, build_context};
use prompt::{Field, Prompt};

/// Maximum configured AI providers on one server.
pub const MAX_PROVIDERS: usize = 32;

/// How often a model is asked: once, and then again for the texts that were
/// refused, with the reason.
pub const MAX_ATTEMPTS: usize = 3;

/// Most tokens one answer may take. Cloud models count their reasoning, so
/// this is far above the texts themselves; a model in the company's own
/// network gets [`Prompt::enough_tokens`] and has its reasoning turned off.
const MAX_ANSWER_TOKENS: usize = 8_192;

/// Longest wait for one answer. A small model on a server without a graphics
/// card needs minutes for a long one. The whole call has
/// [`AI_CALL_TIMEOUT`](aegis_proto::AI_CALL_TIMEOUT).
pub const ANSWER_TIMEOUT: Duration = Duration::from_secs(240);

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
    /// The answer did not have the requested shape or language (AI-04).
    #[error("AI answer refused: {0}")]
    SchemaViolation(&'static str),
    /// The answer states a number or an ID the project does not have (AI-04,
    /// AI-07).
    #[error("AI answer refused: it states {0:?}, which is not in the project")]
    UnsupportedFact(String),
    /// A text is not about the element it was asked for (AI-07).
    #[error("AI answer refused: the text does not contain the words {0:?}")]
    OffTopic(String),
    /// A translation dropped a number or an ID of its source (AI-09).
    #[error("AI answer refused: it leaves out {0:?} from the source text")]
    LostInTranslation(String),
    /// Golden-set evaluation gate blocked this (feature, prompt, model) version (AI-06).
    #[error("AI feature version has not passed the golden evaluation gate")]
    GoldenGateBlocked,
    /// The engine finds nothing left to draft, so no model is asked.
    #[error("nothing to draft: {0}")]
    NothingToDraft(&'static str),
}

impl AiGatewayError {
    /// Whether the model's answer was at fault, so that asking again can help.
    #[must_use]
    pub const fn is_bad_answer(&self) -> bool {
        matches!(
            self,
            Self::SchemaViolation(_)
                | Self::UnsupportedFact(_)
                | Self::OffTopic(_)
                | Self::LostInTranslation(_)
        )
    }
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
    /// Propose threat scenarios the analyst missed.
    MissedThreats,
    /// Propose damage scenarios the analyst missed.
    MissedDamages,
    /// Propose ways through an attack tree the analyst missed.
    MissedPaths,
    /// Propose the reasons the analyst did not write down.
    MissedReasons,
}

impl AiFeature {
    /// Every feature.
    pub const ALL: [Self; 9] = [
        Self::DamageWriter,
        Self::ThreatSuggestions,
        Self::RatingRationale,
        Self::ReportSummary,
        Self::Translation,
        Self::MissedThreats,
        Self::MissedDamages,
        Self::MissedPaths,
        Self::MissedReasons,
    ];

    /// What the app's buttons ask for: "Find what is missing" and "Improve
    /// the reasons".
    pub const MISSED: [Self; 4] = [
        Self::MissedThreats,
        Self::MissedDamages,
        Self::MissedPaths,
        Self::MissedReasons,
    ];

    /// Canonical key used by policy logs and the golden-set gate.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::DamageWriter => "damage_writer",
            Self::ThreatSuggestions => "threat_suggestions",
            Self::RatingRationale => "rating_rationale",
            Self::ReportSummary => "report_summary",
            Self::Translation => "translation",
            Self::MissedThreats => "missed_threats",
            Self::MissedDamages => "missed_damages",
            Self::MissedPaths => "missed_paths",
            Self::MissedReasons => "missed_reasons",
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

impl ProjectClassification {
    /// Every classification.
    pub const ALL: [Self; 4] = [
        Self::Public,
        Self::Internal,
        Self::Confidential,
        Self::Restricted,
    ];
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

impl ProviderInput {
    /// The provider without its key.
    #[must_use]
    pub fn summary(&self) -> ProviderSummary {
        ProviderSummary {
            id: self.id.trim().to_owned(),
            adapter: self.adapter,
            base_url: self.base_url.trim().trim_end_matches('/').to_owned(),
            model: self.model.trim().to_owned(),
            data_leaves_company: self.data_leaves_company,
            model_license: self.model_license.trim().to_owned(),
        }
    }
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

/// The accepted texts of an answer, by field name.
pub type Texts = BTreeMap<String, String>;

/// Who asks for what project.
#[derive(Clone, Copy, Debug)]
pub struct AiRequest<'a> {
    /// The caller; must be allowed to read the project.
    pub principal: &'a Principal,
    /// The project's ID.
    pub project_id: ProjectId,
    /// The project as the caller sees it.
    pub project: &'a Project,
    /// The access table.
    pub access: &'a Access,
    /// Time of the request in ms since the Unix epoch.
    pub now_ms: u64,
}

/// A checked answer returned by [`AiGateway::invoke`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiResponse<T> {
    /// Audit log entry ID (used to record human accept/reject via `record_decision`).
    pub audit_id: u64,
    /// Provider slug that served the request.
    pub provider_id: String,
    /// Model identifier.
    pub model: String,
    /// What the feature made of the answer.
    pub value: T,
    /// The elements the request was about, by visual ID.
    pub citations: Vec<String>,
}

struct State {
    enabled: bool,
    providers: BTreeMap<String, StoredProvider>,
    policies: BTreeMap<(AiFeature, ProjectClassification), PolicyRule>,
    /// What an administrator said; every other project is restricted.
    classifications: BTreeMap<ProjectId, ProjectClassification>,
}

/// Where the approved feature versions come from.
#[derive(Clone)]
enum GateSource {
    Fixed(Arc<GoldenGate>),
    /// A file that `aegis-golden` writes for this suite. It is read for every
    /// question, so that a new run counts at once, whether it passed or not.
    File(Arc<Path>, Arc<str>),
}

#[derive(Serialize, Deserialize)]
struct DiskPolicy {
    feature: AiFeature,
    classification: ProjectClassification,
    rule: PolicyRule,
}

impl State {
    fn classification(&self, project: ProjectId) -> ProjectClassification {
        self.classifications
            .get(&project)
            .copied()
            .unwrap_or(ProjectClassification::Restricted)
    }
}

#[derive(Serialize, Deserialize)]
struct DiskGatewayState {
    enabled: bool,
    providers: BTreeMap<String, StoredProvider>,
    policies: Vec<DiskPolicy>,
    #[serde(default)]
    classifications: BTreeMap<String, ProjectClassification>,
}

/// Server-side AI gateway, **off by default** (AI-01 to AI-05).
#[derive(Clone)]
pub struct AiGateway<H> {
    http: H,
    key: Arc<GatewayKey>,
    state: Arc<RwLock<State>>,
    audit: AiAuditLog,
    backing_file: Option<Arc<PathBuf>>,
    golden_gate: GateSource,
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
                classifications: BTreeMap::new(),
            })),
            audit: AiAuditLog::new(retention),
            backing_file: None,
            golden_gate: GateSource::Fixed(Arc::default()),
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
            classifications: BTreeMap::new(),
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
            for (id, classification) in disk.classifications {
                let id = id
                    .parse()
                    .map_err(|_| AiGatewayError::InvalidInput("corrupt AI gateway state file"))?;
                state.classifications.insert(id, classification);
            }
        }
        Ok(Self {
            http,
            key: Arc::new(key),
            state: Arc::new(RwLock::new(state)),
            audit: AiAuditLog::new(retention),
            backing_file: Some(Arc::new(path)),
            golden_gate: GateSource::Fixed(Arc::default()),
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
            classifications: state
                .classifications
                .iter()
                .map(|(id, c)| (id.to_string(), *c))
                .collect(),
        };
        let bytes = serde_json::to_vec_pretty(&disk).map_err(|_| AiGatewayError::Crypto)?;
        crate::private_file::write(path, &bytes)
            .map_err(|e| AiGatewayError::Transport(format!("write state: {e}")))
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
        let summary = input.summary();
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

    /// Says how confidential a project is, which picks its policy rules. A
    /// project nobody has classified is [`ProjectClassification::Restricted`].
    /// Admin only: whoever asks the model has no say in where the project may
    /// go.
    ///
    /// # Errors
    ///
    /// Returns [`AiGatewayError::Forbidden`] for non-admins.
    pub fn set_classification(
        &self,
        principal: &Principal,
        project: ProjectId,
        classification: ProjectClassification,
    ) -> Result<(), AiGatewayError> {
        if !principal.admin {
            return Err(AiGatewayError::Forbidden);
        }
        let mut g = self
            .state
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        g.classifications.insert(project, classification);
        self.persist_locked(&g)
    }

    /// How confidential a project is.
    #[must_use]
    pub fn classification(&self, project: ProjectId) -> ProjectClassification {
        let g = self
            .state
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        g.classification(project)
    }

    /// Uses the model that runs next to this server (`deploy/compose.assist.yaml`)
    /// for [`AiFeature::MISSED`], for every classification, since no data
    /// leaves the host. A rule an administrator has set stays as it is. This
    /// does not switch the gateway on.
    ///
    /// # Errors
    ///
    /// Returns [`AiGatewayError::InvalidInput`] for a provider that is not on
    /// this host, or any error of [`Self::set_provider`].
    pub fn use_local_model(&self, input: &ProviderInput) -> Result<(), AiGatewayError> {
        if input.data_leaves_company || !is_loopback_url(&input.base_url) {
            return Err(AiGatewayError::InvalidInput("not a model on this host"));
        }
        let provider = self.set_provider(&Principal::admin("server"), input)?;
        let mut g = self
            .state
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        for feature in AiFeature::MISSED {
            for classification in ProjectClassification::ALL {
                g.policies
                    .entry((feature, classification))
                    .or_insert_with(|| PolicyRule {
                        enabled: true,
                        provider_id: provider.id.clone(),
                        allow_external_data: false,
                    });
            }
        }
        self.persist_locked(&g)
    }

    /// Whether the app's buttons would get an answer once the gateway is on:
    /// some feature of [`AiFeature::MISSED`] has a rule, a provider and a
    /// passed golden run for a project nobody has classified.
    #[must_use]
    pub fn is_ready(&self) -> bool {
        let gate = self.gate();
        let g = self
            .state
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        AiFeature::MISSED.into_iter().any(|feature| {
            g.policies
                .get(&(feature, ProjectClassification::Restricted))
                .filter(|rule| rule.enabled)
                .and_then(|rule| g.providers.get(&rule.provider_id))
                .is_some_and(|p| {
                    !p.summary.data_leaves_company
                        && gate.allows(&golden_version(feature, &p.summary))
                })
        })
    }

    /// Uses `gate` as the golden-set gate (AI-06, 090). A new gateway has an
    /// empty one, which refuses every feature.
    #[must_use]
    pub fn with_golden_gate(mut self, gate: GoldenGate) -> Self {
        self.golden_gate = GateSource::Fixed(Arc::new(gate));
        self
    }

    /// Uses the gate file at `path`, written by `aegis-golden` for `suite`.
    /// Without the file every feature is refused, until there is one.
    ///
    /// # Errors
    ///
    /// When the file is there but cannot be read.
    pub fn with_golden_file(mut self, path: &Path, suite: &str) -> Result<Self, String> {
        GoldenGate::load(path, suite)?;
        self.golden_gate = GateSource::File(path.into(), suite.into());
        Ok(self)
    }

    /// What is approved now. A file damaged since the start approves nothing.
    fn gate(&self) -> Arc<GoldenGate> {
        match &self.golden_gate {
            GateSource::Fixed(gate) => Arc::clone(gate),
            GateSource::File(path, suite) => Arc::new(
                GoldenGate::load(path, suite)
                    .inspect_err(|error| tracing::error!(%error, "AI features are refused"))
                    .unwrap_or_default(),
            ),
        }
    }

    /// Records the human accept or reject decision on a prior AI audit entry.
    /// Only the user the proposal was made to, or an admin, may decide on it;
    /// `false` when there is no such entry for `principal`.
    pub fn record_decision(
        &self,
        principal: &Principal,
        audit_id: u64,
        decision: AiDecision,
    ) -> bool {
        let user = (!principal.admin).then_some(&*principal.subject);
        self.audit.set_decision(audit_id, user, decision)
    }

    /// The provider and its API key for `feature`, or why it is refused,
    /// with the provider if one was reached.
    fn admit(
        &self,
        request: &AiRequest<'_>,
        feature: AiFeature,
    ) -> Result<(ProviderSummary, String), Refusal> {
        let principal = request.principal;
        if principal.method != AuthMethod::Development
            && !request
                .access
                .allows(request.project_id, principal, Permission::Read)
        {
            return Err((AiGatewayError::Forbidden, None));
        }
        let g = self
            .state
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !g.enabled {
            return Err((AiGatewayError::Disabled, None));
        }
        let classification = g.classification(request.project_id);
        let rule = g
            .policies
            .get(&(feature, classification))
            .filter(|r| r.enabled)
            .ok_or((AiGatewayError::PolicyDenied, None))?;
        let stored = g
            .providers
            .get(&rule.provider_id)
            .ok_or((AiGatewayError::ProviderNotFound, None))?;
        let provider = &stored.summary;
        let refuse = |e| Err((e, Some(Box::new(provider.clone()))));
        let external_allowed =
            rule.allow_external_data && classification != ProjectClassification::Restricted;
        if provider.data_leaves_company && !external_allowed {
            return refuse(AiGatewayError::DataEgressBlocked);
        }
        if !self.gate().allows(&golden_version(feature, provider)) {
            return refuse(AiGatewayError::GoldenGateBlocked);
        }
        match self.key.open(&provider.id, &stored.sealed_key) {
            Ok(api_key) => Ok((provider.clone(), api_key)),
            Err(e) => refuse(e),
        }
    }

    /// Asks the model `prompt` about the request's project. In order: the
    /// caller's read permission, the global switch, the policy table, the
    /// egress rule, the golden gate, the model, the checks of
    /// [`Prompt::check`], and `read`, which turns the texts (by field name)
    /// into the feature's result or refuses them. A refused text is asked for
    /// again, up to [`MAX_ATTEMPTS`] times in all; the others are kept.
    /// Every attempt and every refusal is audited.
    ///
    /// Threat suggestions are delivered without the lines that stay refused:
    /// the engine finds those threats still open the next time.
    ///
    /// # Errors
    ///
    /// Returns [`AiGatewayError`] for the first check that fails.
    pub async fn invoke<T>(
        &self,
        request: AiRequest<'_>,
        prompt: &Prompt,
        read: impl Fn(&Texts) -> Result<T, AiGatewayError>,
    ) -> Result<AiResponse<T>, AiGatewayError> {
        // A translation needs its source text and nothing else.
        let context = match prompt.feature {
            AiFeature::Translation => ContextBundle {
                ids: prompt.citations.iter().cloned().collect(),
                rendered: String::new(),
            },
            _ => build_context(request.project),
        };
        let audit = |provider: Option<&ProviderSummary>, text: &str, decision| {
            let (id, model) = provider.map_or(("", ""), |p| (&*p.id, &*p.model));
            let refs = match decision {
                AiDecision::Denied => Vec::new(),
                _ => context.ids.iter().cloned().collect(),
            };
            self.audit.record(
                request.now_ms,
                &request.principal.subject,
                prompt.feature,
                id,
                model,
                refs,
                text,
                decision,
            )
        };
        let (provider, api_key) =
            self.admit(&request, prompt.feature)
                .map_err(|(err, provider)| {
                    let _ = audit(provider.as_deref(), &err.to_string(), AiDecision::Denied);
                    err
                })?;
        let deliver = |texts: &Texts| -> Result<AiResponse<T>, AiGatewayError> {
            let value = read(texts)?;
            let shown: Vec<&str> = texts.values().map(String::as_str).collect();
            Ok(AiResponse {
                audit_id: audit(Some(&provider), &shown.join("; "), AiDecision::Proposed),
                provider_id: provider.id.clone(),
                model: provider.model.clone(),
                value,
                citations: prompt.citations.clone(),
            })
        };

        let base = prompt.user(&context.rendered);
        let known = prompt.known(&context.rendered);
        let mut texts = Texts::new();
        let mut user = base.clone();
        let mut last = AiGatewayError::SchemaViolation("no answer");
        for _ in 0..MAX_ATTEMPTS {
            let missing: Vec<&Field> = prompt
                .fields
                .iter()
                .filter(|f| !texts.contains_key(&f.name))
                .collect();
            // The caller may hang up while the model works; the data was sent.
            let mut pending = OnDrop(Some(|| {
                let _ = audit(
                    Some(&provider),
                    "cancelled by the caller",
                    AiDecision::Failed,
                );
            }));
            let message = Message {
                system: prompt.system(),
                user: user.clone(),
                schema: prompt::schema(&missing),
                tokens: prompt.enough_tokens(missing.len()),
            };
            let answer = self.ask(&provider, &api_key, &message).await;
            pending.0 = None;
            let answer = match answer {
                Ok(content) => serde_json::from_str(&content).unwrap_or_default(),
                Err(err) if err.is_bad_answer() => Value::Null,
                Err(err) => {
                    let _ = audit(Some(&provider), &err.to_string(), AiDecision::Failed);
                    return Err(err);
                }
            };
            let mut why = Vec::new();
            for field in missing {
                match prompt.check(field, &answer, &known) {
                    Ok(text) => {
                        texts.insert(field.name.clone(), text);
                    }
                    Err(err) => {
                        why.push(format!("{}: {err}", field.name));
                        last = err;
                    }
                }
            }
            if why.is_empty() {
                match deliver(&texts) {
                    Err(err) if err.is_bad_answer() => {
                        why.push(err.to_string());
                        last = err;
                        texts.clear();
                    }
                    done => return done,
                }
            }
            let _ = audit(Some(&provider), &why.join("; "), AiDecision::Failed);
            let why = why.join("\n");
            user = format!("{base}\n\n{}\n{why}", prompt::AGAIN);
        }
        if prompt.feature == AiFeature::ThreatSuggestions && !texts.is_empty() {
            return deliver(&texts);
        }
        Err(last)
    }

    /// One exchange with the provider: the text of its answer.
    async fn ask(
        &self,
        provider: &ProviderSummary,
        api_key: &str,
        message: &Message,
    ) -> Result<String, AiGatewayError> {
        let request = build_provider_request(provider, api_key, message)?;
        let response = self
            .http
            .send(request)
            .await
            .map_err(|e| AiGatewayError::Transport(e.to_string()))?;
        if !(200..300).contains(&response.status) {
            return Err(AiGatewayError::Remote {
                status: response.status,
                detail: format!("provider HTTP {}", response.status),
            });
        }
        extract_adapter_text(provider.adapter, &response.body)
    }
}

/// One message to a model.
struct Message {
    system: &'static str,
    user: String,
    /// JSON schema of the answer.
    schema: Value,
    /// Tokens that are plenty for the answer of a model without reasoning.
    tokens: usize,
}

/// Why a request is refused, with the provider if one was reached.
type Refusal = (AiGatewayError, Option<Box<ProviderSummary>>);

/// Calls its function when dropped, unless that was taken out.
struct OnDrop<F: Fn()>(Option<F>);

impl<F: Fn()> Drop for OnDrop<F> {
    fn drop(&mut self) {
        if let Some(f) = &self.0 {
            f();
        }
    }
}

/// `feature` as it runs on `provider`, the key of the golden gate.
#[must_use]
pub fn golden_version(feature: AiFeature, provider: &ProviderSummary) -> GoldenVersion {
    GoldenVersion {
        feature: feature.as_str().to_owned(),
        prompt: prompt::version(feature),
        model: format!("{}/{}", provider.id, provider.model),
    }
}

fn build_provider_request(
    provider: &ProviderSummary,
    api_key: &str,
    message: &Message,
) -> Result<HttpRequest, AiGatewayError> {
    let Message {
        system,
        user,
        schema,
        tokens,
    } = message;
    let tokens = if provider.data_leaves_company {
        MAX_ANSWER_TOKENS
    } else {
        (*tokens).min(MAX_ANSWER_TOKENS)
    };
    let (path, mut headers, mut body) = match provider.adapter {
        ProviderAdapter::OpenAiCompatible => {
            let mut body = json!({
                "model": provider.model,
                "max_completion_tokens": tokens,
                "response_format": {
                    "type": "json_schema",
                    "json_schema": { "name": "answer", "strict": true, "schema": schema },
                },
                "messages": [
                    { "role": "system", "content": system },
                    { "role": "user", "content": user }
                ]
            });
            // A model in the company's own network answers the same way every
            // time, so the golden run measures what users get. Cloud models
            // that reason refuse the parameter.
            if !provider.data_leaves_company {
                body["temperature"] = json!(0);
            }
            (
                "/v1/chat/completions",
                vec![("authorization", format!("Bearer {api_key}"))],
                body,
            )
        }
        // No server-side fallback model: the golden gate approved this model
        // only.
        ProviderAdapter::AnthropicMessages => (
            "/v1/messages",
            vec![
                ("x-api-key", api_key.to_owned()),
                ("anthropic-version", "2023-06-01".to_owned()),
            ],
            json!({
                "model": provider.model,
                "max_tokens": tokens,
                "system": system,
                "output_config": {
                    "format": { "type": "json_schema", "schema": schema }
                },
                "messages": [{ "role": "user", "content": user }]
            }),
        ),
    };
    // The model writes its fields in the order of the schema. Without this the
    // order depends on whether any crate of the build turns on serde_json's
    // `preserve_order`, and the golden run would measure another request.
    body.sort_all_objects();
    headers.push(("accept", "application/json".to_owned()));
    headers.push(("content-type", "application/json".to_owned()));
    Ok(HttpRequest {
        method: "POST",
        url: format!("{}{path}", provider.base_url),
        headers,
        body: serde_json::to_vec(&body).map_err(|_| AiGatewayError::Crypto)?,
    })
}

/// The text of a provider's answer, if the model finished it.
fn extract_adapter_text(adapter: ProviderAdapter, body: &[u8]) -> Result<String, AiGatewayError> {
    let remote = |detail: &str| AiGatewayError::Remote {
        status: 200,
        detail: detail.to_owned(),
    };
    let val: Value =
        serde_json::from_slice(body).map_err(|_| remote("provider response was not valid JSON"))?;
    let (stop, text) = match adapter {
        ProviderAdapter::OpenAiCompatible => (
            val.pointer("/choices/0/finish_reason"),
            val.pointer("/choices/0/message/content"),
        ),
        // Reasoning comes in blocks of its own before the text.
        ProviderAdapter::AnthropicMessages => (
            val.get("stop_reason"),
            val["content"]
                .as_array()
                .and_then(|blocks| blocks.iter().rev().find(|b| b["type"] == "text"))
                .and_then(|block| block.get("text")),
        ),
    };
    match stop.and_then(Value::as_str) {
        Some("length" | "max_tokens" | "schema_enforcement_failed") => {
            return Err(AiGatewayError::SchemaViolation(
                "the model did not finish its answer",
            ));
        }
        Some("refusal" | "content_filter") => return Err(remote("the model declined the request")),
        _ => {}
    }
    let text = text
        .and_then(Value::as_str)
        .ok_or_else(|| remote("provider response missing text content"))?;
    // Some local servers leave the model's reasoning in front of the answer.
    let answer = text.rsplit_once("</think>").map_or(text, |(_, rest)| rest);
    Ok(answer.trim().to_owned())
}
