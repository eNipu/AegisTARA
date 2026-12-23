//! Base links (job 212): an element of kind `ElementKind::BaseLink` links a
//! part a system got from its library template to that base part, with the
//! base values at the pinned template version. Attributes, all `AttrValue::Text`:
//! - [`SYSTEM_KEY`]: the system element ID;
//! - [`PART_KIND_KEY`]: a [`PartKind`] key;
//! - [`PART_KEY`]: the base part ([`BasePart::part`]);
//! - [`PART_OF_KEY`]: the part it belongs to, if any ([`BasePart::part_of`]);
//! - [`TARGET_KEY`]: the ID of the part made in the project;
//! - [`TREE_KEY`]: the attack tree ID, for a tree node;
//! - one [`BaseField::key`] per base value.
//!
//! A link whose target is gone means "removed here". All links share the
//! kind cap `MAX_ELEMENTS_PER_KIND`; an edit that would pass it fails with
//! the model's error (intended).

use std::collections::{BTreeMap, HashMap, HashSet};

use aegis_model::library::{ItemKind, ItemNode, LibraryItem, LibraryPack, Switch, SystemTemplate};
use aegis_model::{AssetId, ComponentId, ConditionId, ElementRef, InterfaceId, ThreatId};
use aegis_model::{
    AttrValue, Element, ElementId, ElementKind, GateKind, MAX_ATTRIBUTE_TEXT_CHARS, Methodology,
    Node, NodeId, NodeIdx, Op, Project, PropertySet, Provenance, StepTarget, TreeId, TreeIdx,
};

use crate::commands::EditError;
use crate::i18n::Language;
use crate::phrase::Phrase;
use crate::view::Selection;

/// Attribute key of the system a base link belongs to.
pub const SYSTEM_KEY: &str = "system";
/// Attribute key of the kind of the base part.
pub const PART_KIND_KEY: &str = "part-kind";
/// Attribute key of the base part.
pub const PART_KEY: &str = "part";
/// Attribute key of the part the base part belongs to.
pub const PART_OF_KEY: &str = "part-of";
/// Attribute key of the part made in the project.
pub const TARGET_KEY: &str = "target";
/// Attribute key of the attack tree of a node.
pub const TREE_KEY: &str = "tree";

/// Most characters of a pack key shown in an error (lesson L33).
const MAX_KEY_SHOWN: usize = 64;

/// The kind of a base part.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PartKind {
    /// A component of the item skeleton.
    Component,
    /// An interface of a component.
    Interface,
    /// A typical asset.
    Asset,
    /// A typical threat.
    Threat,
    /// A node of a threat's base attack tree.
    Node,
}

impl PartKind {
    /// The attribute value of this kind.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Component => "component",
            Self::Interface => "interface",
            Self::Asset => "asset",
            Self::Threat => "threat",
            Self::Node => "node",
        }
    }

    /// The kind with this attribute value.
    #[must_use]
    pub fn from_key(key: &str) -> Option<Self> {
        [
            Self::Component,
            Self::Interface,
            Self::Asset,
            Self::Threat,
            Self::Node,
        ]
        .into_iter()
        .find(|k| k.key() == key)
    }
}

/// One base value of a part.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BaseField {
    /// The name (a node's label).
    Name,
    /// A node's gate, as [`gate_key`].
    Gate,
    /// A step's attack type key.
    AttackType,
    /// An asset's security property keys, joined with `,`.
    Properties,
    /// An interface's kind key.
    Kind,
    /// A threat's category key.
    Category,
}

impl BaseField {
    /// The attribute key of this value.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Name => "base-name",
            Self::Gate => "base-gate",
            Self::AttackType => "base-attack-type",
            Self::Properties => "base-properties",
            Self::Kind => "base-kind",
            Self::Category => "base-category",
        }
    }

    /// The values a part of this kind can have.
    #[must_use]
    pub fn fields(kind: PartKind) -> &'static [BaseField] {
        match kind {
            PartKind::Component => &[Self::Name],
            PartKind::Interface => &[Self::Name, Self::Kind],
            PartKind::Asset => &[Self::Name, Self::Properties],
            PartKind::Threat => &[Self::Name, Self::Category],
            PartKind::Node => &[Self::Name, Self::Gate, Self::AttackType],
        }
    }
}

/// A gate as the pack spells it.
#[must_use]
pub const fn gate_key(g: GateKind) -> &'static str {
    match g {
        GateKind::And => "and",
        GateKind::Or => "or",
        GateKind::SeqAnd => "seq_and",
    }
}

/// One part of a template with its base values. An absent value means none;
/// a value is never empty.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BasePart {
    /// The kind of part.
    pub kind: PartKind,
    /// The part: a name, or for a node its key or index path.
    pub part: String,
    /// The part it belongs to: an interface's component, a node's threat.
    pub part_of: Option<String>,
    /// The base values.
    pub values: BTreeMap<BaseField, String>,
}

/// The error for a key this methodology does not have, the key cut short (L33).
pub(crate) fn lacks(what: &'static str, key: &str) -> EditError {
    let key: String = key.chars().take(MAX_KEY_SHOWN).collect();
    EditError::Library(
        Phrase::new("library-methodology-lacks")
            .with_phrase("what", Phrase::new(what))
            .with("key", key),
    )
}

impl BasePart {
    /// Base value `f`, or `""`.
    fn value(&self, f: BaseField) -> &str {
        self.values.get(&f).map_or("", String::as_str)
    }
}

/// A part with its values; empty values are left out.
fn part(kind: PartKind, name: &str, of: Option<&str>, values: &[(BaseField, &str)]) -> BasePart {
    BasePart {
        kind,
        part: name.to_owned(),
        part_of: of.map(str::to_owned),
        values: values
            .iter()
            .filter(|(_, v)| !v.is_empty())
            .map(|&(f, v)| (f, v.to_owned()))
            .collect(),
    }
}

/// Pushes the nodes of a tree in pre-order, without recursion.
fn push_nodes(out: &mut Vec<BasePart>, m: &Methodology, root: &ItemNode, threat: &str) {
    let mut stack = vec![(root, "@".to_owned())];
    while let Some((node, path)) = stack.pop() {
        let gate = node.gate.map_or("", gate_key);
        let attack = node
            .attack_type
            .as_deref()
            .filter(|k| m.attack_type(k).is_some());
        let values = [
            (BaseField::Name, node.label.as_str()),
            (BaseField::Gate, gate),
            (BaseField::AttackType, attack.unwrap_or("")),
        ];
        let name = node.key.as_deref().unwrap_or(&path);
        out.push(part(PartKind::Node, name, Some(threat), &values));
        for (i, c) in node.children.iter().enumerate().rev() {
            let sep = if path == "@" { "" } else { "." };
            stack.push((c, format!("{path}{sep}{i}")));
        }
    }
}

/// The parts of system template `item` of `pack` with their base values, as
/// this project's methodology applies them: each component then its
/// interfaces, the assets, the threats, then the nodes of each threat's base
/// tree in pre-order. Time O(parts).
///
/// # Errors
///
/// [`EditError::Missing`] if the item is gone; [`EditError::Library`] if it
/// is not a system template, names a tree item, property, interface kind or
/// threat category the pack or methodology does not have, or a value is
/// over 256 characters.
pub fn base_parts(
    project: &Project,
    pack: &LibraryPack,
    item: usize,
) -> Result<Vec<BasePart>, EditError> {
    let it = pack.items().get(item).ok_or(EditError::Missing)?;
    let (ItemKind::System, Some(template)) = (&it.kind, &it.system) else {
        return Err(EditError::Library(
            "this item is not a system template".into(),
        ));
    };
    let trees = threat_trees(pack, template)?;
    template_parts(project, template, &trees)
}

