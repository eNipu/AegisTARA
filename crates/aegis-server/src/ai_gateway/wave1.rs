//! AI Wave 1 features built on [`AiGateway`] (AI-07, 091):
//!
//! - Threat suggestions for the asset properties nothing threatens yet
//! - Damage scenario writer
//! - Rating rationale text
//! - Report summary wording
//!
//! In each of them the engine decides the facts and the model writes the
//! wording: which asset and threat category is open comes from the
//! methodology, ratings come from the analyst, and the engine writes the
//! sentence of the summary that has the counts.

use std::sync::Arc;

use aegis_auth::http::HttpClient;
use aegis_model::{
    AssetId, AssetIdx, DamageId, ElementKind, ElementNameDef, ElementRef, Methodology, Op, Project,
    PropertySet, Provenance, ThreatCategory, ThreatId,
};

use super::prompt::{Field, Language, Prompt};
use super::{AiFeature, AiGateway, AiGatewayError, AiRequest, AiResponse};

/// Most threats drafted in one request. The rest stay open and come with the
/// next request, after these were accepted.
pub const MAX_DRAFTED_THREATS: usize = 16;

/// Drafted damage scenario proposal (AI-07).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DamageDraft {
    /// Proposed damage scenario title.
    pub title: String,
    /// Proposed damage scenario description.
    pub description: String,
    /// Adds the unrated damage scenario and its description, with
    /// `Provenance::ai`. Rating it stays with the analyst.
    pub ops: Vec<Op>,
}

/// One suggested threat scenario (AI-07).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThreatSuggestion {
    /// The threatened asset.
    pub asset: AssetId,
    /// Its name.
    pub asset_name: String,
    /// Key of the threat category in the project's methodology, e.g.
    /// `"spoofing"`.
    pub category: String,
    /// The name, made by the engine: category and asset.
    pub name: String,
    /// How it could happen, written by the model.
    pub rationale: String,
    /// Adds the threat scenario with `rationale` as its description, with
    /// `Provenance::ai`.
    pub ops: Vec<Op>,
}

/// Exact project counts computed directly from `aegis_model::Project`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EngineCounts {
    /// Number of components.
    pub components: usize,
    /// Number of assets.
    pub assets: usize,
    /// Number of damage scenarios.
    pub damage_scenarios: usize,
    /// Number of threat scenarios.
    pub threat_scenarios: usize,
    /// Number of security controls.
    pub controls: usize,
    /// Number of cybersecurity requirements.
    pub requirements: usize,
}

impl EngineCounts {
    /// Computes exact counts directly from `project`.
    #[must_use]
    pub fn from_project(project: &Project) -> Self {
        Self {
            components: project.component_count(),
            assets: project.asset_count(),
            damage_scenarios: project.damage_scenario_count(),
            threat_scenarios: project.threat_scenario_count(),
            controls: project.security_control_count(),
            requirements: project.element_count(ElementKind::Requirement),
        }
    }

    /// Each count with its noun, for example `"8 assets"`.
    #[must_use]
    pub fn phrases(&self, m: &Methodology, language: &Language) -> [String; 6] {
        let names = m.element_names_for_lang(&language.tag);
        let japanese = language.tag.starts_with("ja");
        // The methodology names no noun for a requirement.
        let requirement = if japanese {
            ElementNameDef::new("要件", "要件")
        } else {
            ElementNameDef::new("requirement", "requirements")
        };
        [
            (self.components, &names.component),
            (self.assets, &names.asset),
            (self.damage_scenarios, &names.damage_scenario),
            (self.threat_scenarios, &names.threat_scenario),
            (self.controls, &names.security_control),
            (self.requirements, &requirement),
        ]
        .map(|(n, name)| {
            let noun = if n == 1 { &name.singular } else { &name.plural };
            if japanese {
                format!("{noun}{n}件")
            } else {
                format!("{n} {}", noun.to_lowercase())
            }
        })
    }

