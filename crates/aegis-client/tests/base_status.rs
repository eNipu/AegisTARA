//! Inherited and overridden marks and Reset to base (212c).

use std::sync::Arc;

use aegis_client::base::{
    BaseField, BaseMark, FieldOverride, base_info, base_links, base_marks, local_value,
};
use aegis_client::commands::{Edit, EditError};
use aegis_client::view::Selection;
use aegis_client::workspace::{Origin, Workspace};
use aegis_model::library::LibraryPack;
use aegis_model::{AssetId, ElementId, GateKind, Methodology, NodeId, Project, TreeId};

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

fn node(p: &Project, label: &str) -> (TreeId, NodeId) {
    p.attack_trees()
        .find_map(|(_, tree, t)| {
            t.iter()
                .find(|(_, _, n)| n.label() == label)
                .map(|(_, node, _)| (tree, node))
        })
        .expect("node")
}

fn mark(p: &Project, sel: Selection) -> Option<BaseMark> {
    base_marks(p).get(&sel).copied()
}

fn link_of(p: &Project, sel: Selection) -> ElementId {
    base_links(p)
        .into_iter()
        .find(|l| l.target == sel)
        .expect("link")
        .id
}

fn sel_component(p: &Project) -> Selection {
    let (_, id, _) = p
        .components()
        .find(|(_, _, c)| c.name() == "ECU")
        .expect("component");
    Selection::Component(id)
}

fn sel_interface(p: &Project, name: &str) -> Selection {
    let (_, id, _) = p
        .interfaces()
        .find(|(_, _, i)| i.name() == name)
        .expect("interface");
    Selection::Interface(id)
}

fn sel_asset(p: &Project, name: &str) -> Selection {
    let (_, id, _) = p
        .assets()
        .find(|(_, _, a)| a.name() == name)
        .expect("asset");
    Selection::Asset(id)
}

fn sel_threat(p: &Project) -> Selection {
    let (_, id, _) = p.threat_scenarios().next().expect("threat");
    Selection::Threat(id)
}

fn sel_node(p: &Project, label: &str) -> Selection {
    let (tree, node) = node(p, label);
    Selection::TreeNode(tree, node)
}

#[test]
fn fresh_derivation_is_all_inherited() {
    let mut ws = workspace();
    derive(&mut ws);
    let p = ws.project();
    let marks = base_marks(p);
    assert_eq!(marks.len(), 20);
    assert!(marks.values().all(|m| *m == BaseMark::Inherited));
    let count = |f: fn(&Selection) -> bool| marks.keys().filter(|s| f(s)).count();
    assert_eq!(count(|s| matches!(s, Selection::Component(_))), 1);
    assert_eq!(count(|s| matches!(s, Selection::Interface(_))), 5);
    assert_eq!(count(|s| matches!(s, Selection::Asset(_))), 2);
    assert_eq!(count(|s| matches!(s, Selection::Threat(_))), 1);
    assert_eq!(count(|s| matches!(s, Selection::Tree(_))), 1);
    assert_eq!(count(|s| matches!(s, Selection::TreeNode(..))), 10);

    let asset = AssetId::new_v7();
    run(
        &mut ws,
        &Edit::AddAsset {
            id: asset,
            name: "Calibration data".into(),
            properties: vec![1],
        },
    );
    let p = ws.project();
    assert_eq!(mark(p, Selection::Asset(asset)), None);
    assert_eq!(base_info(p, Selection::Asset(asset)), None);
    assert_eq!(base_marks(p).len(), 20);
}

#[test]
fn renamed_step_overrides_it_and_its_tree() {
    let mut ws = workspace();
    derive(&mut ws);
    let (tree, obd) = node(ws.project(), "Reach the OBD port");
    run(
        &mut ws,
        &Edit::RenameTreeNode {
            tree,
            node: obd,
            label: "Reach the diagnostic connector".into(),
        },
    );
    let p = ws.project();
    let marks = base_marks(p);
    let sel = Selection::TreeNode(tree, obd);
    assert_eq!(marks.get(&sel), Some(&BaseMark::Overridden));
    assert_eq!(
        marks.get(&Selection::Tree(tree)),
        Some(&BaseMark::Overridden)
    );
    let others: Vec<&BaseMark> = marks
        .iter()
        .filter(|(s, _)| matches!(s, Selection::TreeNode(..)) && **s != sel)
        .map(|(_, m)| m)
        .collect();
    assert_eq!(others.len(), 9);
    assert!(others.iter().all(|m| **m == BaseMark::Inherited));

    let expected = vec![FieldOverride {
        link: link_of(p, sel),
        field: BaseField::Name,
        base: Some("Reach the OBD port".into()),
        local: Some("Reach the diagnostic connector".into()),
    }];
    let info = base_info(p, sel).expect("info");
    assert_eq!(info.mark, BaseMark::Overridden);
    assert_eq!(info.overrides, expected);
    assert_eq!(info.template, "aegis-demo/ecu-template");
    assert_eq!(info.version, "1.1.0");
    let info = base_info(p, Selection::Tree(tree)).expect("tree info");
    assert_eq!(info.mark, BaseMark::Overridden);
    assert_eq!(info.overrides, expected);
    assert!(info.removed.is_empty());
    assert_eq!(info.own, 0);
}

