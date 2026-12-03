//! Making a system from a library system template (job 211).
//!
//! One batch makes the system, one condition per integration property answer,
//! and the template's components, interfaces, assets, threats and base attack
//! trees; interfaces and tree steps need the conditions of the switches they
//! name, so turning an answer off excludes them through the applicability
//! engine. One undo takes it all back.
//!
//! The batch ends with one base link per part ([`crate::base`]): each
//! component, interface, asset, threat and base tree node, with the part it
//! came from and its base values.
//!
//! The system carries the attributes:
//! - [`TEMPLATE_KEY`]: `Text("<pack id>/<item id>")`, the pinned template;
//! - [`TEMPLATE_VERSION_KEY`]: `Text(<pack version>)`;
//! - one `ip-<switch>` per switch ([`switch_attribute_key`]): `Text(<condition id>)`.

use std::collections::BTreeMap;

use aegis_model::library::{ItemKind, LibraryItem, LibraryPack, Switch, SystemTemplate};
use aegis_model::{
    AssetId, AttrValue, ComponentId, ConditionId, ElementId, ElementKind, ElementRef, InterfaceId,
    Op, Project, PropertySet, Provenance, ThreatId, TreeId,
};

use crate::base::{self, PartKind};
use crate::commands::{EditError, live_system};
use crate::view::Selection;

/// Attribute key of the template a system was made from.
pub const TEMPLATE_KEY: &str = "template";
/// Attribute key of the pack version of that template.
pub const TEMPLATE_VERSION_KEY: &str = "template-version";

/// Prefix of the attribute keys naming a system's answer conditions.
const ANSWER_PREFIX: &str = "ip-";
/// Most characters of a condition name or description made here.
const MAX_CONDITION_TEXT: usize = 256;
/// Most characters of a pack key shown in an error.
const MAX_KEY_SHOWN: usize = 64;

/// The attribute key of a switch: `ip-` and the switch key with `:` as `_`.
///
/// ```
/// use aegis_client::templates::switch_attribute_key;
/// assert_eq!(switch_attribute_key("obd"), "ip-obd");
/// assert_eq!(switch_attribute_key("wireless:lte"), "ip-wireless_lte");
/// ```
#[must_use]
pub fn switch_attribute_key(switch: &str) -> String {
    format!("{ANSWER_PREFIX}{}", switch.replace(':', "_"))
}

fn err(text: &str) -> EditError {
    EditError::Library(text.to_owned())
}

/// A pack key cut short enough for a message (lesson L33).
fn shown(key: &str) -> String {
    key.chars().take(MAX_KEY_SHOWN).collect()
}

fn system_template(
    pack: &LibraryPack,
    item: usize,
) -> Result<(&LibraryItem, &SystemTemplate), EditError> {
    let it = pack.items().get(item).ok_or(EditError::Missing)?;
    match (&it.kind, &it.system) {
        (ItemKind::System, Some(t)) => Ok((it, t)),
        _ => Err(err("this item is not a system template")),
    }
}

pub(crate) fn answer_description(pack: &LibraryPack, template_name: &str) -> String {
    format!(
        "Integration property from template {} ({} {}).",
        template_name,
        pack.id(),
        pack.pack_version()
    )
}

/// Creates a condition and records its ID as the system's answer.
pub(crate) fn switch_answer_ops(
    system: ElementId,
    name: &str,
    description: &str,
    switch: &Switch,
    provenance: &Provenance,
) -> Result<(ConditionId, [Op; 2]), EditError> {
    let text = format!("{name}: {}", switch.label);
    if description.chars().count() > MAX_CONDITION_TEXT || text.chars().count() > MAX_CONDITION_TEXT
    {
        return Err(err(
            "the system name is too long for its integration properties",
        ));
    }
    let id = ConditionId::new_v7();
    Ok((
        id,
        [
            Op::AddCondition {
                id,
                name: text.into(),
                description: description.into(),
                present: switch.on,
                provenance: provenance.clone(),
            },
            Op::SetElementAttribute {
                id: system,
                key: switch_attribute_key(&switch.key).into(),
                value: Some(AttrValue::Text(id.to_string().into())),
                provenance: provenance.clone(),
            },
        ],
    ))
}

