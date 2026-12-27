//! The project explorer: the whole project as one tree (project, shared
//! analysis, every system with the same folders), with counts, problem
//! marks, keyboard moves, a filter and the drop rule; an External system
//! shows only its item definition, problems and non-empty folders. No UI toolkit; the
//! GPUI crate only renders [`ExplorerRow`]s.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use aegis_model::{ElementId, ElementNameDef, ElementNamesDef, Project, SystemSet, SystemUse};

use crate::commands::Edit;
use crate::i18n::Catalog;
use crate::pages::wordless_problems;
use crate::properties::{self, Command};
use crate::systems::system_rows;
use crate::view::{Page, Selection};
use crate::workspace::Workspace;

use Folder as F;

/// Whether an element with these systems belongs to an owner.
type Member<'a> = dyn Fn(SystemSet) -> bool + 'a;

/// Whose folder: the project, one system, or the elements in no system.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Owner {
    /// The project level (definition and shared analysis).
    Project,
    /// One system.
    System(ElementId),
    /// The elements in no system.
    Unassigned,
}

/// One folder of the explorer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[allow(missing_docs)]
pub enum Folder {
    Overview,
    ProjectDefinition,
    Configurations,
    AttackerProfile,
    ProjectSettings,
    Parties,
    SharedAnalysis,
    Systems,
    ItemDefinition,
    Components,
    Interfaces,
    DataFlows,
    TrustBoundaries,
    Assets,
    Damage,
    Threats,
    MisuseCases,
    Trees,
    Controls,
    Risks,
    GoalsAndClaims,
    Goals,
    Claims,
    SharedSteps,
    Fragments,
    Problems,
}

/// How the explorer tree is organised (v3 combined workbench: Project hierarchy
/// vs. TARA process order).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ExplorerMode {
    /// Hierarchy: Project definition, Shared analysis, Systems with identical folders.
    #[default]
    Project,
    /// TARA process order: Overview, Item definition, Assets, Damage, Threats,
    /// Misuse cases, Attack trees, Controls, Risk treatment, Goals, Claims, Problems.
    TaraSteps,
}

/// One node of the explorer tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ExplorerKey {
    /// The project.
    Root,
    /// A folder of an owner.
    Folder(Owner, Folder),
    /// A system.
    System(ElementId),
    /// The elements in no system.
    Unassigned,
    /// An element in a folder of an owner.
    Element(Owner, Folder, Selection),
}

/// The worst lint finding at or below a node.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Mark {
    /// No finding.
    #[default]
    None,
    /// A warning.
    Warning,
    /// An error.
    Error,
}

/// One visible line of the explorer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExplorerRow {
    /// The node.
    pub key: ExplorerKey,
    /// Its parent, `None` for the root.
    pub parent: Option<ExplorerKey>,
    /// Indent level, 0 for the root.
    pub depth: u8,
    /// Display text.
    pub label: String,
    /// Lucide icon name.
    pub icon: &'static str,
    /// Number shown after the label, if any.
    pub count: Option<usize>,
    /// Worst finding at or below.
    pub mark: Mark,
    /// The folder shows shared elements linked to this system.
    pub linked: bool,
    /// The node has children.
    pub has_children: bool,
    /// The children are shown.
    pub expanded: bool,
    /// Colour slot 1-6 of a system row.
    pub system_slot: Option<u8>,
}

#[derive(Clone, Debug, Default)]
struct Node {
    parent: Option<ExplorerKey>,
    depth: u8,
    label: String,
    /// Byte length of the visual ID at the start of an element label.
    split: usize,
    count: Option<usize>,
    mark: Mark,
    linked: bool,
    children: Vec<ExplorerKey>,
    system_slot: Option<u8>,
    /// Overrides the icon of the key (an External system).
    icon: Option<&'static str>,
}

/// One element with its display text and systems.
struct Item {
    sel: Selection,
    visual_id: String,
    name: String,
    set: SystemSet,
}

/// Every element, by the folder of its kind, in project order.
type Items = HashMap<Folder, Vec<Item>>;

/// Fills `out` with one list per kind: `Folder: iterator, visual ID
/// getter, selection variant, systems getter`.
macro_rules! collect_items {
    ($p:ident, $u:ident, $out:ident; $($f:ident: $iter:ident, $vid:ident, $sel:ident, $set:ident;)*) => {$(
        let list = $p.$iter().map(|(i, id, x)| Item {
            sel: Selection::$sel(id),
            visual_id: $p.$vid(i).unwrap_or_default(),
            name: x.name().to_owned(),
            set: $u.$set(i),
        });
        $out.insert(Folder::$f, list.collect());
    )*};
}

