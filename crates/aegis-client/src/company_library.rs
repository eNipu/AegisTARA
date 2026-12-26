//! Company library on the client (job 087): drafts from a tree branch, local
//! ranking of listed rows (the selection never goes to the server), and
//! company packs checked and filled in for the ordinary library insert.

use std::collections::{BTreeMap, BTreeSet};

use aegis_model::library::company::{self, MAX_COMPANY_ITEM_BYTES, PACK_ID};
use aegis_model::library::{
    Facet, FacetFilter, ItemKind, ItemNode, LibraryError, LibraryItem, LibraryPack,
    MAX_LIBRARY_ITEM_DEPTH, MAX_LIBRARY_ITEM_NODES, PackMeta,
};
use aegis_model::{AttackTree, ItemRef, NodeId, NodeIdx, Project, TreeId, TreeIdx, TreeRole};
use aegis_proto as pb;

use crate::commands::EditError;
use crate::phrase::Explain as _;

fn err(text: &'static str) -> EditError {
    EditError::Library(text.into())
}

fn normalize(text: &str) -> String {
    text.trim().to_lowercase()
}

/// One walk over a selected branch; `strict` refuses shared links.
struct Branch<'a> {
    project: &'a Project,
    idx: TreeIdx,
    tree: &'a AttackTree,
    strict: bool,
    count: usize,
    facets: BTreeMap<Facet, Vec<String>>,
}

impl<'a> Branch<'a> {
    fn open(
        p: &'a Project,
        tree: TreeId,
        selected: Option<NodeId>,
        strict: bool,
    ) -> Option<(Self, NodeIdx)> {
        let idx = p.attack_tree_idx(&tree)?;
        let t = p.attack_tree(idx)?;
        let at = match selected {
            Some(id) => t.idx_of(&id)?,
            None => t.root(),
        };
        let facets = BTreeMap::new();
        Some((
            Branch {
                project: p,
                idx,
                tree: t,
                strict,
                count: 0,
                facets,
            },
            at,
        ))
    }

    /// Keeps up to eight distinct normalized values per facet, first seen first.
    fn push(&mut self, facet: Facet, value: &str) {
        let value: String = normalize(value).chars().take(64).collect();
        let value = value.trim();
        if value.is_empty() {
            return;
        }
        let list = self.facets.entry(facet).or_default();
        if list.len() < 8 && !list.iter().any(|v| v == value) {
            list.push(value.to_owned());
        }
    }

    /// Copies `at` and its children in display order; the caps are checked
    /// before a node is visited.
    fn node(&mut self, at: NodeIdx, depth: usize) -> Result<ItemNode, EditError> {
        self.count += 1;
        if self.count > MAX_LIBRARY_ITEM_NODES || depth > MAX_LIBRARY_ITEM_DEPTH {
            return Err(err("the branch has more than 256 nodes or 32 levels"));
        }
        let (p, tree, idx) = (self.project, self.tree, self.idx);
        if self.strict
            && (tree.parents(at).nth(1).is_some()
                || p.step_shared(idx, at).is_some()
                || p.step_fragment(idx, at).is_some())
        {
            return Err(err(
                "the branch has a shared step, fragment link or second parent",
            ));
        }
        let node = tree.get(at).ok_or(EditError::Missing)?;
        let m = p.methodology();
        if let Some(ItemRef::Interface(id)) = p.step_via(idx, at)
            && let Some(i) = p.interface_idx(&id).and_then(|i| p.interface(i))
            && let Some(key) = m.interface_kind_key(i.kind())
        {
            self.push(Facet::Interface, key);
        }
        let attack_type = match node.gate_kind() {
            None => p
                .step_attack_type(idx, at)
                .and_then(|t| m.attack_type_key(t)),
            Some(_) => None,
        };
        if let Some(key) = attack_type {
            self.push(Facet::Attack, key);
        }
        let mut children = Vec::new();
        for &child in tree.children(at) {
            children.push(self.node(child, depth + 1)?);
        }
        Ok(ItemNode {
            label: node.label().to_owned(),
            gate: node.gate_kind(),
            feasibility: None,
            attack_type: attack_type.map(str::to_owned),
            children,
            needs: Vec::new(),
            key: None,
        })
    }

    /// Assets of threats linked to the tree, by name: the model has no asset type.
    fn assets(&mut self) {
        let p = self.project;
        for (_, _, threat) in p.threat_scenarios() {
            if threat.attack_tree() == Some(self.idx)
                && let Some(asset) = p.asset(threat.asset())
            {
                self.push(Facet::Asset, asset.name());
            }
        }
    }
}

/// Facets of the selected branch (default: the root) for ranking. Shared
/// links are read; past the caps, only the nodes visited before count.
#[must_use]
pub fn selection_facets(project: &Project, tree: TreeId, selected: Option<NodeId>) -> FacetFilter {
    let Some((mut branch, at)) = Branch::open(project, tree, selected, false) else {
        return FacetFilter::new();
    };
    let _ = branch.node(at, 1);
    branch.assets();
    let facets = branch.facets.into_iter();
    facets
        .flat_map(|(f, vs)| vs.into_iter().map(move |v| (f, v)))
        .collect()
}

