//! Putting a library item into the project (job 057, LIB-03 and LIB-04).
//!
//! An item is copied: as a new tree, under a gate of a tree, or in place of a
//! step. The whole insert is one batch, so one undo takes it back. Ratings
//! come along only when the user asks, and each one is marked for review. A
//! suggested attack type is filled in on the copy and counted in the origin note.
//! A name that the tree already has is never merged silently: the copy gets
//! its own text ("name (2)") unless the user ticked the name to be shared.

use std::collections::{BTreeMap, BTreeSet};

use aegis_model::catalog_pack::CatalogPack;
use aegis_model::library::{ItemNode, LibraryItem, LibraryPack};
use aegis_model::{
    ConditionId, ElementRef, MAX_ATTACK_TREE_NODES, MAX_LABEL_BYTES, Node, NodeId, Op, Project,
    Provenance, StepTarget, ThreatId, TreeId,
};

use crate::commands::EditError;
use crate::i18n::{Catalog, Language, shared};
use crate::phrase::Explain as _;

/// Where the copy goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InsertMode {
    /// A tree of its own, optionally linked to a threat.
    NewTree {
        /// New ID.
        id: TreeId,
        /// The threat to link it to.
        threat: Option<ThreatId>,
    },
    /// A child of a gate, after its other children.
    UnderGate {
        /// The tree.
        tree: TreeId,
        /// The gate.
        gate: NodeId,
    },
    /// Instead of one step, at its place.
    InPlaceOfLeaf {
        /// The tree.
        tree: TreeId,
        /// The step.
        leaf: NodeId,
    },
}

/// What the user chose besides the place.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InsertOptions {
    /// Bring the suggested ratings along (each is marked for review).
    pub with_ratings: bool,
    /// Texts of steps to share with the step the tree already has, instead
    /// of copying them.
    pub share: BTreeSet<String>,
    /// Share every step the tree already has (the panel's one tick).
    pub share_all: bool,
    /// The language of the note that says where the copy is from.
    pub language: Language,
}

fn err(text: &'static str) -> EditError {
    EditError::Library(text.into())
}

/// One built-in catalog pack, flattened for the library panel (job 112,
/// DOM-04). Catalog packs are metadata only: they are searchable and shown,
/// never inserted into a project.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogView {
    /// The catalog key (for example `capec`).
    pub key: String,
    /// The original catalog name.
    pub name: String,
    /// The original short description.
    pub description: String,
    /// Official homepage.
    pub source_url: String,
    /// Official license-terms page.
    pub terms_url: String,
    /// The required attribution text.
    pub attribution: String,
    /// The license grant, kept for review.
    pub license_terms: String,
}

impl CatalogView {
    fn from_pack(pack: &CatalogPack) -> Self {
        let c = pack.catalog();
        CatalogView {
            key: pack.id().to_owned(),
            name: c.name().to_owned(),
            description: c.description().to_owned(),
            source_url: c.source_url().to_owned(),
            terms_url: c.terms_url().to_owned(),
            attribution: c.attribution().to_owned(),
            license_terms: c.license_terms().to_owned(),
        }
    }

    /// The text shown in the preview, with links and attribution.
    pub fn preview(&self, words: &Catalog) -> String {
        let mut out = String::new();
        out.push_str(&self.name);
        out.push('\n');
        out.push_str(&self.description);
        for (id, value) in [
            ("library-catalog-source", &self.source_url),
            ("library-catalog-terms", &self.terms_url),
            ("library-catalog-attribution", &self.attribution),
            ("library-catalog-license", &self.license_terms),
        ] {
            out.push('\n');
            out.push_str(&words.tr_with(id, &[("value", value)]));
        }
        out
    }
}

/// The three built-in catalog packs, in a stable order (job 112).
pub fn builtin_catalogs() -> Vec<CatalogView> {
    [
        CatalogPack::builtin_capec(),
        CatalogPack::builtin_mitre_attack(),
        CatalogPack::builtin_emb3d(),
    ]
    .iter()
    .map(CatalogView::from_pack)
    .collect()
}

/// The texts of the item that the tree it goes into already has, in item
/// order. The UI offers these as "share instead of copy" ticks.
#[must_use]
pub fn matching_labels(project: &Project, mode: &InsertMode, item: &LibraryItem) -> Vec<String> {
    let (tree, skip) = match mode {
        InsertMode::NewTree { .. } => return Vec::new(),
        InsertMode::UnderGate { tree, .. } => (tree, None),
        InsertMode::InPlaceOfLeaf { tree, leaf } => (tree, Some(*leaf)),
    };
    let Some(t) = project
        .attack_tree_idx(tree)
        .and_then(|i| project.attack_tree(i))
    else {
        return Vec::new();
    };
    let have: BTreeSet<&str> = t
        .iter()
        .filter(|(_, id, _)| Some(*id) != skip)
        .map(|(_, _, n)| n.label())
        .collect();
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    let mut stack = vec![&item.tree];
    while let Some(n) = stack.pop() {
        if have.contains(n.label.as_str()) && seen.insert(n.label.as_str()) {
            out.push(n.label.clone());
        }
        stack.extend(n.children.iter().rev());
    }
    out
}

