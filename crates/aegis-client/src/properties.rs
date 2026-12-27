//! What a user can change about one element, independent of the toolkit.
//!
//! [`properties`] lists the values of the selected element with the edit
//! behind each choice, and [`commands`] lists what can be done to it as a
//! whole. The inspector draws both. Links to other elements are not here:
//! they are relations ([`crate::relations`]).

use aegis_canvas::Tone;
use aegis_model::{
    ComponentId, ControlStatus, DamageId, ElementId, ElementRef, FactorLevel, FeasibilityFactor,
    FeasibilityLevel, GateKind, InterfaceId, LinkTarget, Methodology, Node, NodeId, Project,
    SharedStepId, StepMitigation, StepTarget, ThreatId, TreeId,
};

use crate::commands::{Edit, TREATMENTS, step_op_target};
use crate::i18n::Catalog;
use crate::inspector::{feasibility_text, feasibility_tone};
use crate::pages::{self, Vocabulary};
use crate::systems::{free_system_name, is_external, system_choices};
use crate::table::selection_element_ref;
use crate::view::Selection;

/// One value that can be changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Property {
    /// Stable and unique within one element; for element IDs and tests.
    pub key: String,
    /// What the value is.
    pub label: String,
    /// The value and how it changes.
    pub value: Value,
}

/// A value and the edits that change it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    /// One of a list.
    Choice(Vec<Item>),
    /// Any of a list. Choosing one that is on switches it off.
    Toggles(Vec<Item>),
    /// Words the user types, see [`text_edit`].
    Text {
        /// The words now.
        text: String,
        /// Which words they are.
        field: TextField,
        /// Whether they can have several lines.
        long: bool,
    },
    /// Entries that can be removed, and one that can be added by typing.
    List {
        /// Each entry with the edit that removes it.
        items: Vec<(String, Edit)>,
        /// What typing adds.
        add: TextField,
    },
}

/// One entry of a [`Value::Choice`] or [`Value::Toggles`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    /// The words.
    pub label: String,
    /// Whether it is chosen now.
    pub on: bool,
    /// Color bucket of a rating.
    pub tone: Option<Tone>,
    /// What choosing it does.
    pub edit: Edit,
}

/// The words a [`Value::Text`] or [`Value::List`] holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextField {
    /// The name of the element.
    Name,
    /// Its description.
    Description,
    /// Why the impact is rated as it is.
    ImpactRationale,
    /// Why the direct feasibility is rated as it is.
    FeasibilityRationale,
    /// Why the threat leads to this damage scenario.
    DamageRationale(DamageId),
    /// Why one success works on many products, or not.
    ScalingReason,
    /// A reference into the catalog scheme at this position.
    CatalogRef(usize),
    /// The description in a Japanese report.
    Japanese,
}

/// Something that can be done to the whole element.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command {
    /// Fluent key of the words, also the stable ID.
    pub key: &'static str,
    /// What it does.
    pub edit: Edit,
    /// What to select afterwards; `None` keeps the selection.
    pub then: Option<Selection>,
    /// Whether it takes something away.
    pub removes: bool,
}

pub(crate) fn command(key: &'static str, edit: Edit, then: Option<Selection>) -> Command {
    Command {
        key,
        edit,
        then,
        removes: false,
    }
}

fn remove(edit: Edit) -> Command {
    Command {
        key: "property-remove",
        edit,
        then: None,
        removes: true,
    }
}

/// Builds the list for one element.
struct Builder<'a> {
    m: &'a Methodology,
    catalog: &'a Catalog,
    lang: &'static str,
    vocab: Vocabulary,
    out: Vec<Property>,
}

