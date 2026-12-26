//! Company library on the client (job 087d): drafts from a selection, ranked
//! explanations, server envelopes and filled templates through the insert.

use std::collections::BTreeMap;
use std::sync::Arc;

use aegis_client::commands::{Edit, EditError};
use aegis_client::company_library::{
    CompanySuggestion, decode_company_pack, draft_item, filled_company_pack, rank_suggestions,
    selection_facets,
};
use aegis_client::library::{InsertMode, InsertOptions, is_origin_note};
use aegis_client::workspace::{Origin, Workspace};
use aegis_model::library::company::{MAX_COMPANY_ITEM_BYTES, make_pack};
use aegis_model::library::{Facet, FacetFilter, ItemKind, ItemNode, LibraryError, LibraryItem};
use aegis_model::library::{LibraryPack, PackMeta};
use aegis_model::{AssetId, AttackTree, ComponentId, ElementRef, GateKind, InterfaceId, ItemRef};
use aegis_model::{Methodology, Node, NodeId, Op, Project, Provenance, ProvenanceSource};
use aegis_model::{SharedStepId, StepTarget, ThreatId, TreeId, TreeRole};
use aegis_proto as pb;

const ID: &str = "0190f5c2-7a3b-7c3d-8e4f-123456789abc";
const OTHER: &str = "0190f5c2-7a3b-7c3d-8e4f-cba987654321";
const SOURCES: &str = "Team wiki\npage 4";

fn prov() -> Provenance {
    Provenance::human("tester", 1_792_956_600_000)
}

fn apply(p: &mut Project, op: Op) {
    p.apply(op).expect("applies");
}

fn project() -> Project {
    Project::new(Arc::new(Methodology::iso21434_r155().expect("builtin")))
}

/// A tree from (parent row, label, gate) rows; row 0 is the root.
fn tree(p: &mut Project, role: TreeRole, rows: &[(usize, &str, bool)]) -> (TreeId, Vec<NodeId>) {
    let ids: Vec<NodeId> = rows.iter().map(|_| NodeId::new_v7()).collect();
    let node = |&(_, l, g): &(usize, &str, bool)| {
        if g {
            Node::gate(GateKind::Or, l)
        } else {
            Node::step(l)
        }
    };
    // One op carries at most 32 nodes; the rest are added one by one.
    let first = rows.len().min(32);
    let mut t = AttackTree::new(ids[0], node(&rows[0])).expect("tree");
    let mut idx = vec![t.root()];
    for (row, id) in rows.iter().zip(&ids).take(first).skip(1) {
        let parent = idx[row.0];
        idx.push(t.add_child(parent, *id, node(row)).expect("node"));
    }
    let id = TreeId::new_v7();
    let (step_feasibility, provenance) = (vec![], prov());
    apply(
        p,
        Op::AddAttackTree {
            role,
            id,
            tree: t,
            step_feasibility,
            provenance,
        },
    );
    for (i, row) in rows.iter().enumerate().skip(first) {
        let position = rows[1..i].iter().filter(|r| r.0 == row.0).count() as u32;
        apply(
            p,
            Op::AddTreeNode {
                tree: id,
                parent: ids[row.0],
                id: ids[i],
                node: node(row),
                index: i as u32,
                position,
                provenance: prov(),
            },
        );
    }
    (id, ids)
}

/// A root gate over `steps` steps.
fn fan(p: &mut Project, steps: usize) -> (TreeId, Vec<NodeId>) {
    let labels: Vec<String> = (0..=steps).map(|i| format!("Node {i}")).collect();
    let rows: Vec<_> = labels
        .iter()
        .enumerate()
        .map(|(i, l)| (0, l.as_str(), i == 0))
        .collect();
    tree(p, TreeRole::Threat, &rows)
}

