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

use std::collections::BTreeMap;

use aegis_model::library::{ItemKind, ItemNode, LibraryPack};
use aegis_model::{
    AttrValue, ElementId, ElementKind, GateKind, MAX_ATTRIBUTE_TEXT_CHARS, Methodology, Op,
    Project, PropertySet, Provenance,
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