/// The nodes made for a tree, by key or index path (job 212).
pub(crate) type NodeParts = Vec<(String, NodeId)>;

struct Builder<'a> {
    project: &'a Project,
    tree: TreeId,
    options: &'a InsertOptions,
    prov: Provenance,
    ops: Vec<Op>,
    /// Texts in use, in the tree and among the copies.
    used: BTreeSet<String>,
    /// Existing steps by text that may be shared, with the number of extra
    /// parents each has, counting the links made so far.
    shareable: BTreeMap<String, (NodeId, u32)>,
    /// Arena size as the ops build it up.
    count: u32,
    /// Steps whose attack type was filled in.
    typed: usize,
    /// Switch key to condition, for a tree made from a system template (job
    /// 211); `None` for a library insert, which ignores `needs`.
    needs: Option<&'a BTreeMap<String, ConditionId>>,
    /// Each node made with `AddTreeNode`, by its key or index path (`@`,
    /// `@0`, `@0.1`), for base links (job 212).
    parts: NodeParts,
}

impl<'a> Builder<'a> {
    fn new(
        project: &'a Project,
        tree: TreeId,
        options: &'a InsertOptions,
        prov: Provenance,
        needs: Option<&'a BTreeMap<String, ConditionId>>,
    ) -> Self {
        Builder {
            project,
            tree,
            options,
            prov,
            ops: Vec::new(),
            used: BTreeSet::new(),
            shareable: BTreeMap::new(),
            count: 0,
            typed: 0,
            needs,
            parts: Vec::new(),
        }
    }

    /// The conditions of `keys`, through the switch map; empty without one.
    fn mapped(&self, keys: &[String]) -> Result<BTreeSet<ConditionId>, EditError> {
        let Some(map) = self.needs else {
            return Ok(BTreeSet::new());
        };
        keys.iter()
            .map(|k| {
                map.get(k).copied().ok_or_else(|| {
                    err("the template tree needs a property the template does not have")
                })
            })
            .collect()
    }

    fn unique(&mut self, label: &str) -> Result<String, EditError> {
        let mut text = label.to_owned();
        let mut n = 2;
        while self.used.contains(&text) {
            text = format!("{label} ({n})");
            n += 1;
        }
        if text.len() > MAX_LABEL_BYTES {
            return Err(err("a name of the item is too long once it is made unique"));
        }
        self.used.insert(text.clone());
        Ok(text)
    }

    fn rating(&mut self, node: &ItemNode, id: NodeId) -> Result<(), EditError> {
        let (true, Some(key)) = (self.options.with_ratings, &node.feasibility) else {
            return Ok(());
        };
        let level = self
            .project
            .methodology()
            .feasibility_level(key)
            .ok_or_else(|| {
                err("the item rates a step with a level this methodology does not have")
            })?;
        self.ops.push(Op::SetStepFeasibility {
            target: StepTarget::Step(self.tree, id),
            level: Some(level),
            provenance: self.prov.clone(),
        });
        self.ops.push(Op::SetReviewMark {
            tree: self.tree,
            node: id,
            marked: true,
            provenance: self.prov.clone(),
        });
        Ok(())
    }

    /// Fills in the suggested attack type when the methodology has the key.
    fn attack_type(&mut self, node: &ItemNode, id: NodeId) {
        let Some(key) = &node.attack_type else {
            return;
        };
        if let Some(t) = self.project.methodology().attack_type(key) {
            self.ops.push(Op::SetStepAttackType {
                target: StepTarget::Step(self.tree, id),
                attack_type: Some(t),
                provenance: self.prov.clone(),
            });
            self.typed += 1;
        }
    }

