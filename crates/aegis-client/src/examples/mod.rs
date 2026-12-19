//! Industry examples: complete analyses of real kinds of products, one per
//! industry, to open from the start screen and learn from.
//!
//! Each example is one content file in this folder (`*.json`), built into
//! the app. [`example_workspace`] builds it through the same [`Edit`]s a user
//! makes, so an example can never hold what the app would refuse. A new
//! example is one more file and one more row in [`EXAMPLES`]; no code.
//!
//! The content files are storage for this builder only: customers see the
//! examples in the app, never the files.
//!
//! An attack tree is written as outline lines: `OR`, `AND` or `SEQ` and the
//! text for a gate, `-` and the text for a step. A step adds, after ` | `:
//! where it goes through (a component or interface key), the attack type,
//! the likelihood and the attacker type (`-` where the methodology has
//! none), then any of `ap=<one level per factor>` (attack potential; the
//! likelihood is then computed from it and written `-`),
//! `needs=<condition>` and `unless=<assumption>` (left out while the
//! assumption holds). `- text | @key` uses the shared step `key`.

use std::collections::HashMap;
use std::sync::Arc;

use aegis_model::{
    AssetId, AssumptionId, ClaimId, ComponentId, ConditionId, ControlId, ControlStatus, DamageId,
    DataFlowId, ElementId, ElementKind, ElementRef, GoalId, InterfaceId, ItemRef, LinkTarget,
    Methodology, NodeId, Op, PartyId, PartyKind, Project, Provenance, SharedStepId, ThreatId,
    TreeId, TrustBoundaryId,
};
use serde::Deserialize;

use crate::commands::{Edit, ProjectListField, TREATMENTS, VerificationField};
use crate::i18n::Language;
use crate::pages::ProjectListKind;
use crate::view::Selection;
use crate::workspace::Workspace;

const ACTOR: &str = "AegisTARA examples";

/// One industry example as the start screen lists it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExampleInfo {
    /// Stable key, also the content file's stem.
    pub key: &'static str,
    /// The content file.
    source: &'static str,
}

/// The industry examples, in the order the start screen shows them.
pub const EXAMPLES: &[ExampleInfo] = &[
    ExampleInfo {
        key: "ev-charging",
        source: include_str!("ev-charging.json"),
    },
    ExampleInfo {
        key: "solar-inverter",
        source: include_str!("solar-inverter.json"),
    },
    ExampleInfo {
        key: "factory-gateway",
        source: include_str!("factory-gateway.json"),
    },
    ExampleInfo {
        key: "smart-lock",
        source: include_str!("smart-lock.json"),
    },
    ExampleInfo {
        key: "payments-platform",
        source: include_str!("payments-platform.json"),
    },
    ExampleInfo {
        key: "remote-patient-monitoring",
        source: include_str!("remote-patient-monitoring.json"),
    },
];

/// What the start screen shows for one example, in one language.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExampleCard {
    /// The project name.
    pub title: String,
    /// The industry.
    pub industry: String,
    /// The methodology label.
    pub methodology: String,
    /// One or two sentences on what is analysed.
    pub about: String,
}

impl ExampleInfo {
    /// The card of this example in `language`.
    ///
    /// # Errors
    ///
    /// When the content file does not read; `tests/examples.rs` reads
    /// every one.
    pub fn card(&self, language: Language) -> Result<ExampleCard, String> {
        let c = content(self)?;
        let methodology = methodology(&c.methodology)?;
        let label = methodology.label_for_lang(lang_tag(language)).to_owned();
        let pick = |t: &Text| t.pick(language).to_owned();
        Ok(ExampleCard {
            title: pick(&c.title),
            industry: pick(&c.industry),
            methodology: label,
            about: pick(&c.about),
        })
    }
}

fn lang_tag(language: Language) -> &'static str {
    match language {
        Language::Ja => "ja",
        Language::En | Language::Pseudo => "en",
    }
}

/// The example `key` as a workspace with an empty undo stack, and its
/// project name in `language`.
///
/// # Errors
///
/// When there is no such example or its content does not build; the
/// content is fixed and `tests/examples.rs` builds every one.
pub fn example_workspace(key: &str, language: Language) -> Result<(Workspace, String), String> {
    let info = EXAMPLES
        .iter()
        .find(|e| e.key == key)
        .ok_or_else(|| format!("no example {key}"))?;
    let c = content(info)?;
    let name = c.title.pick(language).to_owned();
    let project = Builder::new(&c)?.build(&c)?;
    Ok((Workspace::new(project, 0), name))
}