/// `levels` levels: gates down to one step.
fn chain(p: &mut Project, levels: usize) -> TreeId {
    let labels: Vec<String> = (0..levels).map(|i| format!("Level {i}")).collect();
    let rows: Vec<_> = labels
        .iter()
        .enumerate()
        .map(|(i, l)| (i.saturating_sub(1), l.as_str(), i + 1 < levels))
        .collect();
    tree(p, TreeRole::Threat, &rows).0
}

fn s(label: &str, attack_type: Option<&str>) -> ItemNode {
    let attack_type = attack_type.map(str::to_owned);
    ItemNode {
        label: label.to_owned(),
        gate: None,
        feasibility: None,
        attack_type,
        children: vec![],
        needs: vec![],
        key: None,
    }
}

fn g(label: &str, children: Vec<ItemNode>) -> ItemNode {
    ItemNode {
        gate: Some(GateKind::Or),
        children,
        ..s(label, None)
    }
}

fn vals(values: &[&str]) -> Vec<String> {
    values.iter().map(|v| (*v).to_owned()).collect()
}

const FW: &str = "firmware-modification";
const BOOT: &str = "bootloader-exploit";

/// Root, gate { sniff (CAN, FW, rated), inject (BOOT) }, open (Ethernet, FW);
/// threats: two on "Gateway ECU" and one on "Telematics" linked, one unlinked.
fn fixture() -> (Project, TreeId, Vec<NodeId>) {
    let mut p = project();
    let m = Arc::clone(p.methodology());
    let rows = [
        (0, "Take over", true),
        (0, "Reach the bus", true),
        (1, "Sniff", false),
        (1, "Inject", false),
        (0, "Open", false),
    ];
    let (tree, ids) = tree(&mut p, TreeRole::Threat, &rows);
    let component = ComponentId::new_v7();
    apply(
        &mut p,
        Op::AddComponent {
            id: component,
            name: "Gateway".into(),
            parent: None,
            provenance: prov(),
        },
    );
    for (row, via, kind) in [
        (2, Some("can"), FW),
        (3, None, BOOT),
        (4, Some("ethernet"), FW),
    ] {
        let target = StepTarget::Step(tree, ids[row]);
        if let Some(key) = via {
            let (id, kind) = (InterfaceId::new_v7(), m.interface_kind(key).expect("kind"));
            apply(
                &mut p,
                Op::AddInterface {
                    id,
                    name: key.into(),
                    component,
                    kind,
                    provenance: prov(),
                },
            );
            apply(
                &mut p,
                Op::SetStepVia {
                    target,
                    via: Some(ItemRef::Interface(id)),
                    provenance: prov(),
                },
            );
        }
        apply(
            &mut p,
            Op::SetStepAttackType {
                target,
                attack_type: m.attack_type(kind),
                provenance: prov(),
            },
        );
    }
    let level = m.feasibility_level("medium");
    apply(
        &mut p,
        Op::SetStepFeasibility {
            target: StepTarget::Step(tree, ids[2]),
            level,
            provenance: prov(),
        },
    );
    let category = m.threat_categories().next().expect("category");
    let mut assets = vec![];
    for name in ["Gateway ECU", "Telematics", "Infotainment"] {
        let id = AssetId::new_v7();
        apply(
            &mut p,
            Op::AddAsset {
                id,
                name: name.into(),
                properties: m.all_properties(),
                provenance: prov(),
            },
        );
        assets.push(id);
    }
    for (n, (asset, linked)) in [(0, true), (0, true), (1, true), (2, false)]
        .into_iter()
        .enumerate()
    {
        let (threat, name) = (ThreatId::new_v7(), format!("Threat {n}").into());
        let (catalog_refs, damages, asset) = (vec![], vec![], assets[asset]);
        apply(
            &mut p,
            Op::AddThreatScenario {
                id: threat,
                name,
                asset,
                category,
                catalog_refs,
                damages,
                provenance: prov(),
            },
        );
        if linked {
            apply(
                &mut p,
                Op::SetThreatAttackTree {
                    threat,
                    tree: Some(tree),
                    provenance: prov(),
                },
            );
        }
    }
    (p, tree, ids)
}