    /// Adds `node` and everything below it, parents before children. With a
    /// switch map, each step needs the conditions of its own `needs` and of
    /// every gate above it, starting from `inherited`. `path` is the index
    /// path of `node`; each node made is recorded in `parts`.
    fn add(
        &mut self,
        node: &ItemNode,
        parent: NodeId,
        position: u32,
        path: &str,
        inherited: BTreeSet<ConditionId>,
    ) -> Result<(), EditError> {
        let mut stack = vec![(node, parent, position, path.to_owned(), inherited)];
        while let Some((n, parent, position, path, inherited)) = stack.pop() {
            if n.children.is_empty()
                && n.gate.is_none()
                && let Some((existing, extra)) = self
                    .shareable
                    .get_mut(&n.label)
                    .filter(|_| self.options.share_all || self.options.share.contains(&n.label))
            {
                self.ops.push(Op::LinkTreeNode {
                    tree: self.tree,
                    parent,
                    child: *existing,
                    position,
                    slot: *extra,
                    provenance: self.prov.clone(),
                });
                *extra += 1;
                continue;
            }
            let label = self.unique(&n.label)?;
            let id = NodeId::new_v7();
            let node_value = match n.gate {
                Some(kind) => Node::gate(kind, label.as_str()),
                None => Node::step(label.as_str()),
            };
            self.ops.push(Op::AddTreeNode {
                tree: self.tree,
                parent,
                id,
                node: node_value,
                index: self.count,
                position,
                provenance: self.prov.clone(),
            });
            self.count += 1;
            let part = n.key.clone().unwrap_or_else(|| path.clone());
            self.parts.push((part, id));
            let mut conditions = inherited;
            conditions.extend(self.mapped(&n.needs)?);
            if n.gate.is_none() {
                for &condition in &conditions {
                    self.ops.push(Op::NeedStepCondition {
                        tree: self.tree,
                        node: id,
                        condition,
                        provenance: self.prov.clone(),
                    });
                }
            }
            self.rating(n, id)?;
            self.attack_type(n, id);
            // Children are pushed backwards so they pop in order.
            let sep = if path == "@" { "" } else { "." };
            for (i, c) in n.children.iter().enumerate().rev() {
                let p = u32::try_from(i).map_err(|_| err("too many children"))?;
                stack.push((c, id, p, format!("{path}{sep}{i}"), conditions.clone()));
            }
        }
        Ok(())
    }
}

/// The server reads the reference in brackets, so it is the same in every
/// language: `(<pack> <version>, item <id>)`.
fn origin_note(pack: &LibraryPack, item: &LibraryItem, typed: usize, language: Language) -> String {
    let words = shared(language);
    let mut note = words.tr_with(
        "library-note-copied",
        &[
            ("title", pack.title()),
            ("pack", pack.id()),
            ("version", pack.pack_version()),
            ("item", &item.id),
            ("license", pack.license()),
        ],
    );
    if typed >= 1 {
        note.push_str(&words.tr_with("library-note-types", &[("n", &typed.to_string())]));
    }
    if pack.id() == aegis_model::library::company::PACK_ID && !pack.sources().trim().is_empty() {
        let sources: Vec<&str> = pack.sources().split_whitespace().collect();
        note.push_str(&words.tr_with("library-note-sources", &[("sources", &sources.join(" "))]));
    }
    note
}

/// Whether `line` of a description is the note that an insert left there, in
/// any language: a project can hold notes from windows in both. O(line).
#[must_use]
pub fn is_origin_note(line: &str) -> bool {
    // Stands for each value of the message; no description holds it.
    const VALUE: &str = "\0";
    [Language::En, Language::Ja].into_iter().any(|language| {
        let note = shared(language).tr_with(
            "library-note-copied",
            &["title", "pack", "version", "item", "license"].map(|name| (name, VALUE)),
        );
        let mut fixed = note.split(VALUE);
        let mut rest = fixed.next().and_then(|start| line.strip_prefix(start));
        for part in fixed {
            rest = rest.and_then(|r| r.split_once(part)).map(|(_, r)| r);
        }
        rest.is_some()
    })
}

