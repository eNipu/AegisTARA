//! The errors of the files the model reads: projects, methodology packs and
//! library packs, and of a server this client does not fit.

use aegis_model::library::{LibraryError, MAX_LIBRARY_PACK_BYTES};
use aegis_model::{
    CompatibilityError, Limit, MethodologyError, PackError, StoreError, VocabKind, WorkspaceProblem,
};

use super::{at_path, too_many, too_many_bytes};
use crate::phrase::{Explain, Phrase};

/// The word for the vocabulary a key belongs to.
fn vocab(kind: VocabKind) -> Phrase {
    use VocabKind as V;
    Phrase::new(match kind {
        V::ImpactCategory => "vocab-impact-category",
        V::Level => "vocab-level",
        V::FeasibilityLevel => "vocab-feasibility-level",
        V::FeasibilityFactor => "vocab-feasibility-factor",
        V::FactorLevel => "vocab-factor-level",
        V::Property => "vocab-property",
        V::ThreatCategory => "vocab-threat-category",
        V::CatalogScheme => "vocab-catalog-scheme",
        V::InterfaceKind => "vocab-interface-kind",
        V::AttackType => "vocab-attack-type",
        V::AttackerType => "vocab-attacker-type",
        V::ControlKind => "vocab-control-kind",
        V::ElementKind => "vocab-element-kind",
        _ => "vocab-word",
    })
}

impl Explain for Limit {
    // One arm per limit, so the length follows the number of limits.
    #[allow(clippy::too_many_lines)]
    fn phrase(&self) -> Phrase {
        use Limit as L;
        match self {
            L::ProjectFileBytes { max } => too_many_bytes("size-project-file", max),
            L::OpRecordBytes { max } => too_many_bytes("size-log-line", max),
            L::NameBytes { max } => too_many_bytes("size-name", max),
            L::DescriptionBytes { max } => too_many_bytes("size-description", max),
            L::LangBytes { max } => too_many_bytes("size-language", max),
            L::ActorBytes { max } => too_many_bytes("size-user", max),
            L::KeyBytes { max } => too_many_bytes("size-key", max),
            L::MethodologyVersionBytes { max } => too_many_bytes("size-version", max),
            L::CatalogRefBytes { max } => too_many_bytes("kind-catalog-ref", max),
            L::PackFileBytes { max } => too_many_bytes("size-pack", max),
            L::LabelBytes { max } => too_many_bytes("size-label", max),
            L::CatalogPrefixBytes { max } => too_many_bytes("size-catalog-prefix", max),
            L::WorkspaceFileBytes { max } => too_many_bytes("size-workspace-file", max),
            L::CatalogRefs { max } => too_many("many-catalog-refs", max),
            L::DamageLinks { max } => too_many("many-damage-scenarios", max),
            L::Impacts { max } => too_many("many-impacts", max),
            L::Properties { max } => too_many("many-properties", max),
            L::AttackTreeNodes { max } => too_many("many-tree-nodes", max),
            L::StepFeasibility { max } => too_many("many-step-ratings", max),
            L::StepMitigations { max } => too_many("many-mitigations", max),
            L::GoalControls { max } => too_many("many-controls", max),
            L::Parties { max } => too_many("many-parties", max),
            L::ExternalRefs { max } => too_many("many-external-refs", max),
            L::Responsible { max } => too_many("many-responsible", max),
            L::Conditions { max } => too_many("many-conditions", max),
            L::SharedSteps { max } => too_many("many-shared-steps", max),
            L::Assumptions { max } | L::ClaimAssumptions { max } => {
                too_many("many-assumptions", max)
            }
            L::ConditionLinks { max } => too_many("many-conditions-of-one", max),
            L::AssumptionExcludes { max } => too_many("many-exclusions", max),
            L::ControlTargets { max } => too_many("many-targets", max),
            L::ControlRules { max } => too_many("many-control-rules", max),
            L::TrustBoundaryMembers { max } => too_many("many-components", max),
            L::ImpactCategories { max } => too_many("many-impact-categories", max),
            L::Levels { max } => too_many("many-levels", max),
            L::ThreatCategories { max } => too_many("many-threat-categories", max),
            L::CatalogSchemes { max } => too_many("many-catalog-schemes", max),
            L::CatalogSegments { max } => too_many("many-catalog-segments", max),
            L::FeasibilityFactors { max } => too_many("many-factors", max),
            L::InterfaceKinds { max } => too_many("many-interface-kinds", max),
            L::VocabularyEntries { max } => too_many("many-words", max),
            L::AttackTypes { max } => too_many("many-attack-types", max),
            L::AttackerTypes { max } => too_many("many-attacker-types", max),
            L::ControlKinds { max } => too_many("many-control-kinds", max),
            L::ControlKindConflicts { max } => too_many("many-control-conflicts", max),
            L::PackTranslations { max } => too_many("many-translations", max),
            L::ClauseRefs { max } => too_many("many-clause-refs", max),
            L::Elements { max } => too_many("many-elements-of-one-kind", max),
            L::ElementAttributes { max } => too_many("many-attributes", max),
            L::ElementLinks { max } => too_many("many-links", max),
            L::WorkspaceFiles { max } => too_many("many-files", max),
            _ => Phrase::new("model-other-limit"),
        }
    }
}