impl Builder<'_> {
    fn push(&mut self, key: impl Into<String>, label: impl Into<String>, value: Value) {
        self.out.push(Property {
            key: key.into(),
            label: label.into(),
            value,
        });
    }

    fn text(&mut self, label: &str, text: &str, field: TextField, long: bool) {
        let key = match field {
            TextField::DamageRationale(id) => format!("{label}-{id}"),
            _ => label.to_owned(),
        };
        let label = self.catalog.tr(label);
        self.push(
            key,
            label,
            Value::Text {
                text: text.to_owned(),
                field,
                long,
            },
        );
    }

    fn name(&mut self, text: &str) {
        self.text("property-name", text, TextField::Name, false);
    }

    /// A choice between `labels`, by position, with "not set" first when the
    /// value can be taken away.
    fn choice(
        &mut self,
        key: &str,
        label: String,
        labels: &[String],
        current: Option<usize>,
        clear: bool,
        edit: impl Fn(Option<usize>) -> Edit,
    ) {
        let none = clear.then(|| Item {
            label: self.catalog.tr("property-unset"),
            on: current.is_none(),
            tone: None,
            edit: edit(None),
        });
        let options = none
            .into_iter()
            .chain(labels.iter().enumerate().map(|(i, l)| Item {
                label: l.clone(),
                on: current == Some(i),
                tone: None,
                edit: edit(Some(i)),
            }))
            .collect();
        self.push(key, label, Value::Choice(options));
    }

    fn switch(&mut self, key: &str, label: &str, on: bool, edit: impl Fn(bool) -> Edit) {
        let options = [(true, "yes"), (false, "no")]
            .map(|(value, word)| Item {
                label: self.catalog.tr(word),
                on: value == on,
                tone: None,
                edit: edit(value),
            })
            .to_vec();
        let label = self.catalog.tr(label);
        self.push(key, label, Value::Choice(options));
    }

    /// The feasibility levels with their colors.
    fn levels(
        &mut self,
        key: impl Into<String>,
        label: String,
        current: Option<FeasibilityLevel>,
        edit: impl Fn(Option<(usize, FeasibilityLevel)>) -> Edit,
    ) {
        let mut options = vec![Item {
            label: self.catalog.tr("property-unset"),
            on: current.is_none(),
            tone: None,
            edit: edit(None),
        }];
        for (i, (level, _, _)) in self.m.feasibility_levels().enumerate() {
            options.push(Item {
                label: feasibility_text(self.m, self.lang, level),
                on: current == Some(level),
                tone: Some(feasibility_tone(self.m, level)),
                edit: edit(Some((i, level))),
            });
        }
        self.push(key, label, Value::Choice(options));
    }

    /// What a step and a shared step have in common.
    fn step(&mut self, step: &StepValues, edits: &StepEdits<'_>) {
        // A pack with attack potential rates the factors and works the level
        // out; the level itself is then offered only where one was set.
        if !self.m.has_attack_potential() || step.level.is_some() {
            let label = self.catalog.tr("feasibility");
            self.levels("feasibility", label, step.level, &edits.level);
        }
        if self.m.has_attack_potential() {
            for (i, factor) in self.m.feasibility_factors().enumerate() {
                let levels: Vec<FactorLevel> = self.m.factor_levels(factor).collect();
                let labels: Vec<String> = levels
                    .iter()
                    .map(|&l| {
                        let name = self
                            .m
                            .factor_level_label_for_lang(factor, l, self.lang)
                            .unwrap_or("?");
                        let points = self.m.factor_level_points(factor, l).unwrap_or(0);
                        format!("{name} ({points})")
                    })
                    .collect();
                let current = step.factors[i].and_then(|l| levels.iter().position(|x| *x == l));
                let label = self
                    .m
                    .feasibility_factor_label_for_lang(factor, self.lang)
                    .unwrap_or("?")
                    .to_owned();
                self.choice(
                    &format!("factor-{i}"),
                    label,
                    &labels,
                    current,
                    true,
                    |pick| (edits.factor)(i, factor, pick.map(|p| (p, levels[p]))),
                );
            }
        }
        let attacks = self.vocab.attack_types.clone();
        if !attacks.is_empty() {
            let label = self.catalog.tr("attack-type");
            self.choice(
                "attack-type",
                label,
                &attacks,
                step.attack,
                true,
                &edits.attack,
            );
        }
        let attackers: Vec<String> = self
            .m
            .attacker_types()
            .map(|t| {
                self.m
                    .attacker_type_label_for_lang(t, self.lang)
                    .unwrap_or("?")
                    .to_owned()
            })
            .collect();
        if !attackers.is_empty() {
            let label = self.catalog.tr("attacker-type");
            self.choice(
                "attacker-type",
                label,
                &attackers,
                step.attacker,
                true,
                &edits.attacker,
            );
        }
    }
}

/// The ratings of a step, by position in the methodology where that is what
/// the edits take.
struct StepValues {
    level: Option<FeasibilityLevel>,
    factors: Vec<Option<FactorLevel>>,
    attack: Option<usize>,
    attacker: Option<usize>,
}

/// The edit that changes a step's direct level, by position in the pack.
type LevelEdit<'a> = Box<dyn Fn(Option<(usize, FeasibilityLevel)>) -> Edit + 'a>;
/// The edit that changes one feasibility factor, by factor and level position.
type FactorEdit<'a> =
    Box<dyn Fn(usize, FeasibilityFactor, Option<(usize, FactorLevel)>) -> Edit + 'a>;

/// How each rating of a step changes.
struct StepEdits<'a> {
    level: LevelEdit<'a>,
    factor: FactorEdit<'a>,
    attack: Box<dyn Fn(Option<usize>) -> Edit + 'a>,
    attacker: Box<dyn Fn(Option<usize>) -> Edit + 'a>,
}

/// What can be changed about `sel`, in the order to show it. Empty when the
/// element is gone or nothing about it can be changed.
/// Time O(vocabulary + links of the element).
#[must_use]
pub fn properties(project: &Project, sel: Selection, catalog: &Catalog) -> Vec<Property> {
    let m = project.methodology();
    let lang = catalog.language().code();
    let mut b = Builder {
        m,
        catalog,
        lang,
        vocab: pages::vocabulary_for_lang(m, lang),
        out: Vec::new(),
    };
    if fill(&mut b, project, sel).is_none() {
        return Vec::new();
    }
    if let Some(target) = described(sel) {
        let text = project.description(target).unwrap_or_default();
        b.text("description", text, TextField::Description, true);
        // Japanese is the only second language a report is written in.
        let japanese = project.description_translation(target, "ja");
        if !text.is_empty() && (lang == "ja" || japanese.is_some()) {
            let japanese = japanese.unwrap_or_default();
            b.text("property-japanese", japanese, TextField::Japanese, true);
        }
    }
    b.out
}

