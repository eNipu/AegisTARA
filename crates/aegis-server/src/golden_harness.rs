//! Public expert TARA golden-set evaluation harness (AI-06, job 090).
//!
//! Loads curated public TARA cases (ISO/SAE 21434 + UN R155 and EU CRA),
//! evaluates model answers against [`crate::golden`], updates a
//! [`crate::golden::Gate`] per `(feature, prompt, model)`, and emits a
//! deterministic [`GoldenReport`] suitable for CI regression gating.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::golden::{self, Answer, Case, Gate, Score, Shortfall, Thresholds, Version};

/// Maximum golden suite JSON file size loaded from disk (4 MiB).
pub const MAX_SUITE_BYTES: usize = 4 * 1024 * 1024;

/// Embedded public expert-authored TARA golden suite.
const BUILTIN_SUITE_JSON: &str = include_str!("../data/golden_tara_cases.json");

/// A collection of expert-authored golden evaluation cases.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GoldenSuite {
    /// Semantic version of the golden case suite.
    pub suite_version: String,
    /// Human-readable description of the suite scope.
    pub description: String,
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
    /// Concise scenario input context supplied to the model.
    pub prompt_context: String,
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
    /// Prompt version tested.
    pub prompt_version: String,
    /// Model identifier tested.
    pub model: String,
    /// Per-case evaluation verdicts.
    pub cases: Vec<CaseVerdict>,
    /// Per-feature aggregate reports and gate decisions.
    pub features: Vec<FeatureReport>,
    /// `true` iff every case and every feature passed with zero shortfalls.
    pub passed: bool,
}

/// Loads the built-in public expert TARA golden suite.
///
/// # Errors
///
/// Returns an error string if the embedded JSON is malformed.
pub fn builtin_suite() -> Result<GoldenSuite, String> {
    parse_suite(BUILTIN_SUITE_JSON)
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
/// score into `gate` for `(feature, prompt_version, model)`, and returns the
/// structured [`GoldenReport`].
///
/// # Errors
///
/// Returns an error if `eval` fails for any case or if `prompt_version` / `model`
/// is empty.
pub fn evaluate_suite<F>(
    suite: &GoldenSuite,
    prompt_version: &str,
    model: &str,
    gate: &mut Gate,
    mut eval: F,
) -> Result<GoldenReport, String>
where
    F: FnMut(&GoldenCase) -> Result<Answer, String>,
{
    if prompt_version.trim().is_empty() {
        return Err("prompt_version must not be empty".to_owned());
    }
    if model.trim().is_empty() {
        return Err("model must not be empty".to_owned());
    }

    let mut case_verdicts = Vec::with_capacity(suite.cases.len());
    let mut by_feature: BTreeMap<String, (Score, Thresholds)> = BTreeMap::new();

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
            .or_insert_with(|| (Score::default(), gc.thresholds));
        entry.0 = entry.0.plus(sc);
        entry.1 = Thresholds {
            recall: entry.1.recall.max(gc.thresholds.recall),
            precision: entry.1.precision.max(gc.thresholds.precision),
            rating_agreement: entry.1.rating_agreement.max(gc.thresholds.rating_agreement),
        };
    }

    let mut features = Vec::with_capacity(by_feature.len());
    for (feature, (agg_score, thresholds)) in by_feature {
        let version = Version {
            feature: feature.clone(),
            prompt: prompt_version.to_owned(),
            model: model.to_owned(),
        };
        let short = gate.record(version.clone(), agg_score, thresholds);
        let gate_allowed = gate.allows(&version);
        features.push(FeatureReport {
            feature,
            score: agg_score,
            thresholds,
            shortfalls: short,
            gate_allowed,
        });
    }

    let passed = case_verdicts.iter().all(|c| c.passed) && features.iter().all(|f| f.gate_allowed);

    Ok(GoldenReport {
        suite_version: suite.suite_version.clone(),
        prompt_version: prompt_version.to_owned(),
        model: model.to_owned(),
        cases: case_verdicts,
        features,
        passed,
    })
}
