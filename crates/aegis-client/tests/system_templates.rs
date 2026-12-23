//! Making a system from a library system template (211b).

use std::collections::BTreeSet;
use std::sync::Arc;

use aegis_client::commands::{Edit, EditError};
use aegis_client::library::{InsertMode, InsertOptions};
use aegis_client::templates::{
    IntegrationRow, TEMPLATE_KEY, TEMPLATE_VERSION_KEY, derive_ops, integration_rows, template_of,
};
use aegis_client::workspace::{Origin, Workspace};
use aegis_model::library::LibraryPack;
use aegis_model::{
    AttrValue, ConditionId, ElementId, ElementRef, Methodology, Op, OpCodec, Project, PropertySet,
    Provenance, Reason, TreeId,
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
            language: aegis_client::i18n::Language::En,
        },
    );
    id
}

fn attr(p: &Project, system: ElementId, key: &str) -> Option<String> {
    match p.element(system)?.attribute(key)? {
        AttrValue::Text(t) => Some(t.to_string()),
        _ => None,
    }
}

fn condition_by_name(p: &Project, name: &str) -> ConditionId {
    p.conditions()
        .find(|(_, _, c)| c.name() == name)
        .map(|(_, id, _)| id)
        .expect("condition")
}

fn excluded_nodes(p: &Project) -> BTreeSet<String> {
    let a = p.applicability();
    let mut out = BTreeSet::new();
    for (_, tree, t) in p.attack_trees() {
        for (_, node, n) in t.iter() {
            if a.is_node_excluded(tree, node) {
                out.insert(n.label().to_owned());
            }
        }
    }
    out
}

fn excluded_interfaces(p: &Project) -> BTreeSet<String> {
    let a = p.applicability();
    p.interfaces()
        .filter(|(_, id, _)| a.is_excluded(ElementRef::Interface(*id)))
        .map(|(_, _, i)| i.name().to_owned())
        .collect()
}

fn set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

fn the_tree(p: &Project) -> TreeId {
    p.attack_trees().next().map(|(_, id, _)| id).expect("tree")
}

fn node_by_label(p: &Project, label: &str) -> aegis_model::NodeId {
    let (_, _, t) = p.attack_trees().next().expect("tree");
    t.iter()
        .find(|(_, _, n)| n.label() == label)
        .map(|(_, id, _)| id)
        .expect("node")
}