#[test]
fn removed_and_own_nodes_override_the_tree() {
    let mut ws = workspace();
    derive(&mut ws);
    let (tree, bluetooth) = node(ws.project(), "Exploit the Bluetooth stack");
    let (_, root) = node(ws.project(), "Take control of the ECU");
    assert_eq!(
        base_info(ws.project(), Selection::Tree(tree))
            .expect("info")
            .mark,
        BaseMark::Inherited
    );
    run(
        &mut ws,
        &Edit::RemoveTreeNode {
            tree,
            node: bluetooth,
        },
    );
    let p = ws.project();
    let info = base_info(p, Selection::Tree(tree)).expect("info");
    assert_eq!(info.removed, vec!["Exploit the Bluetooth stack".to_owned()]);
    assert_eq!(info.own, 0);
    assert!(info.overrides.is_empty());
    assert_eq!(info.mark, BaseMark::Overridden);
    assert_eq!(mark(p, Selection::Tree(tree)), Some(BaseMark::Overridden));
    assert_eq!(mark(p, Selection::TreeNode(tree, bluetooth)), None);

    ws.undo().expect("undo");
    run(
        &mut ws,
        &Edit::AddTreeChild {
            tree,
            parent: root,
            id: NodeId::new_v7(),
            gate: None,
            label: "Spoof the gateway".into(),
        },
    );
    let p = ws.project();
    let info = base_info(p, Selection::Tree(tree)).expect("info");
    assert_eq!(info.own, 1);
    assert!(info.removed.is_empty());
    assert_eq!(info.mark, BaseMark::Overridden);
    assert_eq!(mark(p, Selection::Tree(tree)), Some(BaseMark::Overridden));
}

/// Changes `field` of `sel` with `change`, resets it, undoes the reset,
/// then undoes the change.
fn reset_case(ws: &mut Workspace, sel: Selection, field: BaseField, change: &Edit, base: &str) {
    assert_eq!(
        mark(ws.project(), sel),
        Some(BaseMark::Inherited),
        "{field:?}"
    );
    run(ws, change);
    assert_eq!(
        mark(ws.project(), sel),
        Some(BaseMark::Overridden),
        "{field:?}"
    );
    let link = link_of(ws.project(), sel);
    run(ws, &Edit::ResetToBase { link, field });
    let p = ws.project();
    assert_eq!(mark(p, sel), Some(BaseMark::Inherited), "{field:?}");
    let l = base_links(p)
        .into_iter()
        .find(|l| l.id == link)
        .expect("link");
    let base = (!base.is_empty()).then(|| base.to_owned());
    assert_eq!(local_value(p, &l, field), Some(base), "{field:?}");
    ws.undo().expect("undo");
    assert_eq!(
        mark(ws.project(), sel),
        Some(BaseMark::Overridden),
        "{field:?}"
    );
    // Undo the change too, so the next case starts from the base.
    ws.undo().expect("undo change");
    assert_eq!(
        mark(ws.project(), sel),
        Some(BaseMark::Inherited),
        "{field:?}"
    );
}

fn position<T>(mut it: impl Iterator<Item = T>, f: impl Fn(T) -> bool) -> usize {
    it.position(f).expect("position")
}