#[test]
fn selections_become_tree_fragment_and_leaf_drafts_with_derived_facets() {
    let (p, tree, ids) = fixture();
    let item = draft_item(&p, tree, None).expect("draft");
    let expected = g(
        "Take over",
        vec![
            g(
                "Reach the bus",
                vec![s("Sniff", Some(FW)), s("Inject", Some(BOOT))],
            ),
            s("Open", Some(FW)),
        ],
    );
    assert_eq!(
        (item.kind, item.name.as_str(), &item.tree),
        (ItemKind::Tree, "Take over", &expected)
    );
    assert!(
        item.notes.is_empty()
            && item.tags.is_empty()
            && item.aliases.is_empty()
            && item.system.is_none()
    );
    let assets = (Facet::Asset, vals(&["gateway ecu", "telematics"]));
    let all = BTreeMap::from([
        (Facet::Interface, vals(&["can", "ethernet"])),
        assets.clone(),
        (Facet::Attack, vals(&[FW, BOOT])),
    ]);
    assert_eq!(item.facets, all);
    let flat: FacetFilter = all
        .iter()
        .flat_map(|(f, vs)| vs.iter().map(move |v| (*f, v.clone())))
        .collect();
    assert_eq!(flat.len(), 6);
    assert_eq!(selection_facets(&p, tree, None), flat);

    let fragment = draft_item(&p, tree, Some(ids[1])).expect("draft");
    let expected = BTreeMap::from([
        (Facet::Interface, vals(&["can"])),
        assets.clone(),
        (Facet::Attack, vals(&[FW, BOOT])),
    ]);
    assert_eq!(
        (fragment.kind, fragment.facets),
        (ItemKind::Fragment, expected)
    );
    let leaf = draft_item(&p, tree, Some(ids[3])).expect("draft");
    let expected = BTreeMap::from([assets, (Facet::Attack, vals(&[BOOT]))]);
    assert_eq!(
        (leaf.kind, leaf.tree, leaf.facets),
        (ItemKind::Leaf, s("Inject", Some(BOOT)), expected)
    );
    assert!(matches!(
        draft_item(&p, tree, Some(NodeId::new_v7())),
        Err(EditError::Missing)
    ));
    assert!(matches!(
        draft_item(&p, TreeId::new_v7(), None),
        Err(EditError::Missing)
    ));
    assert!(selection_facets(&p, TreeId::new_v7(), None).is_empty());
}