/// The element reference of `sel`, when the selection has one.
#[must_use]
pub fn element_of(sel: Selection) -> Option<ElementRef> {
    selection_element_ref(sel)
}

/// The element whose description the inspector edits. Steps and conditions
/// have none of their own.
fn described(sel: Selection) -> Option<ElementRef> {
    match sel {
        Selection::TreeNode(..)
        | Selection::Condition(_)
        | Selection::MisuseCase(_)
        | Selection::System(_) => None,
        _ => selection_element_ref(sel),
    }
}

#[allow(clippy::too_many_lines)]
fn fill(b: &mut Builder<'_>, p: &Project, sel: Selection) -> Option<()> {
    let m = b.m;
    let tr = |key: &str| b.catalog.tr(key);
    match sel {
        Selection::Component(id) => {
            let idx = p.component_idx(&id)?;
            let c = p.component(idx)?;
            b.name(c.name());
            // A component cannot sit inside itself.
            let inside = |mut at: aegis_model::ComponentIdx| loop {
                if at == idx {
                    return true;
                }
                match p.component(at).and_then(aegis_model::Component::parent) {
                    Some(up) => at = up,
                    None => return false,
                }
            };
            let hosts: Vec<(ComponentId, String)> = p
                .components()
                .filter(|(i, _, _)| !inside(*i))
                .map(|(i, host, c)| {
                    let visual = p.component_visual_id(i).unwrap_or_default();
                    (host, format!("{visual} · {}", c.name()))
                })
                .collect();
            if !hosts.is_empty() {
                let parent = c.parent().and_then(|i| p.component_id(i));
                let labels: Vec<String> = hosts.iter().map(|(_, n)| n.clone()).collect();
                let current = hosts.iter().position(|(h, _)| Some(*h) == parent);
                let label = tr("property-part-of");
                b.choice("parent", label, &labels, current, true, |pick| {
                    Edit::SetComponentParent {
                        component: id,
                        parent: pick.map(|i| hosts[i].0),
                    }
                });
            }
            // A component inside another one follows it.
            let systems = system_choices(p);
            if c.parent().is_none() && !systems.is_empty() {
                let labels: Vec<String> = systems.iter().map(|s| s.name.clone()).collect();
                let current = systems.iter().position(|s| Some(s.id) == c.system());
                let label = tr("system");
                b.choice("system", label, &labels, current, true, |pick| {
                    Edit::MoveToSystem {
                        components: vec![id],
                        system: pick.map(|i| systems[i].id),
                    }
                });
            }
        }
        Selection::Interface(id) => {
            let i = p.interface(p.interface_idx(&id)?)?;
            let current = m.interface_kinds().position(|k| k == i.kind());
            let label = tr("kind");
            b.name(i.name());
            let kinds = b.vocab.interface_kinds.clone();
            b.choice("kind", label, &kinds, current, false, |pick| {
                Edit::SetInterfaceKind {
                    interface: id,
                    kind: pick.unwrap_or_default(),
                }
            });
        }
        Selection::DataFlow(id) => b.name(p.data_flow(p.data_flow_idx(&id)?)?.name()),
        Selection::TrustBoundary(id) => {
            b.name(p.trust_boundary(p.trust_boundary_idx(&id)?)?.name());
        }
        Selection::Asset(id) => {
            let a = p.asset(p.asset_idx(&id)?)?;
            let label = tr("properties");
            b.name(a.name());
            let options = m
                .properties()
                .zip(&b.vocab.properties)
                .enumerate()
                .map(|(i, (property, label))| {
                    let on = a.properties().contains(property);
                    Item {
                        label: label.clone(),
                        on,
                        tone: None,
                        edit: Edit::SetAssetProperty {
                            asset: id,
                            property: i,
                            on: !on,
                        },
                    }
                })
                .collect();
            b.push("properties", label, Value::Toggles(options));
        }
        Selection::Damage(id) => {
            let d = p.damage_scenario(p.damage_scenario_idx(&id)?)?;
            b.name(d.name());
            let categories = b.vocab.impact_categories.clone();
            for (i, (cat, view)) in m.impact_categories().zip(categories).enumerate() {
                let current = d
                    .impact(cat)
                    .and_then(|l| m.levels(cat).position(|x| x == l));
                b.choice(
                    &format!("impact-{i}"),
                    view.label,
                    &view.levels,
                    current,
                    true,
                    |level| Edit::SetImpact {
                        damage: id,
                        category: i,
                        level,
                    },
                );
            }
            let text = d.impact_rationale();
            b.text("rationale", text, TextField::ImpactRationale, true);
            used_by(b, p, LinkTarget::Damage(id));
        }
        Selection::Threat(id) => threat(b, p, id)?,
        Selection::Tree(id) => {
            let tree = p.attack_tree(p.attack_tree_idx(&id)?)?;
            b.name(tree.get(tree.root())?.label());
            gate(b, id, tree.id_of(tree.root())?, tree.get(tree.root())?);
        }
        Selection::TreeNode(tree, node) => tree_node(b, p, tree, node)?,
        Selection::SharedStep(id) => shared_step(b, p, id)?,
        Selection::Control(id) => {
            let c = p.security_control(p.security_control_idx(&id)?)?;
            let status = tr("property-status");
            let words = [
                "workbench-what-if-implemented",
                "workbench-what-if-planned",
                "workbench-what-if-off",
            ]
            .map(tr);
            let order = [
                ControlStatus::Implemented,
                ControlStatus::Planned,
                ControlStatus::Off,
            ];
            b.name(c.name());
            let current = order.iter().position(|s| *s == c.status());
            b.choice("status", status, &words, current, false, |pick| {
                Edit::SetControlStatus {
                    control: id,
                    status: order[pick.unwrap_or_default()],
                }
            });
            let attacks = b.vocab.attack_types.clone();
            let rule = |i: usize, level: Option<usize>| Edit::SetControlRule {
                control: id,
                attack_type: i,
                level,
            };
            let (top, mut free) = (no_limit(m), Vec::new());
            for (i, attack) in m.attack_types().enumerate() {
                match c.rules().iter().find(|r| r.attack_type() == attack) {
                    Some(r) => b.levels(
                        format!("rule-{i}"),
                        b.catalog
                            .tr_with("property-limits", &[("attack", &attacks[i])]),
                        Some(r.ceiling()),
                        |pick| rule(i, pick.map(|(level, _)| level)),
                    ),
                    None => free.push(Item {
                        label: attacks[i].clone(),
                        on: false,
                        tone: None,
                        edit: rule(i, top),
                    }),
                }
            }
            if !free.is_empty() {
                let label = b.catalog.tr("property-limit-add");
                b.push("rule-add", label, Value::Choice(free));
            }
            used_by(b, p, LinkTarget::Control(id));
        }
        Selection::Goal(id) => {
            b.name(p.cybersecurity_goal(p.cybersecurity_goal_idx(&id)?)?.name());
            used_by(b, p, LinkTarget::Goal(id));
        }
        Selection::Claim(id) => {
            b.name(
                p.cybersecurity_claim(p.cybersecurity_claim_idx(&id)?)?
                    .name(),
            );
            used_by(b, p, LinkTarget::Claim(id));
        }
        Selection::Party(id) => {
            let x = p.party(p.party_idx(&id)?)?;
            b.name(x.name());
            let words =
                aegis_model::PartyKind::ALL.map(|k| b.catalog.tr(&format!("party-{}", k.as_str())));
            let current = aegis_model::PartyKind::ALL
                .iter()
                .position(|k| *k == x.kind());
            let role = b.catalog.tr("party-role");
            b.choice("role", role, &words, current, false, |pick| {
                Edit::SetPartyKind {
                    party: id,
                    kind: aegis_model::PartyKind::ALL[pick.unwrap_or_default()],
                }
            });
        }
        Selection::Condition(id) => {
            let c = p.condition(p.condition_idx(&id)?)?;
            b.name(c.name());
            b.switch("present", "condition-present", c.present(), |present| {
                Edit::SetConditionPresent {
                    condition: id,
                    present,
                }
            });
        }
        Selection::Assumption(id) => {
            let a = p.assumption(p.assumption_idx(&id)?)?;
            b.name(a.name());
            b.switch("holds", "assumption-holds", a.holds(), |holds| {
                Edit::SetAssumptionHolds {
                    assumption: id,
                    holds,
                }
            });
        }
        Selection::MisuseCase(id) => {
            let e = p
                .element(id)
                .filter(|e| e.kind() == aegis_model::ElementKind::MisuseCase)?;
            b.name(e.name());
            let text = match e.attribute("description") {
                Some(aegis_model::AttrValue::Text(s)) => s.to_string(),
                _ => String::new(),
            };
            b.text("description", &text, TextField::Description, true);
        }
        Selection::System(id) => {
            let e = p
                .element(id)
                .filter(|e| e.kind() == aegis_model::ElementKind::System)?;
            b.name(e.name());
            let words = ["system-internal", "system-external"].map(tr);
            let current = Some(usize::from(is_external(p, id)));
            let label = tr("property-system-kind");
            b.choice("system-kind", label, &words, current, false, |pick| {
                Edit::SetSystemKind {
                    system: id,
                    external: pick == Some(1),
                }
            });
        }
    }
    Some(())
}