/// Builds the ops of one insert. The author `actor` and time go into the
/// provenance of every op; the tree and its steps are marked as from a
/// catalog.
///
/// # Errors
///
/// [`EditError`] if the place is wrong (gone, a step instead of a gate, the
/// root or a shared step to replace), the tree would grow past the cap, or
/// the item does not fit this methodology.
pub fn insert_ops(
    project: &Project,
    pack: &LibraryPack,
    item: usize,
    mode: &InsertMode,
    options: &InsertOptions,
    actor: &str,
    now_ms: u64,
) -> Result<Vec<Op>, EditError> {
    let item = tree_item(pack, item)?;
    let prov = Provenance::catalog(actor, now_ms);
    let human = Provenance::human(actor, now_ms);
    let nodes = count_nodes(&item.tree);
    let tree = match mode {
        InsertMode::NewTree { id, .. } => *id,
        InsertMode::UnderGate { tree, .. } | InsertMode::InPlaceOfLeaf { tree, .. } => *tree,
    };
    let mut b = Builder::new(project, tree, options, prov.clone(), None);
    match mode {
        InsertMode::NewTree { id, threat } => {
            new_tree(&mut b, pack, item, *id, *threat, human)?;
        }
        InsertMode::UnderGate { tree, gate } | InsertMode::InPlaceOfLeaf { tree, leaf: gate } => {
            let t = project
                .attack_tree_idx(tree)
                .and_then(|i| project.attack_tree(i))
                .ok_or(EditError::Missing)?;
            let at = t.idx_of(gate).ok_or(EditError::Missing)?;
            let in_place = matches!(mode, InsertMode::InPlaceOfLeaf { .. });
            let (parent, position) = if in_place {
                if t.get(at).is_some_and(|n| n.gate_kind().is_some()) {
                    return Err(err("only a step can be replaced, not a gate"));
                }
                let mut parents = t.parents(at);
                let (Some(owner), None) = (parents.next(), parents.next()) else {
                    return Err(err(
                        "this step is shared or is the root; unlink it or pick another",
                    ));
                };
                let position = t.children(owner).iter().position(|c| *c == at).unwrap_or(0);
                (
                    t.id_of(owner).ok_or(EditError::Missing)?,
                    u32::try_from(position).map_err(|_| err("too many children"))?,
                )
            } else {
                if t.get(at).and_then(Node::gate_kind).is_none() {
                    return Err(err("a step cannot take children; pick a gate"));
                }
                (
                    *gate,
                    u32::try_from(t.children(at).len()).map_err(|_| err("too many children"))?,
                )
            };
            let removed = in_place.then_some(*gate);
            let total = t.len() + nodes - usize::from(in_place);
            if total > MAX_ATTACK_TREE_NODES {
                return Err(err("the tree would get too large"));
            }
            for (idx, id, n) in t.iter() {
                if Some(id) == removed {
                    continue;
                }
                b.used.insert(n.label().to_owned());
                if n.gate_kind().is_none() && n.children().is_empty() {
                    let extra =
                        u32::try_from(t.parents(idx).count().saturating_sub(1)).unwrap_or(0);
                    b.shareable.insert(n.label().to_owned(), (id, extra));
                }
            }
            b.count = u32::try_from(t.len()).map_err(|_| err("the tree is too large"))?;
            if let Some(leaf) = removed {
                b.ops.extend(crate::tree_diff::clear_step_ops(
                    project, *tree, leaf, &prov,
                ));
            }
            b.add(&item.tree, parent, position, "@", BTreeSet::new())?;
            if let Some(leaf) = removed {
                b.ops.push(Op::RemoveTreeNode {
                    tree: *tree,
                    id: leaf,
                    provenance: prov.clone(),
                });
            }
            let note = origin_note(pack, item, b.typed, options.language);
            let old = project.description(ElementRef::Tree(*tree)).unwrap_or("");
            let text = if old.is_empty() {
                note
            } else {
                format!("{old}\n{note}")
            };
            if text.chars().count() > ElementRef::Tree(*tree).max_chars() {
                return Err(err("the tree's description is full; shorten it first"));
            }
            b.ops.push(Op::SetDescription {
                target: ElementRef::Tree(*tree),
                text: text.into(),
                provenance: human,
            });
        }
    }
    Ok(b.ops)
}

/// The item to copy as a tree: not a system template.
fn tree_item(pack: &LibraryPack, item: usize) -> Result<&LibraryItem, EditError> {
    let item = pack.items().get(item).ok_or(EditError::Missing)?;
    if item.kind == aegis_model::library::ItemKind::System {
        return Err(err(
            "a system template makes a system; use New system from template",
        ));
    }
    Ok(item)
}

/// The ops of a new tree `id` from `item`, linked to `threat` when given.
fn new_tree(
    b: &mut Builder<'_>,
    pack: &LibraryPack,
    item: &LibraryItem,
    id: TreeId,
    threat: Option<ThreatId>,
    human: Provenance,
) -> Result<(), EditError> {
    let label = b.unique(&item.tree.label)?;
    let root = NodeId::new_v7();
    let root_node = match item.tree.gate {
        Some(kind) => Node::gate(kind, label.as_str()),
        None => Node::step(label.as_str()),
    };
    let tree = aegis_model::AttackTree::new(root, root_node).map_err(|_| EditError::EmptyName)?;
    b.ops.push(Op::AddAttackTree {
        role: Default::default(),
        id,
        tree,
        step_feasibility: Vec::new(),
        provenance: b.prov.clone(),
    });
    for condition in b.mapped(&item.tree.needs)? {
        b.ops.push(Op::NeedCondition {
            element: ElementRef::Tree(id),
            condition,
            provenance: b.prov.clone(),
        });
    }
    b.count = 1;
    let part = item.tree.key.clone().unwrap_or_else(|| "@".to_owned());
    b.parts.push((part, root));
    b.rating(&item.tree, root)?;
    b.attack_type(&item.tree, root);
    for (i, c) in item.tree.children.iter().enumerate() {
        let p = u32::try_from(i).map_err(|_| err("too many children"))?;
        b.add(c, root, p, &format!("@{i}"), BTreeSet::new())?;
    }
    if let Some(threat) = threat {
        b.ops.push(Op::SetThreatAttackTree {
            threat,
            tree: Some(id),
            provenance: human.clone(),
        });
    }
    let note = origin_note(pack, item, b.typed, b.options.language);
    b.ops.push(Op::SetDescription {
        target: ElementRef::Tree(id),
        text: note.into(),
        provenance: human,
    });
    Ok(())
}

