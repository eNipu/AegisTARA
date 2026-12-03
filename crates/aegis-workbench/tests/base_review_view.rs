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
use aegis_client::templates::template_of;
use aegis_model::library::{ItemNode, LibraryItem, LibraryPack, MAX_LIBRARY_PACK_BYTES, PackMeta};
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
    Arc::new(changed_pack("1.2.0"))
}

fn changed_pack(version: &str) -> LibraryPack {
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
        pack_version: version.into(),
        license: demo.license().into(),
        sources: demo.sources().into(),
    };
    LibraryPack::new(meta, items).expect("valid pack")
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
fn checked_pack_load_refreshes_open_review_and_preserves_saved_project(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    let system = derive(&view, cx);
    let tab = open_item_definition(&view, cx, system);
    let saved = |w: &Workbench| {
        let project = w.workspace().project();
        let mut bytes = Vec::new();
        project.save(&mut bytes).unwrap();
        (bytes, template_of(project, system).unwrap())
    };
    let before = cx.read_entity(&view, |w, _| saved(w));
    assert!(cx.read_entity(&tab, |t, _| t.review().is_none()));

    let dir = std::env::temp_dir().join(format!("aegis-base-{system}"));
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("pack.json");
    let second = changed_pack("2.0.0");
    std::fs::write(&path, second.to_bytes()).unwrap();
    assert!(cx.update(|_, cx| view.update(cx, |w, cx| w.load_base_library(&path, cx))));
    redraw(cx);
    let strip = cx.read_entity(&tab, |t, _| t.review().cloned()).unwrap();
    assert!(strip.title.contains("2.0.0"));

    let reject = |cx: &mut VisualTestContext, expected| {
        assert!(!cx.update(|_, cx| view.update(cx, |w, cx| w.load_base_library(&path, cx))));
        cx.read_entity(&view, |w, _| {
            assert_eq!(w.note(), Some(expected));
            assert_eq!(w.library().pack_version(), second.pack_version());
            assert_eq!(w.library().hash(), second.hash());
            assert_eq!(saved(w), before);
        });
    };

    std::fs::write(&path, b"broken JSON").unwrap();
    reject(cx, "The Base pack is invalid.");
    std::fs::File::create(&path)
        .unwrap()
        .set_len(MAX_LIBRARY_PACK_BYTES as u64 + 1)
        .unwrap();
    reject(cx, "The Base pack exceeds the size limit.");

    let mut conflicting = second.items().to_vec();
    base_node(&mut conflicting, "obd-port").label = "Find the diagnostic port".into();
    let conflict = LibraryPack::new(
        PackMeta {
            id: second.id().into(),
            title: second.title().into(),
            pack_version: second.pack_version().into(),
            license: second.license().into(),
            sources: second.sources().into(),
        },
        conflicting,
    )
    .unwrap();
    std::fs::write(&path, conflict.to_bytes()).unwrap();
    reject(
        cx,
        "This Base pack ID and version already have different contents.",
    );
    redraw(cx);
    assert!(cx.read_entity(&tab, |t, _| t.review().is_some()));
    std::fs::remove_dir_all(dir).unwrap();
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