type ThreatTree<'a> = (usize, &'a ItemNode);

fn threat_trees<'a>(
    pack: &'a LibraryPack,
    template: &SystemTemplate,
) -> Result<Vec<Option<ThreatTree<'a>>>, EditError> {
    template
        .threats
        .iter()
        .map(|t| {
            let Some(id) = &t.tree else { return Ok(None) };
            let (i, item) = pack.item_by_id(id).ok_or_else(|| {
                EditError::Library("the template's base attack tree is not in the pack".into())
            })?;
            Ok(Some((i, &item.tree)))
        })
        .collect()
}

fn template_parts(
    project: &Project,
    template: &SystemTemplate,
    trees: &[Option<ThreatTree<'_>>],
) -> Result<Vec<BasePart>, EditError> {
    use BaseField::{Category, Kind, Name, Properties};
    let m: &Methodology = project.methodology();
    let mut out = Vec::new();
    for c in &template.components {
        out.push(part(PartKind::Component, &c.name, None, &[(Name, &c.name)]));
        for i in &c.interfaces {
            m.interface_kind(&i.kind)
                .ok_or_else(|| lacks("vocab-interface-kind", &i.kind))?;
            let values = [(Name, i.name.as_str()), (Kind, &i.kind)];
            out.push(part(PartKind::Interface, &i.name, Some(&c.name), &values));
        }
    }
    for a in &template.assets {
        let set = a
            .properties
            .iter()
            .map(|k| m.property(k).ok_or_else(|| lacks("vocab-property", k)))
            .collect::<Result<PropertySet, EditError>>()?;
        let keys: Vec<&str> = set.iter().filter_map(|p| m.property_key(p)).collect();
        let values = [(Name, a.name.as_str()), (Properties, &keys.join(","))];
        out.push(part(PartKind::Asset, &a.name, None, &values));
    }
    for t in &template.threats {
        m.threat_category(&t.category)
            .ok_or_else(|| lacks("vocab-threat-category", &t.category))?;
        let values = [(Name, t.name.as_str()), (Category, &t.category)];
        out.push(part(PartKind::Threat, &t.name, None, &values));
    }
    for (t, tree) in template.threats.iter().zip(trees) {
        if let Some((_, root)) = tree {
            push_nodes(&mut out, m, root, &t.name);
        }
    }
    let long = |s: &str| s.chars().count() > MAX_ATTRIBUTE_TEXT_CHARS;
    let too_long = |p: &BasePart| {
        long(&p.part)
            || p.part_of.as_deref().is_some_and(long)
            || p.values.values().any(|v| long(v))
    };
    if out.iter().any(too_long) {
        return Err(EditError::Library("a base value is too long".into()));
    }
    Ok(out)
}

/// The ops that write the base link of `part` of `system`, made as `target`
/// (job 212b): the link element named after the part, then its attributes.
///
/// # Errors
///
/// [`EditError::Library`] if `target` is not a component, interface, asset,
/// threat or tree node, or the part has no name.
pub(crate) fn link_ops(
    system: ElementId,
    part: &BasePart,
    target: Selection,
    provenance: &Provenance,
) -> Result<Vec<Op>, EditError> {
    let (target, tree) = match target {
        Selection::Component(id) => (id.to_string(), None),
        Selection::Interface(id) => (id.to_string(), None),
        Selection::Asset(id) => (id.to_string(), None),
        Selection::Threat(id) => (id.to_string(), None),
        Selection::TreeNode(tree, node) => (node.to_string(), Some(tree.to_string())),
        _ => {
            return Err(EditError::Library(
                "this element cannot have a base link".into(),
            ));
        }
    };
    let name = part
        .values
        .get(&BaseField::Name)
        .ok_or_else(|| EditError::Library("a base part has no name".into()))?;
    let id = ElementId::new_v7();
    let mut ops = vec![Op::AddElement {
        id,
        kind: ElementKind::BaseLink,
        name: name.as_str().into(),
        provenance: provenance.clone(),
    }];
    let mut attrs: Vec<(&str, String)> = vec![
        (SYSTEM_KEY, system.to_string()),
        (PART_KIND_KEY, part.kind.key().to_owned()),
        (PART_KEY, part.part.clone()),
    ];
    if let Some(of) = &part.part_of {
        attrs.push((PART_OF_KEY, of.clone()));
    }
    attrs.push((TARGET_KEY, target));
    if let Some(tree) = tree {
        attrs.push((TREE_KEY, tree));
    }
    attrs.extend(part.values.iter().map(|(f, v)| (f.key(), v.clone())));
    ops.extend(
        attrs
            .into_iter()
            .map(|(key, value)| Op::SetElementAttribute {
                id,
                key: key.into(),
                value: Some(AttrValue::Text(value.into())),
                provenance: provenance.clone(),
            }),
    );
    Ok(ops)
}

/// The ops that remove base link `link`: clear each attribute, then remove
/// the element. Empty if the link is gone.
pub(crate) fn remove_link_ops(
    project: &Project,
    link: ElementId,
    provenance: &Provenance,
) -> Vec<Op> {
    let Some(el) = project.element(link) else {
        return Vec::new();
    };
    let mut ops: Vec<Op> = el
        .attributes()
        .iter()
        .map(|(key, _)| Op::SetElementAttribute {
            id: link,
            key: key.clone(),
            value: None,
            provenance: provenance.clone(),
        })
        .collect();
    ops.push(Op::RemoveElement { id: link });
    ops
}

/// The ops that remove every base link of `system`. Time O(links).
pub(crate) fn remove_links_ops(
    project: &Project,
    system: ElementId,
    provenance: &Provenance,
) -> Vec<Op> {
    let system = system.to_string();
    let links: Vec<ElementId> = project
        .elements(ElementKind::BaseLink)
        .filter(
            |(_, e)| matches!(e.attribute(SYSTEM_KEY), Some(AttrValue::Text(t)) if **t == *system),
        )
        .map(|(id, _)| id)
        .collect();
    links
        .into_iter()
        .flat_map(|l| remove_link_ops(project, l, provenance))
        .collect()
}

/// A base link as read from the project (job 212c).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BaseLink {
    /// The link element.
    pub id: ElementId,
    /// The system it belongs to.
    pub system: ElementId,
    /// The kind of part.
    pub kind: PartKind,
    /// The base part ([`BasePart::part`]).
    pub part: String,
    /// The part it belongs to ([`BasePart::part_of`]).
    pub part_of: Option<String>,
    /// The part made in the project.
    pub target: Selection,
    /// The base values of the part's fields.
    pub base: BTreeMap<BaseField, String>,
}

/// The text attribute `key` of `e`.
fn text_attr<'a>(e: &'a Element, key: &str) -> Option<&'a str> {
    match e.attribute(key)? {
        AttrValue::Text(t) => Some(t),
        _ => None,
    }
}

/// The base link in element `id`, if it parses and its system is live.
fn parse_link(project: &Project, id: ElementId, e: &Element) -> Option<BaseLink> {
    let system: ElementId = text_attr(e, SYSTEM_KEY)?.parse().ok()?;
    (project.element(system)?.kind() == ElementKind::System).then_some(())?;
    let kind = PartKind::from_key(text_attr(e, PART_KIND_KEY)?)?;
    let t = text_attr(e, TARGET_KEY)?;
    let target = match kind {
        PartKind::Component => Selection::Component(t.parse().ok()?),
        PartKind::Interface => Selection::Interface(t.parse().ok()?),
        PartKind::Asset => Selection::Asset(t.parse().ok()?),
        PartKind::Threat => Selection::Threat(t.parse().ok()?),
        PartKind::Node => {
            Selection::TreeNode(text_attr(e, TREE_KEY)?.parse().ok()?, t.parse().ok()?)
        }
    };
    let base = BaseField::fields(kind)
        .iter()
        .filter_map(|&f| text_attr(e, f.key()).map(|v| (f, v.to_owned())))
        .collect();
    Some(BaseLink {
        id,
        system,
        kind,
        part: text_attr(e, PART_KEY)?.to_owned(),
        part_of: text_attr(e, PART_OF_KEY).map(str::to_owned),
        target,
        base,
    })
}

