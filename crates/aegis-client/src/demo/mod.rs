//! The demo project: "Midnight at the Museum", a complete analysis of a
//! product that is not a vehicle (a connected display case) under the EU
//! Cyber Resilience Act.
//!
//! It is built through the same [`Edit`]s a user makes, in English or
//! Japanese. Every threat has an attack tree in which every step is rated.
//! Three switches change the risks while somebody watches:
//!
//! - the assumption that the night guards can be trusted,
//! - the condition "Touring mode", and
//! - the two controls kept in reserve for them.
//!
//! `docs/demo-script.md` tells the story in the order of the app's pages.

mod content;

use std::collections::HashMap;
use std::sync::Arc;

use aegis_model::{
    AssetId, AssumptionId, ClaimId, ComponentId, ConditionId, ControlId, ControlStatus, DamageId,
    DataFlowId, ElementId, ElementKind, ElementRef, GoalId, InterfaceId, ItemRef, LinkTarget,
    Methodology, NodeId, Op, PartyId, Project, Provenance, SharedStepId, ThreatId, TreeId,
    TrustBoundaryId,
};

use crate::commands::{Edit, ProjectListField, TREATMENTS, VerificationField};
use crate::i18n::Language;
use crate::pages::ProjectListKind;
use crate::view::Selection;
use crate::workspace::Workspace;
use content::{Decision, Status, Text};

const TREES: &str = include_str!("trees.txt");
const ACTOR: &str = "Aster Vale";

/// The name shown for the demo project.
#[must_use]
pub fn demo_name(language: Language) -> &'static str {
    pick(content::NAME, language)
}

/// The demo project in `language`, with an empty undo stack. The
/// pseudo-language shows the English one.
///
/// # Panics
///
/// Never in practice: the content is fixed and `tests/demo.rs` builds it in
/// both languages, so a failure is a mistake in `demo/`.
#[must_use]
pub fn demo_workspace(language: Language) -> Workspace {
    let project = Builder::new(language)
        .and_then(Builder::build)
        .unwrap_or_else(|what| panic!("the built-in demo does not build: {what}"));
    Workspace::new(project, 0)
}

fn pick(text: Text, language: Language) -> &'static str {
    match language {
        Language::Ja => text.1,
        Language::En | Language::Pseudo => text.0,
    }
}

/// What a step line of `trees.txt` says after its name.
enum StepLine {
    Shared,
    Own {
        through: &'static str,
        attack: &'static str,
        likelihood: &'static str,
        attacker: &'static str,
        /// Left out while the guards are trusted.
        guard: bool,
    },
}

/// One line of `trees.txt`.
struct Line {
    depth: usize,
    /// `OR`, `AND`, `SEQ` or `-`.
    mark: &'static str,
    label: Text,
    step: Option<StepLine>,
}

/// The lines of the tree `key`. O(size of `trees.txt`).
fn tree_lines(key: &str) -> Result<Vec<Line>, String> {
    let lines: Vec<_> = TREES
        .lines()
        .skip_while(|l| l.strip_prefix("== ") != Some(key))
        .skip(1)
        .take_while(|l| !l.starts_with("== "))
        .filter(|l| !l.trim().is_empty())
        .map(|l| line(l).ok_or_else(|| format!("tree line {l:?}")))
        .collect::<Result<_, _>>()?;
    if lines.is_empty() {
        return Err(format!("no tree {key}"));
    }
    Ok(lines)
}

fn line(text: &'static str) -> Option<Line> {
    let body = text.trim_start();
    let (mark, rest) = body.split_once(' ')?;
    let mut parts = rest.split(" | ").map(str::trim);
    let label = parts.next()?.split_once(" || ")?;
    let step = match parts.next() {
        None => None,
        Some("@after-hours") => Some(StepLine::Shared),
        Some(through) => {
            let (attack, likelihood) = (parts.next()?, parts.next()?);
            let last = parts.next()?;
            let attacker = last.strip_suffix(" ?guard");
            Some(StepLine::Own {
                through,
                attack,
                likelihood,
                attacker: attacker.unwrap_or(last),
                guard: attacker.is_some(),
            })
        }
    };
    (step.is_some() == (mark == "-")).then_some(Line {
        depth: (text.len() - body.len()) / 2,
        mark,
        label,
        step,
    })
}