#[test]
fn reset_each_field() {
    let mut ws = workspace();
    derive(&mut ws);
    let m = methodology();
    let p = ws.project();
    let component = sel_component(p);
    let diag = sel_interface(p, "Diagnostic port");
    let can = sel_interface(p, "CAN bus");
    let control = sel_asset(p, "ECU control functions");
    let firmware = sel_asset(p, "ECU firmware");
    let threat = sel_threat(p);
    let obd = sel_node(p, "Reach the OBD port");
    let jtag = sel_node(p, "Read and modify firmware via JTAG");
    let via_diag = sel_node(p, "Via the diagnostic port");
    let auth = sel_node(p, "Bypass diagnostic authentication");
    let Selection::Component(c) = component else {
        unreachable!()
    };
    reset_case(
        &mut ws,
        component,
        BaseField::Name,
        &Edit::RenameComponent {
            component: c,
            name: "Gateway ECU".into(),
        },
        "ECU",
    );
    let Selection::Interface(i) = diag else {
        unreachable!()
    };
    reset_case(
        &mut ws,
        diag,
        BaseField::Name,
        &Edit::RenameInterface {
            interface: i,
            name: "OBD connector".into(),
        },
        "Diagnostic port",
    );
    let Selection::Interface(i) = can else {
        unreachable!()
    };
    let cellular = position(m.interface_kinds(), |k| {
        m.interface_kind_key(k) == Some("cellular")
    });
    reset_case(
        &mut ws,
        can,
        BaseField::Kind,
        &Edit::SetInterfaceKind {
            interface: i,
            kind: cellular,
        },
        "can",
    );
    let Selection::Asset(a) = firmware else {
        unreachable!()
    };
    reset_case(
        &mut ws,
        firmware,
        BaseField::Name,
        &Edit::RenameAsset {
            asset: a,
            name: "Gateway firmware".into(),
        },
        "ECU firmware",
    );
    let Selection::Asset(a) = control else {
        unreachable!()
    };
    let integrity = position(m.properties(), |q| m.property_key(q) == Some("integrity"));
    reset_case(
        &mut ws,
        control,
        BaseField::Properties,
        &Edit::SetAssetProperties {
            asset: a,
            properties: vec![integrity],
        },
        "integrity,availability",
    );
    let Selection::Threat(t) = threat else {
        unreachable!()
    };
    reset_case(
        &mut ws,
        threat,
        BaseField::Name,
        &Edit::RenameThreat {
            threat: t,
            name: "Take over the gateway".into(),
        },
        "Take control of the ECU",
    );
    let spoofing = position(m.threat_categories(), |k| {
        m.threat_category_key(k) == Some("spoofing")
    });
    reset_case(
        &mut ws,
        threat,
        BaseField::Category,
        &Edit::SetThreatCategory {
            threat: t,
            category: spoofing,
        },
        "tampering",
    );
    let Selection::TreeNode(tree, n) = auth else {
        unreachable!()
    };
    reset_case(
        &mut ws,
        auth,
        BaseField::Name,
        &Edit::RenameTreeNode {
            tree,
            node: n,
            label: "Skip the seed-key check".into(),
        },
        "Bypass diagnostic authentication",
    );
    let Selection::TreeNode(tree, n) = via_diag else {
        unreachable!()
    };
    reset_case(
        &mut ws,
        via_diag,
        BaseField::Gate,
        &Edit::SetTreeNodeGate {
            tree,
            node: n,
            gate: GateKind::Or,
        },
        "and",
    );
    let Selection::TreeNode(tree, n) = jtag else {
        unreachable!()
    };
    reset_case(
        &mut ws,
        jtag,
        BaseField::AttackType,
        &Edit::SetStepAttackType {
            tree,
            node: n,
            attack_type: Some(0),
        },
        "",
    );
    // The untouched step stays inherited.
    assert_eq!(mark(ws.project(), obd), Some(BaseMark::Inherited));
}

#[test]
fn gate_with_steps_cannot_reset_to_step() {
    let mut ws = workspace();
    derive(&mut ws);
    let (tree, can) = node(ws.project(), "Inject frames on the CAN bus");
    run(
        &mut ws,
        &Edit::AddTreeChild {
            tree,
            parent: can,
            id: NodeId::new_v7(),
            gate: None,
            label: "Send forged frames".into(),
        },
    );
    let p = ws.project();
    let sel = Selection::TreeNode(tree, can);
    let l = base_links(p)
        .into_iter()
        .find(|l| l.target == sel)
        .expect("link");
    assert!(matches!(local_value(p, &l, BaseField::Gate), Some(Some(_))));
    assert_eq!(mark(p, sel), Some(BaseMark::Overridden));
    let err = Edit::ResetToBase {
        link: l.id,
        field: BaseField::Gate,
    }
    .to_ops(p, "mira", 2)
    .expect_err("refused");
    assert_eq!(
        err,
        EditError::Library("a gate with steps below it cannot become a step".into())
    );
}

#[test]
fn reset_on_a_gone_target_is_missing() {
    let mut ws = workspace();
    derive(&mut ws);
    let (tree, node) = node(ws.project(), "Exploit the Bluetooth stack");
    let link = link_of(ws.project(), Selection::TreeNode(tree, node));
    run(&mut ws, &Edit::RemoveTreeNode { tree, node });
    let err = Edit::ResetToBase {
        link,
        field: BaseField::Name,
    }
    .to_ops(ws.project(), "mira", 2)
    .expect_err("refused");
    assert_eq!(err, EditError::Missing);
}
