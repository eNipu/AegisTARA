//! Base marks in the explorer and Reset to base in the inspector for a
//! system made from a template, with undo (job 212).
#![cfg(any(target_os = "macos", target_os = "windows"))]

use std::rc::Rc;
use std::sync::Arc;

use aegis_client::base::{BaseField, BaseMark, PartKind, base_links, missing_system_parts};
use aegis_client::commands::Edit;
use aegis_client::explorer::{ExplorerKey, Folder, Owner};
use aegis_client::i18n::{Catalog, Language};
use aegis_client::settings::Appearance;
use aegis_client::templates::template_of;
use aegis_client::view::Selection;
use aegis_model::{AssetId, ElementId, NodeId};
use aegis_workbench::app::{Workbench, apply_appearance, bind_all};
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

fn mark(view: &Entity<Workbench>, cx: &mut VisualTestContext, id: AssetId) -> Option<BaseMark> {
    cx.update(|_, cx| {
        view.read(cx)
            .explorer()
            .read(cx)
            .base_mark(Selection::Asset(id))
    })
}

fn asset_name(view: &Entity<Workbench>, cx: &mut VisualTestContext, id: AssetId) -> String {
    cx.update(|_, cx| {
        let p = view.read(cx).workspace().project();
        p.asset_idx(&id)
            .and_then(|i| p.asset(i))
            .expect("the asset is live")
            .name()
            .to_owned()
    })
}

/// Makes a system from the ECU template; returns it and its "ECU firmware".
fn derive(view: &Entity<Workbench>, cx: &mut VisualTestContext) -> (ElementId, AssetId) {
    let system = cx.update(|_, cx| {
        view.update(cx, |w, cx| {
            let item = w.library().item_by_id("ecu-template").expect("ECU").0;
            w.derive_system(item, cx)
        })
    });
    redraw(cx);
    let system = system.expect("a system");
    let asset = cx.update(|_, cx| {
        let w = view.read(cx);
        let explorer = w.explorer().read(cx);
        w.workspace()
            .project()
            .assets()
            .find(|(_, id, a)| {
                a.name() == "ECU firmware" && explorer.base_mark(Selection::Asset(*id)).is_some()
            })
            .map(|(_, id, _)| id)
    });
    (system, asset.expect("ECU firmware from the template"))
}

#[gpui::test]
fn base_folder_targets_an_existing_system_and_restores_missing_parts(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    let (explorer, pack, item) = cx.read_entity(&view, |w, _| {
        let pack = Arc::clone(w.library());
        let item = pack.item_by_id("ecu-template").unwrap().0;
        (w.explorer().clone(), pack, item)
    });
    let row_count = cx.read_entity(&explorer, |p, _| {
        assert!(p.base_entries().iter().any(|(index, _)| *index == item));
        assert!(
            p.base_entries()
                .iter()
                .all(|(index, _)| pack.items()[*index].system.is_some())
        );
        p.rows().len()
    });
    cx.update(|_, cx| explorer.update(cx, |p, cx| p.select_base_template(&pack, item, cx)));
    assert_eq!(
        cx.read_entity(&explorer, |p, _| p.base_selection()),
        Some(item)
    );
    assert_eq!(cx.read_entity(&explorer, |p, _| p.rows().len()), row_count);

    let system = ElementId::new_v7();
    cx.update(|_, cx| {
        view.update(cx, |w, cx| {
            assert!(w.apply_edit(
                &Edit::AddSystem {
                    id: system,
                    name: "Existing ECU".into()
                },
                cx
            ));
            assert!(!w.derive_into_system(item, system, cx));
            w.select(ExplorerKey::System(system), cx);
            assert!(w.derive_into_system(item, system, cx));
            let project = w.workspace().project();
            assert_eq!(project.element(system).unwrap().name(), "Existing ECU");
            let asset = base_links(project)
                .into_iter()
                .find(|link| {
                    link.system == system
                        && link.kind == PartKind::Asset
                        && link
                            .base
                            .get(&BaseField::Name)
                            .is_some_and(|name| name == "ECU control functions")
                })
                .unwrap();
            let Selection::Asset(id) = asset.target else {
                panic!("expected an asset link")
            };
            assert!(w.apply_edit(&Edit::RemoveAsset { asset: id }, cx));
            assert!(
                missing_system_parts(w.workspace().project(), system)
                    .iter()
                    .any(|part| part.id == asset.id)
            );
            assert!(w.readd_base_part(system, asset.id, cx));
            assert!(missing_system_parts(w.workspace().project(), system).is_empty());

            let assets = w.workspace().project().assets().count();
            w.set_read_only(Some("locked".into()), cx);
            assert!(!w.detach_base(system, cx));
            w.set_read_only(None, cx);
            assert!(w.detach_base(system, cx));
            assert_eq!(template_of(w.workspace().project(), system), None);
            assert_eq!(w.workspace().project().assets().count(), assets);
            assert!(w.derive_into_system(item, system, cx));
            assert!(w.workspace().project().assets().count() > assets);
            w.set_library(Arc::new((*pack).clone()), cx);
        });
        explorer.update(cx, |p, cx| p.select_base_template(&pack, item, cx));
    });
    redraw(cx);
    assert_eq!(cx.read_entity(&explorer, |p, _| p.base_selection()), None);
}