    /// The sentence that states every count.
    #[must_use]
    pub fn sentence(&self, m: &Methodology, language: &Language) -> String {
        let [first @ .., last] = self.phrases(m, language);
        if language.tag.starts_with("ja") {
            format!("本分析の対象は、{}、{last}です。", first.join("、"))
        } else {
            format!("The analysis covers {} and {last}.", first.join(", "))
        }
    }
}

/// Drafted report executive summary (AI-07).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportSummaryDraft {
    /// The summary; every number in it was put there by the engine.
    pub summary: String,
    /// The counts it states.
    pub engine_counts: EngineCounts,
}

/// A threat the methodology asks for and the project does not have yet: a
/// category that violates a property of the asset which no threat on that
/// asset violates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OpenThreat {
    /// The asset.
    pub asset: AssetIdx,
    /// The category.
    pub category: ThreatCategory,
}

/// Every [`OpenThreat`] of `project`, in asset order. Time
/// O(threats + assets x categories).
#[must_use]
pub fn open_threats(project: &Project) -> Vec<OpenThreat> {
    let m = project.methodology();
    let mut covered = vec![PropertySet::empty(); project.asset_count()];
    for (_, _, threat) in project.threat_scenarios() {
        if let Some(set) = covered.get_mut(threat.asset().index()) {
            *set = m
                .violates(threat.category())
                .iter()
                .fold(*set, PropertySet::with);
        }
    }
    project
        .assets()
        .zip(covered)
        .flat_map(|((idx, _, asset), covered)| {
            let open: Vec<_> = asset
                .properties()
                .iter()
                .filter(|p| !covered.contains(*p))
                .collect();
            m.threat_categories()
                .filter(move |&c| open.iter().any(|p| m.violates(c).contains(*p)))
                .map(move |category| OpenThreat {
                    asset: idx,
                    category,
                })
        })
        .collect()
}

/// How many [`OpenThreat`]s `project` has left once every one of
/// `suggestions` is accepted.
#[must_use]
pub fn still_open(project: &Project, suggestions: &[ThreatSuggestion]) -> usize {
    let mut after = project.clone();
    for op in suggestions.iter().flat_map(|s| &s.ops) {
        // Checked when the suggestion was made.
        let _ = after.apply(op.clone());
    }
    open_threats(&after).len()
}

/// `open` narrowed to the assets `scope` names, by asset name, asset ID or
/// component name; all of it when `scope` names none.
fn in_scope(project: &Project, open: Vec<OpenThreat>, scope: &str) -> Vec<OpenThreat> {
    let scope = scope.trim().to_lowercase();
    if scope.is_empty() {
        return open;
    }
    let named = |idx: AssetIdx| {
        let Some(asset) = project.asset(idx) else {
            return false;
        };
        let component = asset
            .component()
            .and_then(|c| project.component(c))
            .map(|c| c.name().to_lowercase());
        scope.contains(&asset.name().to_lowercase())
            || component.is_some_and(|c| scope.contains(&c))
            || project
                .asset_visual_id(idx)
                .is_some_and(|id| scope.split_whitespace().any(|w| w == id.to_lowercase()))
    };
    let narrowed: Vec<_> = open.iter().copied().filter(|t| named(t.asset)).collect();
    if narrowed.is_empty() { open } else { narrowed }
}

/// `"Unlock command" of "Lock unit"`.
fn asset_line(project: &Project, idx: AssetIdx) -> String {
    let Some(asset) = project.asset(idx) else {
        return String::new();
    };
    match asset.component().and_then(|c| project.component(c)) {
        Some(c) => format!("\"{}\" of \"{}\"", asset.name(), c.name()),
        None => format!("\"{}\"", asset.name()),
    }
}