/// The ops of the base attack tree of a system template (job 211): what
/// [`insert_ops`] builds for a new tree linked to `threat`, with default
/// options and its note in `language`, plus the conditions the tree and its steps need through `needs`
/// (switch key to condition). The threat is not looked up: it is made in the
/// same batch. Also returns each node made, by its key or index path.
///
/// # Errors
///
/// [`EditError`] if the item is gone or a system template, a `needs` key is
/// not in `needs`, or the item does not fit this methodology.
#[allow(clippy::too_many_arguments)]
pub(crate) fn template_tree_ops(
    project: &Project,
    pack: &LibraryPack,
    item: usize,
    id: TreeId,
    threat: ThreatId,
    needs: &BTreeMap<String, ConditionId>,
    actor: &str,
    now_ms: u64,
    language: Language,
) -> Result<(Vec<Op>, NodeParts), EditError> {
    let item = tree_item(pack, item)?;
    let options = InsertOptions {
        language,
        ..InsertOptions::default()
    };
    let prov = Provenance::catalog(actor, now_ms);
    let mut b = Builder::new(project, id, &options, prov, Some(needs));
    new_tree(
        &mut b,
        pack,
        item,
        id,
        Some(threat),
        Provenance::human(actor, now_ms),
    )?;
    Ok((b.ops, b.parts))
}

/// Labels and the next arena index for branches appended to one live tree.
pub(crate) struct SubtreeAppend {
    used: BTreeSet<String>,
    count: u32,
}

impl SubtreeAppend {
    pub(crate) fn new(project: &Project, tree: TreeId) -> Result<Self, EditError> {
        let t = project
            .attack_tree_idx(&tree)
            .and_then(|i| project.attack_tree(i))
            .ok_or(EditError::Missing)?;
        Ok(Self {
            used: t.iter().map(|(_, _, n)| n.label().to_owned()).collect(),
            count: u32::try_from(t.len()).map_err(|_| err("the tree is too large"))?,
        })
    }

    /// Appends a branch under a live parent and records its stable part keys.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn subtree_ops(
        &mut self,
        project: &Project,
        tree: TreeId,
        parent: NodeId,
        position: u32,
        node: &ItemNode,
        path: &str,
        inherited: BTreeSet<ConditionId>,
        needs: &BTreeMap<String, ConditionId>,
        provenance: Provenance,
    ) -> Result<(Vec<Op>, NodeParts), EditError> {
        if self.count as usize + count_nodes(node) > MAX_ATTACK_TREE_NODES {
            return Err(err("the tree would get too large"));
        }
        let options = InsertOptions::default();
        let mut b = Builder::new(project, tree, &options, provenance, Some(needs));
        b.used = std::mem::take(&mut self.used);
        b.count = self.count;
        b.add(node, parent, position, path, inherited)?;
        self.used = b.used;
        self.count = b.count;
        Ok((b.ops, b.parts))
    }
}

fn count_nodes(n: &ItemNode) -> usize {
    1 + n.children.iter().map(count_nodes).sum::<usize>()
}

/// The longest search text the panel takes.
pub const MAX_QUERY_CHARS: usize = 200;

/// What the Library panel shows and has chosen: the search text, the facet
/// narrowing and the picked item. Pure state; the window only draws it.
pub struct LibraryView {
    pack: std::sync::Arc<LibraryPack>,
    index: aegis_model::library::LibraryIndex,
    query: String,
    filter: aegis_model::library::FacetFilter,
    hits: Vec<aegis_model::library::Hit>,
    choices: Vec<(aegis_model::library::Facet, String, usize)>,
    picked: Option<usize>,
    /// The built-in catalog packs, searchable but not insertable (job 112).
    catalogs: Vec<CatalogView>,
    /// The picked catalog's position in `catalogs`.
    catalog_picked: Option<usize>,
}