/// The systems that use a damage scenario, control, goal or claim of the
/// project, each one to switch on or off.
fn used_by(b: &mut Builder<'_>, p: &Project, target: LinkTarget) {
    let items: Vec<Item> = system_choices(p)
        .into_iter()
        .map(|s| {
            let on = p.element(s.id).is_some_and(|e| e.links().contains(&target));
            let system = s.id;
            Item {
                label: s.name,
                on,
                tone: None,
                edit: if on {
                    Edit::UnlinkFromSystem { system, target }
                } else {
                    Edit::LinkToSystem { system, target }
                },
            }
        })
        .collect();
    if !items.is_empty() {
        let label = b.catalog.tr("property-used-by-systems");
        b.push("systems", label, Value::Toggles(items));
    }
}

fn threat(b: &mut Builder<'_>, p: &Project, id: ThreatId) -> Option<()> {
    let m = b.m;
    let t = p.threat_scenario(p.threat_scenario_idx(&id)?)?;
    b.name(t.name());
    let label = b.catalog.tr("category");
    let words = b.vocab.threat_categories.clone();
    let current = m.threat_categories().position(|c| c == t.category());
    b.choice("category", label, &words, current, false, |pick| {
        Edit::SetThreatCategory {
            threat: id,
            category: pick.unwrap_or_default(),
        }
    });
    // With a tree the level comes from the tree.
    if t.attack_tree().is_none() {
        let label = b.catalog.tr("feasibility");
        b.levels("feasibility", label, t.direct_feasibility(), |pick| {
            Edit::SetThreatFeasibility {
                threat: id,
                level: pick.map(|(i, _)| i),
            }
        });
    }
    let text = t.feasibility_rationale();
    b.text(
        "feasibility-rationale",
        text,
        TextField::FeasibilityRationale,
        true,
    );
    for &damage in t.damages() {
        let (Some(d), Some(damage_id)) = (p.damage_scenario(damage), p.damage_scenario_id(damage))
        else {
            continue;
        };
        let field = TextField::DamageRationale(damage_id);
        b.text("property-leads-to", t.damage_rationale(damage), field, true);
        if let Some(last) = b.out.last_mut() {
            last.label = b
                .catalog
                .tr_with("property-leads-to", &[("name", d.name())]);
        }
    }
    let label = b.catalog.tr("treatment");
    let words = b.vocab.treatments.clone();
    let current = t
        .treatment()
        .and_then(|x| TREATMENTS.iter().position(|y| *y == x));
    b.choice("treatment", label, &words, current, true, |treatment| {
        Edit::SetTreatment {
            threat: id,
            treatment,
        }
    });
    let label = b.catalog.tr("scales");
    let words = ["yes", "no"].map(|k| b.catalog.tr(k));
    let current = t.scales().map(|yes| usize::from(!yes));
    b.choice("scales", label, &words, current, true, |pick| {
        Edit::SetThreatScaling {
            threat: id,
            scales: pick.map(|i| i == 0),
            reason: t.scaling_reason().to_owned(),
        }
    });
    if t.scales().is_some() {
        let text = t.scaling_reason();
        b.text(
            "property-scaling-reason",
            text,
            TextField::ScalingReason,
            true,
        );
    }
    for (i, scheme) in m.catalog_schemes().enumerate() {
        let items = t
            .catalog_refs()
            .iter()
            .enumerate()
            .filter(|(_, r)| r.scheme() == scheme)
            .map(|(index, r)| {
                let edit = Edit::RemoveCatalogRef { threat: id, index };
                (m.display_catalog_ref(r).to_string(), edit)
            })
            .collect();
        let label = b.vocab.catalog_schemes[i].clone();
        let add = TextField::CatalogRef(i);
        b.push(format!("catalog-{i}"), label, Value::List { items, add });
    }
    Some(())
}

