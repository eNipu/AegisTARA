//! Library packs: reusable attack tree items (job 057, LIB-01 and LIB-02).
//!
//! A pack is one JSON file: a title, a version, a license, the public sources
//! it was written from, a SHA-256 hash of its items, and the items. An item is
//! a leaf step, a fragment (a gate with children), a complete tree or a
//! template, with names, tags, facets (STRIDE category, interface, asset type,
//! attack type, catalog IDs) and the tree itself. Items carry no ratings of
//! their own authority: a leaf may suggest a feasibility level by key, and
//! an insert marks it "needs review" (see `Op::SetReviewMark`). A step may also
//! suggest an attack type by key, which an insert fills in as a normal value.
//!
//! An item of kind `system` is a system template (job 211): its `system`
//! block declares integration properties (yes/no questions and sets of
//! values, each with a default), an item skeleton (components with
//! interfaces), typical assets and threats, and a threat may name a `tree`
//! item of the same pack as its base attack tree. The properties give the
//! template's switches ([`SystemTemplate::switches`]): one per yes/no
//! property, one per value of a set (`"<property>:<value>"`). A tree node or
//! a template interface may list the switch keys it `needs`; on a gate they
//! apply to every step below it. A pack is refused when a `needs` key is not
//! a switch of every template that uses the tree, or when no template uses
//! a tree that has `needs`.
//!
//! # Caps (R3)
//!
//! A file is read up to [`MAX_LIBRARY_PACK_BYTES`]; a pack has at most
//! [`MAX_LIBRARY_ITEMS`] items; an item has at most
//! [`MAX_LIBRARY_ITEM_NODES`] nodes, [`MAX_LIBRARY_ITEM_DEPTH`] levels deep,
//! and strings and lists of bounded size. Unknown fields are refused.
//! A system template has at most [`MAX_TEMPLATE_PROPERTIES`] properties of
//! at most [`MAX_PROPERTY_VALUES`] values, [`MAX_TEMPLATE_SWITCHES`]
//! switches in all, [`MAX_TEMPLATE_COMPONENTS`] components of at most
//! [`MAX_TEMPLATE_INTERFACES`] interfaces, [`MAX_TEMPLATE_ASSETS`] assets and
//! [`MAX_TEMPLATE_THREATS`] threats; a node or interface needs at most
//! [`MAX_NEEDS`] keys, and a property or value key has at most
//! [`MAX_TEMPLATE_KEY_CHARS`] characters.
//! The hash covers the items, so a pack that was edited by hand no longer
//! matches; it detects accident and tampering, it is not a signature.
//!
//! # Search
//!
//! [`LibraryIndex`] matches character bigrams and trigrams of the query with
//! those of the item's name, aliases, tags, facet values, notes and node
//! labels, so typos and partial words match and Japanese works without a word
//! splitter. Text is lower-cased, full-width letters become half-width and
//! katakana becomes hiragana before it is cut into grams. Results are ordered
//! by score, then by position in the pack, so a search is deterministic (P4).

pub mod company;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::Read;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::tree::GateKind;

/// Largest pack file read, in bytes.
pub const MAX_LIBRARY_PACK_BYTES: usize = 4 * 1024 * 1024;
/// Most items in one pack.
pub const MAX_LIBRARY_ITEMS: usize = 5_000;
/// Most nodes in one item, root included. An insert is one batch of at most
/// 1,024 ops, so an item must fit in one.
pub const MAX_LIBRARY_ITEM_NODES: usize = 256;
/// Deepest item tree, the root counting as level 1.
pub const MAX_LIBRARY_ITEM_DEPTH: usize = 32;
/// Most integration properties in one system template.
pub const MAX_TEMPLATE_PROPERTIES: usize = 16;
/// Most values of one set property.
pub const MAX_PROPERTY_VALUES: usize = 16;
/// Most switches of one system template, all properties together. A system
/// has 32 attribute slots, so the switches must leave room for others.
pub const MAX_TEMPLATE_SWITCHES: usize = 24;
/// Most components in one system template.
pub const MAX_TEMPLATE_COMPONENTS: usize = 32;
/// Most interfaces of one template component.
pub const MAX_TEMPLATE_INTERFACES: usize = 32;
/// Most assets in one system template.
pub const MAX_TEMPLATE_ASSETS: usize = 64;
/// Most threats in one system template.
pub const MAX_TEMPLATE_THREATS: usize = 64;
/// Most `needs` keys of one node or interface.
pub const MAX_NEEDS: usize = 8;
/// Longest property or value key of a system template, in characters.
pub const MAX_TEMPLATE_KEY_CHARS: usize = 24;
const MAX_ASSET_PROPERTIES: usize = 32;
const MAX_NAME_CHARS: usize = 256;
const MAX_ID_CHARS: usize = 64;
const MAX_TAGS: usize = 32;
const MAX_ALIASES: usize = 16;
const MAX_FACET_VALUES: usize = 32;
const MAX_SHORT_CHARS: usize = 64;
const MAX_NOTES_CHARS: usize = 4_000;
const MAX_SOURCES_CHARS: usize = 2_000;

