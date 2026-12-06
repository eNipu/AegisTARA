//! Multi-TARA external results (`158-external-results`, MTA-01, MTA-02) and
//! composite projects (`159-composite-projects`, MTA-03, MTA-04, D31).
//!
//! Enables assembling a vehicle- or system-of-systems TARA from independently
//! owned member TARA baselines without coupling their leases, histories, or
//! standalone workflows:
//! - Every imported result is bound to an immutable [`BaselinePin`] (project ID,
//!   baseline ID, SHA-256 baseline hash, and methodology pin) and marked
//!   `read_only = true`.
//! - Updates from a newer source baseline are never applied silently: callers
//!   first inspect an [`ExternalResultDiff`] and then explicitly apply the pin
//!   update as a reviewed operation.
//! - [`CompositeProject`] merges pinned [`MemberProject`] entries with
//!   cross-member qualified IDs (`"<alias>:<visual_id>"`, e.g. `"ECU:T03"`) and
//!   enforces [`NdaScope`] redaction when a supplier TARA is under NDA.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Maximum alias length in bytes for a member/source project.
pub const MAX_SOURCE_ALIAS_BYTES: usize = 32;

/// Maximum number of pinned member projects in a single composite project.
pub const MAX_COMPOSITE_MEMBERS: usize = 64;

/// Errors returned by multi-TARA pinning, diffing, and composite assembly.
#[derive(Clone, Debug, Error, PartialEq, Eq)]
pub enum MultiTaraError {
    /// Source or member alias is empty, too long, or contains invalid characters.
    #[error("invalid source alias '{0}': expected 1..=32 ASCII alphanumeric, '-' or '_' chars")]
    InvalidAlias(String),
    /// A [`BaselinePin`] field is missing or its hash is not 64 hex characters.
    #[error("invalid baseline pin: {0}")]
    InvalidPin(&'static str),
    /// Source baseline methodology does not match the consuming project's methodology.
    #[error(
        "methodology mismatch: expected {expected_key} ({expected_digest}), got {got_key} ({got_digest})"
    )]
    MethodologyMismatch {
        /// Expected methodology key.
        expected_key: String,
        /// Expected methodology content digest.
        expected_digest: String,
        /// Source baseline methodology key.
        got_key: String,
        /// Source baseline methodology content digest.
        got_digest: String,
    },
    /// Attempted to register an external result that was not marked read-only.
    #[error("external result '{0}' must be read-only")]
    NotReadOnly(String),
    /// External result ID did not match the expected `<alias>:<visual_id>` format.
    #[error("external result '{got}' must be qualified with alias '{alias}:'")]
    InvalidQualifiedId {
        /// Expected source alias prefix.
        alias: String,
        /// Actual external ID supplied.
        got: String,
    },
    /// Source alias was not found in the registry or composite project.
    #[error("unknown source alias '{0}'")]
    UnknownSource(String),
    /// Member alias already exists in the composite project.
    #[error("duplicate member alias '{0}'")]
    DuplicateMember(String),
    /// Composite project reached [`MAX_COMPOSITE_MEMBERS`].
    #[error("composite project member limit ({MAX_COMPOSITE_MEMBERS}) exceeded")]
    TooManyMembers,
}

/// Immutable cryptographic pin to a specific baseline of another TARA project.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BaselinePin {
    /// Stable identifier of the source project (server project UUID or folder ID).
    pub source_project_id: String,
    /// Human-readable display name of the source project.
    pub source_name: String,
    /// Baseline identifier in the source project.
    pub baseline_id: String,
    /// 64-character hex SHA-256 digest of the pinned baseline snapshot.
    pub baseline_hash: String,
    /// Methodology key pinned by the source baseline.
    pub methodology_key: String,
    /// Immutable methodology pack digest pinned by the source baseline.
    pub methodology_digest: String,
}

