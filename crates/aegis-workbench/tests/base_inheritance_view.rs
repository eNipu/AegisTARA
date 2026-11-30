//! Base marks in the explorer and Reset to base in the inspector for a
//! system made from a template, with undo (job 212).
#![cfg(any(target_os = "macos", target_os = "windows"))]

use std::rc::Rc;

use aegis_client::base::{BaseField, BaseMark};
use aegis_client::commands::Edit;
use aegis_client::explorer::{ExplorerKey, Folder, Owner};
use aegis_client::i18n::{Catalog, Language};
use aegis_client::settings::Appearance;
use aegis_client::view::Selection;
use aegis_model::{AssetId, ElementId};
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