#[test]
fn derive_makes_the_template_parts() {
    let mut ws = workspace();
    let gateway = derive(&mut ws);
    let p = ws.project();
    let m = p.methodology();
    assert_eq!(p.element(gateway).expect("system").name(), "Gateway");
    assert_eq!(
        attr(p, gateway, TEMPLATE_KEY).as_deref(),
        Some("aegis-demo/ecu-template")
    );
    assert_eq!(
        attr(p, gateway, TEMPLATE_VERSION_KEY).as_deref(),
        Some("1.1.0")
    );
    assert_eq!(
        template_of(p, gateway),
        Some(("aegis-demo/ecu-template".into(), "1.1.0".into()))
    );
    let conditions: Vec<(String, bool)> = p
        .conditions()
        .map(|(_, _, c)| (c.name().to_owned(), c.present()))
        .collect();
    let expected = [
        ("Gateway: Physical diagnostic access (OBD)", true),
        ("Gateway: Wireless interfaces: LTE", true),
        ("Gateway: Wireless interfaces: Bluetooth", false),
        ("Gateway: Software update over the air", true),
        ("Gateway: Debug port (JTAG) reachable in production", false),
    ];
    assert_eq!(
        conditions,
        expected
            .iter()
            .map(|(n, b)| ((*n).to_owned(), *b))
            .collect::<Vec<_>>()
    );
    for (key, name) in [
        ("ip-obd", expected[0].0),
        ("ip-wireless_lte", expected[1].0),
        ("ip-wireless_bluetooth", expected[2].0),
        ("ip-ota", expected[3].0),
        ("ip-jtag", expected[4].0),
    ] {
        assert_eq!(
            attr(p, gateway, key),
            Some(condition_by_name(p, name).to_string()),
            "{key}"
        );
    }
    let ip_count = p
        .element(gateway)
        .expect("system")
        .attributes()
        .iter()
        .filter(|(k, _)| k.starts_with("ip-"))
        .count();
    assert_eq!(ip_count, 5);

    let comps: Vec<_> = p.components().collect();
    assert_eq!(comps.len(), 1);
    let (_, ecu, c) = comps[0];
    assert_eq!(c.name(), "ECU");
    assert_eq!(c.system(), Some(gateway));
    let interfaces: Vec<(String, String)> = p
        .interfaces()
        .map(|(_, _, i)| {
            assert_eq!(p.component_id(i.component()), Some(ecu));
            (
                i.name().to_owned(),
                m.interface_kind_key(i.kind()).expect("kind").to_owned(),
            )
        })
        .collect();
    let want: Vec<(String, String)> = [
        ("CAN bus", "can"),
        ("Diagnostic port", "can"),
        ("LTE modem", "cellular"),
        ("Bluetooth", "wireless"),
        ("JTAG", "debug"),
    ]
    .iter()
    .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
    .collect();
    assert_eq!(interfaces, want);

    let props = |keys: &[&str]| -> PropertySet {
        keys.iter()
            .map(|k| m.property(k).expect("property"))
            .collect()
    };
    let assets: Vec<(String, PropertySet, Option<aegis_model::ComponentId>)> = p
        .assets()
        .map(|(_, _, a)| {
            (
                a.name().to_owned(),
                a.properties(),
                a.component().and_then(|i| p.component_id(i)),
            )
        })
        .collect();
    assert_eq!(
        assets,
        vec![
            (
                "ECU firmware".to_owned(),
                props(&["integrity", "authenticity"]),
                Some(ecu)
            ),
            (
                "ECU control functions".to_owned(),
                props(&["integrity", "availability"]),
                Some(ecu)
            ),
        ]
    );

    let threats: Vec<_> = p.threat_scenarios().collect();
    assert_eq!(threats.len(), 1);
    let (_, _, t) = threats[0];
    assert_eq!(t.name(), "Take control of the ECU");
    assert_eq!(Some(t.category()), m.threat_category("tampering"));
    assert_eq!(p.asset(t.asset()).expect("asset").name(), "ECU firmware");
    let tree_idx = t.attack_tree().expect("tree linked");
    let tree = p.attack_tree(tree_idx).expect("tree");
    assert_eq!(tree.len(), 10);
    let tree_id = p.attack_tree_id(tree_idx).expect("tree id");
    assert!(
        p.description(ElementRef::Tree(tree_id))
            .expect("description")
            .contains("item ecu-base")
    );
}

#[test]
fn answers_switch_branches() {
    let mut ws = workspace();
    derive(&mut ws);
    let defaults_nodes = set(&[
        "Exploit the Bluetooth stack",
        "Read and modify firmware via JTAG",
    ]);
    let defaults_ifaces = set(&["Bluetooth", "JTAG"]);
    assert_eq!(excluded_nodes(ws.project()), defaults_nodes);
    assert_eq!(excluded_interfaces(ws.project()), defaults_ifaces);

    let obd = condition_by_name(ws.project(), "Gateway: Physical diagnostic access (OBD)");
    run(
        &mut ws,
        &Edit::SetConditionPresent {
            condition: obd,
            present: false,
        },
    );
    let p = ws.project();
    let mut off_nodes = defaults_nodes.clone();
    off_nodes.extend(set(&[
        "Via the diagnostic port",
        "Reach the OBD port",
        "Bypass diagnostic authentication",
    ]));
    assert_eq!(excluded_nodes(p), off_nodes);
    let tree = the_tree(p);
    let reach = node_by_label(p, "Reach the OBD port");
    assert_eq!(
        p.applicability().node_reasons(tree, reach),
        &[Reason::ConditionOff(obd)]
    );
    assert_eq!(
        excluded_interfaces(p),
        set(&["Bluetooth", "Diagnostic port", "JTAG"])
    );

    run(
        &mut ws,
        &Edit::SetConditionPresent {
            condition: obd,
            present: true,
        },
    );
    assert_eq!(excluded_nodes(ws.project()), defaults_nodes);
    assert_eq!(excluded_interfaces(ws.project()), defaults_ifaces);
}