/// The catalog id of the name of a facet.
fn facet_id(f: aegis_model::library::Facet) -> &'static str {
    use aegis_model::library::Facet;
    match f {
        Facet::Stride => "library-facet-stride",
        Facet::Interface => "library-facet-interface",
        Facet::Asset => "library-facet-asset",
        Facet::Attack => "library-facet-attack",
        Facet::Catalog => "library-facet-catalog",
    }
}

impl LibraryView {
    /// A panel over `pack`, listing everything.
    #[must_use]
    pub fn new(pack: std::sync::Arc<LibraryPack>) -> Self {
        let index = aegis_model::library::LibraryIndex::new(&pack);
        let mut v = Self {
            pack,
            index,
            query: String::new(),
            filter: aegis_model::library::FacetFilter::new(),
            hits: Vec::new(),
            choices: Vec::new(),
            picked: None,
            catalogs: builtin_catalogs(),
            catalog_picked: None,
        };
        v.refresh();
        v
    }

    fn refresh(&mut self) {
        self.hits = self.index.search(&self.query, &self.filter);
        // System templates make systems, not trees: the tree panel hides them.
        self.hits.retain(|h| {
            self.pack
                .items()
                .get(h.index)
                .is_some_and(|it| it.kind != aegis_model::library::ItemKind::System)
        });
        self.choices = self.index.facet_counts(&self.filter);
        // The chosen facets stay on the list, so they can be turned off.
        for (f, v) in &self.filter {
            if !self.choices.iter().any(|(cf, cv, _)| cf == f && cv == v) {
                self.choices.push((*f, v.clone(), 0));
            }
        }
        self.choices.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
        if self
            .picked
            .is_some_and(|p| !self.hits.iter().any(|h| h.index == p))
        {
            self.picked = None;
        }
        if self
            .catalog_picked
            .is_some_and(|p| !self.catalog_hits().iter().any(|(i, _)| *i == p))
        {
            self.catalog_picked = None;
        }
    }

    /// The pack.
    #[must_use]
    pub fn pack(&self) -> &std::sync::Arc<LibraryPack> {
        &self.pack
    }

    /// Searches. Text beyond [`MAX_QUERY_CHARS`] is dropped.
    pub fn set_query(&mut self, text: &str) {
        self.query = text.chars().take(MAX_QUERY_CHARS).collect();
        self.refresh();
    }

    /// The search text.
    #[must_use]
    pub fn query(&self) -> &str {
        &self.query
    }

    /// The facet choices as dropdown lines, `Interface: CAN (4)`; a chosen
    /// one starts with a check mark.
    #[must_use]
    pub fn facet_choices(&self, words: &Catalog) -> Vec<String> {
        self.choices
            .iter()
            .map(|(f, v, n)| {
                let mark = if self.filter.contains(&(*f, v.clone())) {
                    "✓ "
                } else {
                    ""
                };
                format!("{mark}{}: {v} ({n})", words.tr(facet_id(*f)))
            })
            .collect()
    }

    /// Turns the facet at this position of [`Self::facet_choices`] on or off.
    pub fn toggle_facet(&mut self, position: usize) {
        let Some((f, v, _)) = self.choices.get(position) else {
            return;
        };
        let key = (*f, v.clone());
        if !self.filter.remove(&key) {
            self.filter.insert(key);
        }
        self.refresh();
    }

    /// Drops every facet choice.
    pub fn clear_filters(&mut self) {
        self.filter.clear();
        self.refresh();
    }

    /// The chosen facets as one line, empty when there are none.
    #[must_use]
    pub fn filter_text(&self, words: &Catalog) -> String {
        self.filter
            .iter()
            .map(|(f, v)| format!("{}: {v}", words.tr(facet_id(*f))))
            .collect::<Vec<_>>()
            .join("; ")
    }

    /// The list rows: name and kind.
    #[must_use]
    pub fn rows(&self, words: &Catalog) -> Vec<Vec<String>> {
        use aegis_model::library::ItemKind;
        self.hits
            .iter()
            .map(|h| {
                let it = &self.pack.items()[h.index];
                let kind = match it.kind {
                    ItemKind::Leaf => "library-kind-step",
                    ItemKind::Fragment => "library-kind-fragment",
                    ItemKind::Tree => "library-kind-tree",
                    ItemKind::Template => "library-kind-template",
                    ItemKind::System => "library-kind-system",
                };
                vec![it.name.clone(), words.tr(kind)]
            })
            .collect()
    }

