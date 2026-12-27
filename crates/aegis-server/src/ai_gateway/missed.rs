//! What an analyst may have missed: threat scenarios, damage scenarios and
//! further ways through an attack tree, each with its reason, and the reasons
//! of threats and damage scenarios that are there already.
//!
//! Here the model has the ideas. The engine keeps them inside the project: an
//! idea can only name assets, damage scenarios and places the project has, and
//! only a category that breaks a property its asset must keep. One that
//! repeats the analysis, states a number the project does not have or does not
//! apply cleanly is left out. Whether an idea is any good is for the analyst,
//! who accepts, edits or rejects each one.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::sync::Arc;

use aegis_auth::http::HttpClient;
use aegis_model::{
    AttackTree, DamageId, ElementRef, GateKind, ItemRef, Node, NodeId, NodeIdx, Op, Project,
    Provenance, ProvenanceSource, StepTarget, ThreatId, TreeId, TreeRole,
};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};

use super::audit::AiDecision;
use super::prompt::{self, AREAS, Language};
use super::{
    AiFeature, AiGateway, AiGatewayError, AiRequest, AiResponse, Message, OnDrop, ProviderSummary,
};

/// Most characters of the project a model reads.
const MAX_DATA_CHARS: usize = 24_000;

/// Most characters of one text about an element.
const MAX_ABOUT_CHARS: usize = 600;

/// Longest title and longest attacker step.
const MAX_TITLE_CHARS: usize = 160;

/// Longest story or reason.
const MAX_REASON_CHARS: usize = 1_200;

/// Most choices one enum of the answer shape may have.
///
/// ponytail: a project with more pairs of asset and category gets ideas about
/// its first assets only; ask per system when a customer has one that large.
const MAX_CHOICES: usize = 200;

/// Most ideas from earlier answers that are sent along. A question says no more
/// than what fits next to the project.
///
/// ponytail: with more, the oldest are forgotten and may come back; the app
/// keeps them for as long as the project is open, which is rarely this many.
const MAX_SEEN: usize = 60;

/// How often the model is asked while no idea of it can be used.
const MAX_ATTEMPTS: usize = 2;

/// What to look for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Missed {
    /// Threat scenarios.
    Threats,
    /// Damage scenarios.
    Damages,
    /// Ways to carry out one threat that its attack tree does not have.
    Paths(ThreatId),
    /// Why the threat scenarios with the shortest texts are in the analysis.
    ThreatReasons,
    /// Why the damage scenarios with the shortest texts are in the analysis.
    DamageReasons,
}

impl Missed {
    /// The feature this is for the policy table and the golden gate.
    #[must_use]
    pub const fn feature(self) -> AiFeature {
        match self {
            Self::Threats => AiFeature::MissedThreats,
            Self::Damages => AiFeature::MissedDamages,
            Self::Paths(_) => AiFeature::MissedPaths,
            Self::ThreatReasons | Self::DamageReasons => AiFeature::MissedReasons,
        }
    }

    /// Most ideas in one answer; `again` is a second look.
    #[must_use]
    pub const fn most(self, again: bool) -> usize {
        match self {
            Self::Threats | Self::ThreatReasons | Self::DamageReasons => 8,
            Self::Damages => 5,
            // One for each area.
            Self::Paths(_) if again => AREAS.len(),
            Self::Paths(_) => 3,
        }
    }

    /// The name of the list in the answer.
    const fn list(self) -> &'static str {
        match self {
            Self::Threats => "threats",
            Self::Damages => "damages",
            Self::Paths(_) => "paths",
            Self::ThreatReasons | Self::DamageReasons => "reasons",
        }
    }
}

/// One idea of the model, checked and ready to accept.
#[derive(Clone, Debug, PartialEq)]
pub struct Proposal {
    /// Short title; the name of the new element, or of the one explained.
    pub title: String,
    /// What it is about: `asset / category`, the asset, or the threat.
    pub about: String,
    /// What happens: the attacker's story, or the steps, one per line. Empty
    /// for a damage scenario, whose reason says it. For a reason: what the
    /// analyst wrote so far.
    pub story: String,
    /// Why it belongs in the analysis.
    pub reason: String,
    /// The change to the project, after [`Proposals::setup`].
    pub ops: Vec<Op>,
}

/// The ideas of one answer.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Proposals {
    /// To apply once before the first accepted idea: the empty attack tree of
    /// a threat that has none yet. Mostly empty.
    pub setup: Vec<Op>,
    /// The ideas, the most important first.
    pub ideas: Vec<Proposal>,
}

#[derive(Deserialize)]
struct ThreatIdea {
    key: String,
    name: String,
    story: String,
    damage: String,
    why: String,
}

