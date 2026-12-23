//! The Base changed review against a newer template version (212e).

use std::sync::Arc;

use aegis_client::base::{
    BaseField, BaseMark, BaseReview, PartKind, ReviewKind, ReviewRow, base_info, base_links,
    base_marks, base_review,
};
use aegis_client::commands::{Edit, EditError};
use aegis_client::templates::TEMPLATE_VERSION_KEY;
use aegis_client::view::Selection;
use aegis_client::workspace::{Origin, Workspace};
use aegis_model::library::{ItemNode, LibraryItem, LibraryPack, PackMeta};
use aegis_model::{AttrValue, ElementId, Methodology, NodeId, Project, PropertySet, TreeId};

fn methodology() -> Arc<Methodology> {
    Arc::new(Methodology::iso21434_r155().expect("builtin"))
}

fn workspace() -> Workspace {
    Workspace::empty(methodology())
}

fn pack() -> Arc<LibraryPack> {
    Arc::new(LibraryPack::builtin_demo())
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

/// The node of `ecu-base` with this key.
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

/// The 1.2.0 base of `rows_for_each_case`.
fn changed_base() -> Arc<LibraryPack> {
    newer(|items| {
        base_node(items, "obd-port").label = "Reach the OBD connector".into();
        base_node(items, "diag-auth").label = "Bypass diagnostic security access".into();
        base_node(items, "take-control")
            .children
            .retain(|c| c.key.as_deref() != Some("jtag"));
        base_node(items, "can-inject").label = "Inject CAN frames".into();
        let system = item_mut(items, "ecu-template")
            .system
            .as_mut()
            .expect("template");
        let asset = system
            .assets
            .iter_mut()
            .find(|a| a.name == "ECU firmware")
            .expect("asset");
        asset.properties.push("confidentiality".into());
    })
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

fn rename(ws: &mut Workspace, from: &str, to: &str) {
    let (tree, node) = node(ws.project(), from);
    run(
        ws,
        &Edit::RenameTreeNode {
            tree,
            node,
            label: to.into(),
        },
    );
}

fn link_of(p: &Project, sel: Selection) -> ElementId {
    base_links(p)
        .into_iter()
        .find(|l| l.target == sel)
        .expect("link")
        .id
}

fn sel_asset(p: &Project, name: &str) -> Selection {
    let (_, id, _) = p
        .assets()
        .find(|(_, _, a)| a.name() == name)
        .expect("asset");
    Selection::Asset(id)
}

fn sel_node(p: &Project, label: &str) -> Selection {
    let (tree, node) = node(p, label);
    Selection::TreeNode(tree, node)
}

fn mark(p: &Project, sel: Selection) -> Option<BaseMark> {
    base_marks(p).get(&sel).copied()
}

/// Property keys as the methodology orders and spells them.
fn props(m: &Methodology, keys: &[&str]) -> String {
    let set: PropertySet = keys
        .iter()
        .map(|k| m.property(k).expect("property"))
        .collect();
    let keys: Vec<&str> = set.iter().filter_map(|p| m.property_key(p)).collect();
    keys.join(",")
}

/// A derived system with the local edits of `rows_for_each_case`.
fn edited() -> (Workspace, ElementId) {
    let mut ws = workspace();
    let system = derive(&mut ws);
    rename(
        &mut ws,
        "Bypass diagnostic authentication",
        "Bypass the UDS seed-key check",
    );
    rename(&mut ws, "Inject frames on the CAN bus", "Inject CAN frames");
    (ws, system)
}

fn apply(ws: &mut Workspace, pack: &Arc<LibraryPack>, system: ElementId, take: bool) {
    let review = base_review(ws.project(), pack, system)
        .expect("review")
        .expect("rows");
    let take_base = review
        .rows
        .iter()
        .map(|r| r.review == ReviewKind::Conflict && take)
        .collect();
    run(
        ws,
        &Edit::ApplyBaseReview {
            pack: pack.clone(),
            system,
            take_base,
            language: aegis_client::i18n::Language::En,
        },
    );
}

#[test]
fn nothing_to_review() {
    let mut ws = workspace();
    let system = derive(&mut ws);
    assert_eq!(base_review(ws.project(), &pack(), system), Ok(None));

    let by_hand = ElementId::new_v7();
    run(
        &mut ws,
        &Edit::AddSystem {
            id: by_hand,
            name: "Body".into(),
        },
    );
    let newer = newer(|_| {});
    assert_eq!(base_review(ws.project(), &newer, by_hand), Ok(None));

    let demo = LibraryPack::builtin_demo();
    let meta = PackMeta {
        id: "other-pack".into(),
        title: demo.title().into(),
        pack_version: "1.2.0".into(),
        license: demo.license().into(),
        sources: demo.sources().into(),
    };
    let other = LibraryPack::new(meta, demo.items().to_vec()).expect("valid");
    assert_eq!(base_review(ws.project(), &other, system), Ok(None));
}

#[test]
fn rows_for_each_case() {
    let (ws, system) = edited();
    let p = ws.project();
    let m = p.methodology();
    let review = base_review(p, &changed_base(), system)
        .expect("review")
        .expect("rows");
    let asset = sel_asset(p, "ECU firmware");
    let obd = sel_node(p, "Reach the OBD port");
    let diag = sel_node(p, "Bypass the UDS seed-key check");
    let jtag = sel_node(p, "Read and modify firmware via JTAG");
    let old_props = props(m, &["integrity", "authenticity"]);
    let new_props = props(m, &["integrity", "authenticity", "confidentiality"]);
    let expected = BaseReview {
        system,
        template: "ECU".into(),
        from: "1.1.0".into(),
        to: "1.2.0".into(),
        rows: vec![
            ReviewRow {
                link: Some(link_of(p, asset)),
                kind: PartKind::Asset,
                label: "ECU firmware".into(),
                field: Some(BaseField::Properties),
                old_base: Some(old_props.clone()),
                new_base: Some(new_props),
                local: Some(old_props),
                review: ReviewKind::Update,
            },
            ReviewRow {
                link: Some(link_of(p, obd)),
                kind: PartKind::Node,
                label: "Reach the OBD port".into(),
                field: Some(BaseField::Name),
                old_base: Some("Reach the OBD port".into()),
                new_base: Some("Reach the OBD connector".into()),
                local: Some("Reach the OBD port".into()),
                review: ReviewKind::Update,
            },
            ReviewRow {
                link: Some(link_of(p, diag)),
                kind: PartKind::Node,
                label: "Bypass the UDS seed-key check".into(),
                field: Some(BaseField::Name),
                old_base: Some("Bypass diagnostic authentication".into()),
                new_base: Some("Bypass diagnostic security access".into()),
                local: Some("Bypass the UDS seed-key check".into()),
                review: ReviewKind::Conflict,
            },
            ReviewRow {
                link: Some(link_of(p, jtag)),
                kind: PartKind::Node,
                label: "Read and modify firmware via JTAG".into(),
                field: None,
                old_base: None,
                new_base: None,
                local: None,
                review: ReviewKind::Removed,
            },
        ],
    };
    assert_eq!(review, expected);
}

#[test]
fn apply_keeps_and_takes() {
    let (mut ws, system) = edited();
    let pack = changed_base();
    let before = saved(&ws);
    apply(&mut ws, &pack, system, false);
    let p = ws.project();
    let m = p.methodology();

    let obd = sel_node(p, "Reach the OBD connector");
    assert_eq!(mark(p, obd), Some(BaseMark::Inherited));
    let asset = sel_asset(p, "ECU firmware");
    let (_, _, a) = p
        .assets()
        .find(|(_, _, a)| a.name() == "ECU firmware")
        .expect("asset");
    let keys: Vec<&str> = a
        .properties()
        .iter()
        .filter_map(|q| m.property_key(q))
        .collect();
    assert_eq!(
        keys.join(","),
        props(m, &["integrity", "authenticity", "confidentiality"])
    );
    assert_eq!(mark(p, asset), Some(BaseMark::Inherited));
    let diag = sel_node(p, "Bypass the UDS seed-key check");
    assert_eq!(mark(p, diag), Some(BaseMark::Overridden));
    let can = sel_node(p, "Inject CAN frames");
    assert_eq!(mark(p, can), Some(BaseMark::Inherited));
    let jtag = sel_node(p, "Read and modify firmware via JTAG");
    assert_eq!(mark(p, jtag), None);
    let Selection::TreeNode(tree, _) = jtag else {
        panic!("a node");
    };
    assert_eq!(mark(p, Selection::Tree(tree)), Some(BaseMark::Overridden));
    let info = base_info(p, Selection::Tree(tree)).expect("info");
    assert_eq!(info.own, 1);
    assert_eq!(
        p.element(system)
            .and_then(|e| e.attribute(TEMPLATE_VERSION_KEY))
            .cloned(),
        Some(AttrValue::Text("1.2.0".into()))
    );
    assert_eq!(base_review(p, &pack, system), Ok(None));

    ws.undo().expect("undo");
    assert_eq!(saved(&ws), before);
}

#[test]
fn apply_take_base_on_conflict() {
    let (mut ws, system) = edited();
    let pack = changed_base();
    apply(&mut ws, &pack, system, true);
    let p = ws.project();
    let diag = sel_node(p, "Bypass diagnostic security access");
    assert_eq!(mark(p, diag), Some(BaseMark::Inherited));
    assert!(p.attack_trees().all(|(_, _, t)| {
        t.iter()
            .all(|(_, _, n)| n.label() != "Bypass the UDS seed-key check")
    }));
}

#[test]
fn wrong_choice_count_is_refused() {
    let (ws, system) = edited();
    let edit = Edit::ApplyBaseReview {
        pack: changed_base(),
        system,
        take_base: Vec::new(),
        language: aegis_client::i18n::Language::En,
    };
    assert!(matches!(
        edit.to_ops(ws.project(), "mira", 1),
        Err(EditError::Library(ref e)) if e.to_string() == "the review changed; open it again"
    ));
}

#[test]
fn apply_round_trip() {
    let (mut ws, system) = edited();
    apply(&mut ws, &changed_base(), system, false);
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