/// Why a pack was not accepted. Messages carry no pack text.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum LibraryError {
    /// The file is longer than [`MAX_LIBRARY_PACK_BYTES`].
    #[error("the library pack is larger than {MAX_LIBRARY_PACK_BYTES} bytes")]
    TooLarge,
    /// The file could not be read.
    #[error("the library pack could not be read")]
    Io,
    /// The file is not valid JSON of this shape.
    #[error("the library pack is not valid at line {line}, column {column}")]
    Decode {
        /// 1-based line of the first problem.
        line: usize,
        /// 1-based column of the first problem, in bytes.
        column: usize,
    },
    /// Not an `aegis-library` file, or a version this build does not read.
    #[error("this is not an aegis-library pack of a version this app reads")]
    Unsupported,
    /// A limit was exceeded (named, never quoted).
    #[error("the library pack is over a limit: {0}")]
    Limit(&'static str),
    /// A rule about the content was broken (named, never quoted).
    #[error("the library pack breaks a rule: {0}")]
    Invalid(&'static str),
    /// The items do not match the hash in the file.
    #[error("the items of the library pack do not match its hash")]
    HashMismatch,
}

/// Which kind of thing an item is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemKind {
    /// One attack step with defaults.
    Leaf,
    /// A gate with children, to graft under any gate.
    Fragment,
    /// A complete tree.
    Tree,
    /// A tree to be filled in. Phase 0 inserts its text as it is.
    Template,
    /// A system template (job 211): its `system` block says what a system
    /// made from it gets; its `tree` is one step named like the item.
    System,
}

/// A facet an item can be filtered by.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Facet {
    /// STRIDE category.
    Stride,
    /// Interface type (CAN, Ethernet, OBD, debug port, ...).
    Interface,
    /// Asset type.
    Asset,
    /// Attack type.
    Attack,
    /// Catalog IDs (R155 Annex 5, CAPEC, ATT&CK, EMB3D).
    Catalog,
}

/// The facets chosen to narrow a list: an item must have every one.
pub type FacetFilter = BTreeSet<(Facet, String)>;

/// A node of an item's tree.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ItemNode {
    /// Text of the node.
    pub label: String,
    /// `None` for a step.
    #[serde(default, skip_serializing_if = "Option::is_none", with = "gate_serde")]
    pub gate: Option<GateKind>,
    /// A suggested feasibility level, as the methodology's key (steps only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub feasibility: Option<String>,
    /// A suggested attack type, as the methodology's key (steps only). An
    /// insert fills it in when the project's methodology has the key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attack_type: Option<String>,
    /// Children in order (gates only).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<ItemNode>,
    /// Switch keys this node needs; on a gate they apply to every step
    /// below it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub needs: Vec<String>,
    /// Stable key of the node within its item, `[a-z][a-z0-9-]*`, at most 24
    /// chars; matches the node across pack versions (job 212).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
}

/// One reusable item.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LibraryItem {
    /// Stable ID within the pack: letters, digits, `-`, `_`, `.`.
    pub id: String,
    /// Leaf, fragment, tree, template or system template.
    pub kind: ItemKind,
    /// Display name.
    pub name: String,
    /// Other names, in any language; searched.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<String>,
    /// Free tags; searched.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// Facet values by facet.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub facets: BTreeMap<Facet, Vec<String>>,
    /// Notes, plain text; searched.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub notes: String,
    /// The tree.
    pub tree: ItemNode,
    /// What a system made from this item gets (kind `system` only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system: Option<SystemTemplate>,
}

// serde's `skip_serializing_if` fixes this signature.
#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_false(b: &bool) -> bool {
    !*b
}

/// What a system made from a template gets.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SystemTemplate {
    /// Integration properties, answered for each system made from it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub properties: Vec<IntegrationProperty>,
    /// The item skeleton: components with interfaces.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub components: Vec<TemplateComponent>,
    /// Typical assets.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub assets: Vec<TemplateAsset>,
    /// Typical threats, each with an optional base attack tree.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub threats: Vec<TemplateThreat>,
}

/// A question about how a system is integrated: yes/no without values (`on`
/// is the default), a set of values with them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IntegrationProperty {
    /// Lower-case key, `[a-z][a-z0-9-]*`.
    pub key: String,
    /// Display name.
    pub name: String,
    /// The values of a set; empty for a yes/no property.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub values: Vec<PropertyValue>,
    /// Default answer of a yes/no property; always false for a set.
    #[serde(default, skip_serializing_if = "is_false")]
    pub on: bool,
}

/// One value of a set property.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PropertyValue {
    /// Lower-case key, unique within its property.
    pub key: String,
    /// Display name.
    pub name: String,
    /// Whether the value is chosen by default.
    #[serde(default, skip_serializing_if = "is_false")]
    pub on: bool,
}