#[derive(Deserialize)]
struct DamageIdea {
    asset: String,
    name: String,
    why: String,
}

#[derive(Deserialize)]
struct PathIdea {
    goal: String,
    steps: Vec<StepIdea>,
    why: String,
}

#[derive(Deserialize)]
struct StepIdea {
    #[serde(rename = "do")]
    action: String,
    via: String,
}

#[derive(Deserialize)]
struct ReasonIdea {
    key: String,
    why: String,
}

/// A damage scenario the project does not have yet.
const NEW_DAMAGE: &str = "new";

fn object(properties: &[(&str, Value)]) -> Value {
    let required: Vec<&str> = properties.iter().map(|(name, _)| *name).collect();
    let properties: Map<String, Value> = properties
        .iter()
        .map(|(name, value)| ((*name).to_owned(), value.clone()))
        .collect();
    json!({
        "type": "object",
        "properties": properties,
        "required": required,
        "additionalProperties": false,
    })
}

fn one_of(choices: Vec<String>) -> Value {
    let mut seen = BTreeSet::new();
    let mut choices = choices;
    choices.retain(|c| seen.insert(c.clone()));
    choices.truncate(MAX_CHOICES);
    json!({ "type": "string", "enum": choices })
}

/// Every `asset / category` where the category breaks a property the asset
/// must keep.
fn targets(project: &Project) -> Vec<String> {
    let m = project.methodology();
    project
        .assets()
        .flat_map(|(_, _, asset)| {
            m.threat_categories()
                .filter(|&c| asset.properties().iter().any(|p| m.violates(c).contains(p)))
                .filter_map(|c| m.threat_category_key(c))
                .map(|key| format!("{} / {key}", asset.name()))
        })
        .collect()
}

/// The places a step can go through, by name.
fn places(project: &Project) -> Vec<(String, ItemRef)> {
    let components = project
        .components()
        .map(|(_, id, c)| (c.name().to_owned(), ItemRef::Component(id)));
    let interfaces = project
        .interfaces()
        .map(|(_, id, i)| (i.name().to_owned(), ItemRef::Interface(id)));
    components.chain(interfaces).collect()
}

/// An entry of the analysis that needs a reason.
struct Bare<'a> {
    target: ElementRef,
    /// The last change of `text` was a model's.
    by_model: bool,
    name: &'a str,
    /// `asset / category` of a threat; the threats that lead to a damage.
    about: String,
    /// What the analyst wrote so far.
    text: &'a str,
}

/// The entries that say least about why they are there, the shortest text
/// first. A text a model has worked on before is not asked about again until
/// a person edits it.
fn bare(project: &Project, what: Missed) -> Vec<Bare<'_>> {
    let mut out: Vec<Bare<'_>> = match what {
        Missed::ThreatReasons => project
            .threat_scenarios()
            .map(|(_, id, t)| Bare {
                target: ElementRef::Threat(id),
                by_model: project
                    .description_provenance(ElementRef::Threat(id))
                    .is_some_and(|p| p.source() == ProvenanceSource::Ai),
                name: t.name(),
                about: target(project, t),
                text: project
                    .description(ElementRef::Threat(id))
                    .unwrap_or_default(),
            })
            .collect(),
        Missed::DamageReasons => project
            .damage_scenarios()
            .map(|(idx, id, d)| Bare {
                target: ElementRef::Damage(id),
                by_model: d.provenance().source() == ProvenanceSource::Ai,
                name: d.name(),
                about: project
                    .threat_scenarios()
                    .filter(|(_, _, t)| t.damages().contains(&idx))
                    .map(|(_, _, t)| t.name())
                    .collect::<Vec<_>>()
                    .join("; "),
                text: d.impact_rationale(),
            })
            .collect(),
        Missed::Threats | Missed::Damages | Missed::Paths(_) => Vec::new(),
    };
    out.retain(|b| !(b.by_model && !b.text.is_empty()));
    out.sort_by_key(|b| b.text.chars().count());
    // The answer names an entry by its title.
    let mut seen = BTreeSet::new();
    out.retain(|b| seen.insert(b.name));
    out.truncate(what.most(false));
    out
}

