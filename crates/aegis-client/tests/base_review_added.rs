//! Parts new in the base, added from the Base changed review (212f).

use std::collections::BTreeSet;
use std::sync::Arc;

use aegis_client::base::{
    BaseMark, PartKind, ReviewKind, ReviewRow, base_links, base_marks, base_review,
};
use aegis_client::commands::Edit;
use aegis_client::templates::{TEMPLATE_VERSION_KEY, switch_attribute_key};
use aegis_client::view::Selection;
use aegis_client::workspace::{Origin, Workspace};
use aegis_model::library::{
    IntegrationProperty, ItemNode, LibraryItem, LibraryPack, PackMeta, SystemTemplate,
    TemplateAsset, TemplateComponent, TemplateInterface, TemplateThreat,
};
use aegis_model::{
    AttrValue, ComponentId, ConditionId, ElementId, ElementRef, GateKind, Methodology, NodeId, Op,
    Project, Provenance, Reason, TreeId,
};

fn methodology() -> Arc<Methodology> {
    Arc::new(Methodology::iso21434_r155().expect("builtin"))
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
    let pack = Arc::new(LibraryPack::builtin_demo());
    let id = ElementId::new_v7();
    run(
        ws,
        &Edit::DeriveSystem {
            item: pack.item_by_id("ecu-template").expect("item").0,
            pack,
            id,
            name: "Gateway".into(),
            language: aegis_client::i18n::Language::En,
        },
    );
    id
}

/// The demo pack's items edited by `edit`, as version 1.2.0.
fn newer(edit: impl FnOnce(&mut Vec<LibraryItem>)) -> Arc<LibraryPack> {
    let demo = LibraryPack::builtin_demo();
    let mut items = demo.items().to_vec();
    edit(&mut items);
    let meta = PackMeta {
        id: "aegis-demo".into(),
        title: demo.title().into(),
        pack_version: "1.2.0".into(),
        license: demo.license().into(),
        sources: demo.sources().into(),
    };
    Arc::new(LibraryPack::new(meta, items).expect("valid pack"))
}

fn item_mut<'a>(items: &'a mut [LibraryItem], id: &str) -> &'a mut LibraryItem {
    items.iter_mut().find(|i| i.id == id).expect("item")
}

fn base_node<'a>(items: &'a mut [LibraryItem], key: &str) -> &'a mut ItemNode {
    let mut stack = vec![&mut item_mut(items, "ecu-base").tree];
    while let Some(n) = stack.pop() {
        if n.key.as_deref() == Some(key) {
            return n;
        }
        stack.extend(n.children.iter_mut());
    }
    panic!("no node {key}");
}

fn step(key: &str, label: &str, needs: &[&str]) -> ItemNode {
    ItemNode {
        label: label.into(),
        gate: None,
        feasibility: None,
        attack_type: None,
        children: Vec::new(),
        needs: needs.iter().map(|s| (*s).to_owned()).collect(),
        key: Some(key.into()),
    }
}

fn template(items: &mut [LibraryItem]) -> &mut SystemTemplate {
    item_mut(items, "ecu-template")
        .system
        .as_mut()
        .expect("template")
}

/// The 1.2.0 base with new parts.
fn added_base() -> Arc<LibraryPack> {
    newer(|items| {
        base_node(items, "diag").children.extend([
            step("obd-sniff", "Sniff diagnostic traffic", &[]),
            step("obd-tap", "Tap diagnostic traffic", &[]),
        ]);
        let mut tree = item_mut(items, "ecu-base").clone();
        tree.id = "gateway-dos".into();
        tree.name = "Gateway service disruption".into();
        tree.tree = ItemNode {
            gate: Some(GateKind::Or),
            children: vec![step("radio", "Jam the radio link", &["wifi"])],
            ..step("service", "Interrupt gateway service", &[])
        };
        items.push(tree);
        let t = template(items);
        t.components[0].interfaces.push(TemplateInterface {
            name: "Second CAN bus".into(),
            kind: "can".into(),
            needs: Vec::new(),
        });
        t.components.push(TemplateComponent {
            name: "Gateway MCU".into(),
            interfaces: vec![TemplateInterface {
                name: "Debug UART".into(),
                kind: "debug".into(),
                needs: vec!["jtag".into()],
            }],
        });
        t.assets.push(TemplateAsset {
            name: "Diagnostic keys".into(),
            component: "Gateway MCU".into(),
            properties: vec!["confidentiality".into(), "availability".into()],
        });
        t.properties.push(IntegrationProperty {
            key: "wifi".into(),
            name: "Wi-Fi".into(),
            values: Vec::new(),
            on: false,
        });
        t.threats.push(TemplateThreat {
            name: "Deny service of the ECU".into(),
            asset: "Diagnostic keys".into(),
            category: "denial-of-service".into(),
            tree: Some("gateway-dos".into()),
        });
    })
}