/// What an attack of a category does, for the categories every built-in
/// methodology has; empty for one a customer's methodology adds, which then
/// goes by its label and the properties it breaks.
fn meaning(category: &str) -> &'static str {
    match category {
        "spoofing" => {
            "somebody pretends to be a genuine user, device or sender, or gets a fake one accepted"
        }
        "tampering" => "the attacker changes it without permission",
        "repudiation" => "somebody denies what they did, because nothing proves who did it",
        "information-disclosure" => "the attacker reads or copies it; nothing is changed or faked",
        "denial-of-service" => {
            "the attacker blocks, jams or overloads it so that it is missing when needed; nothing is faked"
        }
        "elevation-of-privilege" => "somebody uses it to do what they are not allowed to do",
        _ => "",
    }
}

fn property_labels(m: &Methodology, set: PropertySet, language: &Language) -> String {
    set.iter()
        .filter_map(|p| m.property_label_for_lang(p, &language.tag))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Refuses ops the project would refuse, so that a proposal can always be
/// accepted.
fn accepted_by_engine(project: &Project, ops: &[Op]) -> Result<(), AiGatewayError> {
    let mut scratch = project.clone();
    for op in ops {
        scratch.apply(op.clone()).map_err(|_| {
            AiGatewayError::SchemaViolation("the project does not accept the draft")
        })?;
    }
    Ok(())
}

/// Drafts a threat scenario for every [`OpenThreat`] in scope, up to
/// [`MAX_DRAFTED_THREATS`].
///
/// # Errors
///
/// Returns [`AiGatewayError::NothingToDraft`] when every declared property
/// already has a threat, or any gateway error.
pub async fn suggest_threats<H: HttpClient>(
    gateway: &AiGateway<H>,
    request: AiRequest<'_>,
    scope_hint: &str,
) -> Result<AiResponse<Vec<ThreatSuggestion>>, AiGatewayError> {
    let project = request.project;
    let m = project.methodology();
    let mut open = in_scope(project, open_threats(project), scope_hint);
    open.truncate(MAX_DRAFTED_THREATS);
    if open.is_empty() {
        return Err(AiGatewayError::NothingToDraft(
            "every security property of every asset already has a threat scenario",
        ));
    }
    let language = Language::of_project(project);
    let mut data = String::from("Threats to describe:");
    let mut quotable = String::new();
    let mut citations = Vec::new();
    for (i, t) in open.iter().enumerate() {
        let key = m.threat_category_key(t.category).unwrap_or_default();
        let mut fact = format!(
            "{}. {} means: ",
            asset_line(project, t.asset),
            m.threat_category_label_for_lang(t.category, &language.tag)
                .unwrap_or(key),
        );
        match meaning(key) {
            "" => {
                let broken = property_labels(m, m.violates(t.category), &language);
                fact.push_str(&format!("the attacker breaks its {broken}"));
            }
            known => fact.push_str(known),
        }
        data.push_str(&format!("\nT{}: {fact}", i + 1));
        quotable.push_str(&fact);
        quotable.push('\n');
        citations.extend(project.asset_visual_id(t.asset));
    }
    citations.dedup();
    let prompt = Prompt {
        feature: AiFeature::ThreatSuggestions,
        data,
        fields: open
            .iter()
            .enumerate()
            .map(|(i, t)| Field {
                name: format!("T{}", i + 1),
                about: project.asset(t.asset).map(|a| a.name().to_owned()),
            })
            .collect(),
        language,
        quotable,
        citations,
    };
    gateway
        .invoke(request, &prompt, |texts| {
            let mut out = Vec::with_capacity(open.len());
            for (i, t) in open.iter().enumerate() {
                let (Some(asset), Some(id)) = (project.asset(t.asset), project.asset_id(t.asset))
                else {
                    return Err(AiGatewayError::SchemaViolation("unknown asset"));
                };
                // A line that stayed refused is still open next time.
                let Some(rationale) = texts.get(&format!("T{}", i + 1)) else {
                    continue;
                };
                let category = m.threat_category_key(t.category).unwrap_or_default();
                let label = m.threat_category_label_for_lang(t.category, &prompt.language.tag);
                let name: String = format!("{}: {}", label.unwrap_or(category), asset.name())
                    .chars()
                    .take(256)
                    .collect();
                let threat = ThreatId::new_v7();
                out.push(ThreatSuggestion {
                    asset: id,
                    asset_name: asset.name().to_owned(),
                    category: category.to_owned(),
                    ops: vec![
                        Op::AddThreatScenario {
                            id: threat,
                            name: Arc::from(&*name),
                            asset: id,
                            category: t.category,
                            catalog_refs: Vec::new(),
                            damages: Vec::new(),
                            provenance: ai(&request),
                        },
                        Op::SetDescription {
                            target: ElementRef::Threat(threat),
                            text: Arc::from(&**rationale),
                            provenance: ai(&request),
                        },
                    ],
                    name,
                    rationale: rationale.clone(),
                });
            }
            let ops: Vec<Op> = out.iter().flat_map(|s| s.ops.clone()).collect();
            accepted_by_engine(project, &ops)?;
            Ok(out)
        })
        .await
}

fn ai(request: &AiRequest<'_>) -> Provenance {
    Provenance::ai(Arc::clone(&request.principal.subject), request.now_ms)
}

/// Drafts the damage scenario that follows from an attack on the asset
/// named `asset_name`. The draft is unrated.
///
/// # Errors
///
/// Returns [`AiGatewayError::InvalidInput`] when no asset has that name, or
/// any gateway error.
pub async fn draft_damage_scenario<H: HttpClient>(
    gateway: &AiGateway<H>,
    request: AiRequest<'_>,
    asset_name: &str,
    hint: &str,
) -> Result<AiResponse<DamageDraft>, AiGatewayError> {
    let project = request.project;
    let wanted = asset_name.trim().to_lowercase();
    let (idx, _, asset) = project
        .assets()
        .find(|(_, _, a)| a.name().to_lowercase() == wanted)
        .ok_or(AiGatewayError::InvalidInput("no asset has that name"))?;
    let language = Language::of_project(project);
    let mut data = format!(
        "Asset: {}. An attack on it breaks its {}.",
        asset_line(project, idx),
        property_labels(project.methodology(), asset.properties(), &language),
    );
    if !hint.trim().is_empty() {
        data.push_str("\nThe analyst adds: ");
        data.extend(hint.trim().chars().take(super::prompt::MAX_TEXT_CHARS));
    }
    let prompt = Prompt {
        feature: AiFeature::DamageWriter,
        quotable: data.clone(),
        data,
        fields: vec![Field::new("title"), Field::new("description")],
        language,
        citations: project.asset_visual_id(idx).into_iter().collect(),
    };
    gateway
        .invoke(request, &prompt, |texts| {
            let (title, description) = (texts["title"].clone(), texts["description"].clone());
            let id = DamageId::new_v7();
            let ops = vec![
                Op::AddDamageScenario {
                    id,
                    name: Arc::from(&*title),
                    impacts: Vec::new(),
                    provenance: ai(&request),
                },
                Op::SetDescription {
                    target: ElementRef::Damage(id),
                    text: Arc::from(&*description),
                    provenance: ai(&request),
                },
            ];
            accepted_by_engine(project, &ops)?;
            Ok(DamageDraft {
                title,
                description,
                ops,
            })
        })
        .await
}

/// One rating of an analyst, in the words of the methodology.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rating {
    /// What is rated, for example `"Expertise"`.
    pub factor: String,
    /// The level given, for example `"Expert"`.
    pub level: String,
    /// What such a rating is about, for the model.
    about: &'static str,
}

