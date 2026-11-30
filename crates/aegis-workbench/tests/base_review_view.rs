//! The Base changed strip on a system's Item definition tab: rows, choices,
//! apply in one undo step (job 212).
#![cfg(any(target_os = "macos", target_os = "windows"))]

use std::rc::Rc;
use std::sync::Arc;

use aegis_client::base::ReviewKind;
use aegis_client::commands::Edit;
use aegis_client::explorer::{ExplorerKey, Folder, Owner};
use aegis_client::i18n::{Catalog, Language};
use aegis_client::settings::Appearance;
use aegis_model::library::{ItemNode, LibraryItem, LibraryPack, PackMeta};
use aegis_model::{ElementId, NodeId, TreeId};
use aegis_workbench::app::{ItemTab, Workbench, apply_appearance, bind_all};
use gpui::{AppContext as _, Entity, TestAppContext, VisualTestContext};

fn redraw(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
}

fn open(cx: &mut TestAppContext) -> (Entity<Workbench>, &mut VisualTestContext) {
    cx.update(|cx| {
        gpui_component::init(cx);
        bind_all(cx);
    });
    let catalog = Rc::new(Catalog::load(Language::En));
    let (view, cx) = cx.add_window_view(|window, cx| {
        apply_appearance(Appearance::Light, window, cx);
        Workbench::new(catalog, Appearance::Light, None, window, cx)
    });
    redraw(cx);
    (view, cx)
}

fn undo(view: &Entity<Workbench>, cx: &mut VisualTestContext) {
    cx.update(|window, cx| view.update(cx, |w, cx| w.run("undo", window, cx)));
    redraw(cx);
}

fn derive(view: &Entity<Workbench>, cx: &mut VisualTestContext) -> ElementId {
    let system = cx.update(|_, cx| {
        view.update(cx, |w, cx| {
            let item = w.library().item_by_id("ecu-template").expect("ECU").0;
            w.derive_system(item, cx)
        })
    });
    redraw(cx);
    system.expect("a system")
}

fn open_item_definition(
    view: &Entity<Workbench>,
    cx: &mut VisualTestContext,
    system: ElementId,
) -> Entity<ItemTab> {
    let key = ExplorerKey::Folder(Owner::System(system), Folder::ItemDefinition);
    cx.update(|window, cx| view.update(cx, |w, cx| w.open(key, window, cx)));
    redraw(cx);
    cx.read_entity(view, |w, _| w.item_tab(key).cloned())
        .expect("item tab")
}

fn base_node<'a>(items: &'a mut [LibraryItem], key: &str) -> &'a mut ItemNode {
    let item = items.iter_mut().find(|i| i.id == "ecu-base").expect("item");
    let mut stack = vec![&mut item.tree];
    while let Some(n) = stack.pop() {
        if n.key.as_deref() == Some(key) {
            return n;
        }
        stack.extend(n.children.iter_mut());
    }
    panic!("no node {key}");
}

/// The demo pack as 1.2.0 with two renamed steps and one new step.
fn newer() -> Arc<LibraryPack> {
    let demo = LibraryPack::builtin_demo();
    let mut items = demo.items().to_vec();
    base_node(&mut items, "obd-port").label = "Reach the OBD connector".into();
    base_node(&mut items, "diag-auth").label = "Bypass diagnostic security access".into();
    base_node(&mut items, "diag").children.insert(
        1,
        ItemNode {
            label: "Sniff diagnostic traffic".into(),
            gate: None,
            feasibility: None,
            attack_type: None,
            children: Vec::new(),
            needs: Vec::new(),
            key: Some("obd-sniff".into()),
        },
    );
    let meta = PackMeta {
        id: "aegis-demo".into(),
        title: demo.title().into(),
        pack_version: "1.2.0".into(),
        license: demo.license().into(),
        sources: demo.sources().into(),
    };
    Arc::new(LibraryPack::new(meta, items).expect("valid pack"))
}