fn collect(p: &Project, u: &SystemUse) -> Items {
    let mut out = Items::new();
    collect_items!(p, u, out;
        Components: components, component_visual_id, Component, component;
        Interfaces: interfaces, interface_visual_id, Interface, interface;
        DataFlows: data_flows, data_flow_visual_id, DataFlow, data_flow;
        TrustBoundaries: trust_boundaries, trust_boundary_visual_id, TrustBoundary, trust_boundary;
        Assets: assets, asset_visual_id, Asset, asset;
        Damage: damage_scenarios, damage_scenario_visual_id, Damage, damage;
        Threats: threat_scenarios, threat_scenario_visual_id, Threat, threat;
        Controls: security_controls, security_control_visual_id, Control, control;
        Goals: cybersecurity_goals, cybersecurity_goal_visual_id, Goal, goal;
        Claims: cybersecurity_claims, cybersecurity_claim_visual_id, Claim, claim;
        SharedSteps: shared_steps, shared_step_visual_id, SharedStep, shared_step;
    );
    let (trees, fragments): (Vec<_>, Vec<_>) = p
        .attack_trees()
        .partition(|(i, _, _)| p.attack_tree_role(*i) != Some(aegis_model::TreeRole::Fragment));
    let tree_item = |(i, id, t): (
        aegis_model::TreeIdx,
        aegis_model::TreeId,
        &aegis_model::AttackTree,
    )| Item {
        sel: Selection::Tree(id),
        visual_id: p.attack_tree_visual_id(i).unwrap_or_default(),
        name: t
            .get(t.root())
            .map(|n| n.label().to_owned())
            .unwrap_or_default(),
        set: u.tree(i),
    };
    out.insert(Folder::Trees, trees.into_iter().map(tree_item).collect());
    out.insert(
        Folder::Fragments,
        fragments.into_iter().map(tree_item).collect(),
    );
    let parties = p.parties().map(|(i, id, x)| Item {
        sel: Selection::Party(id),
        visual_id: p.party_visual_id(i).unwrap_or_default(),
        name: x.name().to_owned(),
        set: SystemSet::EMPTY,
    });
    out.insert(Folder::Parties, parties.collect());
    if Page::MisuseCases.is_visible(p.methodology()) {
        let cases = p
            .elements(aegis_model::ElementKind::MisuseCase)
            .map(|(id, case)| Item {
                sel: Selection::MisuseCase(id),
                visual_id: p.element_visual_id(id).unwrap_or_default(),
                name: case.name().to_owned(),
                set: SystemSet::EMPTY,
            });
        out.insert(F::MisuseCases, cases.collect());
    }
    out
}

/// The items of kind `f` for which `member` holds, in project order.
fn pick<'a>(
    items: &'a Items,
    f: Folder,
    member: &'a Member<'a>,
) -> impl Iterator<Item = &'a Item> + 'a {
    items
        .get(&f)
        .into_iter()
        .flatten()
        .filter(move |i| member(i.set))
}

fn none(_: SystemSet) -> bool {
    false
}

/// The project-level folders and their parent folder (`None`: the root).
const PROJECT_TREE: [(Folder, Option<Folder>); 15] = [
    (F::Overview, None),
    (F::ProjectDefinition, None),
    (F::Parties, Some(F::ProjectDefinition)),
    (F::Configurations, None),
    (F::AttackerProfile, None),
    (F::SharedAnalysis, None),
    (F::Damage, Some(F::SharedAnalysis)),
    (F::Controls, Some(F::SharedAnalysis)),
    (F::Goals, Some(F::SharedAnalysis)),
    (F::Claims, Some(F::SharedAnalysis)),
    (F::SharedSteps, Some(F::SharedAnalysis)),
    (F::Fragments, Some(F::SharedAnalysis)),
    (F::MisuseCases, None),
    (F::Systems, None),
    (F::ProjectSettings, None),
];

/// The folders of a system and of "Not in a system", and their parent
/// folder (`None`: the owner's node).
const OWNER_TREE: [(Folder, Option<Folder>); 14] = [
    (F::ItemDefinition, None),
    (F::Components, Some(F::ItemDefinition)),
    (F::Interfaces, Some(F::ItemDefinition)),
    (F::DataFlows, Some(F::ItemDefinition)),
    (F::TrustBoundaries, Some(F::ItemDefinition)),
    (F::Assets, None),
    (F::Damage, None),
    (F::Threats, None),
    (F::Trees, None),
    (F::SharedSteps, None),
    (F::Controls, None),
    (F::Risks, None),
    (F::GoalsAndClaims, None),
    (F::Problems, None),
];

