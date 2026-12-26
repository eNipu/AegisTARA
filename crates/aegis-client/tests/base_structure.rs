//! Structural resets in a derived system.
use std::sync::Arc;

use aegis_client::base::{
    BaseLink, PartKind, base_links, missing_system_parts, missing_tree_parts,
};
use aegis_client::commands::{Edit, EditError};
use aegis_client::templates::{switch_attribute_key, template_of};
use aegis_client::view::Selection;
use aegis_client::workspace::{Origin, Workspace};
use aegis_model::library::LibraryPack;
use aegis_model::{
    AttrValue, ElementId, GateKind, Methodology, NodeId, Op, Project, Provenance, TreeId,
};

fn methodology() -> Arc<Methodology> {
    Arc::new(Methodology::iso21434_r155().expect("builtin methodology"))
}

fn run(ws: &mut Workspace, edit: &Edit) {
    let ops = edit.to_ops(ws.project(), "mira", 1).expect("builds");
    ws.apply(ops, Origin::Edit).expect("applies");
}

fn derived() -> (Workspace, Arc<LibraryPack>, ElementId) {
    let mut ws = Workspace::empty(methodology());
    let pack = Arc::new(LibraryPack::builtin_demo());
    let system = ElementId::new_v7();
    run(
        &mut ws,
        &Edit::DeriveSystem {
            item: pack.item_by_id("ecu-template").expect("ECU").0,
            pack: Arc::clone(&pack),
            id: system,
            name: "Gateway".into(),
            language: aegis_client::i18n::Language::En,
        },
    );
    (ws, pack, system)
}

fn link(project: &Project, kind: PartKind, part: &str) -> BaseLink {
    base_links(project)
        .into_iter()
        .find(|l| l.kind == kind && l.part == part)
        .expect("keyed link")
}

fn node(project: &Project, key: &str) -> (TreeId, NodeId) {
    let Selection::TreeNode(tree, node) = link(project, PartKind::Node, key).target else {
        panic!("node target");
    };
    (tree, node)
}

fn saved(ws: &Workspace) -> Vec<u8> {
    let mut out = Vec::new();
    ws.project().save(&mut out).expect("save");
    out
}

fn assert_undo(ws: &mut Workspace, before: &[u8]) {
    assert_ne!(saved(ws), before);
    ws.undo().expect("undo");
    assert_eq!(saved(ws), before);
}

fn refusal(ws: &Workspace, edit: &Edit, reason: &str) {
    assert!(matches!(
        edit.to_ops(ws.project(), "mira", 1),
        Err(EditError::Library(text)) if text.to_string().contains(reason)
    ));
}

#[test]
fn restores_asset_to_its_linked_component_and_refuses_a_newer_pack() {
    let (mut ws, pack, system) = derived();
    let old = link(ws.project(), PartKind::Asset, "ECU control functions");
    let Selection::Asset(asset) = old.target else {
        panic!("asset target");
    };
    let Selection::Component(component) = link(ws.project(), PartKind::Component, "ECU").target
    else {
        panic!("component target");
    };
    run(&mut ws, &Edit::RemoveAsset { asset });
    let missing = missing_system_parts(ws.project(), system);
    assert_eq!(missing, std::slice::from_ref(&old));
    let before = saved(&ws);
    let pin = template_of(ws.project(), system);
    let version = format!("\"pack_version\":\"{}\"", pack.pack_version());
    let newer = String::from_utf8(pack.to_bytes())
        .expect("pack JSON")
        .replace(&version, "\"pack_version\":\"99.0.0\"");
    let newer = Arc::new(LibraryPack::from_bytes(newer.as_bytes()).expect("newer pack"));
    assert_ne!(newer.pack_version(), pack.pack_version());
    refusal(
        &ws,
        &Edit::ReaddBasePart {
            pack: newer,
            link: old.id,
            language: aegis_client::i18n::Language::En,
        },
        "exact pinned",
    );
    assert_eq!(saved(&ws), before);
    run(
        &mut ws,
        &Edit::ReaddBasePart {
            pack,
            link: old.id,
            language: aegis_client::i18n::Language::En,
        },
    );
    let after = Project::load(saved(&ws).as_slice(), methodology()).expect("reload");
    assert_eq!(template_of(&after, system), pin);
    let restored = link(&after, PartKind::Asset, &old.part);
    let Selection::Asset(id) = restored.target else {
        panic!("asset target");
    };
    assert_ne!(id, asset);
    assert!(after.asset_idx(&asset).is_none());
    assert_eq!(
        after
            .asset(after.asset_idx(&id).unwrap())
            .unwrap()
            .component(),
        after.component_idx(&component)
    );
    assert_ne!(restored.id, old.id);
    assert!(after.element(old.id).is_none());
    assert!(missing_system_parts(&after, system).is_empty());
    assert_undo(&mut ws, &before);
}