/// The kind of a gate. A step has none; it becomes a gate by a command.
fn gate(b: &mut Builder<'_>, tree: TreeId, node: NodeId, at: &Node) {
    let Some(kind) = at.gate_kind() else {
        return;
    };
    let order = [GateKind::Or, GateKind::And, GateKind::SeqAnd];
    let words = ["gate-or", "gate-and", "gate-seq"].map(|k| b.catalog.tr(k));
    let current = order.iter().position(|k| *k == kind);
    let label = b.catalog.tr("property-gate");
    b.choice("gate", label, &words, current, false, |pick| {
        Edit::SetTreeNodeGate {
            tree,
            node,
            gate: order[pick.unwrap_or_default()],
        }
    });
}

fn tree_node(b: &mut Builder<'_>, p: &Project, tree: TreeId, node: NodeId) -> Option<()> {
    let m = b.m;
    let t = p.attack_tree_idx(&tree)?;
    let n = p.attack_tree(t)?.idx_of(&node)?;
    let at = p.attack_tree(t)?.get(n)?;
    // A node that stands for a fragment is changed in the fragment.
    if p.step_fragment(t, n).is_some() {
        return Some(());
    }
    b.name(at.label());
    if at.gate_kind().is_some() {
        gate(b, tree, node, at);
        return Some(());
    }
    let values = StepValues {
        level: p.step_feasibility(t, n),
        factors: m
            .feasibility_factors()
            .map(|f| p.step_factor(t, n, f))
            .collect(),
        attack: p
            .step_attack_type(t, n)
            .and_then(|a| m.attack_types().position(|x| x == a)),
        attacker: p
            .step_attacker_type(t, n)
            .and_then(|a| m.attacker_types().position(|x| x == a)),
    };
    b.step(
        &values,
        &StepEdits {
            level: Box::new(move |pick| Edit::SetStepFeasibility {
                tree,
                node,
                level: pick.map(|(i, _)| i),
            }),
            factor: Box::new(move |factor, _, pick| Edit::SetStepFactor {
                tree,
                node,
                factor,
                level: pick.map(|(i, _)| i),
            }),
            attack: Box::new(move |attack_type| Edit::SetStepAttackType {
                tree,
                node,
                attack_type,
            }),
            attacker: Box::new(move |attacker_type| Edit::SetStepAttackerType {
                tree,
                node,
                attacker_type,
            }),
        },
    );
    let steps: Vec<(SharedStepId, String)> = p
        .shared_steps()
        .map(|(i, id, s)| {
            let visual = p.shared_step_visual_id(i).unwrap_or_default();
            (id, format!("{visual} · {}", s.name()))
        })
        .collect();
    if !steps.is_empty() {
        let used = p.step_shared_id(t, n);
        let labels: Vec<String> = steps.iter().map(|(_, l)| l.clone()).collect();
        let current = steps.iter().position(|(id, _)| Some(*id) == used);
        let label = b.catalog.tr("shared-step");
        b.choice(
            "shared-step",
            label,
            &labels,
            current,
            true,
            |pick| match pick {
                Some(i) => Edit::UseSharedStep {
                    tree,
                    node,
                    shared_step: steps[i].0,
                },
                None => Edit::UnuseSharedStep { tree, node },
            },
        );
    }
    step_limits(b, p, tree, node, p.step_mitigations(t, n));
    Some(())
}