/// A component of the item skeleton.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TemplateComponent {
    /// Name, unique within the template.
    pub name: String,
    /// Its interfaces.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub interfaces: Vec<TemplateInterface>,
}

/// An interface of a template component.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TemplateInterface {
    /// Name, unique within its component.
    pub name: String,
    /// A methodology interface kind key.
    pub kind: String,
    /// Switch keys the interface needs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub needs: Vec<String>,
}

/// A typical asset of a template.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TemplateAsset {
    /// Name, unique within the template.
    pub name: String,
    /// The name of a template component.
    pub component: String,
    /// Methodology security property keys.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub properties: Vec<String>,
}

/// A typical threat of a template.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TemplateThreat {
    /// Name, unique within the template.
    pub name: String,
    /// The name of a template asset.
    pub asset: String,
    /// A methodology threat category key.
    pub category: String,
    /// The id of a `tree` item of the same pack: the base attack tree.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tree: Option<String>,
}

/// One on/off answer a system made from a template carries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Switch {
    /// `"<property>"` or `"<property>:<value>"`.
    pub key: String,
    /// `"<property name>"` or `"<property name>: <value name>"`.
    pub label: String,
    /// The default.
    pub on: bool,
}

impl SystemTemplate {
    /// The switches, in property order: one per yes/no property, one per
    /// value of a set. Time O(properties + values).
    ///
    /// ```
    /// use aegis_model::library::{IntegrationProperty, PropertyValue, SystemTemplate};
    /// let t = SystemTemplate {
    ///     properties: vec![
    ///         IntegrationProperty { key: "obd".into(), name: "OBD".into(), values: vec![], on: true },
    ///         IntegrationProperty {
    ///             key: "radio".into(),
    ///             name: "Radio".into(),
    ///             values: vec![PropertyValue { key: "lte".into(), name: "LTE".into(), on: false }],
    ///             on: false,
    ///         },
    ///     ],
    ///     components: vec![],
    ///     assets: vec![],
    ///     threats: vec![],
    /// };
    /// let s = t.switches();
    /// assert_eq!((s[0].key.as_str(), s[0].label.as_str(), s[0].on), ("obd", "OBD", true));
    /// assert_eq!((s[1].key.as_str(), s[1].label.as_str(), s[1].on), ("radio:lte", "Radio: LTE", false));
    /// assert_eq!(s.len(), 2);
    /// ```
    #[must_use]
    pub fn switches(&self) -> Vec<Switch> {
        let mut out = Vec::new();
        for p in &self.properties {
            if p.values.is_empty() {
                out.push(Switch {
                    key: p.key.clone(),
                    label: p.name.clone(),
                    on: p.on,
                });
            }
            for v in &p.values {
                out.push(Switch {
                    key: format!("{}:{}", p.key, v.key),
                    label: format!("{}: {}", p.name, v.name),
                    on: v.on,
                });
            }
        }
        out
    }
}

/// What a pack says about itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackMeta {
    /// Pack ID.
    pub id: String,
    /// Title.
    pub title: String,
    /// Version of the pack's content, for the origin note.
    pub pack_version: String,
    /// License of the content (an SPDX ID or a name).
    pub license: String,
    /// The public sources the items were written from.
    pub sources: String,
}

/// A pack: its description, its hash and its items.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LibraryPack {
    meta: PackMeta,
    hash: String,
    items: Vec<LibraryItem>,
}

/// The file as written.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PackFile {
    format: String,
    version: u32,
    id: String,
    title: String,
    pack_version: String,
    license: String,
    sources: String,
    hash: String,
    items: Vec<LibraryItem>,
}

const FORMAT: &str = "aegis-library";
const VERSION: u32 = 1;
const BUILTIN: &str = include_str!("../packs/library-demo.json");

mod gate_serde {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    use crate::tree::GateKind;

    #[derive(Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    enum Wire {
        And,
        Or,
        SeqAnd,
    }

    // serde's `with` fixes this signature.
    #[allow(clippy::ref_option, clippy::trivially_copy_pass_by_ref)]
    pub(super) fn serialize<S: Serializer>(
        gate: &Option<GateKind>,
        s: S,
    ) -> Result<S::Ok, S::Error> {
        gate.map(|k| match k {
            GateKind::And => Wire::And,
            GateKind::Or => Wire::Or,
            GateKind::SeqAnd => Wire::SeqAnd,
        })
        .serialize(s)
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(
        d: D,
    ) -> Result<Option<GateKind>, D::Error> {
        Ok(Option::<Wire>::deserialize(d)?.map(|w| match w {
            Wire::And => GateKind::And,
            Wire::Or => GateKind::Or,
            Wire::SeqAnd => GateKind::SeqAnd,
        }))
    }
}