/// The ops that make system `system` named `name` from system template `item`
/// of `pack`, as one batch.
///
/// # Errors
///
/// [`EditError::Missing`] if the item is gone; [`EditError::EmptyName`] for a
/// blank name; [`EditError::Library`] if the item is not a system template,
/// the name makes a condition text too long, or the template names a part
/// this methodology or pack does not have.
pub fn derive_ops(
    project: &Project,
    pack: &LibraryPack,
    item: usize,
    system: ElementId,
    name: &str,
    actor: &str,
    now_ms: u64,
) -> Result<Vec<Op>, EditError> {
    let name = name.trim();
    let mut ops = vec![Op::AddElement {
        id: system,
        kind: ElementKind::System,
        name: name.into(),
        provenance: Provenance::human(actor, now_ms),
    }];
    ops.extend(materialize_ops(
        project, pack, item, system, name, actor, now_ms,
    )?);
    Ok(ops)
}

pub(crate) fn derive_into_ops(
    project: &Project,
    pack: &LibraryPack,
    item: usize,
    system: ElementId,
    actor: &str,
    now_ms: u64,
) -> Result<Vec<Op>, EditError> {
    let el = live_system(project, system)?;
    if el.attribute(TEMPLATE_KEY).is_some() || el.attribute(TEMPLATE_VERSION_KEY).is_some() {
        return Err(err(
            "this system already has a base; review it or use Detach first",
        ));
    }
    if el
        .attributes()
        .iter()
        .any(|(key, _)| key.starts_with(ANSWER_PREFIX))
    {
        return Err(err(
            "this system already has integration property attributes",
        ));
    }
    materialize_ops(project, pack, item, system, el.name(), actor, now_ms)
}

pub(crate) fn detach_ops(
    project: &Project,
    system: ElementId,
    provenance: &Provenance,
) -> Result<Vec<Op>, EditError> {
    let el = live_system(project, system)?;
    if el.attribute(TEMPLATE_KEY).is_none() && el.attribute(TEMPLATE_VERSION_KEY).is_none() {
        return Err(err("this system has no base to detach"));
    }
    let mut ops: Vec<_> = el
        .attributes()
        .iter()
        .filter(|(key, _)| {
            key.as_ref() == TEMPLATE_KEY
                || key.as_ref() == TEMPLATE_VERSION_KEY
                || key.starts_with(ANSWER_PREFIX)
        })
        .map(|(key, _)| Op::SetElementAttribute {
            id: system,
            key: key.clone(),
            value: None,
            provenance: provenance.clone(),
        })
        .collect();
    ops.extend(base::remove_links_ops(project, system, provenance));
    Ok(ops)
}