/// The level a new limit starts at: the top, where it changes nothing. How much
/// the control helps is the analyst's call.
fn no_limit(m: &Methodology) -> Option<usize> {
    m.feasibility_levels().count().checked_sub(1)
}

/// The controls that hold down this one step, each with its limit, and the
/// ones that could.
fn step_limits(
    b: &mut Builder<'_>,
    p: &Project,
    tree: TreeId,
    node: NodeId,
    attached: &[StepMitigation],
) {
    let limit = |control, level| Edit::SetStepMitigation {
        tree,
        node,
        control,
        level,
    };
    let top = no_limit(b.m);
    let mut free = Vec::new();
    for (i, id, c) in p.security_controls() {
        let visual = p.security_control_visual_id(i).unwrap_or_default();
        let name = format!("{visual} · {}", c.name());
        match attached.iter().find(|m| m.control() == i) {
            Some(m) => b.levels(
                format!("limit-{id}"),
                b.catalog
                    .tr_with("property-step-limit", &[("control", &name)]),
                Some(m.feasibility()),
                |pick| limit(id, pick.map(|(level, _)| level)),
            ),
            None => free.push(Item {
                label: name,
                on: false,
                tone: None,
                edit: limit(id, top),
            }),
        }
    }
    if !free.is_empty() {
        let label = b.catalog.tr("property-step-limit-add");
        b.push("limit-add", label, Value::Choice(free));
    }
}

fn shared_step(b: &mut Builder<'_>, p: &Project, id: SharedStepId) -> Option<()> {
    let m = b.m;
    let s = p.shared_step(p.shared_step_idx(&id)?)?;
    b.name(s.name());
    let values = StepValues {
        level: s.feasibility(),
        factors: m.feasibility_factors().map(|f| s.factor(f)).collect(),
        attack: s
            .attack_type()
            .and_then(|a| m.attack_types().position(|x| x == a)),
        attacker: s
            .attacker_type()
            .and_then(|a| m.attacker_types().position(|x| x == a)),
    };
    b.step(
        &values,
        &StepEdits {
            level: Box::new(move |pick| Edit::SetSharedStepFeasibility {
                shared_step: id,
                level: pick.map(|(_, l)| l),
            }),
            factor: Box::new(move |_, factor, pick| Edit::SetSharedStepFactor {
                shared_step: id,
                factor,
                level: pick.map(|(_, l)| l),
            }),
            attack: Box::new(move |pick| Edit::SetSharedStepAttackType {
                shared_step: id,
                attack_type: pick.and_then(|i| m.attack_types().nth(i)),
            }),
            attacker: Box::new(move |pick| Edit::SetSharedStepAttackerType {
                shared_step: id,
                attacker_type: pick.and_then(|i| m.attacker_types().nth(i)),
            }),
        },
    );
    Some(())
}

/// The edit that stores `text` in `field` of `sel`; `None` when the element
/// is gone or has no such field.
#[must_use]
pub fn text_edit(p: &Project, sel: Selection, field: TextField, text: &str) -> Option<Edit> {
    let name = text.trim().to_owned();
    let text = text.to_owned();
    Some(match (field, sel) {
        (TextField::Name, _) => return rename(p, sel, name),
        (TextField::Description, Selection::MisuseCase(id)) => {
            Edit::SetMisuseCaseDescription { id, text }
        }
        (TextField::Description, _) => Edit::SetDescription {
            target: described(sel)?,
            text,
        },
        (TextField::Japanese, _) => Edit::SetDescriptionTranslation {
            target: described(sel)?,
            lang: "ja".to_owned(),
            text,
        },
        (TextField::ImpactRationale, Selection::Damage(damage)) => {
            Edit::SetImpactRationale { damage, text }
        }
        (TextField::FeasibilityRationale, Selection::Threat(threat)) => {
            Edit::SetFeasibilityRationale { threat, text }
        }
        (TextField::DamageRationale(damage), Selection::Threat(threat)) => {
            Edit::SetDamageLinkRationale {
                threat,
                damage,
                text,
            }
        }
        (TextField::ScalingReason, Selection::Threat(threat)) => Edit::SetThreatScaling {
            threat,
            scales: p
                .threat_scenario_idx(&threat)
                .and_then(|i| p.threat_scenario(i))?
                .scales(),
            reason: text,
        },
        (TextField::CatalogRef(scheme), Selection::Threat(threat)) => Edit::AddCatalogRef {
            threat,
            scheme,
            text,
        },
        _ => return None,
    })
}