/// The display label of a folder.
fn label(f: Folder, n: &ElementNamesDef, c: &Catalog) -> String {
    let plural = |d: &ElementNameDef| d.plural.to_string();
    match f {
        F::Overview => c.tr("explorer-overview"),
        F::ProjectDefinition => c.tr("explorer-project-definition"),
        F::Configurations => c.tr("explorer-configurations"),
        F::AttackerProfile => c.tr("explorer-attacker-profile"),
        F::ProjectSettings => c.tr("cmd-show-settings"),
        F::Parties => c.tr("explorer-parties"),
        F::SharedAnalysis => c.tr("explorer-shared-analysis"),
        F::Systems => c.tr("explorer-systems"),
        F::ItemDefinition => c.tr("explorer-item-definition"),
        F::Risks => c.tr("explorer-risk-treatment"),
        F::GoalsAndClaims => c.tr("explorer-goals-and-claims"),
        F::Problems => c.tr("explorer-problems"),
        F::Components => plural(&n.component),
        F::Interfaces => plural(&n.interface),
        F::DataFlows => plural(&n.data_flow),
        F::TrustBoundaries => plural(&n.trust_boundary),
        F::Assets => plural(&n.asset),
        F::Damage => plural(&n.damage_scenario),
        F::Threats => plural(&n.threat_scenario),
        F::MisuseCases => c.tr("misuse-cases"),
        F::Trees => plural(&n.attack_tree),
        F::Controls => plural(&n.security_control),
        F::Goals => plural(&n.cybersecurity_goal),
        F::Claims => plural(&n.cybersecurity_claim),
        F::SharedSteps => c.tr("folder-shared-steps"),
        F::Fragments => c.tr("folder-fragments"),
    }
}

/// The explorer tree of one project state: every node with its label,
/// count and mark. Rebuild it after every change.
pub struct ExplorerIndex {
    nodes: HashMap<ExplorerKey, Node>,
    base_marks: Arc<HashMap<Selection, crate::base::BaseMark>>,
    base_counts: HashMap<ExplorerKey, (usize, usize)>,
}