/// The tree node labelled `label` in the project, if any.
fn node(
    view: &Entity<Workbench>,
    cx: &mut VisualTestContext,
    label: &str,
) -> Option<(TreeId, NodeId)> {
    cx.update(|_, cx| {
        view.read(cx)
            .workspace()
            .project()
            .attack_trees()
            .find_map(|(_, tree, t)| {
                t.iter()
                    .find(|(_, _, n)| n.label() == label)
                    .map(|(_, node, _)| (tree, node))
            })
    })
}

/// A derived system with `diag-auth` renamed here, then the newer library.
fn edited(view: &Entity<Workbench>, cx: &mut VisualTestContext) -> Entity<ItemTab> {
    let system = derive(view, cx);
    let (tree, node) = node(view, cx, "Bypass diagnostic authentication").expect("diag-auth");
    let edit = Edit::RenameTreeNode {
        tree,
        node,
        label: "Bypass the UDS seed-key check".into(),
    };
    assert!(cx.update(|_, cx| view.update(cx, |w, cx| w.apply_edit(&edit, cx))));
    redraw(cx);
    let tab = open_item_definition(view, cx, system);
    cx.update(|_, cx| view.update(cx, |w, cx| w.set_library(newer(), cx)));
    redraw(cx);
    tab
}

fn kinds(tab: &Entity<ItemTab>, cx: &mut VisualTestContext) -> Option<Vec<ReviewKind>> {
    cx.read_entity(tab, |t, _| {
        t.review().map(|s| s.rows.iter().map(|r| r.kind).collect())
    })
}

#[gpui::test]
fn no_strip_without_a_newer_version(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    let system = derive(&view, cx);
    let tab = open_item_definition(&view, cx, system);
    assert_eq!(cx.read_entity(&tab, |t, _| t.review().cloned()), None);
}

#[gpui::test]
fn strip_lists_rows_and_applies(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    let tab = edited(&view, cx);
    assert_eq!(
        kinds(&tab, cx),
        Some(vec![
            ReviewKind::Update,
            ReviewKind::Conflict,
            ReviewKind::Added
        ])
    );
    let strip = cx
        .read_entity(&tab, |t, _| t.review().cloned())
        .expect("a strip");
    assert_eq!(strip.choices, [false, false, true]);
    assert!(strip.title.contains("1.2.0"), "{}", strip.title);
    assert!(strip.rows[0].pick.is_none());
    assert!(strip.rows[1].pick.is_some());
    assert!(strip.rows[2].pick.is_some());

    // Rows without chips keep their choice.
    cx.update(|_, cx| tab.update(cx, |t, cx| t.choose(0, true, cx)));
    cx.update(|_, cx| tab.update(cx, |t, cx| t.choose(1, true, cx)));
    let choices = cx.read_entity(&tab, |t, _| t.review().map(|s| s.choices.clone()));
    assert_eq!(choices, Some(vec![false, true, true]));

    let ok = cx.update(|_, cx| tab.update(cx, |t, cx| t.apply_review(cx)));
    redraw(cx);
    assert!(ok);
    assert_eq!(cx.read_entity(&tab, |t, _| t.review().cloned()), None);
    assert!(node(&view, cx, "Reach the OBD connector").is_some());
    assert!(node(&view, cx, "Bypass diagnostic security access").is_some());
    assert!(node(&view, cx, "Bypass the UDS seed-key check").is_none());
    assert!(node(&view, cx, "Sniff diagnostic traffic").is_some());

    undo(&view, cx);
    assert_eq!(kinds(&tab, cx).map(|k| k.len()), Some(3));
    assert!(node(&view, cx, "Sniff diagnostic traffic").is_none());
    assert!(node(&view, cx, "Bypass the UDS seed-key check").is_some());
}

#[gpui::test]
fn read_only_project_refuses_apply(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    let tab = edited(&view, cx);
    cx.update(|_, cx| view.update(cx, |w, cx| w.set_read_only(Some("locked".into()), cx)));
    redraw(cx);
    let ok = cx.update(|_, cx| tab.update(cx, |t, cx| t.apply_review(cx)));
    redraw(cx);
    assert!(!ok);
    assert_eq!(kinds(&tab, cx).map(|k| k.len()), Some(3));
    assert!(node(&view, cx, "Sniff diagnostic traffic").is_none());
    assert!(node(&view, cx, "Bypass the UDS seed-key check").is_some());
}
