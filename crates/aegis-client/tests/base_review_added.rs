//! Parts new in the base, added from the Base changed review (212f).

use std::collections::BTreeSet;
use std::sync::Arc;

use aegis_client::base::{BaseMark, PartKind, ReviewKind, ReviewRow, base_marks, base_review};
use aegis_client::commands::Edit;
use aegis_client::templates::TEMPLATE_VERSION_KEY;
use aegis_client::view::Selection;
use aegis_client::workspace::{Origin, Workspace};
use aegis_model::library::{
    IntegrationProperty, ItemNode, LibraryItem, LibraryPack, PackMeta, SystemTemplate,
    TemplateAsset, TemplateComponent, TemplateInterface, TemplateThreat,
};
use aegis_model::{
    AttrValue, ComponentId, ConditionId, ElementId, ElementRef, Methodology, NodeId, Project,
    Reason, TreeId,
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
        base_node(items, "diag")
            .children
            .insert(1, step("obd-sniff", "Sniff diagnostic traffic", &[]));
        base_node(items, "wireless").children.push(step(
            "wifi",
            "Exploit the Wi-Fi stack",
            &["wifi"],
        ));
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
            component: "ECU".into(),
            properties: vec!["confidentiality".into()],
        });
        t.properties.push(IntegrationProperty {
            key: "wifi".into(),
            name: "Wi-Fi".into(),
            values: Vec::new(),
            on: false,
        });
        t.threats.push(TemplateThreat {
            name: "Deny service of the ECU".into(),
            asset: "ECU control functions".into(),
            category: "denial-of-service".into(),
            tree: None,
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
        row(PartKind::Interface, "Second CAN bus", ReviewKind::Added),
        row(PartKind::Component, "Gateway MCU", ReviewKind::Added),
        row(PartKind::Asset, "Diagnostic keys", ReviewKind::Added),
        row(
            PartKind::Threat,
            "Deny service of the ECU",
            ReviewKind::Blocked,
        ),
        row(
            PartKind::Node,
            "Sniff diagnostic traffic",
            ReviewKind::Added,
        ),
        row(
            PartKind::Node,
            "Exploit the Wi-Fi stack",
            ReviewKind::Blocked,
        ),
    ];
    assert_eq!(review.rows, expected);
}

#[test]
#[allow(clippy::too_many_lines)]
fn apply_adds_ticked_parts() {
    let mut ws = Workspace::empty(methodology());
    let system = derive(&mut ws);
    let pack = added_base();
    let before = saved(&ws);
    apply(&mut ws, &pack, system, true);
    let after = saved(&ws);
    let p = ws.project();

    let (tree, sniff) = node(p, "Sniff diagnostic traffic").expect("new step");
    let (_, diag) = node(p, "Via the diagnostic port").expect("gate");
    let (_, _, t) = p
        .attack_trees()
        .find(|(_, id, _)| *id == tree)
        .expect("tree");
    let gate = t.idx_of(&diag).expect("gate idx");
    let second = t.children(gate).get(1).and_then(|c| t.id_of(*c));
    assert_eq!(second, Some(sniff));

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
    assert_eq!(a.component().and_then(|i| p.component_id(i)), Some(ecu));

    let marks = base_marks(p);
    for sel in [
        Selection::Interface(can2),
        Selection::Component(mcu),
        Selection::Interface(uart),
        Selection::Asset(keys),
        Selection::TreeNode(tree, sniff),
    ] {
        assert_eq!(marks.get(&sel), Some(&BaseMark::Inherited), "{sel:?}");
    }
    assert_eq!(node(p, "Exploit the Wi-Fi stack"), None);
    assert_eq!(p.threat_scenarios().count(), 1);
    assert_eq!(base_review(p, &pack, system), Ok(None));

    // The step needs OBD through its gate; the UART needs JTAG (off).
    assert!(!excluded_nodes(p).contains("Sniff diagnostic traffic"));
    assert!(p.applicability().is_excluded(ElementRef::Interface(uart)));
    let obd = condition_by_name(p, "Gateway: Physical diagnostic access (OBD)");
    let jtag = condition_by_name(p, "Gateway: Debug port (JTAG) reachable in production");
    set_present(&mut ws, obd, false);
    set_present(&mut ws, jtag, true);
    let p = ws.project();
    assert!(excluded_nodes(p).contains("Sniff diagnostic traffic"));
    assert_eq!(
        p.applicability().node_reasons(tree, sniff),
        &[Reason::ConditionOff(obd)]
    );
    assert!(!p.applicability().is_excluded(ElementRef::Interface(uart)));
    set_present(&mut ws, jtag, false);
    set_present(&mut ws, obd, true);

    for _ in 0..4 {
        ws.undo().expect("undo a switch");
    }
    assert_eq!(saved(&ws), after);
    ws.undo().expect("undo the review");
    assert_eq!(saved(&ws), before);
}

#[test]
fn apply_skips_unticked() {
    let mut ws = Workspace::empty(methodology());
    let system = derive(&mut ws);
    apply(&mut ws, &added_base(), system, false);
    let p = ws.project();
    assert_eq!(node(p, "Sniff diagnostic traffic"), None);
    assert_eq!(node(p, "Exploit the Wi-Fi stack"), None);
    assert_eq!(interface(p, "Second CAN bus"), None);
    assert_eq!(interface(p, "Debug UART"), None);
    assert_eq!(component(p, "Gateway MCU"), None);
    assert!(p.assets().all(|(_, _, a)| a.name() != "Diagnostic keys"));
    assert_eq!(p.threat_scenarios().count(), 1);
    assert_eq!(
        p.element(system)
            .and_then(|e| e.attribute(TEMPLATE_VERSION_KEY))
            .cloned(),
        Some(AttrValue::Text("1.2.0".into()))
    );
}

#[test]
fn parent_removed_here_blocks() {
    let mut ws = Workspace::empty(methodology());
    let system = derive(&mut ws);
    let (tree, diag) = node(ws.project(), "Via the diagnostic port").expect("gate");
    run(&mut ws, &Edit::RemoveTreeNode { tree, node: diag });
    let review = base_review(ws.project(), &added_base(), system)
        .expect("review")
        .expect("rows");
    let sniff: Vec<&ReviewRow> = review
        .rows
        .iter()
        .filter(|r| r.label == "Sniff diagnostic traffic")
        .collect();
    assert_eq!(
        sniff,
        vec![&row(
            PartKind::Node,
            "Sniff diagnostic traffic",
            ReviewKind::Blocked
        )]
    );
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