impl ExplorerIndex {
    /// Builds the tree: the systems of every element, the members of every
    /// folder, the counts and the marks from the linter. Time O(project x
    /// systems), space the same (an element is listed once per system).
    /// An External system keeps only its non-empty folders (210b).
    #[must_use]
    pub fn build(
        ws: &Workspace,
        names: &ElementNamesDef,
        catalog: &Catalog,
        project_name: &str,
    ) -> Self {
        use ExplorerKey as K;
        let usage = ws.project().system_use();
        let items = collect(ws.project(), &usage);
        let root = Node {
            label: project_name.to_owned(),
            ..Node::default()
        };
        let mut ix = ExplorerIndex {
            nodes: HashMap::from([(K::Root, root)]),
            base_marks: Arc::new(crate::base::base_marks(ws.project())),
            base_counts: HashMap::new(),
        };
        let fill = |ix: &mut Self, o, at, tree: &[_], member: &Member<'_>| {
            ix.folders(o, at, tree, &items, member, &|f| label(f, names, catalog));
        };
        fill(&mut ix, Owner::Project, K::Root, &PROJECT_TREE, &|_| true);
        let rows = system_rows(ws);
        let systems = K::Folder(Owner::Project, F::Systems);
        if let Some(node) = ix.nodes.get_mut(&systems) {
            node.count = Some(rows.len());
        }
        for (pos, row) in rows.iter().enumerate() {
            let node = ix.add(K::System(row.id), systems, row.name.clone());
            node.system_slot = u8::try_from(pos % 6 + 1).ok();
            let set = usage.set_of([row.id]);
            fill(
                &mut ix,
                Owner::System(row.id),
                K::System(row.id),
                &OWNER_TREE,
                &|s| s.intersects(set),
            );
            if crate::systems::is_external(ws.project(), row.id) {
                ix.hide_empty(Owner::System(row.id));
            }
        }
        let shared = [
            F::Damage,
            F::Controls,
            F::Goals,
            F::Claims,
            F::SharedSteps,
            F::Fragments,
            F::Parties,
            F::MisuseCases,
        ];
        let unassigned = items.iter().filter(|(f, _)| !shared.contains(f));
        if unassigned
            .flat_map(|(_, list)| list)
            .any(|i| i.set.is_empty())
        {
            ix.add(K::Unassigned, systems, catalog.tr("explorer-not-in-system"));
            fill(
                &mut ix,
                Owner::Unassigned,
                K::Unassigned,
                &OWNER_TREE,
                &SystemSet::is_empty,
            );
        }
        ix.marks(ws, &usage, &items);
        ix.count_base_members();
        ix
    }

    fn count_base_members(&mut self) {
        use crate::base::BaseMark;
        let mut seen = HashSet::new();
        for (&key, node) in &self.nodes {
            let ExplorerKey::Element(_, _, selection) = key else {
                continue;
            };
            let Some(mark) = self.base_marks.get(&selection) else {
                continue;
            };
            let mut parent = node.parent;
            while let Some(folder @ ExplorerKey::Folder(owner, kind)) = parent {
                let mut count = |key| {
                    if seen.insert((key, selection)) {
                        let (inherited, overridden) = self.base_counts.entry(key).or_default();
                        match mark {
                            BaseMark::Inherited => *inherited += 1,
                            BaseMark::Overridden => *overridden += 1,
                        }
                    }
                };
                count(folder);
                // TARA mode groups the same step across owners if there
                // is no project-level folder of that kind.
                let step = ExplorerKey::Folder(Owner::Project, kind);
                if owner != Owner::Project && !self.nodes.contains_key(&step) {
                    count(step);
                }
                parent = self.nodes.get(&folder).and_then(|n| n.parent);
            }
        }
    }

    /// Live inheritance marks for the project state represented by this index.
    #[must_use]
    pub fn base_marks(&self) -> &Arc<HashMap<Selection, crate::base::BaseMark>> {
        &self.base_marks
    }

    /// Inherited and overridden member counts for a folder, in that order.
    #[must_use]
    pub fn base_counts(&self, key: ExplorerKey) -> (usize, usize) {
        self.base_counts.get(&key).copied().unwrap_or_default()
    }

    /// Marks system `o` External: its own icon, and its empty top-level
    /// folders other than the item definition and problems removed.
    fn hide_empty(&mut self, o: Owner) {
        let Owner::System(id) = o else { return };
        let empty: Vec<ExplorerKey> = OWNER_TREE
            .iter()
            .filter(|(f, up)| up.is_none() && !matches!(f, F::ItemDefinition | F::Problems))
            .map(|(f, _)| ExplorerKey::Folder(o, *f))
            .filter(|k| self.nodes.get(k).is_some_and(|n| n.count == Some(0)))
            .collect();
        for k in &empty {
            self.nodes.remove(k);
        }
        if let Some(node) = self.nodes.get_mut(&ExplorerKey::System(id)) {
            node.icon = Some("external-link");
            node.children.retain(|c| !empty.contains(c));
        }
    }

    /// Adds `key` as the last child of `parent`.
    fn add(&mut self, key: ExplorerKey, parent: ExplorerKey, label: String) -> &mut Node {
        let mut depth = 0;
        if let Some(p) = self.nodes.get_mut(&parent) {
            p.children.push(key);
            depth = p.depth.saturating_add(1);
        }
        let node = self.nodes.entry(key).or_default();
        *node = Node {
            parent: Some(parent),
            depth,
            label,
            ..Node::default()
        };
        node
    }

    /// Adds the folders of `tree` for owner `o` under `at`, each with one
    /// element child per member of its kinds. A folder with an element
    /// kind counts its children (0 included); the item definition counts
    /// its four folders; shared kinds are linked and never unassigned.
    fn folders(
        &mut self,
        o: Owner,
        at: ExplorerKey,
        tree: &[(Folder, Option<Folder>)],
        items: &Items,
        member: &Member<'_>,
        label: &dyn Fn(Folder) -> String,
    ) {
        for &(f, up) in tree {
            if f == F::MisuseCases && !items.contains_key(&f) {
                continue;
            }
            let key = ExplorerKey::Folder(o, f);
            self.add(key, up.map_or(at, |u| ExplorerKey::Folder(o, u)), label(f));
            let linked = o != Owner::Project
                && matches!(
                    f,
                    F::Damage | F::Controls | F::GoalsAndClaims | F::SharedSteps
                );
            let member = if linked && o == Owner::Unassigned {
                &none
            } else {
                member
            };
            let kinds: &[Folder] = match f {
                F::Configurations | F::AttackerProfile | F::ProjectSettings => &[],
                F::Risks => &[F::Threats],
                F::GoalsAndClaims => &[F::Goals, F::Claims],
                _ => std::slice::from_ref(&f),
            };
            let mut n = 0;
            for i in kinds.iter().flat_map(|k| pick(items, *k, member)) {
                let label = format!("{} {}", i.visual_id, i.name);
                self.add(ExplorerKey::Element(o, f, i.sel), key, label)
                    .split = i.visual_id.len();
                n += 1;
            }
            let has_kind = kinds.iter().any(|k| items.contains_key(k));
            let sum = match f {
                F::ItemDefinition | F::Problems => Some(0),
                _ => has_kind.then_some(n),
            };
            if let Some(node) = self.nodes.get_mut(&key) {
                node.count = sum;
                node.linked = linked;
            }
            if let (Some(n), Some(F::ItemDefinition)) = (sum, up)
                && let Some(def) = self
                    .nodes
                    .get_mut(&ExplorerKey::Folder(o, F::ItemDefinition))
            {
                def.count = def.count.map(|c| c + n);
            }
        }
    }

    /// Marks the folders each finding lands in and their ancestors, and
    /// counts the findings per owner.
    fn marks(&mut self, ws: &Workspace, usage: &SystemUse, items: &Items) {
        use ExplorerKey as K;
        let kinds: HashMap<Selection, (Folder, SystemSet)> = items
            .iter()
            .flat_map(|(f, list)| list.iter().map(|i| (i.sel, (*f, i.set))))
            .collect();
        let mut counts: HashMap<Owner, usize> = HashMap::new();
        for row in wordless_problems(ws) {
            let m = if row.error {
                Mark::Error
            } else {
                Mark::Warning
            };
            let found = row.target.and_then(|s| match s {
                Selection::TreeNode(t, _) => kinds.get(&Selection::Tree(t)).copied(),
                s => kinds.get(&s).copied(),
            });
            let (mut keys, mut touched) = (Vec::new(), Vec::new());
            match found {
                None => keys.push(K::Root),
                Some((F::Parties, _)) => keys.push(K::Folder(Owner::Project, F::Parties)),
                Some((F::Fragments, _)) => keys.push(K::Folder(Owner::Project, F::Fragments)),
                Some((f, set)) => {
                    touched = usage.ids(set).map(Owner::System).collect();
                    let linked = match f {
                        F::Goals | F::Claims => Some(F::GoalsAndClaims),
                        F::Damage | F::Controls | F::SharedSteps => Some(f),
                        _ => None,
                    };
                    if let Some(sf) = linked {
                        keys.push(K::Folder(Owner::Project, f));
                        keys.extend(touched.iter().map(|o| K::Folder(*o, sf)));
                    } else {
                        if set.is_empty() {
                            touched.push(Owner::Unassigned);
                        }
                        keys.extend(touched.iter().map(|o| K::Folder(*o, f)));
                    }
                }
            }
            for o in touched {
                keys.push(K::Folder(o, Folder::Problems));
                *counts.entry(o).or_default() += 1;
            }
            for k in keys {
                self.mark(k, m);
            }
        }
        for (o, n) in counts {
            if let Some(node) = self.nodes.get_mut(&K::Folder(o, Folder::Problems)) {
                node.count = Some(n);
            }
        }
    }

    /// Raises the mark of `key` and of every ancestor to at least `m`.
    fn mark(&mut self, key: ExplorerKey, m: Mark) {
        let mut at = Some(key);
        while let Some(k) = at {
            let Some(node) = self.nodes.get_mut(&k) else {
                return;
            };
            node.mark = node.mark.max(m);
            at = node.parent;
        }
    }

    /// The visible rows, depth first, children only under expanded nodes;
    /// time O(visible rows). Dispatches on `state.mode` (`Project` hierarchy or
    /// `TaraSteps` process order). With a filter: the element rows whose visual
    /// ID or name holds it (any case), their ancestors shown expanded, and
    /// the root always; time O(project).
    #[must_use]
    pub fn rows(&self, state: &ExplorerState) -> Vec<ExplorerRow> {
        match state.mode {
            ExplorerMode::Project => self.project_rows(state),
            ExplorerMode::TaraSteps => self.tara_rows(state),
        }
    }

    fn project_rows(&self, state: &ExplorerState) -> Vec<ExplorerRow> {
        let keep = (!state.filter.is_empty()).then(|| self.matching(&state.filter.to_lowercase()));
        let mut out = Vec::new();
        let mut stack = vec![ExplorerKey::Root];
        while let Some(key) = stack.pop() {
            let Some(node) = self.nodes.get(&key) else {
                continue;
            };
            let shown = |c: &ExplorerKey| keep.as_ref().is_none_or(|k| k.contains(c));
            let expanded = match &keep {
                Some(k) => node.children.iter().any(|c| k.contains(c)),
                None => !node.children.is_empty() && state.expanded.contains(&key),
            };
            out.push(ExplorerRow {
                key,
                parent: node.parent,
                depth: node.depth,
                label: node.label.clone(),
                icon: node.icon.unwrap_or_else(|| icon(key, expanded)),
                count: node.count,
                mark: node.mark,
                linked: node.linked,
                has_children: !node.children.is_empty(),
                expanded,
                system_slot: node.system_slot,
            });
            if expanded {
                stack.extend(node.children.iter().rev().filter(|c| shown(c)));
            }
        }
        out
    }

    /// Renders the project in TARA process order (`Overview3.dc.html`), grouping
    /// per-system folders under each TARA step while preserving `ExplorerKey`s.
    fn tara_rows(&self, state: &ExplorerState) -> Vec<ExplorerRow> {
        const STEPS: [Folder; 12] = [
            F::Overview,
            F::ItemDefinition,
            F::Assets,
            F::Damage,
            F::Threats,
            F::MisuseCases,
            F::Trees,
            F::Controls,
            F::Risks,
            F::Goals,
            F::Claims,
            F::Problems,
        ];
        let keep = (!state.filter.is_empty()).then(|| self.matching(&state.filter.to_lowercase()));
        let Some(root) = self.nodes.get(&ExplorerKey::Root) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        let root_expanded = keep.is_some() || state.expanded.contains(&ExplorerKey::Root);
        out.push(ExplorerRow {
            key: ExplorerKey::Root,
            parent: None,
            depth: 0,
            label: root.label.clone(),
            icon: icon(ExplorerKey::Root, root_expanded),
            count: root.count,
            mark: root.mark,
            linked: false,
            has_children: true,
            expanded: root_expanded,
            system_slot: None,
        });
        if !root_expanded {
            return out;
        }

        let systems_key = ExplorerKey::Folder(Owner::Project, F::Systems);
        let owners: Vec<(Owner, String, Option<u8>)> = self
            .nodes
            .get(&systems_key)
            .map(|n| {
                n.children
                    .iter()
                    .filter_map(|&k| {
                        let node = self.nodes.get(&k)?;
                        let owner = match k {
                            ExplorerKey::System(id) => Owner::System(id),
                            ExplorerKey::Unassigned => Owner::Unassigned,
                            _ => return None,
                        };
                        Some((owner, node.label.clone(), node.system_slot))
                    })
                    .collect()
            })
            .unwrap_or_default();

        for step in STEPS {
            let proj_key = ExplorerKey::Folder(Owner::Project, step);
            if let Some(node) = self.nodes.get(&proj_key) {
                if let Some(k) = &keep
                    && !k.contains(&proj_key)
                {
                    continue;
                }
                let has_children = !node.children.is_empty();
                let expanded = match &keep {
                    Some(k) => node.children.iter().any(|c| k.contains(c)),
                    None => has_children && state.expanded.contains(&proj_key),
                };
                out.push(ExplorerRow {
                    key: proj_key,
                    parent: Some(ExplorerKey::Root),
                    depth: 1,
                    label: node.label.clone(),
                    icon: icon(proj_key, expanded),
                    count: node.count,
                    mark: node.mark,
                    linked: false,
                    has_children,
                    expanded,
                    system_slot: None,
                });
                if expanded {
                    for &child in &node.children {
                        if let Some(k) = &keep
                            && !k.contains(&child)
                        {
                            continue;
                        }
                        if let Some(cn) = self.nodes.get(&child) {
                            out.push(ExplorerRow {
                                key: child,
                                parent: Some(proj_key),
                                depth: 2,
                                label: cn.label.clone(),
                                icon: icon(child, false),
                                count: cn.count,
                                mark: cn.mark,
                                linked: cn.linked,
                                has_children: false,
                                expanded: false,
                                system_slot: cn.system_slot,
                            });
                        }
                    }
                }
                continue;
            }

            if step == F::MisuseCases {
                continue;
            }
            // Per-system step folder aggregated under `proj_key`.
            let sys_folders: Vec<(ExplorerKey, &Node, &str, Option<u8>)> = owners
                .iter()
                .filter_map(|(owner, sys_name, slot)| {
                    let fk = ExplorerKey::Folder(*owner, step);
                    if let Some(k) = &keep
                        && !k.contains(&fk)
                    {
                        return None;
                    }
                    let node = self.nodes.get(&fk)?;
                    Some((fk, node, sys_name.as_str(), *slot))
                })
                .collect();
            if sys_folders.is_empty() {
                continue;
            }
            let step_label = sys_folders[0].1.label.clone();
            let total_count: usize = sys_folders.iter().filter_map(|(_, n, _, _)| n.count).sum();
            let worst_mark = sys_folders
                .iter()
                .map(|(_, n, _, _)| n.mark)
                .max()
                .unwrap_or(Mark::None);
            let step_expanded = keep.is_some() || state.expanded.contains(&proj_key);
            out.push(ExplorerRow {
                key: proj_key,
                parent: Some(ExplorerKey::Root),
                depth: 1,
                label: step_label,
                icon: icon(proj_key, step_expanded),
                count: Some(total_count),
                mark: worst_mark,
                linked: false,
                has_children: true,
                expanded: step_expanded,
                system_slot: None,
            });
            if step_expanded {
                for (fk, fnode, sys_name, slot) in sys_folders {
                    let has_children = !fnode.children.is_empty();
                    let f_expanded = match &keep {
                        Some(k) => fnode.children.iter().any(|c| k.contains(c)),
                        None => has_children && state.expanded.contains(&fk),
                    };
                    out.push(ExplorerRow {
                        key: fk,
                        parent: Some(proj_key),
                        depth: 2,
                        label: sys_name.to_owned(),
                        icon: icon(fk, f_expanded),
                        count: fnode.count,
                        mark: fnode.mark,
                        linked: fnode.linked,
                        has_children,
                        expanded: f_expanded,
                        system_slot: slot,
                    });
                    if f_expanded {
                        for &child in &fnode.children {
                            if let Some(k) = &keep
                                && !k.contains(&child)
                            {
                                continue;
                            }
                            if let Some(cn) = self.nodes.get(&child) {
                                out.push(ExplorerRow {
                                    key: child,
                                    parent: Some(fk),
                                    depth: 3,
                                    label: cn.label.clone(),
                                    icon: icon(child, false),
                                    count: cn.count,
                                    mark: cn.mark,
                                    linked: cn.linked,
                                    has_children: false,
                                    expanded: false,
                                    system_slot: cn.system_slot,
                                });
                            }
                        }
                    }
                }
            }
        }
        out
    }

    /// The element nodes matching `needle` (lower case) and their ancestors.
    fn matching(&self, needle: &str) -> HashSet<ExplorerKey> {
        let mut keep = HashSet::new();
        for (key, node) in &self.nodes {
            if !matches!(key, ExplorerKey::Element(..)) {
                continue;
            }
            let (vid, name) = node.label.split_at(node.split.min(node.label.len()));
            if !(vid.to_lowercase().contains(needle)
                || name.trim_start().to_lowercase().contains(needle))
            {
                continue;
            }
            let mut at = Some(*key);
            while let Some(k) = at {
                if !keep.insert(k) {
                    break;
                }
                at = self.nodes.get(&k).and_then(|n| n.parent);
            }
        }
        keep
    }

    /// The first element node holding `sel`, depth first.
    fn find(&self, sel: Selection) -> Option<ExplorerKey> {
        if let Selection::System(id) = sel {
            let key = ExplorerKey::System(id);
            return self.nodes.contains_key(&key).then_some(key);
        }
        let mut stack = vec![ExplorerKey::Root];
        while let Some(key) = stack.pop() {
            if let ExplorerKey::Element(_, _, s) = key
                && s == sel
            {
                return Some(key);
            }
            if let Some(node) = self.nodes.get(&key) {
                stack.extend(node.children.iter().rev());
            }
        }
        None
    }
}