/// The answer's shape, with the project's own names as the only choices. The
/// model writes the fields in the order of their names (the gateway sorts
/// them), so the reason comes last.
fn shape(project: &Project, what: Missed, again: bool) -> Result<Value, AiGatewayError> {
    let text = json!({ "type": "string" });
    let nothing = |choices: &[String], why| {
        if choices.is_empty() {
            Err(AiGatewayError::NothingToDraft(why))
        } else {
            Ok(())
        }
    };
    let mut least = 1;
    let item = match what {
        Missed::Threats => {
            let targets = targets(project);
            nothing(
                &targets,
                "no asset has a security property yet, so nothing can threaten it",
            )?;
            let mut damages: Vec<String> = project
                .damage_scenarios()
                .map(|(_, _, d)| d.name().to_owned())
                .take(MAX_CHOICES - 1)
                .collect();
            damages.push(NEW_DAMAGE.to_owned());
            object(&[
                ("key", one_of(targets)),
                ("name", text.clone()),
                ("story", text.clone()),
                ("damage", one_of(damages)),
                ("why", text),
            ])
        }
        Missed::Damages => {
            let assets: Vec<String> = project
                .assets()
                .map(|(_, _, a)| a.name().to_owned())
                .collect();
            nothing(&assets, "the project has no asset yet")?;
            object(&[
                ("asset", one_of(assets)),
                ("name", text.clone()),
                ("why", text),
            ])
        }
        Missed::Paths(_) => {
            let places: Vec<String> = places(project).into_iter().map(|(name, _)| name).collect();
            nothing(&places, "the project has no component yet")?;
            let step = object(&[("do", text.clone()), ("via", one_of(places))]);
            object(&[
                ("goal", text.clone()),
                (
                    "steps",
                    json!({ "type": "array", "items": step, "minItems": 1, "maxItems": 4 }),
                ),
                ("why", text),
            ])
        }
        Missed::ThreatReasons | Missed::DamageReasons => {
            let names: Vec<String> = bare(project, what)
                .into_iter()
                .map(|b| b.name.to_owned())
                .collect();
            nothing(&names, "every entry has its reason already")?;
            least = names.len();
            object(&[("key", one_of(names)), ("why", text)])
        }
    };
    if again && matches!(what, Missed::Paths(_)) {
        let one = json!({ "type": "array", "items": item, "maxItems": 1 });
        return Ok(object(&AREAS.map(|(area, _)| (area, one.clone()))));
    }
    let list = json!({
        "type": "array", "items": item, "minItems": least, "maxItems": what.most(again),
    });
    Ok(object(&[(what.list(), list)]))
}

/// How much of [`MAX_DATA_CHARS`] a text takes; a letter counts as two bytes.
fn size(text: &str) -> usize {
    text.chars().count().max(text.len().div_ceil(2))
}

/// Adds a titled list to `out`, up to the first line that does not fit.
/// Returns whether all of them did.
fn section(out: &mut String, room: usize, title: &str, lines: Vec<String>) -> bool {
    if lines.is_empty() {
        return true;
    }
    let _ = write!(out, "{title}:");
    let mut all = true;
    for line in lines {
        if size(out) + size(&line) > room {
            all = false;
            break;
        }
        let _ = write!(out, "\n- {line}");
    }
    out.push_str("\n\n");
    all
}

/// The first `most` characters of the text, on one line.
fn short(text: &str, most: usize) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    flat.chars().take(most).collect()
}

/// What an element is described as, after a colon.
fn about(project: &Project, target: ElementRef, most: usize) -> String {
    project
        .description(target)
        .filter(|t| most > 0 && !t.trim().is_empty())
        .map_or(String::new(), |t| format!(": {}", short(t, most)))
}

/// The `asset / category` of a threat scenario, as in [`targets`].
fn target(project: &Project, t: &aegis_model::ThreatScenario) -> String {
    format!(
        "{} / {}",
        project.asset(t.asset()).map_or("", |a| a.name()),
        project
            .methodology()
            .threat_category_key(t.category())
            .unwrap_or_default()
    )
}

/// A threat scenario on one line.
fn threat_line(project: &Project, t: &aegis_model::ThreatScenario) -> String {
    format!("{} [{}]", t.name(), target(project, t))
}

/// The part of the analysis the question is about: the entries that need a
/// reason, or one threat and its attack tree.
fn subject(project: &Project, what: Missed) -> String {
    let room = MAX_DATA_CHARS / 2;
    let mut out = String::new();
    section(
        &mut out,
        room,
        "Reasons wanted",
        bare(project, what)
            .into_iter()
            .map(|b| {
                let mut line = b.name.to_owned();
                if !b.about.is_empty() {
                    let about = short(&b.about, MAX_ABOUT_CHARS);
                    let _ = match what {
                        Missed::DamageReasons => write!(line, " (caused by: {about})"),
                        _ => write!(line, " [{about}]"),
                    };
                }
                if !b.text.trim().is_empty() {
                    let _ = write!(
                        line,
                        ". The analyst wrote: {}",
                        short(b.text, MAX_ABOUT_CHARS)
                    );
                }
                line
            })
            .collect(),
    );
    if what == Missed::Threats {
        let used: BTreeSet<_> = project
            .threat_scenarios()
            .map(|(_, _, t)| target(project, t))
            .collect();
        let mut open = targets(project);
        open.retain(|t| !used.contains(t));
        section(
            &mut out,
            room,
            "Assets and kinds of attack without a threat scenario so far",
            open,
        );
    }
    if let Missed::Paths(id) = what
        && let Some((_, _, threat)) = project.threat_scenarios().find(|(_, i, _)| *i == id)
    {
        section(
            &mut out,
            room,
            "Threat",
            vec![format!(
                "{}{}",
                threat_line(project, threat),
                about(project, ElementRef::Threat(id), MAX_ABOUT_CHARS)
            )],
        );
        out.push_str("Attack tree so far:");
        match threat.attack_tree().and_then(|t| {
            let tree = project.attack_tree(t)?;
            Some((t, tree))
        }) {
            Some((idx, tree)) => {
                let mut lines = Vec::new();
                outline(project, idx, tree, tree.root(), 0, &mut lines);
                for line in lines {
                    if size(&out) + size(&line) > room {
                        break;
                    }
                    let _ = write!(out, "\n{line}");
                }
            }
            None => out.push_str(" none"),
        }
    }
    out
}