fn rename(p: &Project, sel: Selection, name: String) -> Option<Edit> {
    Some(match sel {
        Selection::Component(component) => Edit::RenameComponent { component, name },
        Selection::Interface(interface) => Edit::RenameInterface { interface, name },
        Selection::DataFlow(data_flow) => Edit::RenameDataFlow { data_flow, name },
        Selection::TrustBoundary(boundary) => Edit::RenameTrustBoundary { boundary, name },
        Selection::Asset(asset) => Edit::RenameAsset { asset, name },
        Selection::Damage(damage) => Edit::RenameDamage { damage, name },
        Selection::Threat(threat) => Edit::RenameThreat { threat, name },
        Selection::Tree(tree) => Edit::RenameTreeNode {
            tree,
            node: {
                let t = p.attack_tree(p.attack_tree_idx(&tree)?)?;
                t.id_of(t.root())?
            },
            label: name,
        },
        Selection::TreeNode(tree, node) => match step_op_target(p, tree, node) {
            // The name of a shared step belongs to the shared step.
            StepTarget::Shared(shared_step) => Edit::RenameSharedStep { shared_step, name },
            _ => Edit::RenameTreeNode {
                tree,
                node,
                label: name,
            },
        },
        Selection::SharedStep(shared_step) => Edit::RenameSharedStep { shared_step, name },
        Selection::Control(control) => Edit::RenameControl { control, name },
        Selection::Goal(goal) => Edit::RenameGoal { goal, name },
        Selection::Claim(claim) => Edit::RenameClaim { claim, name },
        Selection::Condition(condition) => Edit::RenameCondition { condition, name },
        Selection::Assumption(assumption) => Edit::RenameAssumption { assumption, name },
        Selection::MisuseCase(id) => Edit::RenameMisuseCase { id, name },
        Selection::System(system) => Edit::RenameSystem { system, name },
        Selection::Party(party) => Edit::RenameParty { party, name },
    })
}

/// Adds a system by hand; its name is free in the project.
#[must_use]
pub fn new_system(p: &Project, catalog: &Catalog) -> Command {
    let id = ElementId::new_v7();
    let kind = catalog.tr("system");
    let name = catalog.tr_with("grid-new-row", &[("kind", &kind)]);
    let edit = Edit::AddSystem {
        id,
        name: free_system_name(p, &name),
    };
    command("cmd-new-system", edit, Some(Selection::System(id)))
}

/// Adds a component to `system`, or to none.
#[must_use]
pub fn new_component(system: Option<ElementId>, catalog: &Catalog) -> Command {
    let id = ComponentId::new_v7();
    let edit = Edit::AddSystemComponent {
        id,
        name: catalog.tr("item-new-component"),
        system,
    };
    command(
        "property-add-component",
        edit,
        Some(Selection::Component(id)),
    )
}