fn icon(key: ExplorerKey, expanded: bool) -> &'static str {
    match key {
        ExplorerKey::Root => "book-open",
        ExplorerKey::System(_) | ExplorerKey::Unassigned => "square",
        ExplorerKey::Element(..) => "file",
        ExplorerKey::Folder(_, Folder::Overview) => "chart-pie",
        ExplorerKey::Folder(_, Folder::Systems) => "cpu",
        ExplorerKey::Folder(_, Folder::Configurations | Folder::ProjectSettings) => "settings-2",
        ExplorerKey::Folder(_, Folder::AttackerProfile) => "eye",
        ExplorerKey::Folder(_, Folder::Problems) => "triangle-alert",
        ExplorerKey::Folder(..) if expanded => "folder-open",
        ExplorerKey::Folder(..) => "folder",
    }
}

/// What the user has opened, selected and typed in the explorer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExplorerState {
    /// The expanded nodes.
    pub expanded: HashSet<ExplorerKey>,
    /// The selected node.
    pub selected: Option<ExplorerKey>,
    /// The filter text; empty shows everything.
    pub filter: String,
    /// Project hierarchy or TARA steps process order.
    pub mode: ExplorerMode,
}

impl Default for ExplorerState {
    fn default() -> Self {
        let pj = |f| ExplorerKey::Folder(Owner::Project, f);
        ExplorerState {
            expanded: [
                ExplorerKey::Root,
                pj(Folder::SharedAnalysis),
                pj(Folder::Systems),
            ]
            .into_iter()
            .collect(),
            selected: Some(ExplorerKey::Root),
            filter: String::new(),
            mode: ExplorerMode::Project,
        }
    }
}

