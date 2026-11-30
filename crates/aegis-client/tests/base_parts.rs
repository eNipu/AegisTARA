//! The base parts of a library system template (212a).

use std::sync::Arc;

use aegis_client::base::{BaseField, BasePart, PartKind, base_parts};
use aegis_client::commands::EditError;
use aegis_client::workspace::Workspace;
use aegis_model::library::{ItemNode, LibraryPack, PackMeta};
use aegis_model::{Methodology, PropertySet};

fn workspace() -> Workspace {
    Workspace::empty(Arc::new(Methodology::iso21434_r155().expect("builtin")))
}

fn item(pack: &LibraryPack, id: &str) -> usize {
    pack.item_by_id(id).expect("item").0
}

fn value(p: &BasePart, f: BaseField) -> Option<&str> {
    p.values.get(&f).map(String::as_str)
}

fn of_kind(parts: &[BasePart], kind: PartKind) -> Vec<&BasePart> {
    parts.iter().filter(|p| p.kind == kind).collect()
}

#[test]
fn ecu_template_parts() {
    let ws = workspace();
    let pack = LibraryPack::builtin_demo();
    let parts = base_parts(ws.project(), &pack, item(&pack, "ecu-template")).expect("parts");
    assert_eq!(parts.len(), 19);
    let kinds: Vec<PartKind> = parts.iter().map(|p| p.kind).collect();
    let mut expected = vec![PartKind::Component];
    expected.extend([PartKind::Interface; 5]);
    expected.extend([PartKind::Asset; 2]);
    expected.push(PartKind::Threat);
    expected.extend([PartKind::Node; 10]);
    assert_eq!(kinds, expected);

    let c = &parts[0];
    assert_eq!(c.part, "ECU");
    assert_eq!(c.part_of, None);
    assert_eq!(value(c, BaseField::Name), Some("ECU"));

    let diag = of_kind(&parts, PartKind::Interface)
        .into_iter()
        .find(|p| p.part == "Diagnostic port")
        .expect("interface");
    assert_eq!(diag.part_of.as_deref(), Some("ECU"));
    assert_eq!(value(diag, BaseField::Name), Some("Diagnostic port"));
    assert_eq!(value(diag, BaseField::Kind), Some("can"));

    let m = ws.project().methodology();
    let set: PropertySet = [
        m.property("integrity").expect("integrity"),
        m.property("authenticity").expect("authenticity"),
    ]
    .into_iter()
    .collect();
    let props: Vec<&str> = set.iter().filter_map(|p| m.property_key(p)).collect();
    let props = props.join(",");
    let firmware = of_kind(&parts, PartKind::Asset)
        .into_iter()
        .find(|p| p.part == "ECU firmware")
        .expect("asset");
    assert_eq!(value(firmware, BaseField::Properties), Some(props.as_str()));

    let threat = of_kind(&parts, PartKind::Threat)[0];
    assert_eq!(threat.part, "Take control of the ECU");
    assert_eq!(value(threat, BaseField::Category), Some("tampering"));

    let nodes = of_kind(&parts, PartKind::Node);
    let names: Vec<&str> = nodes.iter().map(|p| p.part.as_str()).collect();
    assert_eq!(
        names,
        [
            "take-control",
            "diag",
            "obd-port",
            "diag-auth",
            "wireless",
            "lte",
            "bluetooth",
            "ota",
            "jtag",
            "can-inject"
        ]
    );
    for n in &nodes {
        assert_eq!(n.part_of.as_deref(), Some("Take control of the ECU"));
        assert_eq!(value(n, BaseField::AttackType), None);
    }
    assert_eq!(value(nodes[0], BaseField::Gate), Some("or"));
    assert_eq!(
        value(nodes[0], BaseField::Name),
        Some("Take control of the ECU")
    );
    assert_eq!(value(nodes[1], BaseField::Gate), Some("and"));
    assert_eq!(value(nodes[2], BaseField::Gate), None);
    assert_eq!(value(nodes[2], BaseField::Name), Some("Reach the OBD port"));
}

fn clear_keys(node: &mut ItemNode) {
    node.key = None;
    for c in &mut node.children {
        clear_keys(c);
    }
}

#[test]
fn parts_without_keys_use_index_paths() {
    let demo = LibraryPack::builtin_demo();
    let mut items = demo.items().to_vec();
    for it in &mut items {
        clear_keys(&mut it.tree);
    }
    let meta = PackMeta {
        id: demo.id().into(),
        title: demo.title().into(),
        pack_version: demo.pack_version().into(),
        license: demo.license().into(),
        sources: demo.sources().into(),
    };
    let pack = LibraryPack::new(meta, items).expect("pack");
    let ws = workspace();
    let parts = base_parts(ws.project(), &pack, item(&pack, "ecu-template")).expect("parts");
    let nodes: Vec<&str> = of_kind(&parts, PartKind::Node)
        .iter()
        .map(|p| p.part.as_str())
        .collect();
    assert_eq!(
        nodes,
        [
            "@", "@0", "@0.0", "@0.1", "@1", "@1.0", "@1.1", "@2", "@3", "@4"
        ]
    );
}

#[test]
fn tree_item_is_refused() {
    let ws = workspace();
    let pack = LibraryPack::builtin_demo();
    assert!(matches!(
        base_parts(ws.project(), &pack, item(&pack, "ecu-base")),
        Err(EditError::Library(_))
    ));
}

#[test]
fn keys_round_trip() {
    use aegis_client::base::gate_key;
    use aegis_model::GateKind;
    for k in [
        PartKind::Component,
        PartKind::Interface,
        PartKind::Asset,
        PartKind::Threat,
        PartKind::Node,
    ] {
        assert_eq!(PartKind::from_key(k.key()), Some(k));
    }
    assert_eq!(PartKind::from_key("nope"), None);
    assert_eq!(gate_key(GateKind::SeqAnd), "seq_and");
    assert_eq!(gate_key(GateKind::And), "and");
    assert_eq!(BaseField::fields(PartKind::Node).len(), 3);
}