/// The analysis as the model reads it. In a large project the general part
/// gives way to what the question is about, and in the general part the
/// descriptions give way to the names.
fn describe(project: &Project, what: Missed) -> String {
    let subject = subject(project, what);
    let room = MAX_DATA_CHARS - size(&subject);
    let mut out = String::new();
    for most in [MAX_ABOUT_CHARS, MAX_ABOUT_CHARS / 4, 0] {
        let (text, all) = overview(project, room, most);
        out = text;
        if all {
            break;
        }
    }
    out.push_str(&subject);
    out.trim_end().to_owned()
}

/// The product and its analysis in at most `room`, with `most` characters of
/// each description, and whether all of it did fit.
fn overview(project: &Project, room: usize, most: usize) -> (String, bool) {
    let m = project.methodology();
    let (mut out, mut all) = (String::new(), true);
    let mut section = |title: &str, lines| all &= section(&mut out, room, title, lines);
    let about = |target| about(project, target, most);
    let whole = |target| {
        project
            .description(target)
            .map(|t| t.split_whitespace().collect::<Vec<_>>().join(" "))
            .filter(|t| !t.is_empty())
            .map(|t| t.chars().take(4 * MAX_ABOUT_CHARS).collect())
    };
    section(
        "Product",
        whole(ElementRef::ItemDescription)
            .or_else(|| whole(ElementRef::Project))
            .into_iter()
            .collect(),
    );
    section("Scope", whole(ElementRef::ItemScope).into_iter().collect());
    let component = |idx| project.component(idx).map_or("", |c| c.name());
    section(
        "Components",
        project
            .components()
            .map(|(_, id, c)| format!("{}{}", c.name(), about(ElementRef::Component(id))))
            .collect(),
    );
    section(
        "Interfaces",
        project
            .interfaces()
            .map(|(_, id, i)| {
                let on = component(i.component());
                format!("{} (on {on}){}", i.name(), about(ElementRef::Interface(id)))
            })
            .collect(),
    );
    section(
        "Data flows",
        project
            .data_flows()
            .map(|(_, _, f)| {
                format!(
                    "{}: {} to {}",
                    f.name(),
                    component(f.from()),
                    component(f.to())
                )
            })
            .collect(),
    );
    section(
        "Assets",
        project
            .assets()
            .map(|(_, id, a)| {
                let on = a.component().map_or(String::new(), |c| {
                    let on = component(c);
                    format!("on {on}; ")
                });
                let keep: Vec<_> = a
                    .properties()
                    .iter()
                    .filter_map(|p| m.property_key(p))
                    .collect();
                format!(
                    "{} ({on}must keep: {}){}",
                    a.name(),
                    keep.join(", "),
                    about(ElementRef::Asset(id))
                )
            })
            .collect(),
    );
    section(
        "Assumptions",
        project
            .assumptions()
            .map(|(_, _, a)| a.name().to_owned())
            .collect(),
    );
    section(
        "Damage scenarios so far",
        project
            .damage_scenarios()
            .map(|(_, _, d)| {
                let rated: Vec<_> = d
                    .impacts()
                    .filter_map(|(c, l)| {
                        Some(format!(
                            "{} {}",
                            m.impact_category_key(c)?,
                            m.level_key(c, l?)?
                        ))
                    })
                    .collect();
                if rated.is_empty() {
                    d.name().to_owned()
                } else {
                    format!("{} ({})", d.name(), rated.join(", "))
                }
            })
            .collect(),
    );
    section(
        "Threat scenarios so far",
        project
            .threat_scenarios()
            .map(|(_, _, t)| threat_line(project, t))
            .collect(),
    );
    (out, all)
}