fn is_plain(text: &str) -> bool {
    !text.chars().any(|c| c.is_control() && c != '\n')
}

fn check_text(text: &str, max: usize, what: &'static str) -> Result<(), LibraryError> {
    if !is_plain(text) {
        return Err(LibraryError::Invalid("text has a control character"));
    }
    if text.chars().count() > max {
        return Err(LibraryError::Limit(what));
    }
    Ok(())
}

impl LibraryItem {
    /// Validates this item's ID, metadata, system block, and tree shape
    /// against the library bounds.
    ///
    /// # Errors
    ///
    /// Returns [`LibraryError`] if any field is invalid or exceeds its limit.
    pub fn validate(&self) -> Result<(), LibraryError> {
        self.validate_id()?;
        self.validate_body()
    }

    fn validate_id(&self) -> Result<(), LibraryError> {
        if self.id.is_empty()
            || !self
                .id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        {
            return Err(LibraryError::Invalid(
                "an item id is empty or has odd characters",
            ));
        }
        if self.id.len() > MAX_ID_CHARS {
            return Err(LibraryError::Limit("an item id is too long"));
        }
        Ok(())
    }

    fn validate_body(&self) -> Result<(), LibraryError> {
        if self.name.trim().is_empty() {
            return Err(LibraryError::Invalid("an item has no name"));
        }
        check_text(&self.name, MAX_NAME_CHARS, "an item name is too long")?;
        if self.aliases.len() > MAX_ALIASES || self.tags.len() > MAX_TAGS {
            return Err(LibraryError::Limit("too many aliases or tags"));
        }
        for a in &self.aliases {
            check_text(a, MAX_NAME_CHARS, "an alias is too long")?;
        }
        for t in &self.tags {
            check_text(t, MAX_SHORT_CHARS, "a tag is too long")?;
        }
        for values in self.facets.values() {
            if values.len() > MAX_FACET_VALUES {
                return Err(LibraryError::Limit("too many facet values"));
            }
            for v in values {
                check_text(v, MAX_SHORT_CHARS, "a facet value is too long")?;
            }
        }
        check_text(&self.notes, MAX_NOTES_CHARS, "an item's notes are too long")?;
        match (self.kind == ItemKind::System, self.system.is_some()) {
            (false, true) => {
                return Err(LibraryError::Invalid(
                    "only a system item has a system block",
                ));
            }
            (true, false) => {
                return Err(LibraryError::Invalid("a system item has no system block"));
            }
            _ => {}
        }
        check_tree(self)
    }
}

fn check_items(meta: &PackMeta, items: &[LibraryItem]) -> Result<(), LibraryError> {
    for (text, what) in [
        (&meta.id, "pack id"),
        (&meta.title, "pack title"),
        (&meta.pack_version, "pack version"),
        (&meta.license, "pack license"),
    ] {
        if text.trim().is_empty() {
            return Err(LibraryError::Invalid(match what {
                "pack license" => "the pack names no license",
                _ => "the pack has no id, title or version",
            }));
        }
        check_text(text, MAX_NAME_CHARS, "a pack field is too long")?;
    }
    check_text(
        &meta.sources,
        MAX_SOURCES_CHARS,
        "the sources text is too long",
    )?;
    if items.len() > MAX_LIBRARY_ITEMS {
        return Err(LibraryError::Limit("too many items"));
    }
    let mut ids = BTreeSet::new();
    for it in items {
        it.validate_id()?;
        if !ids.insert(&it.id) {
            return Err(LibraryError::Invalid("two items have the same id"));
        }
        it.validate_body()?;
    }
    check_templates(items)
}

/// The nodes of an item's tree, without recursion. Time O(nodes).
fn tree_nodes(root: &ItemNode) -> Vec<&ItemNode> {
    let mut out = Vec::new();
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        out.push(node);
        stack.extend(node.children.iter());
    }
    out
}

fn is_template_key(key: &str) -> bool {
    let mut chars = key.chars();
    chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        && key.chars().count() <= MAX_TEMPLATE_KEY_CHARS
}

fn check_template_key(key: &str) -> Result<(), LibraryError> {
    if is_template_key(key) {
        Ok(())
    } else {
        Err(LibraryError::Invalid(
            "a template key is not a lower-case key",
        ))
    }
}

fn check_template_name(name: &str) -> Result<(), LibraryError> {
    if name.trim().is_empty() {
        return Err(LibraryError::Invalid("a template part has no name"));
    }
    check_text(name, MAX_NAME_CHARS, "a template name is too long")
}

fn check_methodology_key(key: &str) -> Result<(), LibraryError> {
    if key.trim().is_empty() {
        return Err(LibraryError::Invalid("a template methodology key is empty"));
    }
    check_text(
        key,
        MAX_SHORT_CHARS,
        "a template methodology key is too long",
    )
}