/// A file format this build cannot read.
fn unsupported(version: Option<u64>) -> Phrase {
    match version {
        Some(version) => Phrase::new("store-newer-format").with("version", version),
        None => Phrase::new("store-other-format"),
    }
}

impl Explain for WorkspaceProblem {
    fn phrase(&self) -> Phrase {
        Phrase::new(match self {
            Self::Format => "store-problem-format",
            Self::Version => "store-problem-version",
            Self::Kind => "store-problem-kind",
            Self::Json => "store-problem-json",
            _ => "store-problem-other",
        })
    }
}

impl Explain for StoreError {
    fn phrase(&self) -> Phrase {
        use StoreError as E;
        match self {
            E::Io(e) => e.phrase(),
            E::Decode { line, column } => Phrase::new("store-decode")
                .with("line", line)
                .with("column", column),
            E::LimitExceeded(limit) => limit.phrase(),
            E::UnsupportedFormat { version } => unsupported(*version),
            E::MethodologyMismatch { expected, found } => Phrase::new("store-other-methodology")
                .with("expected", expected)
                .with("found", found),
            E::UnknownKey { kind, key } => Phrase::new("store-unknown-key")
                .with_phrase("what", vocab(*kind))
                .with("key", key),
            E::InvalidId => Phrase::new("model-bad-id"),
            E::InvalidCatalogRef { scheme } => {
                Phrase::new("store-catalog-ref").with("scheme", scheme)
            }
            E::DuplicateEntry => Phrase::new("store-entry-twice"),
            E::Sequence { expected, found } => Phrase::new("store-sequence")
                .with("expected", expected)
                .with("found", found),
            E::TruncatedRecord { line } => Phrase::new("store-truncated").with("line", line),
            E::MissingHeader => Phrase::new("store-no-header"),
            E::UnencodableOp => Phrase::new("store-unencodable"),
            E::WorkspacePath { path } => at_path(path, Phrase::new("store-file-unknown")),
            E::WorkspaceDuplicatePath { path } => at_path(path, Phrase::new("store-file-twice")),
            E::WorkspaceUnknownField { path, field } => at_path(
                path,
                Phrase::new("store-field-unknown").with("field", field),
            ),
            E::WorkspaceTreeName { path } => at_path(path, Phrase::new("store-tree-name")),
            E::WorkspaceMethodology { path } => {
                at_path(path, Phrase::new("store-file-methodology"))
            }
            E::InWorkspace { path, source } => at_path(path, source.phrase()),
            E::WorkspaceEnvelope { path, problem } => at_path(path, problem.phrase()),
            E::WorkspaceMissing { path } => at_path(path, Phrase::new("store-file-missing")),
            E::Model(e) => Phrase::new("store-model").with_phrase("error", e.phrase()),
            _ => Phrase::new("store-other"),
        }
    }
}

impl Explain for PackError {
    fn phrase(&self) -> Phrase {
        match self {
            Self::Io(e) => e.phrase(),
            Self::Decode { line, column } => Phrase::new("pack-decode")
                .with("line", line)
                .with("column", column),
            Self::LimitExceeded(limit) => limit.phrase(),
            Self::UnsupportedFormat { version } => unsupported(*version),
            Self::Methodology(e) => Phrase::new("pack-invalid").with_phrase("error", e.phrase()),
            _ => Phrase::new("store-other"),
        }
    }
}

/// The pack needs at least one of `what`.
fn needs_one(what: &'static str) -> Phrase {
    Phrase::new("pack-needs-one").with_phrase("what", Phrase::new(what))
}

/// `owner`, a key or a field of the pack, must have `min` to `max` of `what`.
fn count(owner: impl ToString, what: &'static str, min: usize, max: usize) -> Phrase {
    Phrase::new("pack-count")
        .with("owner", owner)
        .with_phrase("what", Phrase::new(what))
        .with("min", min)
        .with("max", max)
}

/// The same key is declared twice.
fn key_twice(what: &'static str, key: impl ToString) -> Phrase {
    Phrase::new("pack-key-twice")
        .with_phrase("what", Phrase::new(what))
        .with("key", key)
}