/// Every base link of a live system, in element order; a link that does not
/// parse is skipped. Time O(links).
#[must_use]
pub fn base_links(project: &Project) -> Vec<BaseLink> {
    project
        .elements(ElementKind::BaseLink)
        .filter_map(|(id, e)| parse_link(project, id, e))
        .collect()
}

/// The live node `id` of tree `tree`.
fn live_node(project: &Project, tree: TreeId, id: NodeId) -> Option<(TreeIdx, NodeIdx, &Node)> {
    let ti = project.attack_tree_idx(&tree)?;
    let t = project.attack_tree(ti)?;
    let ni = t.idx_of(&id)?;
    Some((ti, ni, t.get(ni)?))
}

/// Whether the part made from `link` is still there.
#[must_use]
pub fn target_live(project: &Project, link: &BaseLink) -> bool {
    local_value(project, link, BaseField::Name).is_some()
}

/// The live value of `field` of the target of `link`, in the form of the
/// base value; `None` when the target is gone. Time O(log n).
#[must_use]
pub fn local_value(project: &Project, link: &BaseLink, field: BaseField) -> Option<Option<String>> {
    use BaseField::{AttackType, Category, Gate, Kind, Name, Properties};
    let m = project.methodology();
    let s = |v: &str| Some(v.to_owned());
    Some(match link.target {
        Selection::Component(id) => {
            let c = project.component(project.component_idx(&id)?)?;
            (field == Name).then(|| c.name().to_owned())
        }
        Selection::Interface(id) => {
            let i = project.interface(project.interface_idx(&id)?)?;
            match field {
                Name => s(i.name()),
                Kind => m.interface_kind_key(i.kind()).map(str::to_owned),
                _ => None,
            }
        }
        Selection::Asset(id) => {
            let a = project.asset_idx(&id).and_then(|i| project.asset(i))?;
            match field {
                Name => s(a.name()),
                Properties => {
                    let keys: Vec<&str> = a
                        .properties()
                        .iter()
                        .filter_map(|p| m.property_key(p))
                        .collect();
                    (!keys.is_empty()).then(|| keys.join(","))
                }
                _ => None,
            }
        }
        Selection::Threat(id) => {
            let t = project.threat_scenario(project.threat_scenario_idx(&id)?)?;
            match field {
                Name => s(t.name()),
                Category => m.threat_category_key(t.category()).map(str::to_owned),
                _ => None,
            }
        }
        Selection::TreeNode(tree, id) => {
            let (ti, ni, n) = live_node(project, tree, id)?;
            match field {
                Name => s(n.label()),
                Gate => n.gate_kind().map(|g| gate_key(g).to_owned()),
                AttackType => project
                    .step_attack_type(ti, ni)
                    .and_then(|a| m.attack_type_key(a))
                    .map(str::to_owned),
                _ => None,
            }
        }
        _ => return None,
    })
}

/// Whether a part still has its base values.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BaseMark {
    /// Every tracked value equals the base.
    Inherited,
    /// Some value differs, or a tree lost or gained nodes.
    Overridden,
}

impl BaseMark {
    /// Fluent key for the short status shown in views and reports.
    #[must_use]
    pub const fn text_key(self) -> &'static str {
        match self {
            Self::Inherited => "base-status-inherited",
            Self::Overridden => "base-status-overridden",
        }
    }

    /// `Overridden` when `changed`.
    const fn of(changed: bool) -> Self {
        if changed {
            Self::Overridden
        } else {
            Self::Inherited
        }
    }
}

/// One value changed from the base.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldOverride {
    /// The base link.
    pub link: ElementId,
    /// The value.
    pub field: BaseField,
    /// The base value.
    pub base: Option<String>,
    /// The value in the project.
    pub local: Option<String>,
}

/// How a part made from a template differs from its base.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BaseInfo {
    /// The system the part belongs to.
    pub system: ElementId,
    /// The pinned template (`"<pack id>/<item id>"`).
    pub template: String,
    /// The pinned pack version.
    pub version: String,
    /// Inherited or overridden.
    pub mark: BaseMark,
    /// The changed values, in field order (for a tree, in link order).
    pub overrides: Vec<FieldOverride>,
    /// For a tree: the base names of nodes removed here.
    pub removed: Vec<String>,
    /// Base link IDs in the same order as the removed names.
    pub removed_links: Vec<ElementId>,
    /// For a tree: nodes with no base link.
    pub own: usize,
}

/// Missing non-node parts owned by a system, in base link order.
#[must_use]
pub fn missing_system_parts(project: &Project, system: ElementId) -> Vec<BaseLink> {
    base_links(project)
        .into_iter()
        .filter(|l| l.system == system && l.kind != PartKind::Node && !target_live(project, l))
        .collect()
}

/// Local leaf steps that can be reset in a live inherited tree.
#[must_use]
pub fn resettable_tree_steps(project: &Project, tree: TreeId) -> Vec<(NodeId, String)> {
    let Some(t) = project
        .attack_tree_idx(&tree)
        .and_then(|i| project.attack_tree(i))
    else {
        return Vec::new();
    };
    let linked: HashSet<_> = base_links(project)
        .into_iter()
        .filter_map(|l| match l.target {
            Selection::TreeNode(id, node) if id == tree => Some(node),
            _ => None,
        })
        .collect();
    if !linked.iter().any(|id| t.idx_of(id).is_some()) {
        return Vec::new();
    }
    t.iter()
        .filter(|(i, id, n)| {
            *i != t.root()
                && !linked.contains(id)
                && n.gate_kind().is_none()
                && t.children(*i).is_empty()
                && t.parents(*i).count() == 1
        })
        .map(|(_, id, n)| (id, n.label().to_owned()))
        .collect()
}

pub(crate) fn reset_own_step_ops(
    project: &Project,
    tree: TreeId,
    node: NodeId,
    p: &Provenance,
) -> Result<Vec<Op>, EditError> {
    if !resettable_tree_steps(project, tree)
        .iter()
        .any(|(id, _)| *id == node)
    {
        return Err(EditError::Library(
            "only a local leaf with one parent can be reset in an inherited tree".into(),
        ));
    }
    crate::tree_diff::remove_node_ops(project, tree, node, p)
}

/// The fields of the live target of `link` that differ from the base.
fn field_overrides(project: &Project, link: &BaseLink) -> Vec<FieldOverride> {
    BaseField::fields(link.kind)
        .iter()
        .filter_map(|&field| {
            let local = local_value(project, link, field)?;
            let base = link.base.get(&field).cloned();
            (base != local).then_some(FieldOverride {
                link: link.id,
                field,
                base,
                local,
            })
        })
        .collect()
}

/// The nodes of tree `tree` that are not in `linked`; 0 if the tree is gone.
fn own_nodes(project: &Project, tree: TreeId, linked: &HashSet<NodeId>) -> usize {
    project
        .attack_tree_idx(&tree)
        .and_then(|i| project.attack_tree(i))
        .map_or(0, |t| {
            t.iter().filter(|(_, id, _)| !linked.contains(id)).count()
        })
}