/// What can be done to the whole element `sel`, removing it last.
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn commands(p: &Project, sel: Selection, catalog: &Catalog) -> Vec<Command> {
    let suffix = || catalog.tr("property-copy-suffix");
    macro_rules! copy {
        ($edit:ident, $sel:ident, $ty:ty, $source:expr) => {{
            let id = <$ty>::new_v7();
            command(
                "property-duplicate",
                Edit::$edit {
                    id,
                    source: $source,
                    suffix: suffix(),
                },
                Some(Selection::$sel(id)),
            )
        }};
    }
    match sel {
        Selection::Component(id) => {
            let interface = InterfaceId::new_v7();
            let add = Edit::AddInterface {
                id: interface,
                name: catalog.tr("property-new-interface"),
                component: id,
                kind: 0,
            };
            vec![
                command(
                    "property-add-interface",
                    add,
                    Some(Selection::Interface(interface)),
                ),
                copy!(DuplicateComponent, Component, ComponentId, id),
                remove(Edit::RemoveComponent { component: id }),
            ]
        }
        Selection::Interface(id) => vec![
            copy!(DuplicateInterface, Interface, InterfaceId, id),
            remove(Edit::RemoveInterface { interface: id }),
        ],
        Selection::DataFlow(id) => vec![
            copy!(DuplicateDataFlow, DataFlow, aegis_model::DataFlowId, id),
            remove(Edit::RemoveDataFlow { data_flow: id }),
        ],
        Selection::TrustBoundary(id) => vec![
            copy!(
                DuplicateTrustBoundary,
                TrustBoundary,
                aegis_model::TrustBoundaryId,
                id
            ),
            remove(Edit::RemoveTrustBoundary { boundary: id }),
        ],
        Selection::Asset(id) => {
            // The asset of a threat cannot be changed later, so a threat is
            // added from its asset.
            let threat = ThreatId::new_v7();
            let kind = &p.methodology().element_names().threat_scenario.singular;
            let add = Edit::AddThreat {
                id: threat,
                name: catalog.tr_with("grid-new-row", &[("kind", kind)]),
                asset: id,
                category: crate::grid::default_threat_category(p, id),
            };
            vec![
                command("property-new-threat", add, Some(Selection::Threat(threat))),
                copy!(DuplicateAsset, Asset, aegis_model::AssetId, id),
                remove(Edit::RemoveAsset { asset: id }),
            ]
        }
        Selection::Damage(id) => vec![
            copy!(DuplicateDamage, Damage, DamageId, id),
            remove(Edit::RemoveDamage { damage: id }),
        ],
        Selection::Threat(id) => {
            let tree = TreeId::new_v7();
            let t = p
                .threat_scenario_idx(&id)
                .and_then(|i| p.threat_scenario(i));
            let new = t.filter(|t| t.attack_tree().is_none()).map(|t| {
                let edit = Edit::NewTree {
                    id: tree,
                    root: t.name().to_owned(),
                    threat: Some(id),
                };
                command("property-new-tree", edit, Some(Selection::Tree(tree)))
            });
            new.into_iter()
                .chain([
                    copy!(DuplicateThreat, Threat, ThreatId, id),
                    remove(Edit::RemoveThreat { threat: id }),
                ])
                .collect()
        }
        Selection::Tree(id) => vec![remove(Edit::RemoveTree { tree: id })],
        Selection::TreeNode(tree, node) => node_commands(p, tree, node, catalog),
        Selection::SharedStep(id) => vec![remove(Edit::RemoveSharedStep { shared_step: id })],
        Selection::Control(id) => vec![
            copy!(DuplicateControl, Control, aegis_model::ControlId, id),
            remove(Edit::RemoveControl { control: id }),
        ],
        Selection::Goal(id) => vec![
            copy!(DuplicateGoal, Goal, aegis_model::GoalId, id),
            remove(Edit::RemoveGoal { goal: id }),
        ],
        Selection::Claim(id) => vec![
            copy!(DuplicateClaim, Claim, aegis_model::ClaimId, id),
            remove(Edit::RemoveClaim { claim: id }),
        ],
        Selection::Party(id) => vec![remove(Edit::RemoveParty { party: id })],
        Selection::Condition(id) => vec![remove(Edit::RemoveCondition { condition: id })],
        Selection::Assumption(id) => vec![remove(Edit::RemoveAssumption { assumption: id })],
        Selection::MisuseCase(id) => vec![remove(Edit::RemoveMisuseCase { id })],
        Selection::System(id) => vec![
            new_component(Some(id), catalog),
            remove(Edit::RemoveSystem { system: id }),
        ],
    }
}

fn node_commands(p: &Project, tree: TreeId, node: NodeId, catalog: &Catalog) -> Vec<Command> {
    let Some((t, n, at)) = (|| {
        let t = p.attack_tree_idx(&tree)?;
        let n = p.attack_tree(t)?.idx_of(&node)?;
        Some((t, n, p.attack_tree(t)?.get(n)?))
    })() else {
        return Vec::new();
    };
    let is_root = p.attack_tree(t).is_some_and(|x| x.root() == n);
    let mut out = Vec::new();
    if p.review_marked(tree, node) {
        let edit = Edit::MarkReviewed { tree, node };
        out.push(command("property-reviewed", edit, None));
    }
    let linked = p.step_shared(t, n).is_some() || p.step_fragment(t, n).is_some();
    if linked {
        out.push(command(
            "property-unshare",
            Edit::Unshare { tree, node },
            None,
        ));
    } else if at.gate_kind().is_some() {
        if !is_root {
            let edit = Edit::MakeSharedFragment {
                tree,
                node,
                id: TreeId::new_v7(),
            };
            out.push(command("property-make-fragment", edit, None));
        }
    } else {
        let edit = Edit::BranchStepToGate {
            tree,
            node,
            id: NodeId::new_v7(),
            gate: GateKind::Or,
            child_label: catalog.tr("property-new-step"),
        };
        out.push(command("property-branch", edit, None));
        let edit = Edit::MakeShared {
            tree,
            node,
            id: SharedStepId::new_v7(),
        };
        out.push(command("property-make-shared", edit, None));
    }
    let gate = NodeId::new_v7();
    let edit = Edit::InsertParentGate {
        tree,
        node,
        id: gate,
        gate: GateKind::Or,
        label: catalog.tr("property-new-gate"),
    };
    let then = Some(Selection::TreeNode(tree, gate));
    out.push(command("property-gate-above", edit, then));
    if !is_root {
        out.push(remove(Edit::RemoveTreeNode { tree, node }));
    }
    out
}