#[test]
fn one_undo_removes_the_derivation() {
    let mut ws = workspace();
    let before = saved(&ws);
    derive(&mut ws);
    assert_ne!(saved(&ws), before);
    ws.undo().expect("undo");
    assert_eq!(saved(&ws), before);
}

#[test]
fn remove_system_and_undo() {
    let mut ws = workspace();
    let gateway = derive(&mut ws);
    let before = saved(&ws);
    run(&mut ws, &Edit::RemoveSystem { system: gateway });
    let p = ws.project();
    assert!(p.element(gateway).is_none());
    let comps: Vec<_> = p
        .components()
        .map(|(_, _, c)| c.name().to_owned())
        .collect();
    assert_eq!(comps, ["ECU"]);
    assert_eq!(p.conditions().count(), 5);
    ws.undo().expect("undo");
    assert_eq!(saved(&ws), before);
}

#[test]
fn remove_condition_clears_its_attribute_and_links() {
    let mut ws = workspace();
    let gateway = derive(&mut ws);
    let before = saved(&ws);
    let obd = condition_by_name(ws.project(), "Gateway: Physical diagnostic access (OBD)");
    run(&mut ws, &Edit::RemoveCondition { condition: obd });
    let p = ws.project();
    assert!(attr(p, gateway, "ip-obd").is_none());
    assert!(attr(p, gateway, "ip-ota").is_some());
    assert!(p.condition_idx(&obd).is_none());
    for (_, id, _) in p.interfaces() {
        assert_eq!(
            p.condition_link_ids(ElementRef::Interface(id)).len(),
            usize::from(
                p.interfaces()
                    .find(|(_, i, _)| *i == id)
                    .is_some_and(|(_, _, i)| matches!(
                        i.name(),
                        "LTE modem" | "Bluetooth" | "JTAG"
                    ))
            )
        );
    }
    let tree = the_tree(p);
    for label in ["Reach the OBD port", "Bypass diagnostic authentication"] {
        assert!(
            p.step_condition_link_ids(tree, node_by_label(p, label))
                .is_empty()
        );
    }
    ws.undo().expect("undo");
    assert_eq!(saved(&ws), before);
}

#[test]
fn round_trips_through_every_store() {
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
        aegis_client::i18n::Language::En,
    )
    .expect("builds");
    let mut derived = Project::new(m.clone());
    for op in ops.clone() {
        derived.apply(op).expect("applies");
    }

    let mut bytes = Vec::new();
    derived.save(&mut bytes).expect("saves");
    let loaded = Project::load(bytes.as_slice(), m.clone()).expect("loads");
    assert_eq!(loaded, derived);

    let files = derived.to_workspace_files().expect("files");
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