/// How `sel` differs from its base: for the live target of a link, its
/// changed fields; for a tree with node links, the changes of all its nodes
/// plus removed and own nodes. `None` for anything else. Time O(links + n).
#[must_use]
pub fn base_info(project: &Project, sel: Selection) -> Option<BaseInfo> {
    let links = base_links(project);
    let mut removed_links = Vec::new();
    let (system, overrides, removed, own) = if let Selection::Tree(tree) = sel {
        let nodes: Vec<&BaseLink> = links
            .iter()
            .filter(|l| matches!(l.target, Selection::TreeNode(t, _) if t == tree))
            .collect();
        let system = nodes.first()?.system;
        let mut overrides = Vec::new();
        let mut removed = Vec::new();
        let mut linked = HashSet::new();
        for l in nodes {
            if target_live(project, l) {
                overrides.extend(field_overrides(project, l));
                if let Selection::TreeNode(_, n) = l.target {
                    linked.insert(n);
                }
            } else {
                removed_links.push(l.id);
                removed.push(l.base.get(&BaseField::Name).unwrap_or(&l.part).clone());
            }
        }
        let own = own_nodes(project, tree, &linked);
        (system, overrides, removed, own)
    } else {
        let l = links
            .iter()
            .find(|l| l.target == sel && target_live(project, l))?;
        (l.system, field_overrides(project, l), Vec::new(), 0)
    };
    let (template, version) = crate::templates::template_of(project, system).unwrap_or_default();
    let changed = !overrides.is_empty() || !removed.is_empty() || own > 0;
    Some(BaseInfo {
        system,
        template,
        version,
        mark: BaseMark::of(changed),
        overrides,
        removed,
        removed_links,
        own,
    })
}

/// The mark of every live target of a link and of every tree with node
/// links. Time O(links + tree nodes).
#[must_use]
pub fn base_marks(project: &Project) -> HashMap<Selection, BaseMark> {
    let mut marks: HashMap<Selection, BaseMark> = HashMap::new();
    let mut trees: HashMap<TreeId, (bool, HashSet<NodeId>)> = HashMap::new();
    for l in base_links(project) {
        let live = target_live(project, &l);
        let changed = live && !field_overrides(project, &l).is_empty();
        if live && (changed || !marks.contains_key(&l.target)) {
            marks.insert(l.target, BaseMark::of(changed));
        }
        if let Selection::TreeNode(t, n) = l.target {
            let entry = trees.entry(t).or_default();
            entry.0 |= changed || !live;
            if live {
                entry.1.insert(n);
            }
        }
    }
    for (t, (changed, linked)) in trees {
        if project.attack_tree_idx(&t).is_none() {
            continue;
        }
        let changed = changed || own_nodes(project, t, &linked) > 0;
        marks.insert(Selection::Tree(t), BaseMark::of(changed));
    }
    marks
}

/// A gate by its pack key.
fn gate_from_key(key: &str) -> Option<GateKind> {
    [GateKind::And, GateKind::Or, GateKind::SeqAnd]
        .into_iter()
        .find(|g| gate_key(*g) == key)
}

/// The op that sets the gate of node `id` of `tree` to `gate`.
fn gate_op(
    node: &Node,
    tree: TreeId,
    id: NodeId,
    gate: Option<GateKind>,
    provenance: Provenance,
) -> Result<Op, EditError> {
    match (gate, node.gate_kind()) {
        (Some(gate), Some(_)) => Ok(Op::SetTreeNodeGate {
            tree,
            id,
            gate,
            provenance,
        }),
        _ if node.children().is_empty() => Ok(Op::SetTreeNodeKind {
            tree,
            id,
            gate,
            provenance,
        }),
        _ => Err(EditError::Library(
            "a gate with steps below it cannot become a step".into(),
        )),
    }
}

/// The op that sets `field` of the target of `link` to `value`; empty if it
/// already has it.
///
/// # Errors
///
/// [`EditError::Missing`] if the target is gone; [`EditError::Library`] if
/// the part has no such field, a name is `None`, a key is not in the
/// methodology, or a gate with children would become a step.
pub(crate) fn set_field_ops(
    project: &Project,
    link: &BaseLink,
    field: BaseField,
    value: Option<&str>,
    provenance: &Provenance,
) -> Result<Vec<Op>, EditError> {
    use BaseField::{AttackType, Category, Gate, Kind, Name, Properties};
    let no_base = || EditError::Library("this field has no base value here".into());
    let local = local_value(project, link, field).ok_or(EditError::Missing)?;
    if !BaseField::fields(link.kind).contains(&field) {
        return Err(no_base());
    }
    if local.as_deref() == value {
        return Ok(Vec::new());
    }
    let m = project.methodology();
    let text = || value.ok_or_else(no_base);
    let p = provenance.clone();
    let op = match (link.target, field) {
        (Selection::Component(id), Name) => Op::RenameComponent {
            id,
            name: text()?.into(),
            provenance: p,
        },
        (Selection::Interface(id), Name) => Op::RenameInterface {
            id,
            name: text()?.into(),
            provenance: p,
        },
        (Selection::Interface(id), Kind) => Op::SetInterfaceKind {
            id,
            kind: m.interface_kind(text()?).ok_or_else(no_base)?,
            provenance: p,
        },
        (Selection::Asset(id), Name) => Op::RenameAsset {
            id,
            name: text()?.into(),
            provenance: p,
        },
        (Selection::Asset(id), Properties) => Op::SetAssetProperties {
            id,
            properties: text()?
                .split(',')
                .map(|k| m.property(k).ok_or_else(no_base))
                .collect::<Result<PropertySet, EditError>>()?,
            provenance: p,
        },
        (Selection::Threat(id), Name) => Op::RenameThreatScenario {
            id,
            name: text()?.into(),
            provenance: p,
        },
        (Selection::Threat(id), Category) => Op::SetThreatCategory {
            id,
            category: m.threat_category(text()?).ok_or_else(no_base)?,
            provenance: p,
        },
        (Selection::TreeNode(tree, id), Name) => Op::RenameTreeNode {
            tree,
            id,
            label: text()?.into(),
            provenance: p,
        },
        (Selection::TreeNode(tree, id), Gate) => {
            let (_, _, node) = live_node(project, tree, id).ok_or(EditError::Missing)?;
            let gate = value
                .map(|v| gate_from_key(v).ok_or_else(no_base))
                .transpose()?;
            gate_op(node, tree, id, gate, p)?
        }
        (Selection::TreeNode(tree, id), AttackType) => Op::SetStepAttackType {
            target: StepTarget::Step(tree, id),
            attack_type: value
                .map(|v| m.attack_type(v).ok_or_else(no_base))
                .transpose()?,
            provenance: p,
        },
        _ => return Err(no_base()),
    };
    Ok(vec![op])
}

/// The op that sets `field` of the target of base link `link` back to its
/// base value (job 212c).
///
/// # Errors
///
/// [`EditError::Missing`] if the link or its target is gone; else as
/// [`set_field_ops`].
pub(crate) fn reset_ops(
    project: &Project,
    link: ElementId,
    field: BaseField,
    provenance: &Provenance,
) -> Result<Vec<Op>, EditError> {
    let link = project
        .element(link)
        .filter(|e| e.kind() == ElementKind::BaseLink)
        .and_then(|e| parse_link(project, link, e))
        .ok_or(EditError::Missing)?;
    let value = link.base.get(&field).map(String::as_str);
    set_field_ops(project, &link, field, value, provenance)
}

/// What the Base changed review does with one row (job 212e).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ReviewKind {
    /// The value was never changed here; it takes the new base value.
    Update,
    /// The value changed here and in the base; the user decides.
    Conflict,
    /// The part is gone from the base; it stays as the user's own.
    Removed,
    /// The part is new in the base (slice 212f).
    Added,
    /// The part is new in the base but cannot be added (slice 212f).
    Blocked,
}