type Keys<T> = HashMap<&'static str, T>;

struct Builder {
    project: Project,
    /// The time every change is dated with: when the demo is opened.
    now_ms: u64,
    m: Arc<Methodology>,
    language: Language,
    systems: Keys<ElementId>,
    items: Keys<ItemRef>,
    components: Keys<ComponentId>,
    assets: Keys<AssetId>,
    harms: Keys<DamageId>,
    threats: Keys<ThreatId>,
    trees: Keys<TreeId>,
    controls: Keys<ControlId>,
    parties: Keys<PartyId>,
    goals: Keys<GoalId>,
    claims: Keys<ClaimId>,
    /// Steps by tree key and English text.
    steps: HashMap<(&'static str, &'static str), NodeId>,
    guard_steps: Vec<(TreeId, NodeId)>,
}

fn get<T: Copy>(keys: &Keys<T>, key: &str) -> Result<T, String> {
    keys.get(key).copied().ok_or_else(|| format!("no {key}"))
}

/// The position of `key` among `keys`, as edits name choices.
fn at<'a>(keys: impl Iterator<Item = Option<&'a str>>, key: &str) -> Result<usize, String> {
    keys.enumerate()
        .find_map(|(i, k)| (k == Some(key)).then_some(i))
        .ok_or_else(|| format!("the methodology has no {key}"))
}

impl Builder {
    fn new(language: Language) -> Result<Self, String> {
        let m = Arc::new(Methodology::eu_cra().map_err(|e| e.to_string())?);
        Ok(Self {
            project: Project::new(Arc::clone(&m)),
            now_ms: crate::workspace::now_ms(),
            m,
            language,
            systems: HashMap::new(),
            items: HashMap::new(),
            components: HashMap::new(),
            assets: HashMap::new(),
            harms: HashMap::new(),
            threats: HashMap::new(),
            trees: HashMap::new(),
            controls: HashMap::new(),
            parties: HashMap::new(),
            goals: HashMap::new(),
            claims: HashMap::new(),
            steps: HashMap::new(),
            guard_steps: Vec::new(),
        })
    }