#[test]
fn integration_rows_list_the_answers() {
    let pack = pack();
    let mut ws = workspace();
    let gateway = derive(&mut ws);
    let rows = integration_rows(ws.project(), &pack, gateway);
    let labels: Vec<(String, bool)> = rows.iter().map(|r| (r.label.clone(), r.present)).collect();
    let want = [
        ("Physical diagnostic access (OBD)", true),
        ("Wireless interfaces: LTE", true),
        ("Wireless interfaces: Bluetooth", false),
        ("Software update over the air", true),
        ("Debug port (JTAG) reachable in production", false),
    ];
    assert_eq!(
        labels,
        want.iter()
            .map(|(l, b)| ((*l).to_owned(), *b))
            .collect::<Vec<_>>()
    );
    for (row, key) in rows.iter().zip([
        "ip-obd",
        "ip-wireless_lte",
        "ip-wireless_bluetooth",
        "ip-ota",
        "ip-jtag",
    ]) {
        assert_eq!(
            attr(ws.project(), gateway, key),
            Some(row.condition.to_string())
        );
    }

    let plain = ElementId::new_v7();
    run(
        &mut ws,
        &Edit::AddSystem {
            id: plain,
            name: "Body".into(),
        },
    );
    assert!(integration_rows(ws.project(), &pack, plain).is_empty());

    let bluetooth = rows[2].condition;
    run(
        &mut ws,
        &Edit::SetConditionPresent {
            condition: bluetooth,
            present: true,
        },
    );
    let rows = integration_rows(ws.project(), &pack, gateway);
    assert_eq!(
        rows[2],
        IntegrationRow {
            label: "Wireless interfaces: Bluetooth".into(),
            condition: bluetooth,
            present: true,
        }
    );

    // The template is not in the pack: the condition names, attribute order.
    ws.apply(
        vec![Op::SetElementAttribute {
            id: gateway,
            key: TEMPLATE_KEY.into(),
            value: Some(AttrValue::Text("other/missing".into())),
            provenance: Provenance::human("mira", 2),
        }],
        Origin::Edit,
    )
    .expect("applies");
    let labels: Vec<String> = integration_rows(ws.project(), &pack, gateway)
        .into_iter()
        .map(|r| r.label)
        .collect();
    assert_eq!(
        labels,
        [
            "Gateway: Debug port (JTAG) reachable in production",
            "Gateway: Physical diagnostic access (OBD)",
            "Gateway: Software update over the air",
            "Gateway: Wireless interfaces: Bluetooth",
            "Gateway: Wireless interfaces: LTE",
        ]
    );
}

#[test]
fn refuses_what_does_not_fit() {
    let pack = pack();
    let ws = workspace();
    let build = |item_id: &str, name: String| {
        Edit::DeriveSystem {
            pack: pack.clone(),
            item: item(&pack, item_id),
            id: ElementId::new_v7(),
            name,
            language: aegis_client::i18n::Language::En,
        }
        .to_ops(ws.project(), "mira", 1)
    };
    assert!(matches!(
        build("ecu-base", "Gateway".into()),
        Err(EditError::Library(_))
    ));
    assert!(matches!(
        build("ecu-template", "x".repeat(250)),
        Err(EditError::Library(_))
    ));
    assert!(matches!(
        build("ecu-template", "x".repeat(220)),
        Err(EditError::Library(_))
    ));
    assert!(matches!(
        build("ecu-template", "   ".into()),
        Err(EditError::EmptyName)
    ));
}

#[test]
fn library_insert_ignores_needs() {
    let pack = pack();
    let mut ws = workspace();
    let id = TreeId::new_v7();
    let edit = Edit::InsertLibraryItem {
        item: item(&pack, "ecu-base"),
        pack,
        mode: InsertMode::NewTree { id, threat: None },
        options: InsertOptions::default(),
    };
    let ops = edit.to_ops(ws.project(), "mira", 1).expect("builds");
    assert!(
        !ops.iter()
            .any(|o| matches!(o, Op::NeedStepCondition { .. } | Op::NeedCondition { .. }))
    );
    ws.apply(ops, Origin::Edit).expect("applies");
    let p = ws.project();
    let (_, _, t) = p.attack_trees().next().expect("tree");
    assert_eq!(t.len(), 10);
    for (_, node, _) in t.iter() {
        assert!(p.step_condition_link_ids(id, node).is_empty());
    }
}