/// A portable company draft of the selected branch (default: the root):
/// labels, gates and attack-type keys, with prefilled facets.
///
/// # Errors
///
/// [`EditError::Missing`] for an unknown tree or node; [`EditError::Library`]
/// for shared links, more than 256 nodes or 32 levels, or invalid labels.
pub fn draft_item(
    project: &Project,
    tree: TreeId,
    selected: Option<NodeId>,
) -> Result<LibraryItem, EditError> {
    let (mut branch, at) = Branch::open(project, tree, selected, true).ok_or(EditError::Missing)?;
    let root = branch.node(at, 1)?;
    branch.assets();
    let base = if root.gate.is_none() {
        ItemKind::Leaf
    } else if at != branch.tree.root()
        || project.attack_tree_role(branch.idx) == Some(TreeRole::Fragment)
    {
        ItemKind::Fragment
    } else {
        ItemKind::Tree
    };
    let mut item = LibraryItem {
        id: "draft".to_owned(),
        kind: ItemKind::Template,
        name: root.label.clone(),
        aliases: Vec::new(),
        tags: Vec::new(),
        facets: branch.facets,
        notes: String::new(),
        tree: root,
        system: None,
    };
    if company::slot_keys(&item).is_err() {
        item.kind = base;
        company::slot_keys(&item).map_err(|e| EditError::Library(e.phrase()))?;
    }
    Ok(item)
}

/// A suggested company item and its matching facet pairs, normalized, in
/// facet and value order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompanySuggestion {
    /// The item's UUID.
    pub item_id: String,
    /// The display name.
    pub name: String,
    /// The matching pairs.
    pub matches: Vec<(Facet, String)>,
}

fn facet_of(key: &str) -> Option<Facet> {
    let facet = match normalize(key).as_str() {
        "stride" => Facet::Stride,
        "interface" => Facet::Interface,
        "asset" => Facet::Asset,
        "attack" => Facet::Attack,
        "catalog" => Facet::Catalog,
        _ => return None,
    };
    Some(facet)
}

/// Up to ten approved rows sharing a facet pair with `context`: most pairs
/// first, then by normalized name and item UUID.
#[must_use]
pub fn rank_suggestions(
    rows: &[pb::CompanyLibrarySummary],
    context: &FacetFilter,
) -> Vec<CompanySuggestion> {
    let wanted: BTreeSet<_> = context.iter().map(|(f, v)| (*f, normalize(v))).collect();
    let mut ranked: Vec<(String, CompanySuggestion)> = rows
        .iter()
        .filter(|row| row.state() == pb::CompanyLibraryState::Approved)
        .filter_map(|row| {
            let pairs = row
                .facets
                .iter()
                .filter_map(|f| Some((facet_of(&f.facet)?, normalize(&f.value))));
            let matches: BTreeSet<_> = pairs.filter(|pair| wanted.contains(pair)).collect();
            let (item_id, name) = (row.item_id.clone(), row.name.clone());
            let matches = matches.into_iter().collect::<Vec<_>>();
            (!matches.is_empty()).then(|| {
                (
                    normalize(&name),
                    CompanySuggestion {
                        item_id,
                        name,
                        matches,
                    },
                )
            })
        })
        .collect();
    ranked.sort_by(|(an, a), (bn, b)| {
        (b.matches.len(), an, &a.item_id).cmp(&(a.matches.len(), bn, &b.item_id))
    });
    ranked.into_iter().take(10).map(|(_, s)| s).collect()
}

fn single_item(pack: &LibraryPack) -> Result<&LibraryItem, LibraryError> {
    match (pack.id() == PACK_ID, pack.items()) {
        (true, [item]) => Ok(item),
        _ => Err(LibraryError::Invalid("not a one-item company pack")),
    }
}

/// Reads the server's pack for `item_id`: at most 64 KiB, company ID and
/// version, that one item, and exactly the pack the authoring rules rebuild.
///
/// # Errors
///
/// Any [`LibraryError`] from decoding or validation, or a mismatch.
pub fn decode_company_pack(bytes: &[u8], item_id: &str) -> Result<LibraryPack, LibraryError> {
    if bytes.len() > MAX_COMPANY_ITEM_BYTES {
        return Err(LibraryError::Limit("company pack exceeds 64 KiB"));
    }
    let pack = LibraryPack::from_bytes(bytes)?;
    let item = single_item(&pack)?;
    if pack.pack_version() != "1" || item.id != item_id {
        return Err(LibraryError::Invalid(
            "the company pack is not the requested item",
        ));
    }
    if company::make_pack(item_id, item.clone(), pack.sources())? != pack {
        return Err(LibraryError::Invalid(
            "the company pack is not in its canonical form",
        ));
    }
    Ok(pack)
}

/// The pack with its slots replaced by `values` as plain text, keeping the
/// item ID and the pack's attribution, for an ordinary library insert.
///
/// # Errors
///
/// A [`LibraryError`] for another pack, wrong bindings or values, or a
/// result over 64 KiB.
pub fn filled_company_pack(
    pack: &LibraryPack,
    values: &BTreeMap<String, String>,
) -> Result<LibraryPack, LibraryError> {
    let bound = company::bind_slots(single_item(pack)?, values)?;
    let meta = PackMeta {
        id: pack.id().to_owned(),
        title: pack.title().to_owned(),
        pack_version: pack.pack_version().to_owned(),
        license: pack.license().to_owned(),
        sources: pack.sources().to_owned(),
    };
    let filled = LibraryPack::new(meta, vec![bound])?;
    if filled.to_bytes().len() > MAX_COMPANY_ITEM_BYTES {
        return Err(LibraryError::Limit("company pack exceeds 64 KiB"));
    }
    Ok(filled)
}