impl BaselinePin {
    /// Validates that every pin field is non-empty and `baseline_hash` is a
    /// 64-character hexadecimal SHA-256 digest.
    ///
    /// # Errors
    ///
    /// Returns [`MultiTaraError::InvalidPin`] if any invariant is violated.
    pub fn validate(&self) -> Result<(), MultiTaraError> {
        if self.source_project_id.trim().is_empty() {
            return Err(MultiTaraError::InvalidPin("source_project_id is empty"));
        }
        if self.source_name.trim().is_empty() {
            return Err(MultiTaraError::InvalidPin("source_name is empty"));
        }
        if self.baseline_id.trim().is_empty() {
            return Err(MultiTaraError::InvalidPin("baseline_id is empty"));
        }
        if self.baseline_hash.len() != 64
            || !self.baseline_hash.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err(MultiTaraError::InvalidPin(
                "baseline_hash must be 64 hex characters",
            ));
        }
        if self.methodology_key.trim().is_empty() || self.methodology_digest.trim().is_empty() {
            return Err(MultiTaraError::InvalidPin(
                "methodology_key and methodology_digest must be non-empty",
            ));
        }
        Ok(())
    }
}

/// Imported read-only TARA element payload from a pinned external baseline.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExternalResultKind {
    /// Imported threat feasibility rating and optional attack-potential factors.
    ThreatFeasibility {
        /// Original visual ID in the source project (e.g. `"T03"`).
        visual_id: String,
        /// Threat scenario name.
        name: String,
        /// Evaluated feasibility level key (e.g. `"very_low"`, `"high"`).
        feasibility_key: String,
        /// Attack-potential factor breakdown (redacted under [`NdaScope::SummaryOnly`]).
        attack_potential_factors: BTreeMap<String, String>,
    },
    /// Imported cybersecurity goal.
    CybersecurityGoal {
        /// Original visual ID in the source project (e.g. `"CG01"`).
        visual_id: String,
        /// Goal statement.
        name: String,
    },
    /// Imported cybersecurity claim.
    CybersecurityClaim {
        /// Original visual ID in the source project (e.g. `"CC01"`).
        visual_id: String,
        /// Claim statement.
        name: String,
    },
}

impl ExternalResultKind {
    /// Original visual ID in the source project.
    #[must_use]
    pub fn visual_id(&self) -> &str {
        match self {
            Self::ThreatFeasibility { visual_id, .. }
            | Self::CybersecurityGoal { visual_id, .. }
            | Self::CybersecurityClaim { visual_id, .. } => visual_id,
        }
    }
}

/// A read-only result imported from a pinned external baseline.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExternalResult {
    /// Cross-project qualified ID: `"<source_alias>:<visual_id>"` (e.g. `"ECU:T03"`).
    pub external_id: String,
    /// Short alias of the source project within the consumer.
    pub source_alias: String,
    /// Immutable pin to the source baseline this result came from.
    pub pin: BaselinePin,
    /// Imported read-only payload.
    pub kind: ExternalResultKind,
    /// Always `true`; external results are never edited in the consuming project.
    pub read_only: bool,
}

impl ExternalResult {
    /// Constructs a read-only external result with qualified ID `"<source_alias>:<visual_id>"`.
    #[must_use]
    pub fn new(
        source_alias: impl Into<String>,
        pin: BaselinePin,
        kind: ExternalResultKind,
    ) -> Self {
        let source_alias = source_alias.into();
        let external_id = format!("{source_alias}:{}", kind.visual_id());
        Self {
            external_id,
            source_alias,
            pin,
            kind,
            read_only: true,
        }
    }
}

/// Announced difference between the currently pinned source baseline and a newer
/// candidate baseline, computed before any pin update is applied.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExternalResultDiff {
    /// Source alias being compared.
    pub source_alias: String,
    /// Currently pinned baseline ID.
    pub old_baseline_id: String,
    /// Candidate newer baseline ID.
    pub new_baseline_id: String,
    /// Currently pinned baseline SHA-256 hash.
    pub old_hash: String,
    /// Candidate newer baseline SHA-256 hash.
    pub new_hash: String,
    /// Qualified external IDs added in the candidate baseline.
    pub added: Vec<String>,
    /// Qualified external IDs removed in the candidate baseline.
    pub removed: Vec<String>,
    /// Qualified external IDs whose payload changed in the candidate baseline.
    pub changed: Vec<String>,
}