    /// Picks the item at this row, or none.
    pub fn pick(&mut self, row: Option<usize>) {
        self.picked = row.and_then(|r| self.hits.get(r)).map(|h| h.index);
    }

    /// The picked item's position in the pack.
    #[must_use]
    pub fn picked_item(&self) -> Option<usize> {
        self.picked
    }

    /// The row of the picked item.
    #[must_use]
    pub fn picked_row(&self) -> Option<usize> {
        let p = self.picked?;
        self.hits.iter().position(|h| h.index == p)
    }

    /// The text of the preview: the outline, the notes, where it is from.
    #[must_use]
    pub fn preview(&self, words: &Catalog) -> String {
        let Some(item) = self.picked.and_then(|p| self.pack.items().get(p)) else {
            return String::new();
        };
        let mut out = String::new();
        let mut stack = vec![(&item.tree, 0usize)];
        while let Some((n, depth)) = stack.pop() {
            let gate = match n.gate {
                Some(aegis_model::GateKind::And) => "AND ",
                Some(aegis_model::GateKind::Or) => "OR ",
                Some(aegis_model::GateKind::SeqAnd) => "SEQ ",
                None => "- ",
            };
            out.push_str(&"  ".repeat(depth));
            out.push_str(gate);
            out.push_str(&n.label);
            if let Some(f) = &n.feasibility {
                out.push_str(&format!("  [{f}]"));
            }
            if let Some(k) = &n.attack_type {
                let kind = words.tr_with("library-preview-type", &[("key", k)]);
                out.push_str(&format!("  {{{kind}}}"));
            }
            out.push('\n');
            stack.extend(n.children.iter().rev().map(|c| (c, depth + 1)));
        }
        if !item.notes.is_empty() {
            out.push('\n');
            out.push_str(&item.notes);
            out.push('\n');
        }
        out.push('\n');
        out.push_str(&words.tr_with(
            "library-preview-from",
            &[
                ("title", self.pack.title()),
                ("version", self.pack.pack_version()),
                ("license", self.pack.license()),
            ],
        ));
        out.push('\n');
        out
    }

    /// The catalog packs whose metadata matches the query. An empty query
    /// lists every catalog (job 112).
    fn catalog_hits(&self) -> Vec<(usize, &CatalogView)> {
        let q = self.query.to_lowercase();
        self.catalogs
            .iter()
            .enumerate()
            .filter(|(_, c)| {
                q.is_empty()
                    || c.name.to_lowercase().contains(&q)
                    || c.key.to_lowercase().contains(&q)
                    || c.description.to_lowercase().contains(&q)
                    || c.attribution.to_lowercase().contains(&q)
            })
            .collect()
    }

    /// The catalog list rows: name and key.
    #[must_use]
    pub fn catalog_rows(&self) -> Vec<Vec<String>> {
        self.catalog_hits()
            .into_iter()
            .map(|(_, c)| vec![c.name.clone(), c.key.clone()])
            .collect()
    }

    /// Picks the catalog at this row, or none.
    pub fn pick_catalog(&mut self, row: Option<usize>) {
        self.catalog_picked = row.and_then(|r| self.catalog_hits().get(r).map(|(i, _)| *i));
    }

    /// The row of the picked catalog.
    #[must_use]
    pub fn catalog_picked_row(&self) -> Option<usize> {
        let p = self.catalog_picked?;
        self.catalog_hits().iter().position(|(i, _)| *i == p)
    }

    /// The preview of the picked catalog, or a hint when none is picked.
    #[must_use]
    pub fn catalog_preview(&self, words: &Catalog) -> String {
        self.catalog_picked
            .and_then(|p| self.catalogs.get(p))
            .map_or_else(String::new, |c| c.preview(words))
    }
}