/// The ratings `summary` states: attack potential factors, impact categories
/// and the feasibility, each written `factor: level` by key or label.
/// Anything else in `summary` is skipped. Time O(parts x vocabulary).
#[must_use]
pub fn stated_ratings(m: &Methodology, summary: &str, language: &Language) -> Vec<Rating> {
    /// The label for the reader, then the other names that are understood.
    type Names<'a> = [Option<&'a str>; 3];
    let tag = &*language.tag;
    let mut known: Vec<(&'static str, Names<'_>, Vec<Names<'_>>)> = Vec::new();
    for f in m.feasibility_factors() {
        known.push((
            "what the attacker needs for the attack",
            [
                m.feasibility_factor_label_for_lang(f, tag),
                m.feasibility_factor_label(f),
                m.feasibility_factor_key(f),
            ],
            m.factor_levels(f)
                .map(|l| {
                    [
                        m.factor_level_label_for_lang(f, l, tag),
                        m.factor_level_label(f, l),
                        m.factor_level_key(f, l),
                    ]
                })
                .collect(),
        ));
    }
    for c in m.impact_categories() {
        known.push((
            "how bad the harm is",
            [
                m.impact_category_label_for_lang(c, tag),
                m.impact_category_label(c),
                m.impact_category_key(c),
            ],
            m.levels(c)
                .map(|l| {
                    [
                        m.level_label_for_lang(c, l, tag),
                        m.level_label(c, l),
                        m.level_key(c, l),
                    ]
                })
                .collect(),
        ));
    }
    known.push((
        "how easily the attack succeeds",
        [
            Some(m.feasibility_label_for_lang(tag)),
            Some(m.feasibility_label()),
            Some("feasibility"),
        ],
        m.feasibility_levels()
            .map(|(l, key, label)| {
                [
                    m.feasibility_level_label_for_lang(l, tag),
                    Some(label),
                    Some(key),
                ]
            })
            .collect(),
    ));
    let is = |names: &Names<'_>, word: &str| {
        names
            .iter()
            .flatten()
            .any(|n| n.to_lowercase() == word.trim().to_lowercase())
    };
    summary
        .split([';', '；', ',', '、', '\n'])
        .filter_map(|part| {
            let (factor, level) = part.split_once([':', '：'])?;
            let (about, names, levels) = known.iter().find(|(_, names, _)| is(names, factor))?;
            let level = levels.iter().find(|names| is(names, level))?;
            Some(Rating {
                factor: names[0]?.to_owned(),
                level: level[0]?.to_owned(),
                about,
            })
        })
        .collect()
}