/// Most lines of an attack tree a model reads.
const MAX_TREE_LINES: usize = 120;

/// The tree below `node`, one indented line for each node.
fn outline(
    project: &Project,
    idx: aegis_model::TreeIdx,
    tree: &AttackTree,
    node: NodeIdx,
    depth: usize,
    lines: &mut Vec<String>,
) {
    let Some(n) = tree.get(node).filter(|_| lines.len() < MAX_TREE_LINES) else {
        return;
    };
    let pad = "  ".repeat(depth);
    let tail = match n.gate_kind() {
        Some(GateKind::Or) => " [any of]".to_owned(),
        Some(GateKind::And) => " [all of]".to_owned(),
        Some(GateKind::SeqAnd) => " [in order]".to_owned(),
        None => match project.step_via(idx, node) {
            Some(ItemRef::Component(id)) => project
                .component_idx(&id)
                .and_then(|c| project.component(c))
                .map(|c| format!(" (via {})", c.name()))
                .unwrap_or_default(),
            Some(ItemRef::Interface(id)) => project
                .interface_idx(&id)
                .and_then(|i| project.interface(i))
                .map(|i| format!(" (via {})", i.name()))
                .unwrap_or_default(),
            None => String::new(),
        },
    };
    lines.push(format!("{pad}- {}{tail}", n.label()));
    for &child in tree.children(node) {
        outline(project, idx, tree, child, depth + 1, lines);
    }
}

/// Letters and digits only, in lower case: two titles that differ in nothing
/// else are the same.
fn plain(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Reads ideas and turns them into proposals.
struct Reader<'a> {
    project: &'a Project,
    what: Missed,
    language: Language,
    known: BTreeSet<String>,
    /// Titles of ideas the analyst has seen already.
    seen: &'a [String],
    provenance: Provenance,
}

/// Where new ways go in the attack tree of a threat.
struct Place {
    tree: TreeId,
    root: NodeId,
    /// Nodes the tree has, and children its root has.
    nodes: u32,
    children: u32,
    setup: Vec<Op>,
}