impl ExternalResultDiff {
    /// Whether the baseline pin or any imported result changed.
    #[must_use]
    pub fn has_changes(&self) -> bool {
        self.old_hash != self.new_hash
            || self.old_baseline_id != self.new_baseline_id
            || !self.added.is_empty()
            || !self.removed.is_empty()
            || !self.changed.is_empty()
    }
}

fn validate_alias(alias: &str) -> Result<(), MultiTaraError> {
    if alias.is_empty()
        || alias.len() > MAX_SOURCE_ALIAS_BYTES
        || !alias
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(MultiTaraError::InvalidAlias(alias.to_owned()));
    }
    Ok(())
}

fn check_methodology(
    expected_key: &str,
    expected_digest: &str,
    pin: &BaselinePin,
) -> Result<(), MultiTaraError> {
    if pin.methodology_key != expected_key || pin.methodology_digest != expected_digest {
        return Err(MultiTaraError::MethodologyMismatch {
            expected_key: expected_key.to_owned(),
            expected_digest: expected_digest.to_owned(),
            got_key: pin.methodology_key.clone(),
            got_digest: pin.methodology_digest.clone(),
        });
    }
    Ok(())
}

fn validate_results(alias: &str, results: &[ExternalResult]) -> Result<(), MultiTaraError> {
    let prefix = format!("{alias}:");
    for r in results {
        if !r.read_only {
            return Err(MultiTaraError::NotReadOnly(r.external_id.clone()));
        }
        if !r.external_id.starts_with(&prefix) || r.source_alias != alias {
            return Err(MultiTaraError::InvalidQualifiedId {
                alias: alias.to_owned(),
                got: r.external_id.clone(),
            });
        }
    }
    Ok(())
}

fn compute_diff(
    alias: &str,
    old_pin: &BaselinePin,
    old_results: &[ExternalResult],
    new_pin: &BaselinePin,
    new_results: &[ExternalResult],
) -> ExternalResultDiff {
    let old_map: BTreeMap<&str, &ExternalResultKind> = old_results
        .iter()
        .map(|r| (r.external_id.as_str(), &r.kind))
        .collect();
    let new_map: BTreeMap<&str, &ExternalResultKind> = new_results
        .iter()
        .map(|r| (r.external_id.as_str(), &r.kind))
        .collect();

    let mut added = Vec::new();
    let mut changed = Vec::new();
    for (&id, &new_kind) in &new_map {
        match old_map.get(id) {
            None => added.push(id.to_owned()),
            Some(&old_kind) if old_kind != new_kind => changed.push(id.to_owned()),
            Some(_) => {}
        }
    }
    let removed: Vec<String> = old_map
        .keys()
        .filter(|&&id| !new_map.contains_key(id))
        .map(|&id| id.to_owned())
        .collect();

    ExternalResultDiff {
        source_alias: alias.to_owned(),
        old_baseline_id: old_pin.baseline_id.clone(),
        new_baseline_id: new_pin.baseline_id.clone(),
        old_hash: old_pin.baseline_hash.clone(),
        new_hash: new_pin.baseline_hash.clone(),
        added,
        removed,
        changed,
    }
}

/// Registry of pinned external TARA results imported into a consuming project (`158`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExternalResultRegistry {
    methodology_key: String,
    methodology_digest: String,
    sources: BTreeMap<String, (BaselinePin, Vec<ExternalResult>)>,
}

impl ExternalResultRegistry {
    /// Creates an empty registry enforcing `methodology_key` and `methodology_digest`.
    #[must_use]
    pub fn new(methodology_key: impl Into<String>, methodology_digest: impl Into<String>) -> Self {
        Self {
            methodology_key: methodology_key.into(),
            methodology_digest: methodology_digest.into(),
            sources: BTreeMap::new(),
        }
    }