fn content(info: &ExampleInfo) -> Result<Content, String> {
    serde_json::from_str(info.source).map_err(|e| format!("{}: {e}", info.key))
}

fn methodology(key: &str) -> Result<Methodology, String> {
    let m = match key {
        "iso21434-r155" => Methodology::iso21434_r155(),
        "eu-cra" => Methodology::eu_cra(),
        "stride-services-cloud" => Methodology::stride_services_cloud(),
        other => return Err(format!("no built-in methodology {other}")),
    };
    m.map_err(|e| e.to_string())
}

/// A text in English, and optionally Japanese for the start screen.
#[derive(Deserialize)]
#[serde(untagged)]
enum Text {
    En(String),
    Both { en: String, ja: String },
}

impl Text {
    fn pick(&self, language: Language) -> &str {
        match (self, language) {
            (Self::Both { ja, .. }, Language::Ja) => ja,
            (Self::Both { en, .. }, _) | (Self::En(en), _) => en,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Content {
    title: Text,
    industry: Text,
    about: Text,
    methodology: String,
    item: String,
    scope: String,
    #[serde(default)]
    systems: Vec<System>,
    components: Vec<Component>,
    interfaces: Vec<Interface>,
    #[serde(default)]
    flows: Vec<Flow>,
    #[serde(default)]
    boundaries: Vec<Boundary>,
    #[serde(default)]
    functions: Vec<Function>,
    assets: Vec<Asset>,
    damages: Vec<Damage>,
    #[serde(default)]
    shared_steps: Vec<SharedStep>,
    #[serde(default)]
    conditions: Vec<Condition>,
    threats: Vec<Threat>,
    controls: Vec<Control>,
    #[serde(default)]
    parties: Vec<Party>,
    #[serde(default)]
    goals: Vec<Goal>,
    #[serde(default)]
    claims: Vec<Claim>,
    #[serde(default)]
    assumptions: Vec<Assumption>,
    #[serde(default)]
    misuse_cases: Vec<Misuse>,
    #[serde(default)]
    requirements: Vec<Requirement>,
    #[serde(default)]
    glossary: Vec<Term>,
    #[serde(default)]
    documents: Vec<Document>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct System {
    key: String,
    name: String,
    #[serde(default)]
    external: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Component {
    key: String,
    system: String,
    name: String,
    about: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Interface {
    key: String,
    component: String,
    kind: String,
    name: String,
    #[serde(default)]
    about: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Flow {
    name: String,
    from: String,
    to: String,
    via: String,
    #[serde(default)]
    about: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Boundary {
    name: String,
    members: Vec<String>,
    #[serde(default)]
    about: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Function {
    name: String,
    component: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Asset {
    key: String,
    component: String,
    name: String,
    properties: Vec<String>,
    #[serde(default)]
    about: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Damage {
    key: String,
    name: String,
    impacts: Vec<(String, String)>,
    why: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SharedStep {
    key: String,
    name: String,
    via: String,
    attack: String,
    likelihood: String,
    #[serde(default)]
    attacker: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Condition {
    key: String,
    name: String,
    about: String,
    present: bool,
    /// Components or interfaces that exist only under this condition.
    #[serde(default)]
    on: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Threat {
    key: String,
    name: String,
    asset: String,
    category: String,
    damages: Vec<String>,
    #[serde(default)]
    catalog: Vec<String>,
    story: String,
    /// `reduce`, `share`, `retain` or `avoid`.
    decision: String,
    #[serde(default)]
    goals: Vec<String>,
    #[serde(default)]
    claim: Option<String>,
    #[serde(default)]
    scales: Option<(bool, String)>,
    tree: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Control {
    key: String,
    name: String,
    about: String,
    /// `implemented`, `planned` or `off`.
    status: String,
    /// A preset kind of the methodology, fitted on the first of `on`.
    #[serde(default)]
    preset: Option<String>,
    #[serde(default)]
    on: Vec<String>,
    /// Attack type and the likelihood it is capped at.
    #[serde(default)]
    rules: Vec<(String, String)>,
    /// Threat key, step text and the likelihood left.
    #[serde(default)]
    mitigates: Vec<(String, String, String)>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Party {
    key: String,
    name: String,
    /// `us`, `customer`, `supplier` or `other`.
    kind: String,
    #[serde(default)]
    about: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Goal {
    key: String,
    name: String,
    #[serde(default)]
    controls: Vec<String>,
    #[serde(default)]
    parties: Vec<String>,
    #[serde(default)]
    about: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Claim {
    key: String,
    name: String,
    party: String,
    #[serde(default)]
    about: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Assumption {
    key: String,
    name: String,
    #[serde(default)]
    claim: Option<String>,
    #[serde(default)]
    about: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Misuse {
    name: String,
    story: String,
    threats: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Requirement {
    name: String,
    goal: String,
    #[serde(default)]
    on: Vec<String>,
    #[serde(default)]
    controls: Vec<String>,
    check: String,
    method: String,
    result: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Term {
    term: String,
    meaning: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    title: String,
    id: String,
    version: String,
}

/// What a step line says after its text.
enum Step<'a> {
    Shared(&'a str),
    Own {
        via: &'a str,
        attack: &'a str,
        likelihood: &'a str,
        attacker: Option<&'a str>,
        potential: Option<&'a str>,
        needs: Option<&'a str>,
        unless: Option<&'a str>,
    },
}

struct Line<'a> {
    depth: usize,
    mark: &'a str,
    label: &'a str,
    step: Option<Step<'a>>,
}

fn line(text: &str) -> Result<Line<'_>, String> {
    let body = text.trim_start();
    let bad = || format!("tree line {text:?}");
    let (mark, rest) = body.split_once(' ').ok_or_else(bad)?;
    let mut parts = rest.split(" | ").map(str::trim);
    let label = parts.next().ok_or_else(bad)?;
    let step = match parts.next() {
        None => None,
        Some(shared) if shared.starts_with('@') => Some(Step::Shared(&shared[1..])),
        Some(via) => {
            let attack = parts.next().ok_or_else(bad)?;
            let likelihood = parts.next().ok_or_else(bad)?;
            let attacker = parts.next().filter(|a| *a != "-");
            let (mut potential, mut needs, mut unless) = (None, None, None);
            for extra in parts {
                match extra.split_once('=') {
                    Some(("ap", v)) => potential = Some(v),
                    Some(("needs", v)) => needs = Some(v),
                    Some(("unless", v)) => unless = Some(v),
                    _ => return Err(bad()),
                }
            }
            Some(Step::Own {
                via,
                attack,
                likelihood,
                attacker,
                potential,
                needs,
                unless,
            })
        }
    };
    if step.is_some() != (mark == "-") {
        return Err(bad());
    }
    Ok(Line {
        depth: (text.len() - body.len()) / 2,
        mark,
        label,
        step,
    })
}

type Keys<T> = HashMap<String, T>;

fn get<T: Copy>(keys: &Keys<T>, key: &str) -> Result<T, String> {
    keys.get(key).copied().ok_or_else(|| format!("no {key}"))
}

/// The position of `key` among `keys`, as edits name choices.
fn at<'a>(keys: impl Iterator<Item = Option<&'a str>>, key: &str) -> Result<usize, String> {
    keys.enumerate()
        .find_map(|(i, k)| (k == Some(key)).then_some(i))
        .ok_or_else(|| format!("the methodology has no {key}"))
}

struct Builder {
    project: Project,
    now_ms: u64,
    m: Arc<Methodology>,
    systems: Keys<ElementId>,
    items: Keys<ItemRef>,
    components: Keys<ComponentId>,
    assets: Keys<AssetId>,
    damages: Keys<DamageId>,
    threats: Keys<ThreatId>,
    trees: Keys<TreeId>,
    shared: Keys<SharedStepId>,
    conditions: Keys<ConditionId>,
    controls: Keys<ControlId>,
    parties: Keys<PartyId>,
    goals: Keys<GoalId>,
    claims: Keys<ClaimId>,
    /// Steps by threat key and text.
    steps: HashMap<(String, String), NodeId>,
    /// Steps left out while an assumption holds, by assumption key.
    unless: HashMap<String, Vec<(TreeId, NodeId)>>,
}

impl Builder {
    fn new(c: &Content) -> Result<Self, String> {
        let m = Arc::new(methodology(&c.methodology)?);
        Ok(Self {
            project: Project::new(Arc::clone(&m)),
            now_ms: crate::workspace::now_ms(),
            m,
            systems: HashMap::new(),
            items: HashMap::new(),
            components: HashMap::new(),
            assets: HashMap::new(),
            damages: HashMap::new(),
            threats: HashMap::new(),
            trees: HashMap::new(),
            shared: HashMap::new(),
            conditions: HashMap::new(),
            controls: HashMap::new(),
            parties: HashMap::new(),
            goals: HashMap::new(),
            claims: HashMap::new(),
            steps: HashMap::new(),
            unless: HashMap::new(),
        })
    }

    fn build(mut self, c: &Content) -> Result<Project, String> {
        self.item(c)?;
        self.damages(c)?;
        self.conditions(c)?;
        self.shared_steps(c)?;
        self.threats(c)?;
        self.controls(c)?;
        self.parties_goals_claims(c)?;
        self.decisions(c)?;
        self.assumptions(c)?;
        self.records(c)?;
        Ok(self.project)
    }

    fn run(&mut self, edit: &Edit) -> Result<(), String> {
        let ops = edit
            .to_ops(&self.project, ACTOR, self.now_ms)
            .map_err(|e| format!("{edit:?}: {e}"))?;
        for op in ops {
            self.apply(op)?;
        }
        Ok(())
    }

    fn apply(&mut self, op: Op) -> Result<(), String> {
        let shown = format!("{op:?}");
        self.project
            .apply(op)
            .map(drop)
            .map_err(|e| format!("{shown}: {e}"))
    }

    fn describe(&mut self, target: ElementRef, text: Option<&str>) -> Result<(), String> {
        match text {
            Some(text) => self.run(&Edit::SetDescription {
                target,
                text: text.to_owned(),
            }),
            None => Ok(()),
        }
    }

    fn item_ref(&self, key: &str) -> Result<ItemRef, String> {
        get(&self.items, key)
    }

    fn element_ref(&self, key: &str) -> Result<ElementRef, String> {
        Ok(match self.item_ref(key)? {
            ItemRef::Component(id) => ElementRef::Component(id),
            ItemRef::Interface(id) => ElementRef::Interface(id),
        })
    }

    fn likelihood(&self, key: &str) -> Result<usize, String> {
        at(self.m.feasibility_levels().map(|(_, k, _)| Some(k)), key)
    }

    fn attack_type(&self, key: &str) -> Result<usize, String> {
        let m = &self.m;
        at(m.attack_types().map(|t| m.attack_type_key(t)), key)
    }

    fn attacker_type(&self, key: &str) -> Result<usize, String> {
        let m = &self.m;
        at(m.attacker_types().map(|t| m.attacker_type_key(t)), key)
    }

    /// The item definition: texts, systems, components, interfaces, flows,
    /// boundaries, functions and assets.
    fn item(&mut self, c: &Content) -> Result<(), String> {
        self.describe(ElementRef::ItemDescription, Some(&c.item))?;
        self.describe(ElementRef::ItemScope, Some(&c.scope))?;
        for s in &c.systems {
            let id = ElementId::new_v7();
            let name = s.name.clone();
            self.run(&Edit::AddSystem { id, name })?;
            if s.external {
                self.run(&Edit::SetSystemKind {
                    system: id,
                    external: true,
                })?;
            }
            self.systems.insert(s.key.clone(), id);
        }
        for k in &c.components {
            let id = ComponentId::new_v7();
            self.run(&Edit::AddSystemComponent {
                id,
                name: k.name.clone(),
                system: Some(get(&self.systems, &k.system)?),
            })?;
            self.describe(ElementRef::Component(id), Some(&k.about))?;
            self.components.insert(k.key.clone(), id);
            self.items.insert(k.key.clone(), ItemRef::Component(id));
        }
        let m = Arc::clone(&self.m);
        for i in &c.interfaces {
            let id = InterfaceId::new_v7();
            self.run(&Edit::AddInterface {
                id,
                name: i.name.clone(),
                component: get(&self.components, &i.component)?,
                kind: at(
                    m.interface_kinds().map(|k| m.interface_kind_key(k)),
                    &i.kind,
                )?,
            })?;
            self.describe(ElementRef::Interface(id), i.about.as_deref())?;
            self.items.insert(i.key.clone(), ItemRef::Interface(id));
        }
        for f in &c.flows {
            let ItemRef::Interface(interface) = self.item_ref(&f.via)? else {
                return Err(format!("{} is no interface", f.via));
            };
            let id = DataFlowId::new_v7();
            self.run(&Edit::AddDataFlow {
                id,
                name: f.name.clone(),
                from: get(&self.components, &f.from)?,
                to: get(&self.components, &f.to)?,
                interface: Some(interface),
            })?;
            self.describe(ElementRef::DataFlow(id), f.about.as_deref())?;
        }
        for b in &c.boundaries {
            let components = b
                .members
                .iter()
                .map(|k| get(&self.components, k))
                .collect::<Result<_, _>>()?;
            let id = TrustBoundaryId::new_v7();
            self.run(&Edit::AddTrustBoundaryAround {
                id,
                name: b.name.clone(),
                components,
            })?;
            self.describe(ElementRef::TrustBoundary(id), b.about.as_deref())?;
        }
        for f in &c.functions {
            self.run(&Edit::AddFunction {
                id: ElementId::new_v7(),
                name: f.name.clone(),
                component: Some(get(&self.components, &f.component)?),
            })?;
        }
        for a in &c.assets {
            let id = AssetId::new_v7();
            let properties = a
                .properties
                .iter()
                .map(|p| at(m.properties().map(|q| m.property_key(q)), p))
                .collect::<Result<_, _>>()?;
            self.run(&Edit::AddAssetBound {
                id,
                name: a.name.clone(),
                properties,
                component: get(&self.components, &a.component)?,
            })?;
            self.describe(ElementRef::Asset(id), a.about.as_deref())?;
            self.assets.insert(a.key.clone(), id);
        }
        Ok(())
    }

    fn damages(&mut self, c: &Content) -> Result<(), String> {
        let m = Arc::clone(&self.m);
        for d in &c.damages {
            let id = DamageId::new_v7();
            self.run(&Edit::AddDamage {
                id,
                name: d.name.clone(),
            })?;
            for (category, level) in &d.impacts {
                let cat = m
                    .impact_category(category)
                    .ok_or_else(|| format!("no impact category {category}"))?;
                self.run(&Edit::SetImpact {
                    damage: id,
                    category: at(
                        m.impact_categories().map(|c| m.impact_category_key(c)),
                        category,
                    )?,
                    level: Some(at(m.levels(cat).map(|l| m.level_key(cat, l)), level)?),
                })?;
            }
            self.run(&Edit::SetImpactRationale {
                damage: id,
                text: d.why.clone(),
            })?;
            self.damages.insert(d.key.clone(), id);
        }
        Ok(())
    }

    fn conditions(&mut self, c: &Content) -> Result<(), String> {
        for k in &c.conditions {
            let condition = ConditionId::new_v7();
            self.run(&Edit::AddCondition {
                id: condition,
                name: k.name.clone(),
            })?;
            self.describe(ElementRef::Condition(condition), Some(&k.about))?;
            self.run(&Edit::SetConditionPresent {
                condition,
                present: k.present,
            })?;
            for key in &k.on {
                self.run(&Edit::SetConditionLink {
                    element: self.element_ref(key)?,
                    condition,
                    linked: true,
                })?;
            }
            self.conditions.insert(k.key.clone(), condition);
        }
        Ok(())
    }

    fn shared_steps(&mut self, c: &Content) -> Result<(), String> {
        for s in &c.shared_steps {
            let shared_step = SharedStepId::new_v7();
            self.run(&Edit::AddSharedStep {
                id: shared_step,
                name: s.name.clone(),
            })?;
            self.run(&Edit::SetSharedStepVia {
                shared_step,
                via: Some(self.item_ref(&s.via)?),
            })?;
            self.run(&Edit::SetSharedStepAttackType {
                shared_step,
                attack_type: self.m.attack_type(&s.attack),
            })?;
            if let Some(attacker) = &s.attacker {
                self.run(&Edit::SetSharedStepAttackerType {
                    shared_step,
                    attacker_type: self.m.attacker_type(attacker),
                })?;
            }
            self.run(&Edit::SetSharedStepFeasibility {
                shared_step,
                level: self.m.feasibility_level(&s.likelihood),
            })?;
            self.shared.insert(s.key.clone(), shared_step);
        }
        Ok(())
    }

    fn threats(&mut self, c: &Content) -> Result<(), String> {
        let m = Arc::clone(&self.m);
        for t in &c.threats {
            let id = ThreatId::new_v7();
            self.run(&Edit::AddThreat {
                id,
                name: t.name.clone(),
                asset: get(&self.assets, &t.asset)?,
                category: at(
                    m.threat_categories().map(|c| m.threat_category_key(c)),
                    &t.category,
                )?,
            })?;
            for damage in &t.damages {
                self.run(&Edit::LinkDamage {
                    threat: id,
                    damage: get(&self.damages, damage)?,
                    linked: true,
                })?;
            }
            for text in &t.catalog {
                let scheme = m
                    .catalog_schemes()
                    .position(|s| m.parse_catalog_ref(s, text).is_ok())
                    .ok_or_else(|| format!("no catalog reads {text}"))?;
                self.run(&Edit::AddCatalogRef {
                    threat: id,
                    scheme,
                    text: text.clone(),
                })?;
            }
            self.describe(ElementRef::Threat(id), Some(&t.story))?;
            if let Some((scales, reason)) = &t.scales {
                self.run(&Edit::SetThreatScaling {
                    threat: id,
                    scales: Some(*scales),
                    reason: reason.clone(),
                })?;
            }
            self.threats.insert(t.key.clone(), id);
            self.tree(t, id)?;
        }
        Ok(())
    }

    fn tree(&mut self, t: &Threat, threat: ThreatId) -> Result<(), String> {
        let lines = t
            .tree
            .iter()
            .map(|l| line(l))
            .collect::<Result<Vec<_>, _>>()?;
        let root = lines
            .first()
            .ok_or_else(|| format!("{}: empty tree", t.key))?;
        let id = TreeId::new_v7();
        self.run(&Edit::NewTree {
            id,
            root: root.label.to_owned(),
            threat: Some(threat),
        })?;
        let outline: Vec<String> = lines
            .iter()
            .map(|l| format!("{}{} {}", "  ".repeat(l.depth), l.mark, l.label))
            .collect();
        self.run(&Edit::ReplaceTree {
            tree: id,
            outline: outline.join("\n"),
        })?;
        for l in &lines {
            let Some(step) = &l.step else { continue };
            let node = self.node(id, l.label)?;
            self.steps.insert((t.key.clone(), l.label.to_owned()), node);
            self.step(id, node, step)?;
        }
        self.trees.insert(t.key.clone(), id);
        Ok(())
    }

    fn node(&self, tree: TreeId, label: &str) -> Result<NodeId, String> {
        self.project
            .attack_tree_idx(&tree)
            .and_then(|i| self.project.attack_tree(i))
            .and_then(|t| t.iter().find(|(_, _, n)| n.label() == label))
            .map(|(_, id, _)| id)
            .ok_or_else(|| format!("no step {label}"))
    }

    fn step(&mut self, tree: TreeId, node: NodeId, step: &Step<'_>) -> Result<(), String> {
        let &Step::Own {
            via,
            attack,
            likelihood,
            attacker,
            potential,
            needs,
            unless,
        } = step
        else {
            let Step::Shared(key) = step else {
                unreachable!()
            };
            let shared_step = get(&self.shared, key)?;
            return self.run(&Edit::UseSharedStep {
                tree,
                node,
                shared_step,
            });
        };
        self.run(&Edit::SetStepVia {
            tree,
            node,
            via: Some(self.item_ref(via)?),
        })?;
        self.run(&Edit::SetStepAttackType {
            tree,
            node,
            attack_type: Some(self.attack_type(attack)?),
        })?;
        if let Some(attacker) = attacker {
            self.run(&Edit::SetStepAttackerType {
                tree,
                node,
                attacker_type: Some(self.attacker_type(attacker)?),
            })?;
        }
        match potential {
            Some(levels) => self.potential(tree, node, levels)?,
            None => self.run(&Edit::SetStepFeasibility {
                tree,
                node,
                level: Some(self.likelihood(likelihood)?),
            })?,
        }
        if let Some(key) = needs {
            self.run(&Edit::SetStepConditionLink {
                tree,
                node,
                condition: get(&self.conditions, key)?,
                linked: true,
            })?;
        }
        if let Some(key) = unless {
            self.unless
                .entry(key.to_owned())
                .or_default()
                .push((tree, node));
        }
        Ok(())
    }

    /// Rates every attack potential factor of a step: one level key per
    /// factor, comma separated, in the methodology's order.
    fn potential(&mut self, tree: TreeId, node: NodeId, levels: &str) -> Result<(), String> {
        let m = Arc::clone(&self.m);
        let keys: Vec<&str> = levels.split(',').map(str::trim).collect();
        if keys.len() != m.feasibility_factor_count() {
            return Err(format!("ap={levels}: one level per factor"));
        }
        for (factor, (f, key)) in m.feasibility_factors().zip(keys).enumerate() {
            let level = at(m.factor_levels(f).map(|l| m.factor_level_key(f, l)), key)?;
            self.run(&Edit::SetStepFactor {
                tree,
                node,
                factor,
                level: Some(level),
            })?;
        }
        Ok(())
    }

    fn controls(&mut self, c: &Content) -> Result<(), String> {
        let m = Arc::clone(&self.m);
        for k in &c.controls {
            let id = ControlId::new_v7();
            let targets =
                k.on.iter()
                    .map(|key| self.item_ref(key))
                    .collect::<Result<Vec<_>, _>>()?;
            match (&k.preset, targets.first()) {
                (Some(preset), Some(&target)) => self.run(&Edit::AddPresetSetting {
                    id,
                    kind: at(m.control_kinds().map(|x| m.control_kind_key(x)), preset)?,
                    name: k.name.clone(),
                    target,
                })?,
                (Some(_), None) => return Err(format!("{}: a preset needs a target", k.key)),
                (None, _) => self.run(&Edit::AddControl {
                    id,
                    name: k.name.clone(),
                })?,
            }
            for (attack, level) in &k.rules {
                self.run(&Edit::SetControlRule {
                    control: id,
                    attack_type: self.attack_type(attack)?,
                    level: Some(self.likelihood(level)?),
                })?;
            }
            let fitted = usize::from(k.preset.is_some());
            for &target in targets.iter().skip(fitted) {
                self.run(&Edit::ApplyControl {
                    control: id,
                    target,
                })?;
            }
            for (threat, step, level) in &k.mitigates {
                let node = self
                    .steps
                    .get(&(threat.clone(), step.clone()))
                    .copied()
                    .ok_or_else(|| format!("no step {step} in {threat}"))?;
                self.run(&Edit::SetStepMitigation {
                    tree: get(&self.trees, threat)?,
                    node,
                    control: id,
                    level: Some(self.likelihood(level)?),
                })?;
            }
            let status = match k.status.as_str() {
                "implemented" => ControlStatus::Implemented,
                "planned" => ControlStatus::Planned,
                "off" => ControlStatus::Off,
                other => return Err(format!("{}: no status {other}", k.key)),
            };
            self.run(&Edit::SetControlStatus {
                control: id,
                status,
            })?;
            self.describe(ElementRef::Control(id), Some(&k.about))?;
            self.controls.insert(k.key.clone(), id);
        }
        Ok(())
    }

    fn parties_goals_claims(&mut self, c: &Content) -> Result<(), String> {
        for p in &c.parties {
            let id = PartyId::new_v7();
            let kind = match p.kind.as_str() {
                "us" => PartyKind::Us,
                "customer" => PartyKind::Customer,
                "supplier" => PartyKind::Supplier,
                "other" => PartyKind::Other,
                other => return Err(format!("{}: no party kind {other}", p.key)),
            };
            self.apply(Op::AddParty {
                id,
                name: p.name.as_str().into(),
                kind,
                provenance: Provenance::human(ACTOR, self.now_ms),
            })?;
            self.describe(ElementRef::Party(id), p.about.as_deref())?;
            self.parties.insert(p.key.clone(), id);
        }
        for g in &c.goals {
            let goal = GoalId::new_v7();
            self.run(&Edit::AddGoal {
                id: goal,
                name: g.name.clone(),
            })?;
            for control in &g.controls {
                self.run(&Edit::LinkGoalControl {
                    goal,
                    control: get(&self.controls, control)?,
                    linked: true,
                })?;
            }
            for party in &g.parties {
                self.run(&Edit::LinkGoalParty {
                    goal,
                    party: get(&self.parties, party)?,
                    linked: true,
                })?;
            }
            self.describe(ElementRef::Goal(goal), g.about.as_deref())?;
            self.goals.insert(g.key.clone(), goal);
        }
        for k in &c.claims {
            let claim = ClaimId::new_v7();
            self.run(&Edit::AddClaim {
                id: claim,
                name: k.name.clone(),
            })?;
            self.run(&Edit::LinkClaimParty {
                claim,
                party: get(&self.parties, &k.party)?,
                linked: true,
            })?;
            self.describe(ElementRef::Claim(claim), k.about.as_deref())?;
            self.claims.insert(k.key.clone(), claim);
        }
        Ok(())
    }

    fn decisions(&mut self, c: &Content) -> Result<(), String> {
        for t in &c.threats {
            let threat = get(&self.threats, &t.key)?;
            self.run(&Edit::SetTreatment {
                threat,
                treatment: Some(at(
                    TREATMENTS.iter().map(|x| Some(x.as_str())),
                    &t.decision,
                )?),
            })?;
            for goal in &t.goals {
                let goal = get(&self.goals, goal)?;
                self.run(&Edit::LinkThreatGoal { threat, goal })?;
            }
            if let Some(claim) = &t.claim {
                let claim = Some(get(&self.claims, claim)?);
                self.run(&Edit::SetThreatClaim { threat, claim })?;
            }
        }
        Ok(())
    }

    fn assumptions(&mut self, c: &Content) -> Result<(), String> {
        for a in &c.assumptions {
            let assumption = AssumptionId::new_v7();
            self.run(&Edit::AddAssumption {
                id: assumption,
                name: a.name.clone(),
                holds: true,
            })?;
            self.describe(ElementRef::Assumption(assumption), a.about.as_deref())?;
            if let Some(claim) = &a.claim {
                self.run(&Edit::LinkClaimAssumption {
                    claim: get(&self.claims, claim)?,
                    assumption,
                    linked: true,
                })?;
            }
            for (tree, node) in self.unless.remove(&a.key).unwrap_or_default() {
                self.run(&Edit::SetAssumptionExclude {
                    assumption,
                    target: Selection::TreeNode(tree, node),
                    excluded: true,
                })?;
            }
        }
        match self.unless.keys().next() {
            Some(key) => Err(format!("unless={key}: no such assumption")),
            None => Ok(()),
        }
    }

    /// Misuse cases, requirements with their checks, glossary, documents.
    fn records(&mut self, c: &Content) -> Result<(), String> {
        for u in &c.misuse_cases {
            let id = ElementId::new_v7();
            self.run(&Edit::AddMisuseCase {
                id,
                name: u.name.clone(),
            })?;
            self.run(&Edit::SetMisuseCaseDescription {
                id,
                text: u.story.clone(),
            })?;
            for threat in &u.threats {
                self.run(&Edit::SetMisuseCaseThreatLink {
                    id,
                    threat: get(&self.threats, threat)?,
                    linked: true,
                })?;
            }
        }
        for r in &c.requirements {
            self.requirement(r)?;
        }
        for t in &c.glossary {
            let fields = vec![(ProjectListField::Description, t.meaning.clone())];
            self.list_row(ProjectListKind::Glossary, &t.term, fields)?;
        }
        for d in &c.documents {
            let fields = vec![
                (ProjectListField::DocumentId, d.id.clone()),
                (ProjectListField::Version, d.version.clone()),
            ];
            self.list_row(ProjectListKind::Documents, &d.title, fields)?;
        }
        Ok(())
    }

    fn requirement(&mut self, r: &Requirement) -> Result<(), String> {
        let (requirement, check) = (ElementId::new_v7(), ElementId::new_v7());
        for (kind, id, name) in [
            (ElementKind::Requirement, requirement, &r.name),
            (ElementKind::Verification, check, &r.check),
        ] {
            let name = name.clone();
            self.run(&Edit::AddRequirementRecord { kind, id, name })?;
        }
        let mut links = vec![
            (
                ElementKind::Requirement,
                requirement,
                LinkTarget::Goal(get(&self.goals, &r.goal)?),
            ),
            (
                ElementKind::Verification,
                check,
                LinkTarget::Requirement(requirement),
            ),
        ];
        for component in &r.on {
            let target = LinkTarget::Component(get(&self.components, component)?);
            links.push((ElementKind::Requirement, requirement, target));
        }
        for control in &r.controls {
            let target = LinkTarget::Control(get(&self.controls, control)?);
            links.push((ElementKind::Requirement, requirement, target));
        }
        for (kind, id, target) in links {
            self.run(&Edit::SetRequirementRecordLink {
                kind,
                id,
                target,
                linked: true,
            })?;
        }
        for (field, value) in [
            (VerificationField::Method, &r.method),
            (VerificationField::Result, &r.result),
        ] {
            self.run(&Edit::SetVerificationField {
                id: check,
                field,
                value: value.clone(),
            })?;
        }
        Ok(())
    }

    fn list_row(
        &mut self,
        list: ProjectListKind,
        name: &str,
        fields: Vec<(ProjectListField, String)>,
    ) -> Result<(), String> {
        let id = ElementId::new_v7();
        self.run(&Edit::AddProjectListRow {
            list,
            id,
            name: name.to_owned(),
        })?;
        for (field, text) in fields {
            self.run(&Edit::SetProjectListField {
                list,
                id,
                field,
                text,
            })?;
        }
        Ok(())
    }
}