/// `owner` lists the same key twice.
fn key_twice_in(owner: impl ToString, what: &'static str, key: impl ToString) -> Phrase {
    Phrase::new("pack-key-twice-in")
        .with("owner", owner)
        .with_phrase("what", Phrase::new(what))
        .with("key", key)
}

/// `owner` names a key the pack does not declare.
fn key_unknown_in(owner: impl ToString, what: &'static str, key: impl ToString) -> Phrase {
    Phrase::new("pack-key-unknown-in")
        .with("owner", owner)
        .with_phrase("what", Phrase::new(what))
        .with("key", key)
}

/// What is wrong with one catalog scheme.
fn scheme(key: impl ToString, error: Phrase) -> Phrase {
    Phrase::new("pack-scheme")
        .with("key", key)
        .with_phrase("error", error)
}

impl Explain for MethodologyError {
    // One arm per error, so the length follows the number of errors.
    #[allow(clippy::too_many_lines)]
    fn phrase(&self) -> Phrase {
        use MethodologyError as E;
        match self {
            E::InvalidKey(key) => Phrase::new("pack-bad-key").with("key", key),
            E::InvalidVersion => Phrase::new("pack-bad-version"),
            E::BlankLabel { key } => Phrase::new("pack-label-blank").with("key", key),
            E::LabelTooLong { key, max } => Phrase::new("pack-label-too-long")
                .with("key", key)
                .with("max", max),

            E::NoImpactCategory => needs_one("vocab-impact-category"),
            E::NoProperty => needs_one("vocab-property"),
            E::NoThreatCategory => needs_one("vocab-threat-category"),

            E::TooManyImpactCategories { max } => too_many("many-impact-categories", max),
            E::TooManyProperties { max } => too_many("many-properties", max),
            E::TooManyThreatCategories { max } => too_many("many-threat-categories", max),
            E::TooManyCatalogSchemes { max } => too_many("many-catalog-schemes", max),
            E::TooManyInterfaceKinds { max } => too_many("many-interface-kinds", max),
            E::TooManyAttackTypes { max } => too_many("many-attack-types", max),
            E::TooManyVocabularyEntries { max } => too_many("many-words", max),
            E::TooManyAttackerTypes { max } => too_many("many-attacker-types", max),
            E::TooManyControlKinds { max } => too_many("many-control-kinds", max),
            E::TooManyTranslations { max } => too_many("many-translations", max),
            E::TooManyClauseRefs { max } => too_many("many-clause-refs", max),

            // The field names are those of the pack file.
            E::LevelCount { category, min, max } => count(category, "many-levels", *min, *max),
            E::FeasibilityLevelCount { min, max } => {
                count("feasibility_levels", "many-levels", *min, *max)
            }
            E::RiskLevelCount { min, max } => count("risk_levels", "many-levels", *min, *max),
            E::FeasibilityFactorCount { min, max } => {
                count("attack_potential", "many-factors", *min, *max)
            }
            E::FactorLevelCount { factor, min, max } => count(factor, "many-levels", *min, *max),
            E::PotentialBandCount { min, max } => {
                count("attack_potential", "many-score-bands", *min, *max)
            }
            E::ControlKindRuleCount { control_kind, max } => {
                count(control_kind, "many-control-rules", 1, *max)
            }

            E::DuplicateImpactCategory(key) => key_twice("vocab-impact-category", key),
            E::DuplicateFeasibilityLevel(key) => key_twice("vocab-feasibility-level", key),
            E::DuplicateRiskLevel(key) => key_twice("vocab-risk-level", key),
            E::DuplicateProperty(key) => key_twice("vocab-property", key),
            E::DuplicateThreatCategory(key) => key_twice("vocab-threat-category", key),
            E::DuplicateCatalogScheme(key) => key_twice("vocab-catalog-scheme", key),
            E::DuplicateFeasibilityFactor(key) => key_twice("vocab-feasibility-factor", key),
            E::DuplicateInterfaceKind(key) => key_twice("vocab-interface-kind", key),
            E::DuplicateAttackType(key) => key_twice("vocab-attack-type", key),
            E::DuplicateVocabularyEntry(key) => key_twice("vocab-word", key),
            E::DuplicateAttackerType(key) => key_twice("vocab-attacker-type", key),
            E::DuplicateControlKind(key) => key_twice("vocab-control-kind", key),
            E::DuplicateLevel { category, level } => key_twice_in(category, "vocab-level", level),
            E::DuplicateFactorLevel { factor, level } => {
                key_twice_in(factor, "vocab-factor-level", level)
            }
            E::RepeatedViolatedProperty { category, property } => {
                key_twice_in(category, "vocab-property", property)
            }
            E::RepeatedControlKindInterfaceKind {
                control_kind,
                interface_kind,
            } => key_twice_in(control_kind, "vocab-interface-kind", interface_kind),
            E::RepeatedControlKindConflict {
                control_kind,
                other,
            } => key_twice_in(control_kind, "vocab-control-kind", other),

            E::UnknownRiskLevel { category, risk } => {
                key_unknown_in(category, "vocab-risk-level", risk)
            }
            E::UnknownViolatedProperty { category, property } => {
                key_unknown_in(category, "vocab-property", property)
            }
            E::UnknownBandFeasibilityLevel { feasibility, .. } => {
                key_unknown_in("attack_potential", "vocab-feasibility-level", feasibility)
            }
            E::UnknownControlKindAttackType {
                control_kind,
                attack_type,
            } => key_unknown_in(control_kind, "vocab-attack-type", attack_type),
            E::UnknownControlKindFeasibilityLevel {
                control_kind,
                level,
            } => key_unknown_in(control_kind, "vocab-feasibility-level", level),
            E::UnknownControlKindInterfaceKind {
                control_kind,
                interface_kind,
            } => key_unknown_in(control_kind, "vocab-interface-kind", interface_kind),
            E::UnknownControlKindConflict {
                control_kind,
                other,
            } => key_unknown_in(control_kind, "vocab-control-kind", other),

            E::RiskMatrixDimensions {
                category,
                expected_rows,
                expected_cols,
            } => Phrase::new("pack-matrix")
                .with("key", category)
                .with("rows", expected_rows)
                .with("cols", expected_cols),
            E::EmptyViolates { category } => {
                Phrase::new("pack-violates-nothing").with("key", category)
            }
            E::CatalogSegmentCount { scheme: key } => {
                scheme(key, Phrase::new("pack-scheme-segments"))
            }
            E::CatalogRequired { scheme: key } => scheme(key, Phrase::new("pack-scheme-required")),
            E::CatalogSegmentRange {
                scheme: key,
                segment,
            } => scheme(key, Phrase::new("pack-scheme-range").with("n", segment)),
            E::CatalogSegmentDigits {
                scheme: key,
                segment,
            } => scheme(key, Phrase::new("pack-scheme-digits").with("n", segment)),
            E::CatalogPrefix { scheme: key } => scheme(key, Phrase::new("pack-scheme-prefix")),
            E::FactorPointsTooLarge { factor, level, max } => Phrase::new("pack-points")
                .with("owner", factor)
                .with("key", level)
                .with("max", max),
            E::PotentialBandRange { band } => Phrase::new("pack-score-band").with("n", band),
            E::ControlKindConflictsWithItself { control_kind } => {
                Phrase::new("pack-conflicts-with-itself").with("key", control_kind)
            }
            _ => Phrase::new("pack-other"),
        }
    }
}