#[allow(clippy::too_many_lines)]
fn materialize_ops(
    project: &Project,
    pack: &LibraryPack,
    item: usize,
    system: ElementId,
    name: &str,
    actor: &str,
    now_ms: u64,
) -> Result<Vec<Op>, EditError> {
    let (it, template) = system_template(pack, item)?;
    if name.is_empty() {
        return Err(EditError::EmptyName);
    }
    let prov = Provenance::catalog(actor, now_ms);
    let m = project.methodology();
    let description = answer_description(pack, &it.name);
    if description.chars().count() > MAX_CONDITION_TEXT {
        return Err(err(
            "the system name is too long for its integration properties",
        ));
    }

    let mut ops = vec![
        Op::SetElementAttribute {
            id: system,
            key: TEMPLATE_KEY.into(),
            value: Some(AttrValue::Text(format!("{}/{}", pack.id(), it.id).into())),
            provenance: prov.clone(),
        },
        Op::SetElementAttribute {
            id: system,
            key: TEMPLATE_VERSION_KEY.into(),
            value: Some(AttrValue::Text(pack.pack_version().into())),
            provenance: prov.clone(),
        },
    ];

    let mut map: BTreeMap<String, ConditionId> = BTreeMap::new();
    for switch in template.switches() {
        let (id, answer) = switch_answer_ops(system, name, &description, &switch, &prov)?;
        ops.extend(answer);
        map.insert(switch.key, id);
    }
    let condition = |key: &String| {
        map.get(key)
            .copied()
            .ok_or_else(|| err("the template needs a property the template does not have"))
    };

    let mut components: BTreeMap<&str, ComponentId> = BTreeMap::new();
    let mut interfaces: BTreeMap<(&str, &str), InterfaceId> = BTreeMap::new();
    for c in &template.components {
        let id = ComponentId::new_v7();
        components.insert(c.name.as_str(), id);
        ops.push(Op::AddComponent {
            id,
            name: c.name.as_str().into(),
            parent: None,
            provenance: prov.clone(),
        });
        ops.push(Op::SetComponentSystem {
            id,
            system: Some(system),
            provenance: prov.clone(),
        });
        for i in &c.interfaces {
            let kind = m.interface_kind(&i.kind).ok_or_else(|| {
                EditError::Library(format!(
                    "the template needs the interface kind {}, which this methodology does not have",
                    shown(&i.kind)
                ))
            })?;
            let iid = InterfaceId::new_v7();
            interfaces.insert((c.name.as_str(), i.name.as_str()), iid);
            ops.push(Op::AddInterface {
                id: iid,
                name: i.name.as_str().into(),
                component: id,
                kind,
                provenance: prov.clone(),
            });
            for key in &i.needs {
                ops.push(Op::NeedCondition {
                    element: ElementRef::Interface(iid),
                    condition: condition(key)?,
                    provenance: prov.clone(),
                });
            }
        }
    }

    let mut assets: BTreeMap<&str, AssetId> = BTreeMap::new();
    for a in &template.assets {
        let properties = a
            .properties
            .iter()
            .map(|key| {
                m.property(key).ok_or_else(|| {
                    EditError::Library(format!(
                        "the template needs the security property {}, which this methodology does not have",
                        shown(key)
                    ))
                })
            })
            .collect::<Result<PropertySet, EditError>>()?;
        let component = *components
            .get(a.component.as_str())
            .ok_or_else(|| err("a template asset names a component the template does not have"))?;
        let id = AssetId::new_v7();
        assets.insert(a.name.as_str(), id);
        ops.push(Op::AddAsset {
            id,
            name: a.name.as_str().into(),
            properties,
            provenance: prov.clone(),
        });
        ops.push(Op::SetAssetComponent {
            asset: id,
            component: Some(component),
            provenance: prov.clone(),
        });
    }

    type Nodes = Option<(TreeId, crate::library::NodeParts)>;
    let mut threats: BTreeMap<&str, (ThreatId, Nodes)> = BTreeMap::new();
    for t in &template.threats {
        let category = m.threat_category(&t.category).ok_or_else(|| {
            EditError::Library(format!(
                "the template needs the threat category {}, which this methodology does not have",
                shown(&t.category)
            ))
        })?;
        let asset = *assets
            .get(t.asset.as_str())
            .ok_or_else(|| err("a template threat names an asset the template does not have"))?;
        let id = ThreatId::new_v7();
        let mut nodes = None;
        ops.push(Op::AddThreatScenario {
            id,
            name: t.name.as_str().into(),
            asset,
            category,
            catalog_refs: vec![],
            damages: vec![],
            provenance: prov.clone(),
        });
        if let Some(tree) = &t.tree {
            let (tree_item, _) = pack
                .item_by_id(tree)
                .ok_or_else(|| err("the template's base attack tree is not in the pack"))?;
            let tree = TreeId::new_v7();
            let (tree_ops, parts) = crate::library::template_tree_ops(
                project, pack, tree_item, tree, id, &map, actor, now_ms,
            )?;
            ops.extend(tree_ops);
            nodes = Some((tree, parts));
        }
        threats.insert(t.name.as_str(), (id, nodes));
    }

    let mismatch = || err("the template and its base parts do not match");
    for part in base::base_parts(project, pack, item)? {
        let of = part.part_of.as_deref().unwrap_or("");
        let target = match part.kind {
            PartKind::Component => components
                .get(part.part.as_str())
                .map(|&c| Selection::Component(c)),
            PartKind::Interface => interfaces
                .get(&(of, part.part.as_str()))
                .map(|&i| Selection::Interface(i)),
            PartKind::Asset => assets.get(part.part.as_str()).map(|&a| Selection::Asset(a)),
            PartKind::Threat => threats
                .get(part.part.as_str())
                .map(|(t, _)| Selection::Threat(*t)),
            PartKind::Node => {
                threats
                    .get(of)
                    .and_then(|(_, n)| n.as_ref())
                    .and_then(|(tree, nodes)| {
                        let (_, node) = nodes.iter().find(|(k, _)| *k == part.part)?;
                        Some(Selection::TreeNode(*tree, *node))
                    })
            }
        }
        .ok_or_else(mismatch)?;
        ops.extend(base::link_ops(system, &part, target, &prov)?);
    }
    Ok(ops)
}

