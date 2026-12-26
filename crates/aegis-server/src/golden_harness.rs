//! Public expert TARA golden-set evaluation harness (AI-06, job 090).
//!
//! Loads TARA cases, evaluates model answers against [`crate::golden`], updates a
//! [`crate::golden::Gate`] per `(feature, prompt, model)`, and emits a
//! deterministic [`GoldenReport`] suitable for CI regression gating.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::golden::{self, Answer, Case, Gate, Score, Shortfall, Thresholds, Version};
use crate::golden_live::{Ask, ProjectSpec};

/// Maximum golden suite JSON file size loaded from disk (4 MiB).
pub const MAX_SUITE_BYTES: usize = 4 * 1024 * 1024;

/// The suite the gate counts. `aegis-client`'s `tests/golden_suite.rs` makes
/// it from the analyses that ship with the app.
const BUILTIN_SUITE_JSON: &str = include_str!("../data/golden_tara_cases_v2.json");

/// Suite 1.0.0: six cases without a project, so only `answers-file` can
/// score them. Kept to compare with older figures.
const FIRST_SUITE_JSON: &str = include_str!("../data/golden_tara_cases.json");

/// A collection of expert-authored golden evaluation cases.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GoldenSuite {
    /// Semantic version of the golden case suite.
    pub suite_version: String,
    /// Human-readable description of the suite scope.
    pub description: String,
    /// The projects the cases ask about, by key.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub projects: BTreeMap<String, ProjectSpec>,
    /// Ordered evaluation cases.
    pub cases: Vec<GoldenCase>,
}

/// One expert-authored TARA evaluation case.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GoldenCase {
    /// Stable unique case identifier.
    pub id: String,
    /// Domain / standard context (e.g. ISO/SAE 21434, EU CRA).
    pub domain: String,
    /// AI feature key matching [`crate::ai_gateway::AiFeature::as_str`].
    pub feature: String,
    /// What the case is about, for the reader of a report.
    pub prompt_context: String,
    /// Key of the project in [`GoldenSuite::projects`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    /// Names of threat scenarios, damage scenarios and first-level branches
    /// of attack trees that are taken out of the project before the question.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hide: Vec<String>,
    /// What to ask the gateway about it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ask: Option<Ask>,
    /// Expert expected items and citable references.
    pub case: Case,
    /// Minimum required thresholds for this case, in thousandths.
    pub thresholds: Thresholds,
}

/// Evaluation result for a single [`GoldenCase`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaseVerdict {
    /// Case identifier.
    pub id: String,
    /// Feature evaluated.
    pub feature: String,
    /// Exact counts produced by [`golden::score`].
    pub score: Score,
    /// Shortfalls against the case's thresholds (empty when passing).
    pub shortfalls: Vec<Shortfall>,
    /// Whether this case passed all thresholds.
    pub passed: bool,
}

/// Aggregated evaluation result for one AI feature across all its cases.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeatureReport {
    /// Feature name.
    pub feature: String,
    /// The prompt and model the figures belong to.
    pub version: Version,
    /// Number of cases behind the figures.
    pub cases: usize,
    /// Combined score across all cases of this feature.
    pub score: Score,
    /// Thresholds applied to the aggregate feature score.
    pub thresholds: Thresholds,
    /// Shortfalls recorded by [`Gate::record`].
    pub shortfalls: Vec<Shortfall>,
    /// Whether the feature version is now allowed by the [`Gate`].
    pub gate_allowed: bool,
}

/// Complete deterministic report from evaluating a [`GoldenSuite`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GoldenReport {
    /// Version string from the evaluated [`GoldenSuite`].
    pub suite_version: String,
    /// Per-case evaluation verdicts.
    pub cases: Vec<CaseVerdict>,
    /// Per-feature aggregate reports and gate decisions.
    pub features: Vec<FeatureReport>,
    /// `true` iff every feature reached its thresholds over all its cases.
    pub passed: bool,
}

/// Loads the built-in golden suite, the one the gate counts.
///
/// # Errors
///
/// Returns an error string if the embedded JSON is malformed.
pub fn builtin_suite() -> Result<GoldenSuite, String> {
    parse_suite(BUILTIN_SUITE_JSON)
}

/// Loads suite 1.0.0.
///
/// # Errors
///
/// Returns an error string if the embedded JSON is malformed.
pub fn first_suite() -> Result<GoldenSuite, String> {
    parse_suite(FIRST_SUITE_JSON)
}