fn unique<'a>(seen: &mut BTreeSet<&'a str>, name: &'a str) -> Result<(), LibraryError> {
    if seen.insert(name) {
        Ok(())
    } else {
        Err(LibraryError::Invalid("a template repeats a name or key"))
    }
}

/// Checks the system templates of a pack and the `needs` keys of every
/// item. Time O(items × nodes).
fn check_templates(items: &[LibraryItem]) -> Result<(), LibraryError> {
    let kinds: HashMap<&str, (ItemKind, &ItemNode)> = items
        .iter()
        .map(|it| (it.id.as_str(), (it.kind, &it.tree)))
        .collect();
    let mut used = BTreeSet::new();
    for t in items.iter().filter_map(|it| it.system.as_ref()) {
        check_template(t)?;
        let switches: BTreeSet<String> = t.switches().into_iter().map(|s| s.key).collect();
        let lacks = |needs: &[String]| needs.iter().any(|k| !switches.contains(k));
        for i in t.components.iter().flat_map(|c| &c.interfaces) {
            if lacks(&i.needs) {
                return Err(LibraryError::Invalid(
                    "a branch needs a property the template does not have",
                ));
            }
        }
        for th in &t.threats {
            let Some(id) = &th.tree else { continue };
            let Some((ItemKind::Tree, root)) = kinds.get(id.as_str()) else {
                return Err(LibraryError::Invalid(
                    "a template threat names no tree item",
                ));
            };
            if tree_nodes(root).iter().any(|n| lacks(&n.needs)) {
                return Err(LibraryError::Invalid(
                    "a branch needs a property the template does not have",
                ));
            }
            used.insert(id.as_str());
        }
    }
    for it in items {
        if !used.contains(it.id.as_str())
            && tree_nodes(&it.tree).iter().any(|n| !n.needs.is_empty())
        {
            return Err(LibraryError::Invalid(
                "an item needs a property but no template uses it",
            ));
        }
    }
    Ok(())
}

/// Checks one template on its own: caps, keys, names and references.
fn check_template(t: &SystemTemplate) -> Result<(), LibraryError> {
    if t.properties.len() > MAX_TEMPLATE_PROPERTIES
        || t.properties
            .iter()
            .any(|p| p.values.len() > MAX_PROPERTY_VALUES)
    {
        return Err(LibraryError::Limit(
            "too many template properties or values",
        ));
    }
    if t.components.len() > MAX_TEMPLATE_COMPONENTS
        || t.components
            .iter()
            .any(|c| c.interfaces.len() > MAX_TEMPLATE_INTERFACES)
    {
        return Err(LibraryError::Limit(
            "too many template components or interfaces",
        ));
    }
    if t.assets.len() > MAX_TEMPLATE_ASSETS
        || t.threats.len() > MAX_TEMPLATE_THREATS
        || t.assets
            .iter()
            .any(|a| a.properties.len() > MAX_ASSET_PROPERTIES)
    {
        return Err(LibraryError::Limit("too many template assets or threats"));
    }
    let switches: usize = t.properties.iter().map(|p| p.values.len().max(1)).sum();
    if switches > MAX_TEMPLATE_SWITCHES {
        return Err(LibraryError::Limit("a template has too many switches"));
    }
    let mut keys = BTreeSet::new();
    for p in &t.properties {
        check_template_key(&p.key)?;
        check_template_name(&p.name)?;
        unique(&mut keys, &p.key)?;
        if !p.values.is_empty() && p.on {
            return Err(LibraryError::Invalid(
                "a set property is switched on as a whole",
            ));
        }
        let mut values = BTreeSet::new();
        for v in &p.values {
            check_template_key(&v.key)?;
            check_template_name(&v.name)?;
            unique(&mut values, &v.key)?;
        }
    }
    let mut components = BTreeSet::new();
    for c in &t.components {
        check_template_name(&c.name)?;
        unique(&mut components, &c.name)?;
        let mut interfaces = BTreeSet::new();
        for i in &c.interfaces {
            check_template_name(&i.name)?;
            unique(&mut interfaces, &i.name)?;
            check_methodology_key(&i.kind)?;
            if i.needs.len() > MAX_NEEDS {
                return Err(LibraryError::Limit(
                    "an interface needs too many properties",
                ));
            }
        }
    }
    let mut assets = BTreeSet::new();
    for a in &t.assets {
        check_template_name(&a.name)?;
        unique(&mut assets, &a.name)?;
        for k in &a.properties {
            check_methodology_key(k)?;
        }
        if !components.contains(a.component.as_str()) {
            return Err(LibraryError::Invalid(
                "a template refers to a part it does not have",
            ));
        }
    }
    let mut threats = BTreeSet::new();
    for th in &t.threats {
        check_template_name(&th.name)?;
        unique(&mut threats, &th.name)?;
        check_methodology_key(&th.category)?;
        if !assets.contains(th.asset.as_str()) {
            return Err(LibraryError::Invalid(
                "a template refers to a part it does not have",
            ));
        }
    }
    Ok(())
}