fn row(kind: PartKind, name: &str, review: ReviewKind) -> ReviewRow {
    ReviewRow {
        link: None,
        kind,
        label: name.into(),
        field: None,
        old_base: None,
        new_base: Some(name.into()),
        local: None,
        review,
    }
}

fn apply(ws: &mut Workspace, pack: &Arc<LibraryPack>, system: ElementId, tick: bool) {
    let review = base_review(ws.project(), pack, system)
        .expect("review")
        .expect("rows");
    run(
        ws,
        &Edit::ApplyBaseReview {
            pack: pack.clone(),
            system,
            take_base: vec![tick; review.rows.len()],
            language: aegis_client::i18n::Language::En,
        },
    );
}

fn node(p: &Project, label: &str) -> Option<(TreeId, NodeId)> {
    p.attack_trees().find_map(|(_, tree, t)| {
        t.iter()
            .find(|(_, _, n)| n.label() == label)
            .map(|(_, node, _)| (tree, node))
    })
}

fn component(p: &Project, name: &str) -> Option<ComponentId> {
    p.components()
        .find(|(_, _, c)| c.name() == name)
        .map(|(_, id, _)| id)
}

/// The interface named `name` and the ID of its component.
fn interface(p: &Project, name: &str) -> Option<(aegis_model::InterfaceId, Option<ComponentId>)> {
    p.interfaces()
        .find(|(_, _, i)| i.name() == name)
        .map(|(_, id, i)| (id, p.component_id(i.component())))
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

fn set_present(ws: &mut Workspace, condition: ConditionId, present: bool) {
    run(ws, &Edit::SetConditionPresent { condition, present });
}

#[test]
fn added_and_blocked_rows() {
    let mut ws = Workspace::empty(methodology());
    let system = derive(&mut ws);
    let review = base_review(ws.project(), &added_base(), system)
        .expect("review")
        .expect("rows");
    let expected = vec![
        ReviewRow {
            new_base: Some("false".into()),
            ..row(PartKind::Component, "Wi-Fi", ReviewKind::Update)
        },
        row(PartKind::Interface, "Second CAN bus", ReviewKind::Added),
        row(PartKind::Component, "Gateway MCU", ReviewKind::Added),
        row(PartKind::Asset, "Diagnostic keys", ReviewKind::Added),
        row(
            PartKind::Threat,
            "Deny service of the ECU",
            ReviewKind::Added,
        ),
        row(
            PartKind::Node,
            "Sniff diagnostic traffic",
            ReviewKind::Added,
        ),
        row(PartKind::Node, "Tap diagnostic traffic", ReviewKind::Added),
    ];
    assert_eq!(review.rows, expected);
}

#[test]
#[allow(clippy::too_many_lines)]
fn apply_adds_ticked_parts() {
    let mut ws = Workspace::empty(methodology());
    let system = derive(&mut ws);
    let pack = added_base();
    let obd = condition_by_name(ws.project(), "Gateway: Physical diagnostic access (OBD)");
    let jtag = condition_by_name(
        ws.project(),
        "Gateway: Debug port (JTAG) reachable in production",
    );
    set_present(&mut ws, jtag, true);
    let before = saved(&ws);
    apply(&mut ws, &pack, system, true);
    let after = saved(&ws);
    let p = ws.project();

    let (tree, diag) = node(p, "Via the diagnostic port").expect("gate");
    let (_, _, t) = p
        .attack_trees()
        .find(|(_, id, _)| *id == tree)
        .expect("tree");
    let gate = t.idx_of(&diag).expect("gate idx");
    let expected = [
        "Reach the OBD port",
        "Bypass diagnostic authentication",
        "Sniff diagnostic traffic",
        "Tap diagnostic traffic",
    ]
    .map(|label| {
        let (owner, id) = node(p, label).expect(label);
        assert_eq!(owner, tree);
        id
    });
    let children: Vec<_> = t
        .children(gate)
        .iter()
        .map(|&i| t.id_of(i).expect("child"))
        .collect();
    assert_eq!(children, expected);
    let [_, _, sniff, tap] = expected;

    let ecu = component(p, "ECU").expect("ECU");
    let (can2, on) = interface(p, "Second CAN bus").expect("interface");
    assert_eq!(on, Some(ecu));
    let mcu = component(p, "Gateway MCU").expect("new component");
    let (_, _, c) = p
        .components()
        .find(|(_, id, _)| *id == mcu)
        .expect("component");
    assert_eq!(c.system(), Some(system));
    let (uart, on) = interface(p, "Debug UART").expect("UART");
    assert_eq!(on, Some(mcu));
    let (_, keys, a) = p
        .assets()
        .find(|(_, _, a)| a.name() == "Diagnostic keys")
        .expect("asset");
    assert_eq!(a.component().and_then(|i| p.component_id(i)), Some(mcu));
    let props: Vec<&str> = a
        .properties()
        .iter()
        .filter_map(|q| p.methodology().property_key(q))
        .collect();
    assert_eq!(props.join(","), "confidentiality,availability");

    let (_, threat, scenario) = p
        .threat_scenarios()
        .find(|(_, _, t)| t.name() == "Deny service of the ECU")
        .expect("threat");
    assert_eq!(p.asset_id(scenario.asset()), Some(keys));
    let threat_tree = scenario
        .attack_tree()
        .and_then(|i| p.attack_tree_id(i))
        .expect("threat tree");
    let (root_tree, root) = node(p, "Interrupt gateway service").expect("root");
    let (radio_tree, radio) = node(p, "Jam the radio link").expect("step");
    assert_eq!((root_tree, radio_tree), (threat_tree, threat_tree));

    let marks = base_marks(p);
    let links = base_links(p);
    let threat_name = "Deny service of the ECU";
    for (sel, key, owner) in [
        (Selection::Interface(can2), "Second CAN bus", Some("ECU")),
        (Selection::Component(mcu), "Gateway MCU", None),
        (
            Selection::Interface(uart),
            "Debug UART",
            Some("Gateway MCU"),
        ),
        (Selection::Asset(keys), "Diagnostic keys", None),
        (
            Selection::TreeNode(tree, sniff),
            "obd-sniff",
            Some("Take control of the ECU"),
        ),
        (
            Selection::TreeNode(tree, tap),
            "obd-tap",
            Some("Take control of the ECU"),
        ),
        (Selection::Threat(threat), threat_name, None),
        (
            Selection::TreeNode(threat_tree, root),
            "service",
            Some(threat_name),
        ),
        (
            Selection::TreeNode(threat_tree, radio),
            "radio",
            Some(threat_name),
        ),
    ] {
        assert_eq!(marks.get(&sel), Some(&BaseMark::Inherited), "{sel:?}");
        let mut matching = links.iter().filter(|l| l.target == sel);
        let link = matching.next().expect("base link");
        assert_eq!(
            (link.system, link.part.as_str(), link.part_of.as_deref()),
            (system, key, owner)
        );
        assert!(matching.next().is_none());
    }
    assert_eq!(p.threat_scenarios().count(), 2);
    assert_eq!(base_review(p, &pack, system), Ok(None));

    let wifi = condition_by_name(p, "Gateway: Wi-Fi");
    let element = p.element(system).expect("system");
    for (key, id, present) in [
        ("wifi", wifi, false),
        ("jtag", jtag, true),
        ("obd", obd, true),
    ] {
        assert_eq!(
            element.attribute(&switch_attribute_key(key)).cloned(),
            Some(AttrValue::Text(id.to_string().into()))
        );
        assert_eq!(
            p.condition(p.condition_idx(&id).expect("index"))
                .expect("condition")
                .present(),
            present
        );
    }
    assert!(excluded_nodes(p).contains("Jam the radio link"));
    assert!(!excluded_nodes(p).contains("Sniff diagnostic traffic"));
    assert!(!p.applicability().is_excluded(ElementRef::Interface(uart)));
    set_present(&mut ws, obd, false);
    set_present(&mut ws, jtag, false);
    set_present(&mut ws, wifi, true);
    let p = ws.project();
    for step in [sniff, tap] {
        assert_eq!(
            p.applicability().node_reasons(tree, step),
            &[Reason::ConditionOff(obd)]
        );
    }
    assert!(p.applicability().is_excluded(ElementRef::Interface(uart)));
    assert!(!excluded_nodes(p).contains("Jam the radio link"));

    for _ in 0..3 {
        ws.undo().expect("undo a switch");
    }
    assert_eq!(saved(&ws), after);
    ws.undo().expect("undo the review");
    assert_eq!(saved(&ws), before);
    ws.redo().expect("redo the review");
    assert_eq!(saved(&ws), after);
}

#[test]
fn apply_skips_unticked_prerequisites() {
    for skip in ["Gateway MCU", "Diagnostic keys"] {
        let mut ws = Workspace::empty(methodology());
        let system = derive(&mut ws);
        let pack = added_base();
        let review = base_review(ws.project(), &pack, system)
            .expect("review")
            .expect("rows");
        run(
            &mut ws,
            &Edit::ApplyBaseReview {
                pack: pack.clone(),
                system,
                take_base: review
                    .rows
                    .iter()
                    .map(|row| row.label != skip && row.review == ReviewKind::Added)
                    .collect(),
                language: aegis_client::i18n::Language::En,
            },
        );
        let p = ws.project();
        assert_eq!(component(p, "Gateway MCU").is_none(), skip == "Gateway MCU");
        assert_eq!(interface(p, "Debug UART").is_none(), skip == "Gateway MCU");
        assert!(p.assets().all(|(_, _, a)| a.name() != "Diagnostic keys"));
        assert_eq!(p.threat_scenarios().count(), 1);
        assert!(node(p, "Interrupt gateway service").is_none());
        assert!(
            p.element(system)
                .expect("system")
                .attribute(&switch_attribute_key("wifi"))
                .is_some()
        );
        assert_eq!(base_review(p, &pack, system), Ok(None));
        assert_eq!(
            p.element(system)
                .and_then(|e| e.attribute(TEMPLATE_VERSION_KEY))
                .cloned(),
            Some(AttrValue::Text("1.2.0".into()))
        );
    }
}

#[test]
fn parent_removed_here_blocks() {
    let mut ws = Workspace::empty(methodology());
    let system = derive(&mut ws);
    let (tree, diag) = node(ws.project(), "Via the diagnostic port").expect("gate");
    run(&mut ws, &Edit::RemoveTreeNode { tree, node: diag });
    let pack = added_base();
    let review = base_review(ws.project(), &pack, system)
        .expect("review")
        .expect("rows");
    for label in ["Sniff diagnostic traffic", "Tap diagnostic traffic"] {
        assert_eq!(
            review.rows.iter().find(|r| r.label == label),
            Some(&row(PartKind::Node, label, ReviewKind::Blocked))
        );
    }
    apply(&mut ws, &pack, system, true);
    assert!(node(ws.project(), "Sniff diagnostic traffic").is_none());
    assert!(node(ws.project(), "Tap diagnostic traffic").is_none());
    assert_eq!(base_review(ws.project(), &pack, system), Ok(None));
}

#[test]
fn stale_answer_blocks_threat_and_is_preserved() {
    let mut ws = Workspace::empty(methodology());
    let system = derive(&mut ws);
    let key = switch_attribute_key("wifi");
    let stale = AttrValue::Text(ConditionId::new_v7().to_string().into());
    ws.apply(
        vec![Op::SetElementAttribute {
            id: system,
            key: key.as_str().into(),
            value: Some(stale.clone()),
            provenance: Provenance::human("mira", 1),
        }],
        Origin::Edit,
    )
    .expect("record a stale answer");
    let pack = added_base();
    let review = base_review(ws.project(), &pack, system)
        .expect("review")
        .expect("rows");
    assert!(review.rows.iter().all(|r| r.label != "Wi-Fi"));
    assert!(review.rows.contains(&row(
        PartKind::Threat,
        "Deny service of the ECU",
        ReviewKind::Blocked,
    )));
    apply(&mut ws, &pack, system, true);
    let p = ws.project();
    assert_eq!(
        p.element(system).and_then(|e| e.attribute(&key)),
        Some(&stale)
    );
    assert!(p.assets().any(|(_, _, a)| a.name() == "Diagnostic keys"));
    assert_eq!(p.threat_scenarios().count(), 1);
    assert!(node(p, "Interrupt gateway service").is_none());
    assert_eq!(base_review(p, &pack, system), Ok(None));
}

#[test]
fn added_round_trip() {
    let mut ws = Workspace::empty(methodology());
    let system = derive(&mut ws);
    apply(&mut ws, &added_base(), system, true);
    let p = ws.project();
    let m = methodology();
    let mut bytes = Vec::new();
    p.save(&mut bytes).expect("saves");
    let loaded = Project::load(bytes.as_slice(), m.clone()).expect("loads");
    assert_eq!(&loaded, p);
    let files = p.to_workspace_files().expect("files");
    let from_files = Project::from_workspace_files(
        files.iter().map(|f| (f.path.as_str(), f.bytes.as_slice())),
        m,
    )
    .expect("loads files");
    assert_eq!(&from_files, p);
}