#[test]
fn fragment_roots_templates_shared_links_and_exact_caps() {
    let mut p = project();
    let (frag, _) = tree(
        &mut p,
        TreeRole::Fragment,
        &[(0, "Bypass boot", true), (0, "Glitch", false)],
    );
    let item = draft_item(&p, frag, None).expect("draft");
    assert_eq!(
        (item.kind, item.facets.len()),
        (ItemKind::Fragment, 0),
        "no links, no facets"
    );
    assert!(selection_facets(&p, frag, None).is_empty());
    let (template, _) = tree(
        &mut p,
        TreeRole::Threat,
        &[
            (0, "Attack {{ecu}}", true),
            (0, "Flash {{ecu}} via {{bus}}", false),
        ],
    );
    assert_eq!(
        draft_item(&p, template, None).expect("draft").kind,
        ItemKind::Template
    );
    let refused = |p: &Project, t: TreeId, at: Option<NodeId>| {
        matches!(draft_item(p, t, at), Err(EditError::Library(_)))
    };
    let (malformed, _) = tree(&mut p, TreeRole::Threat, &[(0, "Attack {{ECU}}", false)]);
    assert!(refused(&p, malformed, None));

    let (shared_tree, ids) = tree(
        &mut p,
        TreeRole::Threat,
        &[(0, "Shared", true), (0, "Uses", false)],
    );
    let step = SharedStepId::new_v7();
    apply(
        &mut p,
        Op::AddSharedStep {
            id: step,
            name: "Common".into(),
            provenance: prov(),
        },
    );
    apply(
        &mut p,
        Op::UseSharedStep {
            tree: shared_tree,
            node: ids[1],
            step,
            provenance: prov(),
        },
    );
    assert!(refused(&p, shared_tree, None));
    assert!(
        selection_facets(&p, shared_tree, None).is_empty(),
        "read, not refused"
    );
    let (source, ids) = tree(
        &mut p,
        TreeRole::Threat,
        &[(0, "Source", true), (0, "Calls", false)],
    );
    apply(
        &mut p,
        Op::UseFragment {
            tree: source,
            node: ids[1],
            fragment: frag,
            provenance: prov(),
        },
    );
    assert!(refused(&p, source, None));
    let (r, gate, twice) = (NodeId::new_v7(), NodeId::new_v7(), NodeId::new_v7());
    let mut t = AttackTree::new(r, Node::gate(GateKind::Or, "Root")).expect("t");
    let gi = t
        .add_child(t.root(), gate, Node::gate(GateKind::And, "Gate"))
        .expect("g");
    let si = t.add_child(gi, twice, Node::step("Twice")).expect("s");
    t.link(t.root(), si).expect("link");
    let dag = TreeId::new_v7();
    apply(
        &mut p,
        Op::AddAttackTree {
            role: TreeRole::Threat,
            id: dag,
            tree: t,
            step_feasibility: vec![],
            provenance: prov(),
        },
    );
    assert!(refused(&p, dag, None) && refused(&p, dag, Some(twice)));

    let (fits, _) = fan(&mut p, 255);
    assert!(draft_item(&p, fits, None).is_ok(), "256 nodes fit");
    let (over, _) = fan(&mut p, 256);
    assert!(refused(&p, over, None));
    let deep = chain(&mut p, 32);
    assert!(draft_item(&p, deep, None).is_ok(), "32 levels fit");
    let too_deep = chain(&mut p, 33);
    assert!(refused(&p, too_deep, None));
    let m = Arc::clone(p.methodology());
    let keys: Vec<String> = m
        .attack_types()
        .take(9)
        .map(|t| m.attack_type_key(t).expect("key").to_owned())
        .collect();
    let (typed, ids) = fan(&mut p, 9);
    for (node, key) in ids[1..].iter().zip(&keys) {
        let target = StepTarget::Step(typed, *node);
        apply(
            &mut p,
            Op::SetStepAttackType {
                target,
                attack_type: m.attack_type(key),
                provenance: prov(),
            },
        );
    }
    let item = draft_item(&p, typed, None).expect("draft");
    assert_eq!(
        (keys.len(), item.facets.get(&Facet::Attack)),
        (9, Some(&keys[..8].to_vec()))
    );
}

fn row(
    id: &str,
    name: &str,
    state: pb::CompanyLibraryState,
    facets: &[(&str, &str)],
) -> pb::CompanyLibrarySummary {
    let facets = facets.iter().map(|(f, v)| pb::CompanyLibraryFacet {
        facet: (*f).to_owned(),
        value: (*v).to_owned(),
    });
    let (item_id, name, kind) = (id.to_owned(), name.to_owned(), "tree".to_owned());
    pb::CompanyLibrarySummary {
        item_id,
        name,
        kind,
        facets: facets.collect(),
        state: state.into(),
        uses: 0,
        can_transition: false,
    }
}