/// Checks the tree of one item without recursion. Time O(nodes).
fn check_tree(it: &LibraryItem) -> Result<(), LibraryError> {
    let mut stack = vec![(&it.tree, 1usize)];
    let mut count = 0usize;
    let mut keys = BTreeSet::new();
    while let Some((node, depth)) = stack.pop() {
        count += 1;
        if count > MAX_LIBRARY_ITEM_NODES {
            return Err(LibraryError::Limit("too many nodes in an item"));
        }
        if depth > MAX_LIBRARY_ITEM_DEPTH {
            return Err(LibraryError::Limit("an item's tree is too deep"));
        }
        if node.label.trim().is_empty() {
            return Err(LibraryError::Invalid("a node has no text"));
        }
        check_text(&node.label, MAX_NAME_CHARS, "a node text is too long")?;
        if node.gate.is_none() && !node.children.is_empty() {
            return Err(LibraryError::Invalid("a step has children"));
        }
        if node.gate.is_some() && node.feasibility.is_some() {
            return Err(LibraryError::Invalid("a gate has a rating"));
        }
        if let Some(key) = &node.feasibility {
            check_text(key, MAX_SHORT_CHARS, "a rating key is too long")?;
        }
        if node.gate.is_some() && node.attack_type.is_some() {
            return Err(LibraryError::Invalid("a gate has an attack type"));
        }
        if let Some(key) = &node.attack_type {
            if key.trim().is_empty() {
                return Err(LibraryError::Invalid("an attack type key is empty"));
            }
            check_text(key, MAX_SHORT_CHARS, "an attack type key is too long")?;
        }
        if node.needs.len() > MAX_NEEDS {
            return Err(LibraryError::Limit("a node needs too many properties"));
        }
        for key in &node.needs {
            if key.trim().is_empty() {
                return Err(LibraryError::Invalid("a needs key is empty"));
            }
            check_text(key, MAX_SHORT_CHARS, "a needs key is too long")?;
        }
        if let Some(key) = &node.key {
            if !is_template_key(key) {
                return Err(LibraryError::Invalid("a node key is not valid"));
            }
            if !keys.insert(key.as_str()) {
                return Err(LibraryError::Invalid(
                    "two nodes of an item have the same key",
                ));
            }
        }
        stack.extend(node.children.iter().map(|c| (c, depth + 1)));
    }
    if it.kind == ItemKind::Leaf && (it.tree.gate.is_some() || !it.tree.children.is_empty()) {
        return Err(LibraryError::Invalid("a leaf item is more than one step"));
    }
    if matches!(it.kind, ItemKind::Fragment | ItemKind::Tree) && it.tree.gate.is_none() {
        return Err(LibraryError::Invalid(
            "a fragment or tree starts with a gate",
        ));
    }
    if it.kind == ItemKind::System && (it.tree.gate.is_some() || !it.tree.children.is_empty()) {
        return Err(LibraryError::Invalid(
            "a system template's tree is one step",
        ));
    }
    Ok(())
}

fn items_hash(items: &[LibraryItem]) -> String {
    use std::fmt::Write as _;
    // Serializing plain structs and maps cannot fail.
    let bytes = serde_json::to_vec(items).unwrap_or_default();
    Sha256::digest(bytes)
        .iter()
        .fold(String::with_capacity(64), |mut out, b| {
            let _ = write!(out, "{b:02x}");
            out
        })
}

fn decode_error(e: &serde_json::Error) -> LibraryError {
    LibraryError::Decode {
        line: e.line(),
        column: e.column(),
    }
}

impl LibraryPack {
    /// Builds a pack from items, checking them and computing the hash.
    ///
    /// # Errors
    ///
    /// [`LibraryError::Limit`] or [`LibraryError::Invalid`].
    pub fn new(meta: PackMeta, items: Vec<LibraryItem>) -> Result<Self, LibraryError> {
        check_items(&meta, &items)?;
        Ok(Self {
            hash: items_hash(&items),
            meta,
            items,
        })
    }

    /// Reads a pack from at most [`MAX_LIBRARY_PACK_BYTES`] bytes.
    ///
    /// # Errors
    ///
    /// Any [`LibraryError`].
    pub fn from_reader<R: Read>(reader: &mut R) -> Result<Self, LibraryError> {
        let mut bytes = Vec::new();
        reader
            .take(MAX_LIBRARY_PACK_BYTES as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| LibraryError::Io)?;
        Self::from_bytes(&bytes)
    }