    /// Pins a source baseline and its read-only results under `alias`.
    ///
    /// # Errors
    ///
    /// Returns [`MultiTaraError`] on invalid alias, invalid pin, methodology
    /// mismatch, or non-read-only/unqualified results.
    pub fn pin_source(
        &mut self,
        alias: impl Into<String>,
        pin: BaselinePin,
        results: Vec<ExternalResult>,
    ) -> Result<(), MultiTaraError> {
        let alias = alias.into();
        validate_alias(&alias)?;
        pin.validate()?;
        check_methodology(&self.methodology_key, &self.methodology_digest, &pin)?;
        validate_results(&alias, &results)?;
        self.sources.insert(alias, (pin, results));
        Ok(())
    }

    /// Computes the diff between the currently pinned baseline for `alias` and a
    /// newer candidate baseline without modifying the registry.
    ///
    /// # Errors
    ///
    /// Returns [`MultiTaraError`] if `alias` is unknown or the candidate pin/results
    /// are invalid.
    pub fn diff_candidate(
        &self,
        alias: &str,
        new_pin: &BaselinePin,
        candidate: &[ExternalResult],
    ) -> Result<ExternalResultDiff, MultiTaraError> {
        let (old_pin, old_results) = self
            .sources
            .get(alias)
            .ok_or_else(|| MultiTaraError::UnknownSource(alias.to_owned()))?;
        new_pin.validate()?;
        check_methodology(&self.methodology_key, &self.methodology_digest, new_pin)?;
        validate_results(alias, candidate)?;
        Ok(compute_diff(
            alias,
            old_pin,
            old_results,
            new_pin,
            candidate,
        ))
    }

    /// Explicitly applies a reviewed pin update for `alias`, returning the diff
    /// that was applied.
    ///
    /// # Errors
    ///
    /// Returns [`MultiTaraError`] if `alias` is unknown or validation fails.
    pub fn apply_pin_update(
        &mut self,
        alias: &str,
        new_pin: BaselinePin,
        results: Vec<ExternalResult>,
    ) -> Result<ExternalResultDiff, MultiTaraError> {
        let diff = self.diff_candidate(alias, &new_pin, &results)?;
        self.sources.insert(alias.to_owned(), (new_pin, results));
        Ok(diff)
    }

    /// Looks up one imported result by its qualified ID (`"<alias>:<visual_id>"`).
    #[must_use]
    pub fn get(&self, external_id: &str) -> Option<&ExternalResult> {
        let (alias, _) = external_id.split_once(':')?;
        let (_, results) = self.sources.get(alias)?;
        results.iter().find(|r| r.external_id == external_id)
    }

    /// Returns all pinned external results across every source in deterministic order.
    #[must_use]
    pub fn all_results(&self) -> Vec<&ExternalResult> {
        self.sources
            .values()
            .flat_map(|(_, list)| list.iter())
            .collect()
    }
}

/// NDA visibility boundary for a member project inside a [`CompositeProject`] (D21, D31).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum NdaScope {
    /// Composite project may inspect full imported results including attack-potential factors.
    FullElements,
    /// Supplier NDA boundary: internal attack-potential factors are redacted, exposing
    /// only threat feasibility level, goals, and claims.
    SummaryOnly,
}

/// One independently owned member project pinned inside a [`CompositeProject`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemberProject {
    /// Short alias prefix used for qualified IDs (`"<alias>:<visual_id>"`).
    pub alias: String,
    /// Pinned baseline of this member project.
    pub pin: BaselinePin,
    /// NDA visibility boundary governing what the composite may expose.
    pub nda: NdaScope,
    /// Read-only results exported from the member's pinned baseline.
    pub results: Vec<ExternalResult>,
}

/// Aggregate visibility counts for a [`CompositeProject`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompositeSummary {
    /// Number of pinned member projects.
    pub member_count: usize,
    /// Number of visible imported threats across all members.
    pub visible_threats: usize,
    /// Number of visible imported cybersecurity goals.
    pub visible_goals: usize,
    /// Number of visible imported cybersecurity claims.
    pub visible_claims: usize,
    /// Number of members operating under [`NdaScope::SummaryOnly`].
    pub redacted_members: usize,
}