#[test]
fn ranking_counts_distinct_exact_pairs_of_approved_rows_in_a_stable_order() {
    use pb::CompanyLibraryState::{Approved, Deprecated, Draft};
    let (can, ecu, fw) = (
        (Facet::Interface, "can"),
        (Facet::Asset, "gateway ecu"),
        (Facet::Attack, FW),
    );
    let context: FacetFilter = [can, ecu, fw]
        .into_iter()
        .map(|(f, v)| (f, v.to_owned()))
        .collect();
    let mut rows = vec![
        row(
            "a",
            "Bus flood",
            Approved,
            &[("interface", "CAN"), ("attack", FW)],
        ),
        row(
            "b",
            "  alpha",
            Approved,
            &[
                ("asset", " Gateway ECU "),
                ("interface", "can"),
                ("attack", FW),
                ("color", "can"),
            ],
        ),
        row("c", "Draft", Draft, &[("interface", "can")]),
        row("d", "Old", Deprecated, &[("interface", "can")]),
        row(
            "e",
            "Unrelated",
            Approved,
            &[("interface", "ethernet"), ("asset", "gateway")],
        ),
        row(
            "0f",
            "bus flood",
            Approved,
            &[("interface", "can"), ("Interface", "CAN ")],
        ),
        row("0a", "Bus Flood", Approved, &[("asset", "gateway ecu")]),
    ];
    rows.extend((0..10).map(|i| {
        row(
            &format!("z{i}"),
            &format!("zz {i}"),
            Approved,
            &[("attack", "FIRMWARE-MODIFICATION")],
        )
    }));
    let hit = |id: &str, name: &str, pairs: &[(Facet, &str)]| CompanySuggestion {
        item_id: id.to_owned(),
        name: name.to_owned(),
        matches: pairs.iter().map(|(f, v)| (*f, (*v).to_owned())).collect(),
    };
    let mut expected = vec![
        hit("b", "  alpha", &[can, ecu, fw]),
        hit("a", "Bus flood", &[can, fw]),
    ];
    expected.extend([
        hit("0a", "Bus Flood", &[ecu]),
        hit("0f", "bus flood", &[can]),
    ]);
    expected.extend((0..6).map(|i| hit(&format!("z{i}"), &format!("zz {i}"), &[fw])));
    assert_eq!(rank_suggestions(&rows, &context), expected);
    rows.reverse();
    assert_eq!(rank_suggestions(&rows, &context), expected, "deterministic");
    assert!(rank_suggestions(&rows, &FacetFilter::new()).is_empty());
}

fn template(id: &str, kind: ItemKind) -> LibraryItem {
    let tree = g(
        "Attack {{ecu}}",
        vec![s("Flash {{ecu}} via {{bus}}", Some(FW))],
    );
    let facets = BTreeMap::from([(Facet::Interface, vals(&["can"]))]);
    let (id, name) = (id.to_owned(), "Flash an ECU".to_owned());
    LibraryItem {
        id,
        kind,
        name,
        aliases: vec![],
        tags: vec![],
        facets,
        notes: String::new(),
        tree,
        system: None,
    }
}

fn envelope(pack_id: &str, title: &str, version: &str, items: Vec<LibraryItem>) -> Vec<u8> {
    let (id, title, pack_version) = (pack_id.to_owned(), title.to_owned(), version.to_owned());
    let (license, sources) = ("Company internal".to_owned(), SOURCES.to_owned());
    LibraryPack::new(
        PackMeta {
            id,
            title,
            pack_version,
            license,
            sources,
        },
        items,
    )
    .expect("pack")
    .to_bytes()
}