impl Explain for LibraryError {
    fn phrase(&self) -> Phrase {
        match self {
            Self::TooLarge => too_many_bytes("size-library-pack", MAX_LIBRARY_PACK_BYTES),
            Self::Io => Phrase::new("library-io"),
            Self::Decode { line, column } => Phrase::new("library-decode")
                .with("line", line)
                .with("column", column),
            Self::Unsupported => Phrase::new("library-unsupported"),
            Self::Limit(cause) => {
                Phrase::new("library-limit").with_phrase("error", Phrase::Fixed(cause))
            }
            Self::Invalid(cause) => {
                Phrase::new("library-invalid").with_phrase("error", Phrase::Fixed(cause))
            }
            Self::HashMismatch => Phrase::new("library-hash"),
        }
    }
}

impl Explain for CompatibilityError {
    fn phrase(&self) -> Phrase {
        match self {
            Self::EngineSemanticsMismatch { client, server } => Phrase::new(if client < server {
                "compatibility-app-older"
            } else {
                "compatibility-app-newer"
            })
            .with("client", client)
            .with("server", server),
            Self::EngineVersionMismatch { client, server } => {
                Phrase::new("compatibility-other-engine")
                    .with("client", client)
                    .with("server", server)
            }
            Self::ProtocolTooOld {
                client,
                server_min,
                server_current,
            } => Phrase::new("compatibility-protocol-old")
                .with("client", client)
                .with("min", server_min)
                .with("server", server_current),
            Self::ProtocolTooNew {
                client,
                server_current,
            } => Phrase::new("compatibility-protocol-new")
                .with("client", client)
                .with("server", server_current),
            Self::MalformedHeader(cause) => {
                Phrase::new("compatibility-headers").with_phrase("error", Phrase::Fixed(cause))
            }
        }
    }
}