#[test]
fn restores_branch_and_its_links_beneath_the_inherited_gate() {
    let (mut ws, pack, _) = derived();
    let (tree, root) = node(ws.project(), "take-control");
    let (_, branch) = node(ws.project(), "diag");
    let (_, child) = node(ws.project(), "obd-port");
    let old = link(ws.project(), PartKind::Node, "diag");
    let old_child = link(ws.project(), PartKind::Node, "obd-port");
    run(&mut ws, &Edit::RemoveTreeNode { tree, node: branch });
    let independent = NodeId::new_v7();
    run(
        &mut ws,
        &Edit::AddTreeChild {
            tree,
            parent: root,
            id: independent,
            gate: None,
            label: "Via the diagnostic port".into(),
        },
    );
    let before = saved(&ws);
    assert_eq!(
        missing_tree_parts(ws.project(), &pack, tree),
        std::slice::from_ref(&old)
    );
    run(
        &mut ws,
        &Edit::ReaddBasePart {
            pack,
            link: old.id,
            language: aegis_client::i18n::Language::En,
        },
    );
    let after = Project::load(saved(&ws).as_slice(), methodology()).expect("reload");
    let (restored_tree, restored) = node(&after, "diag");
    let (_, restored_child) = node(&after, "obd-port");
    assert_eq!(restored_tree, tree);
    assert_ne!(restored, branch);
    assert_ne!(restored, independent);
    assert_ne!(restored_child, child);
    assert!(after.element(old_child.id).is_none());
    let t = after
        .attack_tree(after.attack_tree_idx(&tree).unwrap())
        .unwrap();
    let idx = t.idx_of(&restored).unwrap();
    assert_eq!(t.owner(idx), t.idx_of(&root));
    assert_eq!(t.owner(t.idx_of(&restored_child).unwrap()), Some(idx));
    assert_eq!(t.owner(t.idx_of(&independent).unwrap()), t.idx_of(&root));
    assert_undo(&mut ws, &before);
}

#[test]
fn resets_only_an_unshared_local_leaf() {
    let (mut ws, _, _) = derived();
    let (tree, root) = node(ws.project(), "take-control");
    let gate = NodeId::new_v7();
    let leaf = NodeId::new_v7();
    for (id, parent, kind) in [(gate, root, Some(GateKind::Or)), (leaf, gate, None)] {
        run(
            &mut ws,
            &Edit::AddTreeChild {
                tree,
                parent,
                id,
                gate: kind,
                label: "Local".into(),
            },
        );
    }
    let before = saved(&ws);
    refusal(
        &ws,
        &Edit::ResetOwnTreeStep { tree, node: gate },
        "only a local leaf",
    );
    let reset = Edit::ResetOwnTreeStep { tree, node: leaf };
    run(&mut ws, &reset);
    let after = Project::load(saved(&ws).as_slice(), methodology()).expect("reload");
    let t = after
        .attack_tree(after.attack_tree_idx(&tree).unwrap())
        .unwrap();
    assert!(t.idx_of(&leaf).is_none());
    assert_eq!(t.owner(t.idx_of(&gate).unwrap()), t.idx_of(&root));
    assert_undo(&mut ws, &before);
    ws.apply(
        vec![Op::LinkTreeNode {
            tree,
            parent: root,
            child: leaf,
            position: 0,
            slot: 0,
            provenance: Provenance::catalog("mira", 1),
        }],
        Origin::Edit,
    )
    .expect("share leaf");
    let shared = saved(&ws);
    refusal(&ws, &reset, "only a local leaf");
    assert_eq!(saved(&ws), shared);
}

