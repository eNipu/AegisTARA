//! The golden set and the gate of an AI feature (AI-06).
//!
//! A golden case is what experts answered for one input. A feature's answers
//! are scored against its cases, and the feature is allowed only for the exact
//! prompt and model whose latest run passed, so every change to either needs a
//! new run. Nothing is allowed before its first passing run.
//!
//! Scores are whole numbers and thresholds are in thousandths, so a verdict
//! does not depend on rounding.

use std::collections::{BTreeSet, HashMap};

use serde::{Deserialize, Serialize};

/// One thing an answer should contain, or does.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Item {
    /// What identifies it, for example an asset and threat category. Case and
    /// spacing do not matter.
    pub key: String,
    /// Its rating, when the feature rates.
    #[serde(default)]
    pub rating: Option<String>,
}

/// What experts expect for one input.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Case {
    /// What the answer should contain.
    pub expected: Vec<Item>,
    /// The references an answer may cite.
    #[serde(default)]
    pub citable: BTreeSet<String>,
}

/// What a feature answered for one case.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Answer {
    /// What it produced.
    pub items: Vec<Item>,
    /// The references it cited.
    #[serde(default)]
    pub citations: Vec<String>,
}

/// Counts of one answer, or of a whole run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Score {
    /// Expected items.
    pub expected: u64,
    /// Produced items.
    pub produced: u64,
    /// Produced items that match an expected one, each expected one once.
    pub matched: u64,
    /// Matched items that experts rated.
    pub rated: u64,
    /// Of those, the ones with the experts' rating.
    pub agreed: u64,
    /// Citations that name nothing citable.
    pub unresolved: u64,
}

impl Score {
    /// The counts of both together.
    #[must_use]
    pub fn plus(self, other: Self) -> Self {
        Self {
            expected: self.expected + other.expected,
            produced: self.produced + other.produced,
            matched: self.matched + other.matched,
            rated: self.rated + other.rated,
            agreed: self.agreed + other.agreed,
            unresolved: self.unresolved + other.unresolved,
        }
    }
}

fn normal(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// Scores one answer. A repeated item matches only as often as the experts
/// listed it. Time O((expected + produced) x their repeats + citations).
#[must_use]
pub fn score(case: &Case, answer: &Answer) -> Score {
    let mut open: HashMap<String, Vec<Option<String>>> = HashMap::new();
    for item in &case.expected {
        open.entry(normal(&item.key))
            .or_default()
            .push(item.rating.as_deref().map(normal));
    }
    let mut out = Score {
        expected: case.expected.len() as u64,
        produced: answer.items.len() as u64,
        ..Score::default()
    };
    for item in &answer.items {
        let Some(ratings) = open.get_mut(&normal(&item.key)) else {
            continue;
        };
        let given = item.rating.as_deref().map(normal);
        // Prefer the expected entry with the same rating.
        let Some(at) = ratings
            .iter()
            .position(|r| *r == given)
            .or_else(|| ratings.len().checked_sub(1))
        else {
            continue;
        };
        let wanted = ratings.swap_remove(at);
        out.matched += 1;
        if wanted.is_some() {
            out.rated += 1;
            out.agreed += u64::from(wanted == given);
        }
    }
    let citable: BTreeSet<String> = case.citable.iter().map(|c| normal(c)).collect();
    out.unresolved = answer
        .citations
        .iter()
        .filter(|c| !citable.contains(&normal(c)))
        .count() as u64;
    out
}

/// The least a feature must reach, in thousandths.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Thresholds {
    /// Expected items found.
    pub recall: u16,
    /// Produced items that are expected.
    pub precision: u16,
    /// Rated matches with the experts' rating; 0 for a feature that does not
    /// rate.
    #[serde(default)]
    pub rating_agreement: u16,
}

/// Why a run does not pass.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Shortfall {
    /// The run has no expected item, so it shows nothing.
    NothingExpected,
    /// Too few expected items were found.
    Recall,
    /// Too many produced items are not expected.
    Precision,
    /// Too few ratings agree, or none could be compared.
    RatingAgreement,
    /// A citation names nothing citable. No threshold allows this.
    Citations,
}

/// Every way `run` falls short of `need`; empty when it passes.
#[must_use]
pub fn shortfalls(run: Score, need: Thresholds) -> Vec<Shortfall> {
    // A share of nothing reaches only a threshold of zero.
    let reaches = |part: u64, whole: u64, thousandths: u16| {
        thousandths == 0
            || (whole > 0 && u128::from(part) * 1000 >= u128::from(thousandths) * u128::from(whole))
    };
    [
        (run.expected == 0, Shortfall::NothingExpected),
        (
            !reaches(run.matched, run.expected, need.recall),
            Shortfall::Recall,
        ),
        (
            !reaches(run.matched, run.produced, need.precision),
            Shortfall::Precision,
        ),
        (
            !reaches(run.agreed, run.rated, need.rating_agreement),
            Shortfall::RatingAgreement,
        ),
        (run.unresolved > 0, Shortfall::Citations),
    ]
    .into_iter()
    .filter_map(|(short, why)| short.then_some(why))
    .collect()
}