/// Converts a live shared fragment in `project` into a detached, validated
/// [`LibraryItem`] (`ItemKind::Fragment`) for explicit saving (144a).
///
/// Expands nested fragment references in place and copies DAG descendants on
/// each path, enforcing [`aegis_model::library::MAX_LIBRARY_ITEM_NODES`],
/// [`aegis_model::library::MAX_LIBRARY_ITEM_DEPTH`], and
/// [`aegis_model::MAX_FRAGMENT_DEPTH`]. Direct step feasibility is included
/// only when `with_ratings` is true.
///
/// # Errors
///
/// Returns [`EditError`] if `tree` is missing or not a [`TreeRole::Fragment`],
/// if a referenced fragment is missing, non-fragment, or cyclic, if limits are
/// exceeded, if a methodology key cannot be resolved, or if the resulting item
/// fails [`LibraryItem::validate`].
pub fn fragment_library_item(
    project: &Project,
    tree: TreeId,
    item_id: String,
    with_ratings: bool,
) -> Result<LibraryItem, EditError> {
    use aegis_model::library::{ItemKind, MAX_LIBRARY_ITEM_DEPTH, MAX_LIBRARY_ITEM_NODES};
    use aegis_model::{MAX_FRAGMENT_DEPTH, NodeIdx, TreeIdx, TreeRole};

    let root_tree = project.attack_tree_idx(&tree).ok_or(EditError::Missing)?;
    if project.attack_tree_role(root_tree) != Some(TreeRole::Fragment) {
        return Err(err("only a shared fragment can be exported to the library"));
    }
    let attack_tree = project.attack_tree(root_tree).ok_or(EditError::Missing)?;
    let root_idx = attack_tree.root();
    let name = attack_tree
        .get(root_idx)
        .ok_or(EditError::Missing)?
        .label()
        .to_owned();

    struct Converter<'a> {
        project: &'a Project,
        with_ratings: bool,
        emitted: usize,
        active_fragments: Vec<TreeIdx>,
    }

    impl Converter<'_> {
        fn convert(
            &mut self,
            tree_idx: TreeIdx,
            node_idx: NodeIdx,
            depth: usize,
        ) -> Result<ItemNode, EditError> {
            if depth > MAX_LIBRARY_ITEM_DEPTH {
                return Err(err("expanded fragment exceeds maximum library item depth"));
            }
            let tree = self
                .project
                .attack_tree(tree_idx)
                .ok_or(EditError::Missing)?;
            let node = tree.get(node_idx).ok_or(EditError::Missing)?;

            if let Some(target_idx) = self.project.step_fragment(tree_idx, node_idx) {
                if self.project.attack_tree_role(target_idx) != Some(TreeRole::Fragment) {
                    return Err(err("fragment reference does not point to a fragment"));
                }
                if self.active_fragments.contains(&target_idx) {
                    return Err(err("fragment references form a cycle"));
                }
                if self.active_fragments.len() > MAX_FRAGMENT_DEPTH {
                    return Err(err("nested fragment references exceed maximum depth"));
                }
                let target_tree = self
                    .project
                    .attack_tree(target_idx)
                    .ok_or(EditError::Missing)?;
                self.active_fragments.push(target_idx);
                let out = self.convert(target_idx, target_tree.root(), depth);
                self.active_fragments.pop();
                return out;
            }

            self.emitted += 1;
            if self.emitted > MAX_LIBRARY_ITEM_NODES {
                return Err(err("expanded fragment exceeds maximum library item nodes"));
            }

            if let Some(gate) = node.gate_kind() {
                let mut children = Vec::new();
                for &child_idx in tree.children(node_idx) {
                    children.push(self.convert(tree_idx, child_idx, depth + 1)?);
                }
                return Ok(ItemNode {
                    label: node.label().to_owned(),
                    gate: Some(gate),
                    feasibility: None,
                    attack_type: None,
                    children,
                    needs: Vec::new(),
                    key: None,
                });
            }

            let label = if let Some(shared_idx) = self.project.step_shared(tree_idx, node_idx) {
                self.project
                    .shared_step(shared_idx)
                    .ok_or(EditError::Missing)?
                    .name()
                    .to_owned()
            } else {
                node.label().to_owned()
            };

            let meth = self.project.methodology();
            let attack_type = match self.project.step_attack_type(tree_idx, node_idx) {
                Some(kind) => Some(
                    meth.attack_type_key(kind)
                        .ok_or_else(|| err("attack type has no methodology key"))?
                        .to_owned(),
                ),
                None => None,
            };
            let feasibility = if self.with_ratings {
                match self.project.step_feasibility(tree_idx, node_idx) {
                    Some(level) => Some(
                        meth.feasibility_level_key(level)
                            .ok_or_else(|| err("feasibility level has no methodology key"))?
                            .to_owned(),
                    ),
                    None => None,
                }
            } else {
                None
            };

            Ok(ItemNode {
                label,
                gate: None,
                feasibility,
                attack_type,
                children: Vec::new(),
                needs: Vec::new(),
                key: None,
            })
        }
    }

    let mut conv = Converter {
        project,
        with_ratings,
        emitted: 0,
        active_fragments: vec![root_tree],
    };
    let tree_node = conv.convert(root_tree, root_idx, 1)?;
    let item = LibraryItem {
        id: item_id,
        kind: ItemKind::Fragment,
        name,
        aliases: Vec::new(),
        tags: Vec::new(),
        facets: std::collections::BTreeMap::new(),
        notes: String::new(),
        tree: tree_node,
        system: None,
    };
    item.validate()
        .map_err(|e| EditError::Library(e.phrase()))?;
    Ok(item)
}