    /// Reads a pack from bytes.
    ///
    /// # Errors
    ///
    /// [`LibraryError::TooLarge`] before anything is decoded, then
    /// [`LibraryError::Decode`] (unknown fields are refused),
    /// [`LibraryError::Unsupported`], [`LibraryError::Limit`],
    /// [`LibraryError::Invalid`] and [`LibraryError::HashMismatch`].
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, LibraryError> {
        if bytes.len() > MAX_LIBRARY_PACK_BYTES {
            return Err(LibraryError::TooLarge);
        }
        let file: PackFile = serde_json::from_slice(bytes).map_err(|e| decode_error(&e))?;
        if file.format != FORMAT || file.version != VERSION {
            return Err(LibraryError::Unsupported);
        }
        let meta = PackMeta {
            id: file.id,
            title: file.title,
            pack_version: file.pack_version,
            license: file.license,
            sources: file.sources,
        };
        check_items(&meta, &file.items)?;
        if items_hash(&file.items) != file.hash {
            return Err(LibraryError::HashMismatch);
        }
        Ok(Self {
            meta,
            hash: file.hash,
            items: file.items,
        })
    }

    /// For pack authors: reads a pack file whose hash is stale (an item was
    /// edited by hand), checks everything else, and returns the canonical
    /// bytes with the hash recomputed. The hash in the file is ignored.
    ///
    /// # Errors
    ///
    /// As [`from_bytes`](Self::from_bytes), except [`LibraryError::HashMismatch`].
    pub fn rehash(bytes: &[u8]) -> Result<Vec<u8>, LibraryError> {
        match Self::from_bytes(bytes) {
            Ok(pack) => Ok(pack.to_bytes()),
            Err(LibraryError::HashMismatch) => {
                let file: PackFile = serde_json::from_slice(bytes).map_err(|e| decode_error(&e))?;
                let meta = PackMeta {
                    id: file.id,
                    title: file.title,
                    pack_version: file.pack_version,
                    license: file.license,
                    sources: file.sources,
                };
                Ok(Self::new(meta, file.items)?.to_bytes())
            }
            Err(e) => Err(e),
        }
    }

    /// The pack as canonical JSON: the same pack always gives the same bytes.
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        let file = PackFile {
            format: FORMAT.to_owned(),
            version: VERSION,
            id: self.meta.id.clone(),
            title: self.meta.title.clone(),
            pack_version: self.meta.pack_version.clone(),
            license: self.meta.license.clone(),
            sources: self.meta.sources.clone(),
            hash: self.hash.clone(),
            items: self.items.clone(),
        };
        serde_json::to_vec(&file).unwrap_or_default()
    }

    /// The demo pack that ships with the app: a few items written from
    /// public sources (R155 Annex 5 and CAPEC titles), no ISO text.
    ///
    /// # Panics
    ///
    /// Never: a test checks that the file is a valid pack.
    #[must_use]
    pub fn builtin_demo() -> Self {
        Self::from_bytes(BUILTIN.as_bytes()).expect("the built-in library pack is valid")
    }

    /// The items, in pack order.
    #[must_use]
    pub fn items(&self) -> &[LibraryItem] {
        &self.items
    }

    /// The item with this id and its position in the pack. Time O(items).
    #[must_use]
    pub fn item_by_id(&self, id: &str) -> Option<(usize, &LibraryItem)> {
        self.items.iter().enumerate().find(|(_, it)| it.id == id)
    }

    /// SHA-256 of the items, as hex.
    #[must_use]
    pub fn hash(&self) -> &str {
        &self.hash
    }

    /// Pack ID.
    #[must_use]
    pub fn id(&self) -> &str {
        &self.meta.id
    }

    /// Title.
    #[must_use]
    pub fn title(&self) -> &str {
        &self.meta.title
    }

    /// Version of the content.
    #[must_use]
    pub fn pack_version(&self) -> &str {
        &self.meta.pack_version
    }

    /// License of the content.
    #[must_use]
    pub fn license(&self) -> &str {
        &self.meta.license
    }

    /// The public sources the items were written from.
    #[must_use]
    pub fn sources(&self) -> &str {
        &self.meta.sources
    }
}

// ---------------------------------------------------------------------------
// Search.
// ---------------------------------------------------------------------------

/// A search result: the item's position in the pack and its score (0 to
/// 1,000; higher is closer).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hit {
    /// Position in [`LibraryPack::items`].
    pub index: usize,
    /// Closeness of the match.
    pub score: u32,
}

/// Lower-cases, makes full-width ASCII half-width, turns katakana into
/// hiragana, and cuts at everything that is not a letter or digit.
fn tokens(text: &str) -> Vec<Vec<char>> {
    let mut out = vec![Vec::new()];
    for c in text.chars() {
        let c = match c {
            '\u{FF01}'..='\u{FF5E}' => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
            '\u{30A1}'..='\u{30F6}' => char::from_u32(c as u32 - 0x60).unwrap_or(c),
            _ => c,
        };
        if c.is_alphanumeric() {
            if let Some(t) = out.last_mut() {
                t.extend(c.to_lowercase());
            }
        } else if out.last().is_some_and(|t| !t.is_empty()) {
            out.push(Vec::new());
        }
    }
    out.retain(|t| !t.is_empty());
    out
}