/// A feature as it would run: any change to the prompt or the model makes
/// another one.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version {
    /// The feature.
    pub feature: String,
    /// The prompt's version, such as a hash of its text.
    pub prompt: String,
    /// The provider and model.
    pub model: String,
}

/// Which feature versions are allowed.
#[derive(Clone, Debug, Default)]
pub struct Gate {
    passed: BTreeSet<Version>,
}

impl Gate {
    /// Takes the result of a run over `version`'s golden cases: it is allowed
    /// if the run passes and withdrawn if it does not. Returns the shortfalls.
    pub fn record(&mut self, version: Version, run: Score, need: Thresholds) -> Vec<Shortfall> {
        let short = shortfalls(run, need);
        if short.is_empty() {
            self.passed.insert(version);
        } else {
            self.passed.remove(&version);
        }
        short
    }

    /// Whether `version` may be used.
    #[must_use]
    pub fn allows(&self, version: &Version) -> bool {
        self.passed.contains(version)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn case() -> Case {
        serde_json::from_str(
            r#"{"expected": [
                    {"key": "ECU / Spoofing", "rating": "high"},
                    {"key": "ECU / Tampering", "rating": "low"},
                    {"key": "Bus / Denial"}
                ],
                "citable": ["CAPEC-94"]}"#,
        )
        .expect("case")
    }

    fn answer(items: &[(&str, Option<&str>)], citations: &[&str]) -> Answer {
        Answer {
            items: items
                .iter()
                .map(|&(key, rating)| Item {
                    key: key.into(),
                    rating: rating.map(str::to_owned),
                })
                .collect(),
            citations: citations.iter().map(|&c| c.to_owned()).collect(),
        }
    }

    const NEED: Thresholds = Thresholds {
        recall: 667,
        precision: 500,
        rating_agreement: 500,
    };

    #[test]
    fn each_expected_item_counts_once_and_ratings_are_compared() {
        let got = score(
            &case(),
            &answer(
                &[
                    ("ecu  /  spoofing", Some("High")),
                    ("ECU / Spoofing", Some("high")),
                    ("ECU / Tampering", Some("high")),
                    ("Invented", None),
                ],
                &["capec-94", "CAPEC-1"],
            ),
        );
        assert_eq!(
            got,
            Score {
                expected: 3,
                produced: 4,
                matched: 2,
                rated: 2,
                agreed: 1,
                unresolved: 1,
            }
        );
        assert_eq!(
            shortfalls(got, NEED),
            [Shortfall::Recall, Shortfall::Citations],
            "2 of 3 is under 0.667, and one citation is invented"
        );
    }

    #[test]
    fn empty_runs_and_silent_answers_do_not_pass() {
        assert_eq!(
            shortfalls(Score::default(), NEED),
            [
                Shortfall::NothingExpected,
                Shortfall::Recall,
                Shortfall::Precision,
                Shortfall::RatingAgreement,
            ]
        );
        let silent = score(&case(), &Answer::default());
        assert!(shortfalls(silent, NEED).contains(&Shortfall::Precision));
    }

    #[test]
    fn a_feature_is_allowed_only_as_it_last_passed() {
        let good = score(
            &case(),
            &answer(
                &[
                    ("ECU / Spoofing", Some("high")),
                    ("ECU / Tampering", Some("low")),
                    ("Bus / Denial", None),
                ],
                &["CAPEC-94"],
            ),
        );
        let version = Version {
            feature: "threats".into(),
            prompt: "p1".into(),
            model: "m1".into(),
        };
        let mut gate = Gate::default();
        assert!(!gate.allows(&version), "off by default");
        assert!(gate.record(version.clone(), good, NEED).is_empty());
        assert!(gate.allows(&version));
        for other in [
            Version {
                prompt: "p2".into(),
                ..version.clone()
            },
            Version {
                model: "m2".into(),
                ..version.clone()
            },
        ] {
            assert!(!gate.allows(&other));
        }
        gate.record(
            version.clone(),
            good.plus(Score {
                unresolved: 1,
                ..Score::default()
            }),
            NEED,
        );
        assert!(!gate.allows(&version), "a failing run withdraws it");
    }
}