/// One integration property answer of a system, for the form (job 211).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IntegrationRow {
    /// The switch label, or the condition name when the template is unknown.
    pub label: String,
    /// The condition holding the answer.
    pub condition: ConditionId,
    /// Whether the answer is on.
    pub present: bool,
}

/// The live condition an attribute value names, with its name and presence.
fn live_condition(project: &Project, value: &AttrValue) -> Option<(ConditionId, String, bool)> {
    let AttrValue::Text(t) = value else {
        return None;
    };
    let id: ConditionId = t.parse().ok()?;
    let c = project.condition(project.condition_idx(&id)?)?;
    Some((id, c.name().to_owned(), c.present()))
}

/// The answers of `system`: in template order with switch labels when its
/// template is a system item of `pack`, else in attribute order with the
/// condition names. Empty for a system not made from a template.
#[must_use]
pub fn integration_rows(
    project: &Project,
    pack: &LibraryPack,
    system: ElementId,
) -> Vec<IntegrationRow> {
    let Some(el) = project
        .element(system)
        .filter(|e| e.kind() == ElementKind::System)
    else {
        return Vec::new();
    };
    let Some(AttrValue::Text(pinned)) = el.attribute(TEMPLATE_KEY) else {
        return Vec::new();
    };
    let template = pinned
        .split_once('/')
        .filter(|(pid, _)| *pid == pack.id())
        .and_then(|(_, iid)| pack.item_by_id(iid))
        .and_then(|(i, _)| system_template(pack, i).ok())
        .map(|(_, t)| t);
    match template {
        Some(t) => t
            .switches()
            .into_iter()
            .filter_map(|s| {
                let v = el.attribute(&switch_attribute_key(&s.key))?;
                let (condition, _, present) = live_condition(project, v)?;
                Some(IntegrationRow {
                    label: s.label,
                    condition,
                    present,
                })
            })
            .collect(),
        None => el
            .attributes()
            .iter()
            .filter(|(k, _)| k.starts_with(ANSWER_PREFIX))
            .filter_map(|(_, v)| {
                let (condition, label, present) = live_condition(project, v)?;
                Some(IntegrationRow {
                    label,
                    condition,
                    present,
                })
            })
            .collect(),
    }
}

/// The pinned template (`"<pack id>/<item id>"`) and pack version of `system`.
#[must_use]
pub fn template_of(project: &Project, system: ElementId) -> Option<(String, String)> {
    let el = project.element(system)?;
    let text = |key: &str| match el.attribute(key) {
        Some(AttrValue::Text(t)) => Some(t.to_string()),
        _ => None,
    };
    Some((text(TEMPLATE_KEY)?, text(TEMPLATE_VERSION_KEY)?))
}