impl ExplorerState {
    fn position(&self, rows: &[ExplorerRow]) -> Option<usize> {
        let sel = self.selected?;
        rows.iter().position(|r| r.key == sel)
    }

    fn select_at(&mut self, rows: &[ExplorerRow], i: usize) {
        if let Some(r) = rows.get(i) {
            self.selected = Some(r.key);
        }
    }

    /// Selects the next row; stops at the last.
    pub fn down(&mut self, rows: &[ExplorerRow]) {
        let last = rows.len().saturating_sub(1);
        let i = self.position(rows).map_or(0, |i| (i + 1).min(last));
        self.select_at(rows, i);
    }

    /// Selects the previous row; stops at the first.
    pub fn up(&mut self, rows: &[ExplorerRow]) {
        let i = self.position(rows).map_or(0, |i| i.saturating_sub(1));
        self.select_at(rows, i);
    }

    /// Expands a collapsed node, or moves into an expanded one.
    pub fn right(&mut self, rows: &[ExplorerRow]) {
        let Some(i) = self.position(rows) else {
            return;
        };
        let Some(row) = rows.get(i) else {
            return;
        };
        if row.has_children && !row.expanded {
            self.expanded.insert(row.key);
        } else if row.expanded
            && let Some(next) = rows.get(i + 1)
            && next.parent == Some(row.key)
        {
            self.selected = Some(next.key);
        }
    }