/// A composite TARA assembling multiple independently owned [`MemberProject`]
/// baselines alongside composite-level boundary notes (`159-composite-projects`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompositeProject {
    /// Display name of the composite TARA (e.g. `"Vehicle Platform TARA"`).
    pub name: String,
    /// Required methodology key across members.
    pub methodology_key: String,
    /// Required methodology pack digest across members.
    pub methodology_digest: String,
    /// Pinned member projects keyed by unique alias.
    pub members: BTreeMap<String, MemberProject>,
    /// Composite-level boundary flow and integration notes owned by the integrator.
    pub boundary_notes: Vec<String>,
}

impl CompositeProject {
    /// Creates an empty composite project pinned to a methodology identity.
    #[must_use]
    pub fn new(
        name: impl Into<String>,
        methodology_key: impl Into<String>,
        methodology_digest: impl Into<String>,
    ) -> Self {
        Self {
            name: name.into(),
            methodology_key: methodology_key.into(),
            methodology_digest: methodology_digest.into(),
            members: BTreeMap::new(),
            boundary_notes: Vec::new(),
        }
    }

    /// Adds a pinned [`MemberProject`] to the composite assembly.
    ///
    /// # Errors
    ///
    /// Returns [`MultiTaraError`] on duplicate alias, capacity overflow, invalid
    /// pin, methodology mismatch, or invalid external results.
    pub fn add_member(&mut self, member: MemberProject) -> Result<(), MultiTaraError> {
        if self.members.len() >= MAX_COMPOSITE_MEMBERS {
            return Err(MultiTaraError::TooManyMembers);
        }
        validate_alias(&member.alias)?;
        if self.members.contains_key(&member.alias) {
            return Err(MultiTaraError::DuplicateMember(member.alias));
        }
        member.pin.validate()?;
        check_methodology(&self.methodology_key, &self.methodology_digest, &member.pin)?;
        validate_results(&member.alias, &member.results)?;
        self.members.insert(member.alias.clone(), member);
        Ok(())
    }

    /// Returns the deterministic merged view of all member results with
    /// [`NdaScope::SummaryOnly`] redaction enforced.
    #[must_use]
    pub fn visible_results(&self) -> Vec<ExternalResult> {
        let mut out = Vec::new();
        for member in self.members.values() {
            for r in &member.results {
                let mut view = r.clone();
                if member.nda == NdaScope::SummaryOnly
                    && let ExternalResultKind::ThreatFeasibility {
                        attack_potential_factors,
                        ..
                    } = &mut view.kind
                {
                    attack_potential_factors.clear();
                }
                out.push(view);
            }
        }
        out
    }

    /// Computes aggregate counts across the composite assembly.
    #[must_use]
    pub fn summary(&self) -> CompositeSummary {
        let mut s = CompositeSummary {
            member_count: self.members.len(),
            redacted_members: self
                .members
                .values()
                .filter(|m| m.nda == NdaScope::SummaryOnly)
                .count(),
            ..CompositeSummary::default()
        };
        for member in self.members.values() {
            for r in &member.results {
                match r.kind {
                    ExternalResultKind::ThreatFeasibility { .. } => s.visible_threats += 1,
                    ExternalResultKind::CybersecurityGoal { .. } => s.visible_goals += 1,
                    ExternalResultKind::CybersecurityClaim { .. } => s.visible_claims += 1,
                }
            }
        }
        s
    }

    /// Announces the diff between a member's pinned baseline and a newer candidate
    /// baseline without silently updating the composite.
    ///
    /// # Errors
    ///
    /// Returns [`MultiTaraError`] if `alias` is unknown or the candidate is invalid.
    pub fn check_member_update(
        &self,
        alias: &str,
        new_pin: &BaselinePin,
        candidate: &[ExternalResult],
    ) -> Result<ExternalResultDiff, MultiTaraError> {
        let member = self
            .members
            .get(alias)
            .ok_or_else(|| MultiTaraError::UnknownSource(alias.to_owned()))?;
        new_pin.validate()?;
        check_methodology(&self.methodology_key, &self.methodology_digest, new_pin)?;
        validate_results(alias, candidate)?;
        Ok(compute_diff(
            alias,
            &member.pin,
            &member.results,
            new_pin,
            candidate,
        ))
    }
}
