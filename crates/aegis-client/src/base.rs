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

use aegis_model::library::{ItemKind, ItemNode, LibraryPack};
use aegis_model::{
    AttrValue, Element, ElementId, ElementKind, GateKind, MAX_ATTRIBUTE_TEXT_CHARS, Methodology,
    Node, NodeId, NodeIdx, Op, Project, PropertySet, Provenance, StepTarget, TreeId, TreeIdx,
};

use crate::commands::EditError;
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
fn lacks(what: &str, key: &str) -> EditError {
    let key: String = key.chars().take(MAX_KEY_SHOWN).collect();
    EditError::Library(format!(
        "the template needs the {what} {key}, which this methodology does not have"
    ))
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
    use BaseField::{Category, Kind, Name, Properties};
    let it = pack.items().get(item).ok_or(EditError::Missing)?;
    let (ItemKind::System, Some(template)) = (&it.kind, &it.system) else {
        return Err(EditError::Library(
            "this item is not a system template".into(),
        ));
    };
    let m: &Methodology = project.methodology();
    let mut out = Vec::new();
    for c in &template.components {
        out.push(part(PartKind::Component, &c.name, None, &[(Name, &c.name)]));
        for i in &c.interfaces {
            m.interface_kind(&i.kind)
                .ok_or_else(|| lacks("interface kind", &i.kind))?;
            let values = [(Name, i.name.as_str()), (Kind, &i.kind)];
            out.push(part(PartKind::Interface, &i.name, Some(&c.name), &values));
        }
    }
    for a in &template.assets {
        let set = a
            .properties
            .iter()
            .map(|k| m.property(k).ok_or_else(|| lacks("security property", k)))
            .collect::<Result<PropertySet, EditError>>()?;
        let keys: Vec<&str> = set.iter().filter_map(|p| m.property_key(p)).collect();
        let values = [(Name, a.name.as_str()), (Properties, &keys.join(","))];
        out.push(part(PartKind::Asset, &a.name, None, &values));
    }
    for t in &template.threats {
        m.threat_category(&t.category)
            .ok_or_else(|| lacks("threat category", &t.category))?;
        let values = [(Name, t.name.as_str()), (Category, &t.category)];
        out.push(part(PartKind::Threat, &t.name, None, &values));
    }
    for t in &template.threats {
        let Some(tree) = &t.tree else { continue };
        let (_, tree_item) = pack.item_by_id(tree).ok_or_else(|| {
            EditError::Library("the template's base attack tree is not in the pack".into())
        })?;
        push_nodes(&mut out, m, &tree_item.tree, &t.name);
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
    /// For a tree: nodes with no base link.
    pub own: usize,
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
    /// The rows: matched parts in base part order, then removed parts.
    pub rows: Vec<ReviewRow>,
}

/// A live base link matched to its part in the new base, if any.
struct Matched {
    link: BaseLink,
    part: Option<usize>,
}

/// A review with the new base parts and the matched live links.
type Reviewed = (BaseReview, Vec<BasePart>, Vec<Matched>);

/// The review and the matched live links, or `None` (see [`base_review`]).
fn review_parts(
    project: &Project,
    pack: &LibraryPack,
    system: ElementId,
) -> Result<Option<Reviewed>, EditError> {
    if project
        .element(system)
        .is_none_or(|e| e.kind() != ElementKind::System)
    {
        return Ok(None);
    }
    let Some((pinned, from)) = crate::templates::template_of(project, system) else {
        return Ok(None);
    };
    let found = pinned
        .split_once('/')
        .filter(|(pid, _)| *pid == pack.id())
        .and_then(|(_, iid)| pack.item_by_id(iid));
    let Some((item, it)) = found else {
        return Ok(None);
    };
    let links: Vec<BaseLink> = base_links(project)
        .into_iter()
        .filter(|l| l.system == system)
        .collect();
    if from == pack.pack_version() || links.is_empty() {
        return Ok(None);
    }
    let parts = base_parts(project, pack, item)?;
    let index: HashMap<(PartKind, &str, Option<&str>), usize> = parts
        .iter()
        .enumerate()
        .rev()
        .map(|(i, p)| ((p.kind, p.part.as_str(), p.part_of.as_deref()), i))
        .collect();
    let matched: Vec<Matched> = links
        .into_iter()
        .filter(|l| target_live(project, l))
        .map(|link| {
            let key = (link.kind, link.part.as_str(), link.part_of.as_deref());
            let part = index.get(&key).copied();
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
    let review = BaseReview {
        system,
        template: it.name.clone(),
        from,
        to: pack.pack_version().to_owned(),
        rows,
    };
    Ok(Some((review, parts, matched)))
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
    Ok(review_parts(project, pack, system)?.map(|(r, _, _)| r))
}

/// The ops that apply the Base changed review of `system`: `take_base` has
/// one entry per row and says, for a `Conflict` row, to take the new base
/// value. Updates the base values of every matched link, removes the links
/// of removed parts (their elements stay) and pins the new version.
///
/// # Errors
///
/// [`EditError::Library`] if there is nothing to review or `take_base` does
/// not fit the review; else as [`base_parts`] and [`set_field_ops`].
pub(crate) fn review_ops(
    project: &Project,
    pack: &LibraryPack,
    system: ElementId,
    take_base: &[bool],
    provenance: &Provenance,
) -> Result<Vec<Op>, EditError> {
    let (review, parts, matched) = review_parts(project, pack, system)?
        .ok_or_else(|| EditError::Library("there is nothing to review".into()))?;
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
    for m in &matched {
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
    ops.push(Op::SetElementAttribute {
        id: system,
        key: crate::templates::TEMPLATE_VERSION_KEY.into(),
        value: Some(AttrValue::Text(review.to.as_str().into())),
        provenance: provenance.clone(),
    });
    Ok(ops)
}