    /// Collapses an expanded node, or moves to the parent.
    pub fn left(&mut self, rows: &[ExplorerRow]) {
        let Some(row) = self.position(rows).and_then(|i| rows.get(i)) else {
            return;
        };
        if row.expanded && self.expanded.remove(&row.key) {
            return;
        }
        if let Some(parent) = row.parent {
            self.selected = Some(parent);
        }
    }

    /// Expands or collapses `key`.
    pub fn toggle(&mut self, key: ExplorerKey) {
        if !self.expanded.remove(&key) {
            self.expanded.insert(key);
        }
    }

    /// Selects `key`.
    pub fn select(&mut self, key: ExplorerKey) {
        self.selected = Some(key);
    }

    /// Selects the first row of `sel` and expands its
    /// ancestors; does nothing when no row holds it. Time O(tree).
    pub fn reveal(&mut self, index: &ExplorerIndex, sel: Selection) {
        let Some(key) = index.find(sel) else {
            return;
        };
        let mut at = index.nodes.get(&key).and_then(|n| n.parent);
        while let Some(k) = at {
            self.expanded.insert(k);
            at = index.nodes.get(&k).and_then(|n| n.parent);
        }
        self.selected = Some(key);
    }
}

/// What the menu of row `key` offers besides opening it, with its words: a
/// new system on the project, a new row on a folder that holds elements, and
/// the commands of the element itself on every other row.
#[must_use]
pub fn row_commands(
    project: &Project,
    key: ExplorerKey,
    catalog: &Catalog,
) -> Vec<(String, Command)> {
    let named = |c: Command| (catalog.tr(c.key), c);
    let sel = match key {
        ExplorerKey::Root | ExplorerKey::Folder(_, F::Systems) => {
            return vec![named(properties::new_system(project, catalog))];
        }
        ExplorerKey::Folder(owner, F::Components) => {
            let system = match owner {
                Owner::System(id) => Some(id),
                Owner::Project | Owner::Unassigned => None,
            };
            return vec![named(properties::new_component(system, catalog))];
        }
        ExplorerKey::Folder(owner, folder) => {
            let table = crate::table::table_for_folder(folder);
            let row = table.and_then(|t| crate::grid::new_row(project, t, owner, catalog).ok());
            return row.into_iter().collect();
        }
        ExplorerKey::Unassigned => return Vec::new(),
        ExplorerKey::System(id) => Selection::System(id),
        ExplorerKey::Element(_, _, sel) => sel,
    };
    let commands = properties::commands(project, sel, catalog);
    commands.into_iter().map(named).collect()
}

/// The edit for dropping `dragged` on `target`: a top-level component onto
/// another system (or onto "Not in a system") moves it there. Every other
/// pair returns `None`.
#[must_use]
pub fn drop_edit(project: &Project, dragged: &ExplorerKey, target: &ExplorerKey) -> Option<Edit> {
    let ExplorerKey::Element(_, Folder::Components, Selection::Component(c)) = *dragged else {
        return None;
    };
    let component = project
        .component_idx(&c)
        .and_then(|i| project.component(i))?;
    if component.parent().is_some() {
        return None;
    }
    let system = match *target {
        ExplorerKey::System(s) | ExplorerKey::Folder(Owner::System(s), _) => Some(s),
        ExplorerKey::Unassigned | ExplorerKey::Folder(Owner::Unassigned, _) => None,
        _ => return None,
    };
    (component.system() != system).then(|| Edit::MoveToSystem {
        components: vec![c],
        system,
    })
}