/// One row of the Base changed review.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewRow {
    /// The base link, if the part has one.
    pub link: Option<ElementId>,
    /// The kind of part.
    pub kind: PartKind,
    /// The element's live name, else the base name.
    pub label: String,
    /// The changed value; `None` for a whole part.
    pub field: Option<BaseField>,
    /// The base value at the pinned version.
    pub old_base: Option<String>,
    /// The base value at the new version.
    pub new_base: Option<String>,
    /// The value in the project.
    pub local: Option<String>,
    /// What applying the review does.
    pub review: ReviewKind,
}

/// The Base changed review of a system against a template version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BaseReview {
    /// The system.
    pub system: ElementId,
    /// The template's item name in the pack.
    pub template: String,
    /// The pinned version.
    pub from: String,
    /// The pack's version.
    pub to: String,
    /// Matched rows in base part order, then removals, new answers and additions.
    pub rows: Vec<ReviewRow>,
}

/// A live base link matched to its part in the new base, if any.
struct Matched {
    link: BaseLink,
    part: Option<usize>,
}

/// A review with what applying it works from.
struct Reviewed<'a> {
    review: BaseReview,
    parts: Vec<BasePart>,
    matched: Vec<Matched>,
    /// The `(row, part)` of each `Added` row (slice 212f).
    added: Vec<(usize, usize)>,
    extras: Vec<Extra<'a>>,
    /// The system's live answer conditions and the answers to make.
    map: BTreeMap<String, ConditionId>,
    switches: Vec<Switch>,
    index: HashMap<PartKey, usize>,
    /// The live targets of the matched links, by part.
    live: HashMap<usize, Selection>,
}

/// A base part as a base link names it.
type PartKey = (PartKind, String, Option<String>);

fn key_of(p: &BasePart) -> PartKey {
    (p.kind, p.part.clone(), p.part_of.clone())
}

fn link_key(l: &BaseLink) -> PartKey {
    (l.kind, l.part.clone(), l.part_of.clone())
}

/// What adding a base part needs beyond its values (slice 212f).
struct Extra<'a> {
    /// The owning component, asset, threat or parent node.
    on: Option<usize>,
    /// An interface's switch keys; for a node, those of every gate above it.
    needs: Vec<&'a str>,
    /// For a node: its pack node, index path and place under its parent.
    node: Option<(&'a ItemNode, String, u32)>,
    tree: Option<ThreatTree<'a>>,
}

/// One [`Extra`] per part, in [`base_parts`] order.
fn extras<'a>(t: &'a SystemTemplate, trees: &[Option<ThreatTree<'a>>]) -> Vec<Extra<'a>> {
    let strs = |v: &'a [String]| v.iter().map(String::as_str).collect::<Vec<_>>();
    let bare = |on| Extra {
        on,
        needs: Vec::new(),
        node: None,
        tree: None,
    };
    let mut out = Vec::new();
    let mut comps: HashMap<&str, usize> = HashMap::new();
    for c in &t.components {
        comps.entry(c.name.as_str()).or_insert(out.len());
        let on = Some(out.len());
        out.push(bare(None));
        for i in &c.interfaces {
            let needs = strs(&i.needs);
            out.push(Extra { needs, ..bare(on) });
        }
    }
    let mut assets = HashMap::new();
    for a in &t.assets {
        assets.insert(a.name.as_str(), out.len());
        out.push(bare(comps.get(a.component.as_str()).copied()));
    }
    let first_threat = out.len();
    for (th, &tree) in t.threats.iter().zip(trees) {
        out.push(Extra {
            tree,
            ..bare(assets.get(th.asset.as_str()).copied())
        });
    }
    for (i, tree) in trees.iter().enumerate() {
        let Some((_, root)) = tree else { continue };
        let mut stack = vec![(*root, "@".to_owned(), Some(first_threat + i), 0, Vec::new())];
        while let Some((n, path, on, place, needs)) = stack.pop() {
            let mut below = needs.clone();
            below.extend(strs(&n.needs));
            let sep = if path == "@" { "" } else { "." };
            for (i, c) in n.children.iter().enumerate().rev() {
                let (at, me) = (format!("{path}{sep}{i}"), Some(out.len()));
                let p = u32::try_from(i).unwrap_or(u32::MAX);
                stack.push((c, at, me, p, below.clone()));
            }
            let node = Some((n, path, place));
            out.push(Extra {
                needs,
                node,
                ..bare(on)
            });
        }
    }
    out
}

/// The live and missing answers. A stale attribute still belongs to the user.
fn review_switches(
    project: &Project,
    system: &Element,
    template: &SystemTemplate,
) -> (BTreeMap<String, ConditionId>, Vec<Switch>) {
    let mut map = BTreeMap::new();
    let mut missing = Vec::new();
    for switch in template.switches() {
        let attr = crate::templates::switch_attribute_key(&switch.key);
        if system.attribute(&attr).is_none() {
            missing.push(switch);
        } else if let Some(id) = text_attr(system, &attr).and_then(|id| id.parse().ok())
            && project.condition_idx(&id).is_some()
        {
            map.insert(switch.key, id);
        }
    }
    (map, missing)
}

/// Whether every node of the branch under `n` has its switches answered.
fn branch_answered(n: &ItemNode, answered: &impl Fn(&str) -> bool) -> bool {
    let mut stack = vec![n];
    while let Some(n) = stack.pop() {
        if !n.needs.iter().all(|k| answered(k)) {
            return false;
        }
        stack.extend(&n.children);
    }
    true
}

/// Pushes the `Added` and `Blocked` rows of the unlinked base parts (212f).
fn added_rows(project: &Project, r: &mut Reviewed<'_>, linked: &HashSet<PartKey>) {
    use ReviewKind::{Added, Blocked};
    let planned: HashSet<&str> = r.switches.iter().map(|s| s.key.as_str()).collect();
    let answered = |key: &str| r.map.contains_key(key) || planned.contains(key);
    let mut made: HashSet<usize> = HashSet::new();
    for (i, (p, x)) in r.parts.iter().zip(&r.extras).enumerate() {
        if linked.contains(&key_of(p)) {
            continue;
        }
        let on = x.on.and_then(|j| r.parts.get(j));
        let on_live = x.on.and_then(|j| r.live.get(&j));
        let on_made = x.on.is_some_and(|j| made.contains(&j));
        let ok = x.needs.iter().all(|k| answered(k));
        let review = match p.kind {
            PartKind::Component => Added,
            PartKind::Interface if on_made && ok => continue,
            PartKind::Interface | PartKind::Asset if ok && (on_made || on_live.is_some()) => Added,
            PartKind::Threat
                if (on_made || matches!(on_live, Some(Selection::Asset(_))))
                    && x.tree
                        .is_none_or(|(_, root)| branch_answered(root, &answered)) =>
            {
                Added
            }
            PartKind::Node if on.is_some_and(|q| !linked.contains(&key_of(q))) => continue,
            PartKind::Node => {
                let gate_here = matches!(on_live, Some(Selection::TreeNode(t, n))
                    if live_node(project, *t, *n).is_some_and(|(_, _, n)| n.gate_kind().is_some()));
                let branch = x.node.as_ref().map(|b| b.0);
                let ok = ok && branch.is_some_and(|b| branch_answered(b, &answered));
                if gate_here && ok { Added } else { Blocked }
            }
            _ => Blocked,
        };
        if review == ReviewKind::Added {
            made.insert(i);
            r.added.push((r.review.rows.len(), i));
        }
        let name = p.values.get(&BaseField::Name).cloned();
        r.review.rows.push(ReviewRow {
            link: None,
            kind: p.kind,
            label: name.clone().unwrap_or_else(|| p.part.clone()),
            field: None,
            old_base: None,
            new_base: name,
            local: None,
            review,
        });
    }
}

fn pinned_item<'a>(pack: &'a LibraryPack, pinned: &str) -> Option<&'a LibraryItem> {
    let (pack_id, item_id) = pinned.split_once('/')?;
    let (_, item) = pack.item_by_id(item_id).filter(|_| pack_id == pack.id())?;
    (item.kind == ItemKind::System).then_some(item)
}