impl Reader<'_> {
    /// Refuses a text that is missing, too long, in the wrong language or
    /// states a number or ID the project does not have.
    fn text(&self, text: &str, most: usize) -> Result<Arc<str>, AiGatewayError> {
        let text = text.trim();
        prompt::check_text(text, &self.language, &self.known, most)?;
        Ok(Arc::from(text))
    }

    /// The place for new ways of `threat`: below the top of its tree, which
    /// has to be an OR gate, or in a new tree.
    fn place(&self, threat: ThreatId) -> Result<Place, AiGatewayError> {
        let project = self.project;
        let (_, _, t) = project
            .threat_scenarios()
            .find(|(_, id, _)| *id == threat)
            .ok_or(AiGatewayError::InvalidInput(
                "no such threat in this project",
            ))?;
        let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
        if let Some(idx) = t.attack_tree()
            && let (Some(tree), Some(id)) = (project.attack_tree(idx), project.attack_tree_id(idx))
        {
            let top = tree.get(tree.root());
            if top.and_then(Node::gate_kind) != Some(GateKind::Or) {
                return Err(AiGatewayError::NothingToDraft(
                    "the top of this attack tree is not an OR gate, so it has no place for another way",
                ));
            }
            return Ok(Place {
                tree: id,
                root: tree
                    .id_of(tree.root())
                    .ok_or(AiGatewayError::InvalidInput("the attack tree has no top"))?,
                nodes: count(tree.len()),
                children: count(tree.children(tree.root()).len()),
                setup: Vec::new(),
            });
        }
        let (tree, root) = (TreeId::new_v7(), NodeId::new_v7());
        let top = AttackTree::new(root, Node::gate(GateKind::Or, t.name()))
            .map_err(|_| AiGatewayError::InvalidInput("the threat has no usable name"))?;
        let provenance = || self.provenance.clone();
        Ok(Place {
            tree,
            root,
            nodes: 1,
            children: 0,
            setup: vec![
                Op::AddAttackTree {
                    role: TreeRole::default(),
                    id: tree,
                    tree: top,
                    step_feasibility: Vec::new(),
                    provenance: provenance(),
                },
                Op::SetThreatAttackTree {
                    threat,
                    tree: Some(tree),
                    provenance: provenance(),
                },
            ],
        })
    }

    fn threat(&self, idea: &ThreatIdea) -> Result<Proposal, AiGatewayError> {
        let unknown = AiGatewayError::SchemaViolation("an idea is about something unknown");
        let m = self.project.methodology();
        let (asset, category) = idea.key.rsplit_once(" / ").ok_or(unknown)?;
        let fits = targets(self.project).contains(&idea.key);
        let (Some((_, asset, _)), Some(category), true) = (
            self.project.assets().find(|(_, _, a)| a.name() == asset),
            m.threat_category(category),
            fits,
        ) else {
            return Err(AiGatewayError::SchemaViolation(
                "an idea has a category that breaks nothing its asset must keep",
            ));
        };
        let damage: Option<DamageId> = self
            .project
            .damage_scenarios()
            .find(|(_, _, d)| d.name() == idea.damage)
            .map(|(_, id, _)| id);
        let name = self.text(&idea.name, MAX_TITLE_CHARS)?;
        let story = self.text(&idea.story, MAX_REASON_CHARS)?;
        let why = self.text(&idea.why, MAX_REASON_CHARS)?;
        let threat = ThreatId::new_v7();
        let provenance = || self.provenance.clone();
        let mut ops = vec![Op::AddThreatScenario {
            id: threat,
            name: Arc::clone(&name),
            asset,
            category,
            catalog_refs: Vec::new(),
            damages: damage.into_iter().collect(),
            provenance: provenance(),
        }];
        // The reason belongs to the link to the damage; without one it
        // follows the story.
        let description = match damage {
            Some(_) => Arc::clone(&story),
            None => Arc::from(format!("{story}\n\n{why}")),
        };
        ops.push(Op::SetDescription {
            target: ElementRef::Threat(threat),
            text: description,
            provenance: provenance(),
        });
        if let Some(damage) = damage {
            ops.push(Op::SetDamageLinkRationale {
                threat,
                damage,
                text: Arc::clone(&why),
                provenance: provenance(),
            });
        }
        Ok(Proposal {
            title: name.to_string(),
            about: idea.key.clone(),
            story: story.to_string(),
            reason: why.to_string(),
            ops,
        })
    }

    /// Unrated, since the rating is the analyst's: the largest local model
    /// tried gave the rating of a hand-written analysis one time in three.
    fn damage(&self, idea: &DamageIdea) -> Result<Proposal, AiGatewayError> {
        if !self
            .project
            .assets()
            .any(|(_, _, a)| a.name() == idea.asset)
        {
            return Err(AiGatewayError::SchemaViolation(
                "an idea is about something unknown",
            ));
        }
        let name = self.text(&idea.name, MAX_TITLE_CHARS)?;
        let why = self.text(&idea.why, MAX_REASON_CHARS)?;
        let id = DamageId::new_v7();
        Ok(Proposal {
            title: name.to_string(),
            about: idea.asset.clone(),
            story: String::new(),
            reason: why.to_string(),
            ops: vec![
                Op::AddDamageScenario {
                    id,
                    name,
                    impacts: Vec::new(),
                    provenance: self.provenance.clone(),
                },
                Op::SetImpactRationale {
                    damage: id,
                    text: why,
                    provenance: self.provenance.clone(),
                },
            ],
        })
    }

    fn path(&self, idea: &PathIdea, place: &Place) -> Result<Proposal, AiGatewayError> {
        let places = places(self.project);
        let goal = self.text(&idea.goal, MAX_TITLE_CHARS)?;
        let why = self.text(&idea.why, MAX_REASON_CHARS)?;
        let mut steps = Vec::with_capacity(idea.steps.len());
        for step in &idea.steps {
            let via = places
                .iter()
                .find(|(name, _)| *name == step.via)
                .map(|(_, item)| *item)
                .ok_or(AiGatewayError::SchemaViolation(
                    "a step goes through something unknown",
                ))?;
            steps.push((self.text(&step.action, MAX_TITLE_CHARS)?, via));
        }
        let provenance = || self.provenance.clone();
        let add = |parent, id, node, index, position| Op::AddTreeNode {
            tree: place.tree,
            parent,
            id,
            node,
            index,
            position,
            provenance: provenance(),
        };
        let mut ops = Vec::new();
        let (mut parent, mut index, mut position) = (place.root, place.nodes, place.children);
        if steps.len() != 1 {
            let gate = NodeId::new_v7();
            let node = Node::gate(GateKind::SeqAnd, Arc::clone(&goal));
            ops.push(add(parent, gate, node, index, position));
            (parent, index, position) = (gate, index + 1, 0);
        }
        for (i, (action, via)) in (0_u32..).zip(&steps) {
            let id = NodeId::new_v7();
            ops.push(add(
                parent,
                id,
                Node::step(Arc::clone(action)),
                index + i,
                position + i,
            ));
            ops.push(Op::SetStepVia {
                target: StepTarget::Step(place.tree, id),
                via: Some(*via),
                provenance: provenance(),
            });
        }
        let about = match self.what {
            Missed::Paths(id) => self
                .project
                .threat_scenarios()
                .find(|(_, i, _)| *i == id)
                .map(|(_, _, t)| t.name().to_owned()),
            _ => None,
        };
        Ok(Proposal {
            title: goal.to_string(),
            about: about.unwrap_or_default(),
            story: idea
                .steps
                .iter()
                .map(|s| format!("{} ({})", s.action.trim(), s.via))
                .collect::<Vec<_>>()
                .join("\n"),
            reason: why.to_string(),
            ops,
        })
    }

    /// The reason goes below what the analyst wrote: in the description of a
    /// threat scenario, in the rationale of a damage scenario.
    fn reason(&self, idea: &ReasonIdea) -> Result<Proposal, AiGatewayError> {
        let entry = bare(self.project, self.what)
            .into_iter()
            .find(|b| b.name == idea.key)
            .ok_or(AiGatewayError::SchemaViolation(
                "an idea is about something unknown",
            ))?;
        let why = self.text(&idea.why, MAX_REASON_CHARS)?;
        if plain(entry.text).contains(&plain(&why)) || plain(entry.name) == plain(&why) {
            return Err(AiGatewayError::SchemaViolation(
                "the analysis already has this idea",
            ));
        }
        let text = if entry.text.trim().is_empty() {
            Arc::clone(&why)
        } else {
            Arc::from(format!("{}\n\n{why}", entry.text))
        };
        Ok(Proposal {
            title: entry.name.to_owned(),
            about: entry.about,
            story: entry.text.to_owned(),
            reason: why.to_string(),
            ops: vec![match entry.target {
                ElementRef::Damage(damage) => Op::SetImpactRationale {
                    damage,
                    text,
                    provenance: self.provenance.clone(),
                },
                target => Op::SetDescription {
                    target,
                    text,
                    provenance: self.provenance.clone(),
                },
            }],
        })
    }

    /// Titles the analysis already has.
    fn taken(&self) -> BTreeSet<String> {
        let p = self.project;
        match self.what {
            Missed::Threats => p
                .threat_scenarios()
                .map(|(_, _, t)| plain(t.name()))
                .collect(),
            Missed::Damages => p
                .damage_scenarios()
                .map(|(_, _, d)| plain(d.name()))
                .collect(),
            Missed::Paths(id) => p
                .threat_scenarios()
                .find(|(_, i, _)| *i == id)
                .and_then(|(_, _, t)| p.attack_tree(t.attack_tree()?))
                .into_iter()
                .flat_map(AttackTree::iter)
                .map(|(_, _, n)| plain(n.label()))
                .collect(),
            // One reason for each entry.
            Missed::ThreatReasons | Missed::DamageReasons => BTreeSet::new(),
        }
    }

    /// The ideas in `answer` that can be used, and why the others cannot.
    fn read(&self, answer: &Value, place: Option<&Place>) -> (Proposals, Vec<AiGatewayError>) {
        fn parsed<T: DeserializeOwned>(item: &Value) -> Result<T, AiGatewayError> {
            T::deserialize(item)
                .map_err(|_| AiGatewayError::SchemaViolation("an idea has another shape"))
        }
        let setup = place.map_or(Vec::new(), |p| p.setup.clone());
        let mut scratch = self.project.clone();
        for op in &setup {
            // Checked again with the first idea.
            let _ = scratch.apply(op.clone());
        }
        let (mut out, mut refused) = (Vec::new(), Vec::new());
        let mut taken = self.taken();
        taken.extend(self.seen.iter().map(|title| plain(title)));
        let again = !self.seen.is_empty();
        let lists = match self.what {
            // The areas are only there to spread the search.
            Missed::Paths(_) if again => AREAS.map(|(area, _)| area).to_vec(),
            what => vec![what.list()],
        };
        let items = lists
            .into_iter()
            .filter_map(|list| answer.get(list)?.as_array());
        let most = self.what.most(again);
        for item in items.flatten().take(most) {
            let proposal = match (self.what, place) {
                (Missed::Threats, _) => parsed(item).and_then(|idea| self.threat(&idea)),
                (Missed::Damages, _) => parsed(item).and_then(|idea| self.damage(&idea)),
                (Missed::Paths(_), Some(place)) => {
                    parsed(item).and_then(|idea| self.path(&idea, place))
                }
                (Missed::ThreatReasons | Missed::DamageReasons, _) => {
                    parsed(item).and_then(|idea| self.reason(&idea))
                }
                (Missed::Paths(_), None) => Err(AiGatewayError::InvalidInput("no attack tree")),
            };
            let checked = proposal.and_then(|p| {
                if !taken.insert(plain(&p.title)) {
                    return Err(AiGatewayError::SchemaViolation(
                        "the analysis already has this idea",
                    ));
                }
                let mut after = scratch.clone();
                for op in &p.ops {
                    after.apply(op.clone()).map_err(|_| {
                        AiGatewayError::SchemaViolation("the project does not accept the idea")
                    })?;
                }
                scratch = after;
                Ok(p)
            });
            match checked {
                Ok(p) => out.push(p),
                Err(e) => refused.push(e),
            }
        }
        if out.is_empty() && refused.is_empty() {
            refused.push(AiGatewayError::SchemaViolation("no idea in the answer"));
        }
        (Proposals { setup, ideas: out }, refused)
    }
}