/// Drafts why the ratings in `rating_summary` (see [`stated_ratings`]) fit
/// `subject`: one line per rating, `factor (level): reason`.
///
/// # Errors
///
/// Returns [`AiGatewayError::InvalidInput`] when `rating_summary` states no
/// rating of the methodology, or any gateway error.
pub async fn draft_rating_rationale<H: HttpClient>(
    gateway: &AiGateway<H>,
    request: AiRequest<'_>,
    subject: &str,
    rating_summary: &str,
) -> Result<AiResponse<String>, AiGatewayError> {
    let project = request.project;
    let language = Language::of_project(project);
    let ratings = stated_ratings(project.methodology(), rating_summary, &language);
    if ratings.is_empty() {
        return Err(AiGatewayError::InvalidInput(
            "the rating summary states no rating of this methodology as \"factor: level\"",
        ));
    }
    let mut data = format!("Subject: {}\nRatings:", subject.trim());
    let mut quotable = subject.to_owned();
    for (i, r) in ratings.iter().enumerate() {
        data.push_str(&format!(
            "\nR{}: {} is rated {} ({})",
            i + 1,
            r.factor,
            r.level,
            r.about
        ));
        quotable.push_str(&format!("\n{} {}", r.factor, r.level));
    }
    // The subject may be an element of the project; then it is the citation.
    let wanted = subject.trim().to_lowercase();
    let citations = project
        .assets()
        .find(|(_, _, a)| a.name().to_lowercase() == wanted)
        .and_then(|(idx, _, _)| project.asset_visual_id(idx))
        .or_else(|| {
            project
                .threat_scenarios()
                .find(|(_, _, t)| t.name().to_lowercase() == wanted)
                .and_then(|(idx, _, _)| project.threat_scenario_visual_id(idx))
        })
        .or_else(|| {
            project
                .damage_scenarios()
                .find(|(_, _, d)| d.name().to_lowercase() == wanted)
                .and_then(|(idx, _, _)| project.damage_scenario_visual_id(idx))
        })
        .into_iter()
        .collect();
    let prompt = Prompt {
        feature: AiFeature::RatingRationale,
        data,
        fields: (1..=ratings.len())
            .map(|i| Field::new(&format!("R{i}")))
            .collect(),
        language,
        quotable,
        citations,
    };
    gateway
        .invoke(request, &prompt, |texts| {
            let lines: Vec<String> = ratings
                .iter()
                .enumerate()
                .map(|(i, r)| {
                    let reason = &texts[&format!("R{}", i + 1)];
                    format!("{} ({}): {reason}", r.factor, r.level)
                })
                .collect();
            Ok(lines.join("\n"))
        })
        .await
}