fn part_index(parts: &[BasePart]) -> HashMap<PartKey, usize> {
    parts
        .iter()
        .enumerate()
        .rev()
        .map(|(i, p)| (key_of(p), i))
        .collect()
}

/// The exact pinned template and its condition bindings for restoration.
struct Restore<'a> {
    parts: Vec<BasePart>,
    extras: Vec<Extra<'a>>,
    index: HashMap<PartKey, usize>,
    map: BTreeMap<String, ConditionId>,
    live: HashMap<usize, Selection>,
}

impl<'a> Restore<'a> {
    fn new(
        project: &Project,
        pack: &'a LibraryPack,
        system: ElementId,
        links: &[BaseLink],
    ) -> Result<Self, EditError> {
        let template = crate::templates::template_of(project, system)
            .filter(|(_, version)| version == pack.pack_version())
            .and_then(|(pin, _)| pinned_item(pack, &pin))
            .and_then(|item| item.system.as_ref())
            .ok_or_else(|| {
                EditError::Library(
                    "restoration requires the exact pinned library pack and template".into(),
                )
            })?;
        let trees = threat_trees(pack, template)?;
        let parts = template_parts(project, template, &trees)?;
        let index = part_index(&parts);
        let element = project.element(system).ok_or(EditError::Missing)?;
        let (map, _) = review_switches(project, element, template);
        let live = links
            .iter()
            .filter(|l| l.system == system && target_live(project, l))
            .filter_map(|l| Some((*index.get(&link_key(l))?, l.target)))
            .collect();
        Ok(Self {
            parts,
            extras: extras(template, &trees),
            index,
            map,
            live,
        })
    }

    fn restorable(&self, project: &Project, link: &BaseLink, i: usize) -> Result<(), EditError> {
        if self.live.contains_key(&i) {
            return Err(EditError::Library(
                "a restored part already has a live target".into(),
            ));
        }
        let x = &self.extras[i];
        let parent = x.on.and_then(|j| self.live.get(&j));
        let ready = match link.target {
            Selection::Component(_) => true,
            Selection::Interface(_) | Selection::Asset(_) => {
                matches!(parent, Some(Selection::Component(_)))
            }
            Selection::Threat(_) => matches!(parent, Some(Selection::Asset(_))),
            Selection::TreeNode(tree, _) => matches!(parent, Some(Selection::TreeNode(t, n))
                if *t == tree && live_node(project, *t, *n).is_some_and(|(_, _, n)| n.gate_kind().is_some())),
            _ => false,
        };
        if !ready {
            return Err(EditError::Library(
                "the inherited parent must be live before restoring this part".into(),
            ));
        }
        if let Some((_, path, _)) = &x.node {
            let below = |extra: &Extra<'_>| {
                extra.node.as_ref().is_some_and(|(_, child, _)| {
                    child
                        .strip_prefix(path.as_str())
                        .is_some_and(|suffix| suffix.starts_with('.'))
                })
            };
            if self
                .extras
                .iter()
                .enumerate()
                .skip(i + 1)
                .take_while(|(_, extra)| below(extra))
                .any(|(j, _)| self.live.contains_key(&j))
            {
                return Err(EditError::Library(
                    "a restored branch already has a live descendant".into(),
                ));
            }
        }
        let answered = |key: &str| self.map.contains_key(key);
        let branch = x
            .node
            .as_ref()
            .map(|(node, _, _)| *node)
            .or(x.tree.map(|(_, root)| root));
        if !x.needs.iter().all(|k| answered(k))
            || branch.is_some_and(|root| !branch_answered(root, &answered))
        {
            return Err(EditError::Library(
                "the restored part needs valid condition answers".into(),
            ));
        }
        Ok(())
    }
}

/// Removed nodes in a live tree whose base parent and answers permit restoration.
#[must_use]
pub fn missing_tree_parts(project: &Project, pack: &LibraryPack, tree: TreeId) -> Vec<BaseLink> {
    if project.attack_tree_idx(&tree).is_none() {
        return Vec::new();
    }
    let links = base_links(project);
    let in_tree = |l: &BaseLink| matches!(l.target, Selection::TreeNode(t, _) if t == tree);
    let Some(first) = links.iter().find(|l| in_tree(l)) else {
        return Vec::new();
    };
    let system = first.system;
    let Ok(restore) = Restore::new(project, pack, system, &links) else {
        return Vec::new();
    };
    links
        .into_iter()
        .filter(|l| {
            l.system == system
                && in_tree(l)
                && !target_live(project, l)
                && restore
                    .index
                    .get(&link_key(l))
                    .is_some_and(|&i| restore.restorable(project, l, i).is_ok())
        })
        .collect()
}

pub(crate) fn readd_part_ops(
    project: &Project,
    pack: &LibraryPack,
    link: ElementId,
    p: &Provenance,
    language: Language,
) -> Result<Vec<Op>, EditError> {
    let links = base_links(project);
    let link = links
        .iter()
        .find(|l| l.id == link && !target_live(project, l))
        .ok_or(EditError::Missing)?;
    let system = link.system;
    let r = Restore::new(project, pack, system, &links)?;
    let i = *r.index.get(&link_key(link)).ok_or_else(|| {
        EditError::Library("the missing part is absent from the pinned template".into())
    })?;
    r.restorable(project, link, i)?;
    let mut records: HashMap<usize, Vec<ElementId>> = HashMap::new();
    for dead in links
        .iter()
        .filter(|l| l.system == system && !target_live(project, l))
    {
        if let Some(&j) = r.index.get(&link_key(dead)) {
            records.entry(j).or_default().push(dead.id);
        }
    }
    Adding {
        system,
        parts: &r.parts,
        extras: &r.extras,
        index: &r.index,
        live: &r.live,
        map: &r.map,
        restoring: Some(&records),
        project,
        pack,
        prov: Provenance::catalog(p.actor(), p.timestamp_ms()),
        language,
    }
    .part_ops(i, &mut Made::default())
}