#[test]
fn refuses_missing_dependencies_and_shared_inherited_descendants() {
    let (mut ws, pack, _) = derived();
    let (tree, root) = node(ws.project(), "take-control");
    let (_, branch) = node(ws.project(), "diag");
    let (_, child) = node(ws.project(), "obd-port");
    let branch_link = link(ws.project(), PartKind::Node, "diag").id;
    ws.apply(
        vec![Op::LinkTreeNode {
            tree,
            parent: root,
            child,
            position: 0,
            slot: 0,
            provenance: Provenance::catalog("mira", 1),
        }],
        Origin::Edit,
    )
    .expect("share inherited descendant");
    run(&mut ws, &Edit::RemoveTreeNode { tree, node: branch });
    refusal(
        &ws,
        &Edit::ReaddBasePart {
            pack: Arc::clone(&pack),
            link: branch_link,
            language: aegis_client::i18n::Language::En,
        },
        "live descendant",
    );

    let interface = link(ws.project(), PartKind::Interface, "CAN bus");
    let Selection::Component(component) = link(ws.project(), PartKind::Component, "ECU").target
    else {
        panic!("component target");
    };
    run(&mut ws, &Edit::RemoveComponent { component });
    let before = saved(&ws);
    refusal(
        &ws,
        &Edit::ReaddBasePart {
            pack,
            link: interface.id,
            language: aegis_client::i18n::Language::En,
        },
        "parent must be live",
    );
    assert_eq!(saved(&ws), before);
}

#[test]
fn restores_a_threat_and_recreates_its_missing_tree() {
    let (mut ws, pack, system) = derived();
    let old = link(ws.project(), PartKind::Threat, "Take control of the ECU");
    let Selection::Threat(threat) = old.target else {
        panic!("threat target");
    };
    let (tree, root) = node(ws.project(), "take-control");
    let Selection::Asset(asset) = link(ws.project(), PartKind::Asset, "ECU firmware").target else {
        panic!("asset target");
    };
    run(&mut ws, &Edit::RemoveThreat { threat });
    run(&mut ws, &Edit::RemoveTree { tree });
    let before = saved(&ws);
    assert_eq!(
        missing_system_parts(ws.project(), system),
        std::slice::from_ref(&old)
    );
    assert!(missing_tree_parts(ws.project(), &pack, tree).is_empty());
    run(
        &mut ws,
        &Edit::ReaddBasePart {
            pack,
            link: old.id,
            language: aegis_client::i18n::Language::En,
        },
    );
    let after = Project::load(saved(&ws).as_slice(), methodology()).expect("reload");
    let Selection::Threat(id) = link(&after, PartKind::Threat, &old.part).target else {
        panic!("threat target");
    };
    let (new_tree, new_root) = node(&after, "take-control");
    assert_ne!(id, threat);
    assert_ne!(new_tree, tree);
    assert_ne!(new_root, root);
    let t = after
        .threat_scenario(after.threat_scenario_idx(&id).unwrap())
        .unwrap();
    assert_eq!(Some(t.asset()), after.asset_idx(&asset));
    assert_eq!(t.attack_tree(), after.attack_tree_idx(&new_tree));
    assert_undo(&mut ws, &before);
}

#[test]
fn refuses_a_missing_condition_answer() {
    let (mut ws, pack, system) = derived();
    let old = link(ws.project(), PartKind::Interface, "Diagnostic port");
    let Selection::Interface(interface) = old.target else {
        panic!("interface target");
    };
    let key = switch_attribute_key("obd");
    let Some(AttrValue::Text(answer)) = ws.project().element(system).unwrap().attribute(&key)
    else {
        panic!("condition answer");
    };
    let condition = answer.parse().expect("condition ID");
    run(&mut ws, &Edit::RemoveInterface { interface });
    run(&mut ws, &Edit::RemoveCondition { condition });
    let before = saved(&ws);
    refusal(
        &ws,
        &Edit::ReaddBasePart {
            pack,
            link: old.id,
            language: aegis_client::i18n::Language::En,
        },
        "valid condition answers",
    );
    assert_eq!(saved(&ws), before);
}