/// Whether `text` counts elements itself, as in "10 threat scenarios" or
/// "脅威シナリオが10件": a number among the two words before the noun, or, in
/// Japanese, in the few characters around it.
fn counts_elements(text: &str, m: &Methodology, language: &Language) -> bool {
    let names = m.element_names_for_lang(&language.tag);
    let text = text.to_lowercase();
    let digit = |s: &str| {
        s.chars()
            .any(|c| c.is_ascii_digit() || matches!(c, '０'..='９'))
    };
    [
        &names.component,
        &names.asset,
        &names.damage_scenario,
        &names.threat_scenario,
        &names.security_control,
    ]
    .iter()
    .flat_map(|n| [n.singular.to_lowercase(), n.plural.to_lowercase()])
    .chain(
        [
            "requirement",
            "threat",
            "control",
            "scenario",
            "要件",
            "脅威",
            "対策",
        ]
        .map(Into::into),
    )
    .any(|noun| {
        text.match_indices(&*noun).any(|(at, _)| {
            let before = text[..at].rsplit(['.', ',', ';', '。', '、']).next();
            let before = before.unwrap_or_default();
            if language.tag.starts_with("ja") {
                let after: String = text[at + noun.len()..].chars().take(4).collect();
                let near: String = before.chars().rev().take(4).collect();
                digit(&near) || digit(&after)
            } else {
                before.split_whitespace().rev().take(2).any(digit)
            }
        })
    })
}

/// Drafts the report summary: the model writes what the analysis is about
/// and the engine adds the sentence with the counts.
///
/// # Errors
///
/// Returns any gateway error.
pub async fn draft_report_summary<H: HttpClient>(
    gateway: &AiGateway<H>,
    request: AiRequest<'_>,
) -> Result<AiResponse<ReportSummaryDraft>, AiGatewayError> {
    let project = request.project;
    let counts = EngineCounts::from_project(project);
    let language = Language::of_project(project);
    let sentence = counts.sentence(project.methodology(), &language);
    let prompt = Prompt {
        feature: AiFeature::ReportSummary,
        data: format!(
            "Methodology: {}",
            project.methodology().label_for_lang(&language.tag)
        ),
        fields: vec![Field::new("overview")],
        language,
        quotable: String::new(),
        citations: Vec::new(),
    };
    gateway
        .invoke(request, &prompt, |texts| {
            let overview = &texts["overview"];
            if counts_elements(overview, project.methodology(), &prompt.language) {
                return Err(AiGatewayError::SchemaViolation(
                    "the overview says how many elements there are",
                ));
            }
            Ok(ReportSummaryDraft {
                summary: format!("{overview} {sentence}"),
                engine_counts: counts,
            })
        })
        .await
}