/// Loads a [`GoldenSuite`] from disk, refusing files larger than [`MAX_SUITE_BYTES`].
///
/// # Errors
///
/// Returns an error string on I/O failure, size cap violation, or invalid JSON.
pub fn load_suite(path: &Path) -> Result<GoldenSuite, String> {
    let meta = std::fs::metadata(path).map_err(|e| format!("stat {}: {e}", path.display()))?;
    if meta.len() > MAX_SUITE_BYTES as u64 {
        return Err(format!(
            "golden suite {} exceeds {} byte limit",
            path.display(),
            MAX_SUITE_BYTES
        ));
    }
    let raw = std::fs::read_to_string(path).map_err(|e| format!("read {}: {e}", path.display()))?;
    parse_suite(&raw)
}

/// Parses a [`GoldenSuite`] from JSON text.
///
/// # Errors
///
/// Returns an error string if the JSON fails schema validation or contains no cases.
pub fn parse_suite(raw: &str) -> Result<GoldenSuite, String> {
    if raw.len() > MAX_SUITE_BYTES {
        return Err(format!("golden suite exceeds {MAX_SUITE_BYTES} byte limit"));
    }
    let suite: GoldenSuite =
        serde_json::from_str(raw).map_err(|e| format!("invalid golden suite JSON: {e}"))?;
    if suite.cases.is_empty() {
        return Err("golden suite must contain at least one case".to_owned());
    }
    Ok(suite)
}

/// Builds an exact reference [`Answer`] matching the expert expectation of `case`
/// (useful for harness self-checks and CI smoke tests).
#[must_use]
pub fn baseline_reference_answer(case: &GoldenCase) -> Answer {
    Answer {
        items: case.case.expected.clone(),
        citations: case.case.citable.iter().cloned().collect(),
    }
}

/// Evaluates every case in `suite` using `eval`, records each feature's aggregate
/// score into `gate` under the [`Version`] that `version` gives for the
/// feature, and returns the structured [`GoldenReport`].
///
/// # Errors
///
/// Returns an error if `eval` fails for any case or if a version has an empty
/// prompt or model.
pub fn evaluate_suite<F>(
    suite: &GoldenSuite,
    version: impl Fn(&str) -> Version,
    gate: &mut Gate,
    mut eval: F,
) -> Result<GoldenReport, String>
where
    F: FnMut(&GoldenCase) -> Result<Answer, String>,
{
    let mut case_verdicts = Vec::with_capacity(suite.cases.len());
    let mut by_feature: BTreeMap<String, (usize, Score, Thresholds)> = BTreeMap::new();

    for gc in &suite.cases {
        let answer = eval(gc)?;
        let sc = golden::score(&gc.case, &answer);
        let short = golden::shortfalls(sc, gc.thresholds);
        let passed = short.is_empty();
        case_verdicts.push(CaseVerdict {
            id: gc.id.clone(),
            feature: gc.feature.clone(),
            score: sc,
            shortfalls: short,
            passed,
        });

        let entry = by_feature
            .entry(gc.feature.clone())
            .or_insert_with(|| (0, Score::default(), gc.thresholds));
        entry.0 += 1;
        entry.1 = entry.1.plus(sc);
        entry.2 = Thresholds {
            recall: entry.2.recall.max(gc.thresholds.recall),
            precision: entry.2.precision.max(gc.thresholds.precision),
            rating_agreement: entry.2.rating_agreement.max(gc.thresholds.rating_agreement),
        };
    }

    let mut features = Vec::with_capacity(by_feature.len());
    for (feature, (cases, agg_score, thresholds)) in by_feature {
        let version = version(&feature);
        if version.prompt.trim().is_empty() || version.model.trim().is_empty() {
            return Err("prompt version and model must not be empty".to_owned());
        }
        let short = gate.record(version.clone(), agg_score, thresholds);
        let gate_allowed = gate.allows(&version);
        features.push(FeatureReport {
            feature,
            version,
            cases,
            score: agg_score,
            thresholds,
            shortfalls: short,
            gate_allowed,
        });
    }

    let passed = features.iter().all(|f| f.gate_allowed);

    Ok(GoldenReport {
        suite_version: suite.suite_version.clone(),
        cases: case_verdicts,
        features,
        passed,
    })
}