/// The review and the matched live links, or `None` (see [`base_review`]).
#[allow(clippy::too_many_lines)]
fn review_parts<'a>(
    project: &Project,
    pack: &'a LibraryPack,
    system: ElementId,
) -> Result<Option<Reviewed<'a>>, EditError> {
    let Some(element) = project
        .element(system)
        .filter(|e| e.kind() == ElementKind::System)
    else {
        return Ok(None);
    };
    let Some((pinned, from)) = crate::templates::template_of(project, system) else {
        return Ok(None);
    };
    let Some(it) = pinned_item(pack, &pinned) else {
        return Ok(None);
    };
    let links: Vec<BaseLink> = base_links(project)
        .into_iter()
        .filter(|l| l.system == system)
        .collect();
    if from == pack.pack_version() || links.is_empty() {
        return Ok(None);
    }
    let Some(template) = it.system.as_ref() else {
        return Ok(None);
    };
    let trees = threat_trees(pack, template)?;
    let parts = template_parts(project, template, &trees)?;
    let linked: HashSet<PartKey> = links.iter().map(link_key).collect();
    let index = part_index(&parts);
    let matched: Vec<Matched> = links
        .into_iter()
        .filter(|l| target_live(project, l))
        .map(|link| {
            let part = index.get(&link_key(&link)).copied();
            Matched { link, part }
        })
        .collect();
    let mut rows = Vec::new();
    let mut order: Vec<&Matched> = matched.iter().filter(|m| m.part.is_some()).collect();
    order.sort_by_key(|m| m.part);
    for m in order {
        let Some(p) = m.part.and_then(|i| parts.get(i)) else {
            continue;
        };
        let label = local_value(project, &m.link, BaseField::Name)
            .flatten()
            .or_else(|| m.link.base.get(&BaseField::Name).cloned())
            .unwrap_or_else(|| m.link.part.clone());
        for &field in BaseField::fields(m.link.kind) {
            let old = m.link.base.get(&field).cloned();
            let new = p.values.get(&field).cloned();
            if old == new {
                continue;
            }
            let local = local_value(project, &m.link, field).flatten();
            let review = if local == old {
                ReviewKind::Update
            } else if local == new {
                continue;
            } else {
                ReviewKind::Conflict
            };
            rows.push(ReviewRow {
                link: Some(m.link.id),
                kind: m.link.kind,
                label: label.clone(),
                field: Some(field),
                old_base: old,
                new_base: new,
                local,
                review,
            });
        }
    }
    for m in matched.iter().filter(|m| m.part.is_none()) {
        let label = local_value(project, &m.link, BaseField::Name)
            .flatten()
            .unwrap_or_else(|| m.link.part.clone());
        rows.push(ReviewRow {
            link: Some(m.link.id),
            kind: m.link.kind,
            label,
            field: None,
            old_base: None,
            new_base: None,
            local: None,
            review: ReviewKind::Removed,
        });
    }
    let (map, switches) = review_switches(project, element, template);
    for switch in &switches {
        // Answer rows are system-level updates with no base link or field.
        rows.push(ReviewRow {
            link: None,
            kind: PartKind::Component,
            label: switch.label.clone(),
            field: None,
            old_base: None,
            new_base: Some(switch.on.to_string()),
            local: None,
            review: ReviewKind::Update,
        });
    }
    let review = BaseReview {
        system,
        template: it.name.clone(),
        from,
        to: pack.pack_version().to_owned(),
        rows,
    };
    let live = matched
        .iter()
        .filter_map(|m| m.part.map(|i| (i, m.link.target)))
        .collect();
    let mut r = Reviewed {
        review,
        parts,
        added: Vec::new(),
        extras: extras(template, &trees),
        map,
        switches,
        index,
        live,
        matched,
    };
    added_rows(project, &mut r, &linked);
    Ok(Some(r))
}

/// The Base changed review of `system` against the template version in
/// `pack` (job 212e): `None` when the system is not live, was not made from
/// a template of this pack, already has this version or has no base links.
/// Time O(links + parts).
///
/// # Errors
///
/// As [`base_parts`].
pub fn base_review(
    project: &Project,
    pack: &LibraryPack,
    system: ElementId,
) -> Result<Option<BaseReview>, EditError> {
    Ok(review_parts(project, pack, system)?.map(|r| r.review))
}

/// The ops that apply the Base changed review of `system`: `take_base` has
/// one entry per row and says, for a `Conflict` row, to take the new base
/// value. Updates the base values of every matched link, removes the links
/// of removed parts (their elements stay) and pins the new version.
/// New answers are automatic. `Added` rows apply when selected and their
/// prerequisites are present or are also added in this batch.
///
/// # Errors
///
/// [`EditError::Library`] if there is nothing to review or `take_base` does
/// not fit the review; else as [`base_parts`] and [`set_field_ops`].
#[allow(clippy::too_many_lines)]
pub(crate) fn review_ops(
    project: &Project,
    pack: &LibraryPack,
    system: ElementId,
    take_base: &[bool],
    provenance: &Provenance,
    language: Language,
) -> Result<Vec<Op>, EditError> {
    let mut r = review_parts(project, pack, system)?
        .ok_or_else(|| EditError::Library("there is nothing to review".into()))?;
    let (review, parts, matched) = (&r.review, &r.parts, &r.matched);
    if take_base.len() != review.rows.len() {
        return Err(EditError::Library(
            "the review changed; open it again".into(),
        ));
    }
    let links: HashMap<ElementId, &BaseLink> =
        matched.iter().map(|m| (m.link.id, &m.link)).collect();
    let mut ops = Vec::new();
    for (row, &take) in review.rows.iter().zip(take_base) {
        let link = row.link.and_then(|id| links.get(&id));
        match (row.review, row.field, link) {
            (ReviewKind::Update, Some(f), Some(l)) | (ReviewKind::Conflict, Some(f), Some(l))
                if row.review == ReviewKind::Update || take =>
            {
                ops.extend(set_field_ops(
                    project,
                    l,
                    f,
                    row.new_base.as_deref(),
                    provenance,
                )?);
            }
            (ReviewKind::Removed, _, Some(l)) => {
                ops.extend(remove_link_ops(project, l.id, provenance));
            }
            _ => {}
        }
    }
    for m in matched {
        let Some(p) = m.part.and_then(|i| parts.get(i)) else {
            continue;
        };
        for &field in BaseField::fields(m.link.kind) {
            let new = p.values.get(&field);
            if m.link.base.get(&field) == new {
                continue;
            }
            ops.push(Op::SetElementAttribute {
                id: m.link.id,
                key: field.key().into(),
                value: new.map(|v| AttrValue::Text(v.as_str().into())),
                provenance: provenance.clone(),
            });
            if let (BaseField::Name, Some(name)) = (field, new) {
                ops.push(Op::RenameElement {
                    id: m.link.id,
                    name: name.as_str().into(),
                    provenance: provenance.clone(),
                });
            }
        }
    }
    let prov = Provenance::catalog(provenance.actor(), provenance.timestamp_ms());
    let name = project.element(system).ok_or(EditError::Missing)?.name();
    let description = crate::templates::answer_description(pack, &review.template, language);
    for switch in &r.switches {
        let (id, answer) =
            crate::templates::switch_answer_ops(system, name, &description, switch, &prov)?;
        r.map.insert(switch.key.clone(), id);
        ops.extend(answer);
    }
    let add = Adding {
        system,
        parts: &r.parts,
        extras: &r.extras,
        index: &r.index,
        live: &r.live,
        map: &r.map,
        restoring: None,
        project,
        pack,
        prov,
        language,
    };
    let mut made = Made::default();
    for &(row, i) in &r.added {
        let ready = r.extras[i]
            .on
            .is_none_or(|j| r.live.contains_key(&j) || made.parts.contains_key(&j));
        if take_base[row] && ready {
            ops.extend(add.part_ops(i, &mut made)?);
        }
    }
    ops.push(Op::SetElementAttribute {
        id: system,
        key: crate::templates::TEMPLATE_VERSION_KEY.into(),
        value: Some(AttrValue::Text(review.to.as_str().into())),
        provenance: provenance.clone(),
    });
    Ok(ops)
}

/// The targets and insertion state as the batch builds up.
#[derive(Default)]
struct Made {
    parts: HashMap<usize, Selection>,
    trees: HashMap<TreeId, crate::library::SubtreeAppend>,
    children: HashMap<(TreeId, NodeId), u32>,
}

/// What adding the parts of `Added` rows works from.
struct Adding<'a> {
    system: ElementId,
    parts: &'a [BasePart],
    extras: &'a [Extra<'a>],
    index: &'a HashMap<PartKey, usize>,
    live: &'a HashMap<usize, Selection>,
    map: &'a BTreeMap<String, ConditionId>,
    restoring: Option<&'a HashMap<usize, Vec<ElementId>>>,
    project: &'a Project,
    pack: &'a LibraryPack,
    prov: Provenance,
    /// The language of the notes on new trees.
    language: Language,
}