#[test]
fn server_envelopes_must_be_the_canonical_requested_company_item() {
    let pack = make_pack(ID, template("local", ItemKind::Template), SOURCES).expect("pack");
    assert_eq!(decode_company_pack(&pack.to_bytes(), ID), Ok(pack.clone()));
    let wrong = LibraryError::Invalid("the company pack is not the requested item");
    let foreign = LibraryError::Invalid("not a one-item company pack");
    let one = || vec![template(ID, ItemKind::Template)];
    let cases = [
        (pack.to_bytes(), OTHER, wrong.clone()),
        (
            vec![b' '; MAX_COMPANY_ITEM_BYTES + 1],
            ID,
            LibraryError::Limit("company pack exceeds 64 KiB"),
        ),
        (
            envelope(
                "company-library",
                "Company library",
                "1",
                [one(), vec![template(OTHER, ItemKind::Template)]].concat(),
            ),
            ID,
            foreign.clone(),
        ),
        (
            envelope("other-library", "Company library", "1", one()),
            ID,
            foreign,
        ),
        (
            envelope("company-library", "Company library", "2", one()),
            ID,
            wrong,
        ),
        (
            envelope("company-library", "Shared library", "1", one()),
            ID,
            LibraryError::Invalid("the company pack is not in its canonical form"),
        ),
        (
            envelope(
                "company-library",
                "Company library",
                "1",
                vec![template(ID, ItemKind::Tree)],
            ),
            ID,
            LibraryError::Invalid("company slots require a template"),
        ),
    ];
    for (bytes, id, error) in cases {
        assert_eq!(decode_company_pack(&bytes, id), Err(error));
    }
    assert!(matches!(
        decode_company_pack(b"not json", ID),
        Err(LibraryError::Decode { .. })
    ));
}

fn values(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect()
}

#[test]
fn filled_templates_insert_as_plain_text_with_attribution_and_one_undo() {
    let pack = make_pack(ID, template("local", ItemKind::Template), SOURCES).expect("pack");
    let invalid = |text| Err(LibraryError::Invalid(text));
    assert_eq!(
        filled_company_pack(&pack, &values(&[("ecu", "Body")])),
        invalid("company slot bindings must match the slots")
    );
    assert_eq!(
        filled_company_pack(&pack, &values(&[("ecu", "{x}"), ("bus", "CAN")])),
        invalid("invalid company slot value")
    );
    assert_eq!(
        filled_company_pack(&LibraryPack::builtin_demo(), &values(&[])),
        invalid("not a one-item company pack")
    );
    let filled = filled_company_pack(&pack, &values(&[("ecu", "Body <b>&"), ("bus", "CAN")]))
        .expect("filled");
    let item = &filled.items()[0];
    let expected = g(
        "Attack Body <b>&",
        vec![s("Flash Body <b>& via CAN", Some(FW))],
    );
    assert_eq!(
        (item.id.as_str(), item.kind, &item.tree),
        (ID, ItemKind::Template, &expected)
    );
    let meta = |p: &LibraryPack| {
        (
            p.id().to_owned(),
            p.title().to_owned(),
            p.pack_version().to_owned(),
            p.license().to_owned(),
            p.sources().to_owned(),
        )
    };
    assert_eq!(meta(&filled), meta(&pack));

    let mut ws = Workspace::empty(Arc::new(Methodology::iso21434_r155().expect("builtin")));
    let before = ws.project().clone();
    let tree = TreeId::new_v7();
    let mode = InsertMode::NewTree {
        id: tree,
        threat: None,
    };
    let edit = Edit::InsertLibraryItem {
        pack: Arc::new(filled),
        item: 0,
        mode,
        options: InsertOptions::default(),
    };
    let ops = edit.to_ops(ws.project(), "alice", 77).expect("ops");
    ws.apply(ops, Origin::Edit).expect("applies");
    let p = ws.project();
    let idx = p.attack_tree_idx(&tree).expect("tree");
    let labels: Vec<&str> = p
        .attack_tree(idx)
        .expect("tree")
        .iter()
        .map(|(_, _, n)| n.label())
        .collect();
    assert_eq!(labels, ["Attack Body <b>&", "Flash Body <b>& via CAN"]);
    let note = format!(
        "Copied from library \"Company library\" (company-library 1, item {ID}), license Company internal. \
         Suggested attack types were filled in on 1 step(s); check them in the step inspector. Sources: Team wiki page 4"
    );
    assert_eq!(p.description(ElementRef::Tree(tree)), Some(note.as_str()));
    assert!(is_origin_note(&note));
    assert_eq!(
        p.attack_tree_provenance(idx).expect("provenance").source(),
        ProvenanceSource::Catalog
    );
    ws.undo().expect("one undo step");
    assert_eq!(ws.project(), &before);
}