#[gpui::test]
fn a_renamed_part_shows_overridden_and_resets_to_base_with_undo(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    let (system, id) = derive(&view, cx);
    assert_eq!(mark(&view, cx, id), Some(BaseMark::Inherited));

    let edit = Edit::RenameAsset {
        asset: id,
        name: "Main firmware".to_owned(),
    };
    assert!(cx.update(|_, cx| view.update(cx, |w, cx| w.apply_edit(&edit, cx))));
    redraw(cx);
    assert_eq!(mark(&view, cx, id), Some(BaseMark::Overridden));

    let key = ExplorerKey::Element(Owner::System(system), Folder::Assets, Selection::Asset(id));
    cx.update(|_, cx| view.update(cx, |w, cx| w.select(key, cx)));
    redraw(cx);
    let inspector = cx.update(|_, cx| view.read(cx).inspector().clone());
    let fields: Option<Vec<BaseField>> = cx.read_entity(&inspector, |i, _| {
        i.base()
            .map(|b| b.overrides.iter().map(|o| o.field).collect())
    });
    assert_eq!(fields, Some(vec![BaseField::Name]));

    let reset = cx.update(|_, cx| inspector.update(cx, |i, cx| i.reset_to_base(0, cx)));
    redraw(cx);
    assert!(reset);
    assert_eq!(mark(&view, cx, id), Some(BaseMark::Inherited));
    assert_eq!(asset_name(&view, cx, id), "ECU firmware");
    let left = cx.read_entity(&inspector, |i, _| i.base().map(|b| b.overrides.len()));
    assert_eq!(left, Some(0));

    undo(&view, cx);
    assert_eq!(mark(&view, cx, id), Some(BaseMark::Overridden));
    assert_eq!(asset_name(&view, cx, id), "Main firmware");
}

#[gpui::test]
fn structural_resets_refresh_the_tree_inspector_and_undo(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    let (system, _) = derive(&view, cx);
    let (tree, root, branch, link) = cx.update(|_, cx| {
        let w = view.read(cx);
        let links = base_links(w.workspace().project());
        let target = |part| {
            let l = links
                .iter()
                .find(|l| l.system == system && l.kind == PartKind::Node && l.part == part)
                .expect("base node link");
            let Selection::TreeNode(tree, node) = l.target else {
                panic!("tree node")
            };
            (tree, node, l.id)
        };
        let (tree, root, _) = target("take-control");
        let (_, branch, link) = target("diag");
        (tree, root, branch, link)
    });
    let local = NodeId::new_v7();
    cx.update(|window, cx| {
        view.update(cx, |w, cx| {
            assert!(w.apply_edit(&Edit::RemoveTreeNode { tree, node: branch }, cx));
            assert!(w.apply_edit(
                &Edit::AddTreeChild {
                    tree,
                    parent: root,
                    id: local,
                    gate: None,
                    label: "Local step".into(),
                },
                cx
            ));
            w.open_target(Selection::Tree(tree), window, cx);
        })
    });
    redraw(cx);
    let inspector = cx.update(|_, cx| view.read(cx).inspector().clone());
    assert!(cx.read_entity(&inspector, |i, _| {
        i.base().unwrap().removed_links.contains(&link)
    }));
    cx.update(|_, cx| inspector.update(cx, |i, cx| i.readd_base_part(link, cx)));
    redraw(cx);
    assert!(cx.read_entity(&inspector, |i, _| i.base().unwrap().removed.is_empty()));
    cx.update(|_, cx| inspector.update(cx, |i, cx| i.reset_own_tree_step(tree, local, cx)));
    redraw(cx);
    assert_eq!(cx.read_entity(&inspector, |i, _| i.base().unwrap().own), 0);
    cx.update(|_, cx| {
        let project = view.read(cx).workspace().project();
        let tree = project
            .attack_tree(project.attack_tree_idx(&tree).unwrap())
            .unwrap();
        assert!(tree.idx_of(&branch).is_none());
        assert!(tree.idx_of(&local).is_none());
    });
    undo(&view, cx);
    assert_eq!(cx.read_entity(&inspector, |i, _| i.base().unwrap().own), 1);
    undo(&view, cx);
    assert!(cx.read_entity(&inspector, |i, _| {
        i.base().unwrap().removed_links.contains(&link)
    }));
}