impl Adding<'_> {
    fn link_part(&self, i: usize, target: Selection) -> Result<Vec<Op>, EditError> {
        let mut ops = Vec::new();
        if let Some(records) = self.restoring {
            if self.live.contains_key(&i) {
                return Err(EditError::Library(
                    "a restored part already has a live target".into(),
                ));
            }
            if let Some(dead) = records.get(&i) {
                for &link in dead {
                    ops.extend(remove_link_ops(self.project, link, &self.prov));
                }
            }
        }
        ops.extend(link_ops(self.system, &self.parts[i], target, &self.prov)?);
        Ok(ops)
    }

    /// The live or newly created target of the part that part `i` hangs on.
    fn parent(&self, i: usize, made: &Made) -> Option<Selection> {
        let j = self.extras.get(i)?.on?;
        self.live.get(&j).or_else(|| made.parts.get(&j)).copied()
    }

    fn component(&self, i: usize, made: &Made) -> Result<ComponentId, EditError> {
        match self.parent(i, made) {
            Some(Selection::Component(id)) => Ok(id),
            _ => Err(EditError::Missing),
        }
    }

    /// The ops of new interface part `i` on `component`, with its link.
    fn interface_ops(&self, i: usize, component: ComponentId) -> Result<Vec<Op>, EditError> {
        let (Some(p), Some(x)) = (self.parts.get(i), self.extras.get(i)) else {
            return Err(EditError::Missing);
        };
        let m = self.project.methodology();
        let kind = m.interface_kind(p.value(BaseField::Kind));
        let (id, prov) = (InterfaceId::new_v7(), &self.prov);
        let mut ops = vec![Op::AddInterface {
            id,
            name: p.part.as_str().into(),
            component,
            kind: kind.ok_or(EditError::Missing)?,
            provenance: prov.clone(),
        }];
        for &condition in x.needs.iter().filter_map(|k| self.map.get(*k)) {
            ops.push(Op::NeedCondition {
                element: ElementRef::Interface(id),
                condition,
                provenance: prov.clone(),
            });
        }
        let sel = Selection::Interface(id);
        ops.extend(self.link_part(i, sel)?);
        Ok(ops)
    }

    /// The ops that add part `i` of an `Added` row with its base links.
    fn part_ops(&self, i: usize, made: &mut Made) -> Result<Vec<Op>, EditError> {
        let p = self.parts.get(i).ok_or(EditError::Missing)?;
        let (system, prov) = (self.system, &self.prov);
        let mut ops = Vec::new();
        match p.kind {
            PartKind::Component => {
                let id = ComponentId::new_v7();
                ops.push(Op::AddComponent {
                    id,
                    name: p.part.as_str().into(),
                    parent: None,
                    provenance: prov.clone(),
                });
                ops.push(Op::SetComponentSystem {
                    id,
                    system: Some(system),
                    provenance: prov.clone(),
                });
                ops.extend(self.link_part(i, Selection::Component(id))?);
                made.parts.insert(i, Selection::Component(id));
                for (j, y) in self.extras.iter().enumerate().skip(i + 1) {
                    if self.parts[j].kind != PartKind::Interface || y.on != Some(i) {
                        break;
                    }
                    let answered = y.needs.iter().all(|k| self.map.contains_key(*k));
                    if answered {
                        ops.extend(self.interface_ops(j, id)?);
                    }
                }
            }
            PartKind::Interface => ops.extend(self.interface_ops(i, self.component(i, made)?)?),
            PartKind::Asset => {
                let m = self.project.methodology();
                let keys = p.value(BaseField::Properties).split(',');
                let id = AssetId::new_v7();
                ops.push(Op::AddAsset {
                    id,
                    name: p.part.as_str().into(),
                    properties: keys.filter_map(|k| m.property(k)).collect(),
                    provenance: prov.clone(),
                });
                ops.push(Op::SetAssetComponent {
                    asset: id,
                    component: Some(self.component(i, made)?),
                    provenance: prov.clone(),
                });
                ops.extend(self.link_part(i, Selection::Asset(id))?);
                made.parts.insert(i, Selection::Asset(id));
            }
            PartKind::Node => ops.extend(self.node_ops(i, made)?),
            PartKind::Threat => ops.extend(self.threat_ops(i, made)?),
        }
        Ok(ops)
    }

    fn threat_ops(&self, i: usize, made: &Made) -> Result<Vec<Op>, EditError> {
        let p = &self.parts[i];
        let Some(Selection::Asset(asset)) = self.parent(i, made) else {
            return Err(EditError::Missing);
        };
        let category = self
            .project
            .methodology()
            .threat_category(p.value(BaseField::Category))
            .ok_or(EditError::Missing)?;
        let id = ThreatId::new_v7();
        let mut ops = vec![Op::AddThreatScenario {
            id,
            name: p.part.as_str().into(),
            asset,
            category,
            catalog_refs: vec![],
            damages: vec![],
            provenance: self.prov.clone(),
        }];
        ops.extend(self.link_part(i, Selection::Threat(id))?);
        if let Some((item, root)) = self.extras[i].tree {
            let root_key = (
                PartKind::Node,
                root.key.as_deref().unwrap_or("@").to_owned(),
                Some(p.part.clone()),
            );
            if self.restoring.is_some()
                && let Some(Selection::TreeNode(tree, _)) =
                    self.index.get(&root_key).and_then(|j| self.live.get(j))
            {
                ops.push(Op::SetThreatAttackTree {
                    threat: id,
                    tree: Some(*tree),
                    provenance: self.prov.clone(),
                });
                return Ok(ops);
            }
            let tree = TreeId::new_v7();
            let (tree_ops, nodes) = crate::library::template_tree_ops(
                self.project,
                self.pack,
                item,
                tree,
                id,
                self.map,
                self.prov.actor(),
                self.prov.timestamp_ms(),
                self.language,
            )?;
            ops.extend(tree_ops);
            self.link_nodes(&mut ops, tree, Some(p.part.clone()), nodes)?;
        }
        Ok(ops)
    }

    /// The ops of the new base branch at part `i`, with a link per node.
    fn node_ops(&self, i: usize, made: &mut Made) -> Result<Vec<Op>, EditError> {
        use std::collections::hash_map::Entry;

        let (p, x) = (&self.parts[i], &self.extras[i]);
        let (Some(Selection::TreeNode(tree, parent)), Some((node, path, place))) =
            (self.parent(i, made), &x.node)
        else {
            return Err(EditError::Missing);
        };
        let count = match made.children.entry((tree, parent)) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => {
                let (ti, ni, _) =
                    live_node(self.project, tree, parent).ok_or(EditError::Missing)?;
                let t = self.project.attack_tree(ti).ok_or(EditError::Missing)?;
                entry.insert(u32::try_from(t.children(ni).len()).map_err(|_| EditError::Missing)?)
            }
        };
        let position = (*place).min(*count);
        *count += 1;
        let append = match made.trees.entry(tree) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => {
                entry.insert(crate::library::SubtreeAppend::new(self.project, tree)?)
            }
        };
        let inherited = x.needs.iter().filter_map(|k| self.map.get(*k).copied());
        let (mut ops, nodes) = append.subtree_ops(
            self.project,
            tree,
            parent,
            position,
            node,
            path,
            inherited.collect(),
            self.map,
            self.prov.clone(),
        )?;
        self.link_nodes(&mut ops, tree, p.part_of.clone(), nodes)?;
        Ok(ops)
    }

    fn link_nodes(
        &self,
        ops: &mut Vec<Op>,
        tree: TreeId,
        owner: Option<String>,
        nodes: crate::library::NodeParts,
    ) -> Result<(), EditError> {
        for (part, id) in nodes {
            let i = self
                .index
                .get(&(PartKind::Node, part, owner.clone()))
                .ok_or(EditError::Missing)?;
            let sel = Selection::TreeNode(tree, id);
            ops.extend(self.link_part(*i, sel)?);
        }
        Ok(())
    }
}