    fn build(mut self) -> Result<Project, String> {
        self.item()?;
        self.harms()?;
        self.threats()?;
        self.controls()?;
        self.parties_and_goals()?;
        self.decisions()?;
        self.switches()?;
        self.records()?;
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

    fn text(&self, text: Text) -> String {
        pick(text, self.language).to_owned()
    }

    /// Describes `target`; the English project also carries the Japanese
    /// text, so its Japanese report reads well.
    fn describe(&mut self, target: ElementRef, text: Text) -> Result<(), String> {
        self.run(&Edit::SetDescription {
            target,
            text: self.text(text),
        })?;
        if self.language == Language::Ja {
            return Ok(());
        }
        self.run(&Edit::SetDescriptionTranslation {
            target,
            lang: "ja".into(),
            text: text.1.into(),
        })
    }

    /// Systems, components, interfaces, flows, boundaries, functions, assets.
    fn item(&mut self) -> Result<(), String> {
        if self.language != Language::Ja {
            let langs = vec!["en".into(), "ja".into()];
            self.run(&Edit::SetProjectLanguages { langs })?;
        }
        self.describe(ElementRef::Project, content::ITEM)?;
        for &(key, name, external) in content::SYSTEMS {
            let id = ElementId::new_v7();
            let name = self.text(name);
            self.run(&Edit::AddSystem { id, name })?;
            if external {
                self.run(&Edit::SetSystemKind {
                    system: id,
                    external,
                })?;
            }
            self.systems.insert(key, id);
        }
        for &(key, system, name, about) in content::COMPONENTS {
            let id = ComponentId::new_v7();
            let system = Some(get(&self.systems, system)?);
            let name = self.text(name);
            self.run(&Edit::AddSystemComponent { id, name, system })?;
            self.describe(ElementRef::Component(id), about)?;
            self.components.insert(key, id);
            self.items.insert(key, ItemRef::Component(id));
        }
        let m = Arc::clone(&self.m);
        for &(key, component, kind, name) in content::INTERFACES {
            let id = InterfaceId::new_v7();
            self.run(&Edit::AddInterface {
                id,
                name: self.text(name),
                component: get(&self.components, component)?,
                kind: at(m.interface_kinds().map(|k| m.interface_kind_key(k)), kind)?,
            })?;
            self.items.insert(key, ItemRef::Interface(id));
        }
        for &(name, from, to, interface) in content::FLOWS {
            let ItemRef::Interface(interface) = get(&self.items, interface)? else {
                return Err(format!("{interface} is no interface"));
            };
            self.run(&Edit::AddDataFlow {
                id: DataFlowId::new_v7(),
                name: self.text(name),
                from: get(&self.components, from)?,
                to: get(&self.components, to)?,
                interface: Some(interface),
            })?;
        }
        for &(name, members) in content::BOUNDARIES {
            let components = members
                .iter()
                .map(|c| get(&self.components, c))
                .collect::<Result<_, _>>()?;
            self.run(&Edit::AddTrustBoundaryAround {
                id: TrustBoundaryId::new_v7(),
                name: self.text(name),
                components,
            })?;
        }
        for &(name, component) in content::FUNCTIONS {
            self.run(&Edit::AddFunction {
                id: ElementId::new_v7(),
                name: self.text(name),
                component: Some(get(&self.components, component)?),
            })?;
        }
        for &(key, component, properties, name) in content::ASSETS {
            let id = AssetId::new_v7();
            let properties = properties
                .iter()
                .map(|p| at(m.properties().map(|q| m.property_key(q)), p))
                .collect::<Result<_, _>>()?;
            self.run(&Edit::AddAssetBound {
                id,
                name: self.text(name),
                properties,
                component: get(&self.components, component)?,
            })?;
            self.assets.insert(key, id);
        }
        Ok(())
    }

    fn harms(&mut self) -> Result<(), String> {
        let m = Arc::clone(&self.m);
        for &(key, name, ratings, why) in content::HARMS {
            let id = DamageId::new_v7();
            let name = self.text(name);
            self.run(&Edit::AddDamage { id, name })?;
            for &(category, level) in ratings {
                let c = m
                    .impact_category(category)
                    .ok_or_else(|| format!("no {category}"))?;
                self.run(&Edit::SetImpact {
                    damage: id,
                    category: at(
                        m.impact_categories().map(|c| m.impact_category_key(c)),
                        category,
                    )?,
                    level: Some(at(m.levels(c).map(|l| m.level_key(c, l)), level)?),
                })?;
            }
            let text = self.text(why);
            self.run(&Edit::SetImpactRationale { damage: id, text })?;
            self.harms.insert(key, id);
        }
        Ok(())
    }

    fn threats(&mut self) -> Result<(), String> {
        let after_hours = self.after_hours()?;
        let m = Arc::clone(&self.m);
        for threat in content::THREATS {
            let id = ThreatId::new_v7();
            self.run(&Edit::AddThreat {
                id,
                name: self.text(threat.name),
                asset: get(&self.assets, threat.asset)?,
                category: at(
                    m.threat_categories().map(|c| m.threat_category_key(c)),
                    threat.category,
                )?,
            })?;
            for harm in threat.harms {
                self.run(&Edit::LinkDamage {
                    threat: id,
                    damage: get(&self.harms, harm)?,
                    linked: true,
                })?;
            }
            self.run(&Edit::AddCatalogRef {
                threat: id,
                scheme: 0,
                text: threat.annex.into(),
            })?;
            self.describe(ElementRef::Threat(id), threat.story)?;
            if let Some((scales, reason)) = threat.scales {
                self.run(&Edit::SetThreatScaling {
                    threat: id,
                    scales: Some(scales),
                    reason: self.text(reason),
                })?;
            }
            self.threats.insert(threat.key, id);
            let tree = TreeId::new_v7();
            self.tree(threat.key, tree, Some(id), after_hours)?;
        }
        let (_, key) = content::BYPASS;
        self.tree(key, TreeId::new_v7(), None, after_hours)
    }

    /// The step that several trees share.
    fn after_hours(&mut self) -> Result<SharedStepId, String> {
        let (name, through, attack, likelihood, attacker) = content::AFTER_HOURS;
        let shared_step = SharedStepId::new_v7();
        let m = Arc::clone(&self.m);
        self.run(&Edit::AddSharedStep {
            id: shared_step,
            name: self.text(name),
        })?;
        self.run(&Edit::SetSharedStepVia {
            shared_step,
            via: Some(get(&self.items, through)?),
        })?;
        self.run(&Edit::SetSharedStepAttackType {
            shared_step,
            attack_type: m.attack_type(attack),
        })?;
        self.run(&Edit::SetSharedStepAttackerType {
            shared_step,
            attacker_type: m.attacker_type(attacker),
        })?;
        self.run(&Edit::SetSharedStepFeasibility {
            shared_step,
            level: m.feasibility_level(likelihood),
        })?;
        Ok(shared_step)
    }

    /// Adds the tree `key` of `trees.txt` as `id`: for `threat`, or as a
    /// fragment.
    fn tree(
        &mut self,
        key: &'static str,
        id: TreeId,
        threat: Option<ThreatId>,
        after_hours: SharedStepId,
    ) -> Result<(), String> {
        let lines = tree_lines(key)?;
        let root = lines
            .first()
            .map(|l| self.text(l.label))
            .unwrap_or_default();
        self.run(&if threat.is_some() {
            Edit::NewTree { id, root, threat }
        } else {
            Edit::NewFragment { id, root }
        })?;
        let outline: Vec<String> = lines
            .iter()
            .map(|l| format!("{}{} {}", "  ".repeat(l.depth), l.mark, self.text(l.label)))
            .collect();
        self.run(&Edit::ReplaceTree {
            tree: id,
            outline: outline.join("\n"),
        })?;
        for line in &lines {
            let Some(step) = &line.step else { continue };
            let node = self.node(id, &self.text(line.label))?;
            self.steps.insert((key, line.label.0), node);
            self.step(id, node, step, after_hours)?;
        }
        self.trees.insert(key, id);
        Ok(())
    }

    /// The node of `tree` with this text.
    fn node(&self, tree: TreeId, label: &str) -> Result<NodeId, String> {
        self.project
            .attack_tree_idx(&tree)
            .and_then(|i| self.project.attack_tree(i))
            .and_then(|t| t.iter().find(|(_, _, n)| n.label() == label))
            .map(|(_, id, _)| id)
            .ok_or_else(|| format!("no step {label}"))
    }

    fn step(
        &mut self,
        tree: TreeId,
        node: NodeId,
        step: &StepLine,
        shared_step: SharedStepId,
    ) -> Result<(), String> {
        let &StepLine::Own {
            through,
            attack,
            likelihood,
            attacker,
            guard,
        } = step
        else {
            return self.run(&Edit::UseSharedStep {
                tree,
                node,
                shared_step,
            });
        };
        let m = Arc::clone(&self.m);
        self.run(&Edit::SetStepVia {
            tree,
            node,
            via: Some(get(&self.items, through)?),
        })?;
        self.run(&Edit::SetStepAttackType {
            tree,
            node,
            attack_type: Some(self.attack_type(attack)?),
        })?;
        self.run(&Edit::SetStepAttackerType {
            tree,
            node,
            attacker_type: Some(at(
                m.attacker_types().map(|t| m.attacker_type_key(t)),
                attacker,
            )?),
        })?;
        self.run(&Edit::SetStepFeasibility {
            tree,
            node,
            level: Some(self.likelihood(likelihood)?),
        })?;
        if guard {
            self.guard_steps.push((tree, node));
        }
        Ok(())
    }

    fn attack_type(&self, key: &str) -> Result<usize, String> {
        let m = &self.m;
        at(m.attack_types().map(|t| m.attack_type_key(t)), key)
    }

    fn likelihood(&self, key: &str) -> Result<usize, String> {
        at(self.m.feasibility_levels().map(|(_, k, _)| Some(k)), key)
    }

    fn controls(&mut self) -> Result<(), String> {
        let m = Arc::clone(&self.m);
        for control in content::CONTROLS {
            let id = ControlId::new_v7();
            let name = self.text(control.name);
            let targets = control
                .on
                .iter()
                .map(|key| get(&self.items, key))
                .collect::<Result<Vec<_>, _>>()?;
            match (control.preset, targets.first()) {
                (Some(preset), Some(&target)) => self.run(&Edit::AddPresetSetting {
                    id,
                    kind: at(m.control_kinds().map(|k| m.control_kind_key(k)), preset)?,
                    name,
                    target,
                })?,
                _ => self.run(&Edit::AddControl { id, name })?,
            }
            for &(attack, level) in control.rules {
                self.run(&Edit::SetControlRule {
                    control: id,
                    attack_type: self.attack_type(attack)?,
                    level: Some(self.likelihood(level)?),
                })?;
            }
            let fitted = usize::from(control.preset.is_some());
            for &target in targets.iter().skip(fitted) {
                self.run(&Edit::ApplyControl {
                    control: id,
                    target,
                })?;
            }
            self.controls.insert(control.key, id);
        }
        let (key, tree) = content::BYPASS;
        self.run(&Edit::SetControlBypass {
            control: get(&self.controls, key)?,
            tree: Some(get(&self.trees, tree)?),
        })?;
        for control in content::CONTROLS {
            let id = get(&self.controls, control.key)?;
            for &(tree, step, level) in control.steps {
                let node = self
                    .steps
                    .get(&(tree, step))
                    .copied()
                    .ok_or_else(|| format!("no step {step} in {tree}"))?;
                self.run(&Edit::SetStepMitigation {
                    tree: get(&self.trees, tree)?,
                    node,
                    control: id,
                    level: Some(self.likelihood(level)?),
                })?;
            }
            let status = match control.status {
                Status::Built => ControlStatus::Implemented,
                Status::Planned => ControlStatus::Planned,
                Status::Off => ControlStatus::Off,
            };
            self.run(&Edit::SetControlStatus {
                control: id,
                status,
            })?;
            self.describe(ElementRef::Control(id), control.about)?;
        }
        Ok(())
    }

    fn parties_and_goals(&mut self) -> Result<(), String> {
        for &(key, name, kind) in content::PARTIES {
            let id = PartyId::new_v7();
            self.apply(Op::AddParty {
                id,
                name: self.text(name).into(),
                kind,
                provenance: Provenance::human(ACTOR, self.now_ms),
            })?;
            self.parties.insert(key, id);
        }
        for &(key, name, controls, parties) in content::GOALS {
            let goal = GoalId::new_v7();
            let name = self.text(name);
            self.run(&Edit::AddGoal { id: goal, name })?;
            for control in controls {
                self.run(&Edit::LinkGoalControl {
                    goal,
                    control: get(&self.controls, control)?,
                    linked: true,
                })?;
            }
            for party in parties {
                self.run(&Edit::LinkGoalParty {
                    goal,
                    party: get(&self.parties, party)?,
                    linked: true,
                })?;
            }
            self.goals.insert(key, goal);
        }
        for &(key, name, party) in content::CLAIMS {
            let claim = ClaimId::new_v7();
            let name = self.text(name);
            self.run(&Edit::AddClaim { id: claim, name })?;
            self.run(&Edit::LinkClaimParty {
                claim,
                party: get(&self.parties, party)?,
                linked: true,
            })?;
            self.claims.insert(key, claim);
        }
        Ok(())
    }

    fn decisions(&mut self) -> Result<(), String> {
        for entry in content::THREATS {
            let threat = get(&self.threats, entry.key)?;
            let (decision, goals, claim) = match entry.decision {
                Decision::Reduce(goals) => ("reduce", goals, None),
                Decision::Share(claim) => ("share", &[][..], Some(claim)),
                Decision::Retain(claim) => ("retain", &[][..], Some(claim)),
                Decision::Avoid => ("avoid", &[][..], None),
            };
            self.run(&Edit::SetTreatment {
                threat,
                treatment: Some(at(TREATMENTS.iter().map(|t| Some(t.as_str())), decision)?),
            })?;
            for goal in goals {
                let goal = get(&self.goals, goal)?;
                self.run(&Edit::LinkThreatGoal { threat, goal })?;
            }
            if let Some(claim) = claim {
                let claim = Some(get(&self.claims, claim)?);
                self.run(&Edit::SetThreatClaim { threat, claim })?;
            }
        }
        Ok(())
    }

    /// The assumptions and the condition that switch parts of the analysis.
    fn switches(&mut self) -> Result<(), String> {
        for &(key, name, claim) in content::ASSUMPTIONS {
            let assumption = AssumptionId::new_v7();
            self.run(&Edit::AddAssumption {
                id: assumption,
                name: self.text(name),
                holds: true,
            })?;
            self.run(&Edit::LinkClaimAssumption {
                claim: get(&self.claims, claim)?,
                assumption,
                linked: true,
            })?;
            if key == content::GUARDS {
                for (tree, node) in self.guard_steps.clone() {
                    self.run(&Edit::SetAssumptionExclude {
                        assumption,
                        target: Selection::TreeNode(tree, node),
                        excluded: true,
                    })?;
                }
            }
        }
        let condition = ConditionId::new_v7();
        let name = self.text(content::TOURING);
        self.run(&Edit::AddCondition {
            id: condition,
            name,
        })?;
        self.describe(ElementRef::Condition(condition), content::TOURING_ABOUT)?;
        self.run(&Edit::SetConditionPresent {
            condition,
            present: false,
        })?;
        let ItemRef::Interface(bluetooth) = get(&self.items, "bluetooth")? else {
            return Err("bluetooth is no interface".into());
        };
        self.run(&Edit::SetConditionLink {
            element: ElementRef::Interface(bluetooth),
            condition,
            linked: true,
        })
    }

    /// Misuse cases, requirements with their checks, glossary, documents.
    fn records(&mut self) -> Result<(), String> {
        for &(name, story, threats) in content::MISUSE {
            let id = ElementId::new_v7();
            let name = self.text(name);
            self.run(&Edit::AddMisuseCase { id, name })?;
            let text = self.text(story);
            self.run(&Edit::SetMisuseCaseDescription { id, text })?;
            for threat in threats {
                self.run(&Edit::SetMisuseCaseThreatLink {
                    id,
                    threat: get(&self.threats, threat)?,
                    linked: true,
                })?;
            }
        }
        for r in content::REQUIREMENTS {
            self.requirement(r)?;
        }
        for &(term, meaning) in content::GLOSSARY {
            let fields = match self.language {
                Language::Ja => vec![(ProjectListField::Description, self.text(meaning))],
                _ => vec![
                    (ProjectListField::Description, self.text(meaning)),
                    (ProjectListField::Japanese, term.1.to_owned()),
                ],
            };
            self.list_row(ProjectListKind::Glossary, term, fields)?;
        }
        for &(title, number, version) in content::DOCUMENTS {
            let fields = vec![
                (ProjectListField::DocumentId, number.to_owned()),
                (ProjectListField::Version, version.to_owned()),
            ];
            self.list_row(ProjectListKind::Documents, title, fields)?;
        }
        Ok(())
    }

    fn requirement(&mut self, r: &content::Requirement) -> Result<(), String> {
        let (requirement, check) = (ElementId::new_v7(), ElementId::new_v7());
        for (kind, id, name) in [
            (ElementKind::Requirement, requirement, r.name),
            (ElementKind::Verification, check, r.check),
        ] {
            let name = self.text(name);
            self.run(&Edit::AddRequirementRecord { kind, id, name })?;
        }
        let mut links = vec![
            (
                ElementKind::Requirement,
                requirement,
                LinkTarget::Goal(get(&self.goals, r.goal)?),
            ),
            (
                ElementKind::Verification,
                check,
                LinkTarget::Requirement(requirement),
            ),
        ];
        for component in r.on {
            let target = LinkTarget::Component(get(&self.components, component)?);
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
            (VerificationField::Method, r.method),
            (VerificationField::Result, r.result),
        ] {
            self.run(&Edit::SetVerificationField {
                id: check,
                field,
                value: value.into(),
            })?;
        }
        Ok(())
    }

    fn list_row(
        &mut self,
        list: ProjectListKind,
        name: Text,
        fields: Vec<(ProjectListField, String)>,
    ) -> Result<(), String> {
        let id = ElementId::new_v7();
        let name = self.text(name);
        self.run(&Edit::AddProjectListRow { list, id, name })?;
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
