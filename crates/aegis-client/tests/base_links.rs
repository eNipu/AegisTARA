//! Base links written when a system is made from a template (212b).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use aegis_client::commands::Edit;
use aegis_client::templates::derive_ops;
use aegis_client::workspace::{Origin, Workspace};
use aegis_model::library::LibraryPack;
use aegis_model::{
    AttrValue, Element, ElementId, ElementKind, Methodology, OpCodec, Project, PropertySet,
};

fn methodology() -> Arc<Methodology> {
    Arc::new(Methodology::iso21434_r155().expect("builtin"))
}

fn workspace() -> Workspace {
    Workspace::empty(methodology())
}

fn pack() -> Arc<LibraryPack> {
    Arc::new(LibraryPack::builtin_demo())
}

fn item(pack: &LibraryPack, id: &str) -> usize {
    pack.item_by_id(id).expect("item").0
}

fn run(ws: &mut Workspace, edit: &Edit) {
    let ops = edit.to_ops(ws.project(), "mira", 1).expect("builds");
    ws.apply(ops, Origin::Edit).expect("applies");
}

fn saved(ws: &Workspace) -> Vec<u8> {
    let mut out = Vec::new();
    ws.project().save(&mut out).expect("save");
    out
}

fn derive(ws: &mut Workspace) -> ElementId {
    let pack = pack();
    let id = ElementId::new_v7();
    run(
        ws,
        &Edit::DeriveSystem {
            item: item(&pack, "ecu-template"),
            pack,
            id,
            name: "Gateway".into(),
        },
    );
    id
}

fn text<'a>(e: &'a Element, key: &str) -> Option<&'a str> {
    match e.attribute(key)? {
        AttrValue::Text(t) => Some(t),
        _ => None,
    }
}

fn links(p: &Project) -> Vec<&Element> {
    p.elements(ElementKind::BaseLink).map(|(_, e)| e).collect()
}

fn link<'a>(p: &'a Project, kind: &str, part: &str) -> &'a Element {
    links(p)
        .into_iter()
        .find(|e| text(e, "part-kind") == Some(kind) && text(e, "part") == Some(part))
        .expect("link")
}

#[test]
fn derive_writes_19_links() {
    let mut ws = workspace();
    let system = derive(&mut ws);
    let p = ws.project();
    let all = links(p);
    assert_eq!(all.len(), 19);
    let sys = system.to_string();
    assert!(all.iter().all(|e| text(e, "system") == Some(sys.as_str())));
    let mut per_kind: BTreeMap<&str, usize> = BTreeMap::new();
    for e in &all {
        *per_kind
            .entry(text(e, "part-kind").expect("kind"))
            .or_default() += 1;
    }
    let expected: BTreeMap<&str, usize> = [
        ("component", 1),
        ("interface", 5),
        ("asset", 2),
        ("threat", 1),
        ("node", 10),
    ]
    .into_iter()
    .collect();
    assert_eq!(per_kind, expected);

    let c = link(p, "component", "ECU");
    assert_eq!(text(c, "base-name"), Some("ECU"));
    assert_eq!(text(c, "part-of"), None);

    let diag = link(p, "interface", "Diagnostic port");
    assert_eq!(text(diag, "part-of"), Some("ECU"));
    assert_eq!(text(diag, "base-kind"), Some("can"));

    let m = p.methodology();
    let set: PropertySet = [
        m.property("integrity").expect("integrity"),
        m.property("authenticity").expect("authenticity"),
    ]
    .into_iter()
    .collect();
    let props: Vec<&str> = set.iter().filter_map(|k| m.property_key(k)).collect();
    let firmware = link(p, "asset", "ECU firmware");
    assert_eq!(
        text(firmware, "base-properties"),
        Some(props.join(",").as_str())
    );

    let threat = link(p, "threat", "Take control of the ECU");
    assert_eq!(text(threat, "base-category"), Some("tampering"));

    let nodes: BTreeSet<&str> = all
        .iter()
        .filter(|e| text(e, "part-kind") == Some("node"))
        .filter_map(|e| text(e, "part"))
        .collect();
    let expected: BTreeSet<&str> = [
        "take-control",
        "diag",
        "obd-port",
        "diag-auth",
        "wireless",
        "lte",
        "bluetooth",
        "ota",
        "jtag",
        "can-inject",
    ]
    .into_iter()
    .collect();
    assert_eq!(nodes, expected);
    assert_eq!(text(link(p, "node", "diag"), "base-gate"), Some("and"));
    assert_eq!(text(link(p, "node", "obd-port"), "base-gate"), None);

    // Every target is a live element of its kind named as the base name.
    let (_, _, t) = p.threat_scenarios().next().expect("threat");
    let tree_idx = t.attack_tree().expect("tree");
    let (_, tree_id, tree) = p
        .attack_trees()
        .find(|(i, _, _)| *i == tree_idx)
        .expect("tree");
    let mut live: BTreeMap<(&str, String), String> = BTreeMap::new();
    for (_, id, c) in p.components() {
        live.insert(("component", id.to_string()), c.name().to_owned());
    }
    for (_, id, i) in p.interfaces() {
        live.insert(("interface", id.to_string()), i.name().to_owned());
    }
    for (_, id, a) in p.assets() {
        live.insert(("asset", id.to_string()), a.name().to_owned());
    }
    for (_, id, t) in p.threat_scenarios() {
        live.insert(("threat", id.to_string()), t.name().to_owned());
    }
    for (_, id, n) in tree.iter() {
        live.insert(("node", id.to_string()), n.label().to_owned());
    }
    let tree_text = tree_id.to_string();
    for e in &all {
        let kind = text(e, "part-kind").expect("kind");
        let target = text(e, "target").expect("target").to_owned();
        assert_eq!(
            live.get(&(kind, target)).map(String::as_str),
            text(e, "base-name"),
            "{kind} {:?}",
            text(e, "part")
        );
        let expected_tree = (kind == "node").then_some(tree_text.as_str());
        assert_eq!(text(e, "tree"), expected_tree);
    }
}