/// Bigrams and trigrams of every token (a one-character token is its own
/// gram).
fn grams(text: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for t in tokens(text) {
        if t.len() == 1 {
            out.insert(t.iter().collect());
            continue;
        }
        for n in [2usize, 3] {
            for w in t.windows(n) {
                out.insert(w.iter().collect());
            }
        }
    }
    out
}

/// A search index over one pack. Built once, O(pack text).
#[derive(Clone, Debug)]
pub struct LibraryIndex {
    /// Inverted index: gram to sorted posting list `(item_idx, best_weight)`.
    postings: HashMap<String, Vec<(u32, u8)>>,
    facets: Vec<BTreeSet<(Facet, String)>>,
    all_facet_counts: Vec<(Facet, String, usize)>,
}

impl LibraryIndex {
    /// Indexes the items of `pack`.
    #[must_use]
    pub fn new(pack: &LibraryPack) -> Self {
        let mut postings: HashMap<String, Vec<(u32, u8)>> = HashMap::new();
        let mut facets = Vec::with_capacity(pack.items.len());
        let mut facet_totals: BTreeMap<(Facet, String), usize> = BTreeMap::new();
        for (item_idx, it) in pack.items.iter().enumerate() {
            let mut w: HashMap<String, u8> = HashMap::new();
            let mut add = |text: &str, weight: u8| {
                for g in grams(text) {
                    let slot = w.entry(g).or_insert(0);
                    *slot = (*slot).max(weight);
                }
            };
            add(&it.name, 4);
            it.aliases.iter().for_each(|a| add(a, 3));
            it.tags.iter().for_each(|t| add(t, 3));
            it.facets.values().flatten().for_each(|v| add(v, 2));
            add(&it.notes, 1);
            let mut stack = vec![&it.tree];
            while let Some(n) = stack.pop() {
                add(&n.label, 1);
                stack.extend(n.children.iter());
            }
            let idx = u32::try_from(item_idx).unwrap_or(u32::MAX);
            for (g, weight) in w {
                postings.entry(g).or_default().push((idx, weight));
            }
            let item_facets: BTreeSet<(Facet, String)> = it
                .facets
                .iter()
                .flat_map(|(f, vs)| vs.iter().map(move |v| (*f, v.clone())))
                .collect();
            for f in &item_facets {
                *facet_totals.entry(f.clone()).or_default() += 1;
            }
            facets.push(item_facets);
        }
        let all_facet_counts = facet_totals
            .into_iter()
            .map(|((f, v), n)| (f, v, n))
            .collect();
        Self {
            postings,
            facets,
            all_facet_counts,
        }
    }

    fn passes(&self, i: usize, filter: &FacetFilter) -> bool {
        filter.iter().all(|f| self.facets[i].contains(f))
    }

    /// Items that match `query` and have every facet in `filter`, closest
    /// first. At least half of the query's grams must be found. An empty
    /// query lists the items that pass the filter in pack order.
    #[must_use]
    pub fn search(&self, query: &str, filter: &FacetFilter) -> Vec<Hit> {
        let q = grams(query);
        if q.is_empty() {
            return (0..self.facets.len())
                .filter(|&i| self.passes(i, filter))
                .map(|index| Hit { index, score: 0 })
                .collect();
        }
        let mut acc = vec![(0u32, 0u32); self.facets.len()];
        let mut touched = Vec::new();
        for g in &q {
            if let Some(list) = self.postings.get(g) {
                for &(idx, w) in list {
                    let i = idx as usize;
                    if acc[i].0 == 0 {
                        touched.push(i);
                    }
                    acc[i].0 += 1;
                    acc[i].1 += u32::from(w);
                }
            }
        }
        touched.sort_unstable();
        let q_len = q.len();
        let denom = 4 * u32::try_from(q_len).unwrap_or(u32::MAX);
        let mut hits = Vec::with_capacity(touched.len());
        for i in touched {
            let (found, total) = acc[i];
            if (found as usize) * 2 < q_len || !self.passes(i, filter) {
                continue;
            }
            let score = total * 1000 / denom;
            hits.push(Hit { index: i, score });
        }
        // Stable: equal scores keep pack order.
        hits.sort_by_key(|h| std::cmp::Reverse(h.score));
        hits
    }

    /// The facet values of the items that pass `filter`, with how many items
    /// have each, in facet and value order.
    #[must_use]
    pub fn facet_counts(&self, filter: &FacetFilter) -> Vec<(Facet, String, usize)> {
        if filter.is_empty() {
            return self.all_facet_counts.clone();
        }
        let mut counts: BTreeMap<(Facet, String), usize> = BTreeMap::new();
        for i in 0..self.facets.len() {
            if self.passes(i, filter) {
                for f in &self.facets[i] {
                    *counts.entry(f.clone()).or_default() += 1;
                }
            }
        }
        counts.into_iter().map(|((f, v), n)| (f, v, n)).collect()
    }
}