/// Asks the model what the analysis of the request's project has missed.
/// Ideas that cannot be used are left out; asked again only when none is
/// left. Every attempt and every refusal is audited.
///
/// `seen` are the titles of ideas from earlier answers, accepted or not. They
/// do not come back, and a second look for attack paths searches area by
/// area: the same question again only brings the same answer.
///
/// # Errors
///
/// [`AiGatewayError::NothingToDraft`] when the project has nothing to build
/// on, the last refusal when no idea could be used, or any gateway error.
pub async fn propose_missed<H: HttpClient>(
    gateway: &AiGateway<H>,
    request: AiRequest<'_>,
    what: Missed,
    seen: &[String],
) -> Result<AiResponse<Proposals>, AiGatewayError> {
    let project = request.project;
    let feature = what.feature();
    let audit = |provider: Option<&ProviderSummary>, text: &str, decision| {
        let (id, model) = provider.map_or(("", ""), |p| (&*p.id, &*p.model));
        gateway.audit.record(
            request.now_ms,
            &request.principal.subject,
            feature,
            id,
            model,
            Vec::new(),
            text,
            decision,
        )
    };
    let (provider, api_key) = gateway
        .admit(&request, feature)
        .map_err(|(err, provider)| {
            let _ = audit(provider.as_deref(), &err.to_string(), AiDecision::Denied);
            err
        })?;

    let language = Language::of_project(project);
    // The data cannot close its own block and pose as an instruction.
    let mut data = prompt::sealed(&describe(project, what));
    let seen = &seen[seen.len().saturating_sub(MAX_SEEN)..];
    let again = !seen.is_empty();
    let reader = Reader {
        project,
        what,
        // Before the earlier ideas: those come from the caller, not from the
        // project, so they allow no number.
        known: prompt::quotable(&data),
        seen,
        language,
        provenance: Provenance::ai(Arc::clone(&request.principal.subject), request.now_ms),
    };
    let place = match what {
        Missed::Paths(threat) => Some(reader.place(threat)?),
        _ => None,
    };
    if again {
        data.push_str("\n\nAlready proposed, do not propose them again:");
        for title in seen {
            let _ = write!(data, "\n- {}", short(title, MAX_TITLE_CHARS));
        }
        data = prompt::sealed(&data);
    }
    let mut task = prompt::task(feature).to_owned();
    if again && matches!(what, Missed::Paths(_)) {
        task.push_str(&prompt::area_by_area());
    }
    let message = Message {
        system: prompt::system(feature),
        user: format!(
            "{task}\nWrite in {}.\n\n<data>\n{data}\n</data>",
            reader.language.name,
        ),
        schema: shape(project, what, again)?,
        tokens: 512 + 450 * what.most(again),
    };
    let mut last = AiGatewayError::SchemaViolation("no answer");
    for _ in 0..MAX_ATTEMPTS {
        // The caller may hang up while the model works; the data was sent.
        let mut pending = OnDrop(Some(|| {
            let _ = audit(
                Some(&provider),
                "cancelled by the caller",
                AiDecision::Failed,
            );
        }));
        let answer = gateway.ask(&provider, &api_key, &message).await;
        pending.0 = None;
        let answer = match answer {
            Ok(content) => serde_json::from_str(&content).unwrap_or_default(),
            Err(err) if err.is_bad_answer() => Value::Null,
            Err(err) => {
                let _ = audit(Some(&provider), &err.to_string(), AiDecision::Failed);
                return Err(err);
            }
        };
        let (value, mut refused) = reader.read(&answer, place.as_ref());
        if !refused.is_empty() {
            let why: Vec<_> = refused.iter().map(ToString::to_string).collect();
            let _ = audit(Some(&provider), &why.join("; "), AiDecision::Failed);
        }
        if value.ideas.is_empty() {
            last = refused.pop().unwrap_or(last);
            continue;
        }
        let shown: Vec<_> = value
            .ideas
            .iter()
            .map(|p| format!("{} [{}]: {}", p.title, p.about, p.reason))
            .collect();
        return Ok(AiResponse {
            audit_id: audit(Some(&provider), &shown.join("; "), AiDecision::Proposed),
            provider_id: provider.id.clone(),
            model: provider.model.clone(),
            value,
            citations: Vec::new(),
        });
    }
    Err(last)
}