#[test]
fn undo_derive_restores_bytes() {
    let mut ws = workspace();
    let before = saved(&ws);
    derive(&mut ws);
    assert_ne!(saved(&ws), before);
    ws.undo().expect("undo");
    assert_eq!(saved(&ws), before);
}

#[test]
fn remove_system_removes_links_and_undo_restores() {
    let mut ws = workspace();
    let system = derive(&mut ws);
    let before = saved(&ws);
    run(&mut ws, &Edit::RemoveSystem { system });
    assert!(links(ws.project()).is_empty());
    ws.undo().expect("undo");
    assert_eq!(saved(&ws), before);
}

#[test]
fn removing_a_derived_node_keeps_its_link() {
    let mut ws = workspace();
    derive(&mut ws);
    let before = saved(&ws);
    let p = ws.project();
    let (tree, node) = p
        .attack_trees()
        .find_map(|(_, tree, t)| {
            t.iter()
                .find(|(_, _, n)| n.label() == "Exploit the Bluetooth stack")
                .map(|(_, node, _)| (tree, node))
        })
        .expect("node");
    run(&mut ws, &Edit::RemoveTreeNode { tree, node });
    let p = ws.project();
    let target = node.to_string();
    assert!(
        links(p)
            .iter()
            .any(|e| text(e, "target") == Some(target.as_str()))
    );
    assert_eq!(links(p).len(), 19);
    ws.undo().expect("undo");
    assert_eq!(saved(&ws), before);
}

#[test]
fn links_round_trip() {
    let m = methodology();
    let pack = pack();
    let fresh = Project::new(m.clone());
    let ops = derive_ops(
        &fresh,
        &pack,
        item(&pack, "ecu-template"),
        ElementId::new_v7(),
        "Gateway",
        "mira",
        1,
    )
    .expect("builds");
    let mut derived = Project::new(m.clone());
    for op in ops.clone() {
        derived.apply(op).expect("applies");
    }
    assert_eq!(links(&derived).len(), 19);

    let mut bytes = Vec::new();
    derived.save(&mut bytes).expect("saves");
    let loaded = Project::load(bytes.as_slice(), m.clone()).expect("loads");
    assert_eq!(loaded, derived);

    let files = derived.to_workspace_files().expect("files");
    assert!(
        files
            .iter()
            .any(|f| f.path == "systems/main/base-links.json")
    );
    let from_files = Project::from_workspace_files(
        files.iter().map(|f| (f.path.as_str(), f.bytes.as_slice())),
        m.clone(),
    )
    .expect("loads files");
    assert_eq!(from_files, derived);

    let codec = OpCodec::new(m.clone());
    let mut replayed = Project::new(m);
    for op in &ops {
        let record = codec.encode(op).expect("encodes");
        let decoded = codec.decode(&record).expect("decodes");
        assert_eq!(&decoded, op);
        replayed.apply(decoded).expect("applies");
    }
    assert_eq!(replayed, derived);
}
