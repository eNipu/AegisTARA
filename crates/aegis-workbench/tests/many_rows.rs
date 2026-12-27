//! Tables and the Explorer draw only the rows in view, and follow the
//! chosen row.
#![cfg(any(target_os = "macos", target_os = "windows"))]

use std::ops::Range;
use std::rc::Rc;

use aegis_client::commands::Edit;
use aegis_client::demo::demo_workspace;
use aegis_client::explorer::{ExplorerKey, Folder, Owner};
use aegis_client::grid::GridSelection;
use aegis_client::i18n::{Catalog, Language};
use aegis_client::settings::Appearance;
use aegis_client::view::Selection;
use aegis_model::AssetId;
use aegis_workbench::app::{Workbench, apply_appearance, bind_all};
use gpui::{
    AppContext as _, Entity, Pixels, ScrollDelta, ScrollEvent, TestAppContext, VisualTestContext,
    point, px, size,
};

const ASSETS: ExplorerKey = ExplorerKey::Folder(Owner::Project, Folder::Assets);
const MANY: usize = 300;

/// The demo with many more assets, on the assets page.
fn many_assets(cx: &mut TestAppContext) -> (Entity<Workbench>, &mut VisualTestContext) {
    cx.update(|cx| {
        gpui_component::init(cx);
        bind_all(cx);
    });
    let mut project = demo_workspace(Language::En).project().clone();
    for n in 0..MANY {
        let edit = Edit::AddAsset {
            id: AssetId::new_v7(),
            name: format!("Asset {n}"),
            properties: vec![0],
        };
        for op in edit.to_ops(&project, "a", 0).expect("ops") {
            project.apply(op).expect("a new asset");
        }
    }
    let (wb, vcx) = cx.add_window_view(|window, cx| {
        apply_appearance(Appearance::Light, window, cx);
        let catalog = Rc::new(Catalog::load(Language::En));
        Workbench::new(catalog, Appearance::Light, None, window, cx)
    });
    vcx.simulate_resize(size(px(1400.), px(900.)));
    wb.update_in(vcx, |w, window, cx| {
        w.show_project(project, "Demo", None, window, cx);
        w.open(ASSETS, window, cx);
    });
    vcx.run_until_parked();
    (wb, vcx)
}

/// Where row `ix` is on the screen, if it is drawn.
fn place(rows: &str, ix: usize, vcx: &mut VisualTestContext) -> Option<Range<Pixels>> {
    vcx.run_until_parked();
    let bounds = vcx.debug_bounds(format!("{rows}-{ix}").leak())?;
    Some(bounds.top()..bounds.bottom())
}

/// Whether all of row `ix` is between the bars at the top and the bottom.
fn in_view(rows: &str, ix: usize, vcx: &mut VisualTestContext) -> bool {
    place(rows, ix, vcx).is_some_and(|p| p.start > px(60.) && p.end <= px(900. - 24.))
}

#[gpui::test]
fn a_table_draws_the_rows_in_view_and_follows_the_active_one(cx: &mut TestAppContext) {
    const ROWS: &str = "table-row";
    let (wb, vcx) = many_assets(cx);
    let table = vcx.read_entity(&wb, |w, _| w.table_tab(ASSETS).expect("the assets"));
    let last = vcx.read_entity(&table, |t, _| t.visible_row_count()) - 1;
    assert!(last > MANY);
    let drawn = (0..=last).filter(|&ix| place(ROWS, ix, vcx).is_some());
    assert!((5..80).contains(&drawn.count()));

    let first = GridSelection::single(0, 0);
    table.update(vcx, |t, cx| t.set_selection(Some(first), cx));
    let start = place(ROWS, 0, vcx).expect("the first row");
    for row in 1..=60 {
        table.update_in(vcx, |t, window, cx| {
            assert!(t.handle_grid_key("down", false, window, cx));
        });
        assert!(in_view(ROWS, row, vcx), "row {row} after an arrow key");
    }
    assert_eq!(place(ROWS, 0, vcx), None, "it has scrolled");

    for row in [last, 0, 150, 151] {
        let sel = Some(GridSelection::single(row, 0));
        table.update(vcx, |t, cx| t.set_selection(sel, cx));
        assert!(in_view(ROWS, row, vcx), "row {row} after a jump");
    }
    let sel = Some(first);
    table.update(vcx, |t, cx| t.set_selection(sel, cx));
    assert_eq!(place(ROWS, 0, vcx), Some(start));

    // The wheel scrolls the rows, and to the side a table that does not fit.
    vcx.simulate_resize(size(px(900.), px(900.)));
    vcx.run_until_parked();
    let at = vcx.debug_bounds("table-row-3").expect("row 3");
    let wheel = |x, y, vcx: &mut VisualTestContext| {
        vcx.simulate_event(ScrollEvent {
            position: point(px(450.), at.center().y),
            delta: ScrollDelta::Pixels(point(px(x), px(y))),
            ..Default::default()
        });
        vcx.run_until_parked();
    };
    wheel(-40., 0., vcx);
    let aside = vcx.debug_bounds("table-row-3").expect("row 3");
    assert_eq!(aside.left(), at.left() - px(40.));
    assert_eq!(aside.top(), at.top());
    wheel(0., -30., vcx);
    let up = vcx.debug_bounds("table-row-3").expect("row 3");
    assert_eq!(up.top(), at.top() - px(30.));
    assert_eq!(up.left(), aside.left());
}

#[gpui::test]
fn the_explorer_shows_the_chosen_row_and_moves_no_more_than_needed(cx: &mut TestAppContext) {
    const ROWS: &str = "explorer-row";
    let (wb, vcx) = many_assets(cx);
    let assets: Vec<AssetId> = vcx.read_entity(&wb, |w, _| {
        let assets = w.workspace().project().assets();
        assets.map(|(_, id, _)| id).collect()
    });
    let top = place(ROWS, 0, vcx).expect("the project");
    let row_of = |asset: AssetId, vcx: &mut VisualTestContext| {
        let explorer = vcx.read_entity(&wb, |w, _| w.explorer().clone());
        let sel = Selection::Asset(asset);
        vcx.read_entity(&explorer, |e, _| {
            let of = |key| matches!(key, ExplorerKey::Element(_, _, s) if s == sel);
            e.rows().iter().position(|r| of(r.key))
        })
    };
    wb.update(vcx, |w, cx| w.expand_all_explorer(cx));
    assert_eq!(
        place(ROWS, 0, vcx),
        Some(top),
        "opening folders moves nothing"
    );
    let far = *assets.last().expect("assets");
    wb.update(vcx, |w, cx| w.reveal(Selection::Asset(far), cx));
    let ix = row_of(far, vcx).expect("its row");
    assert!(ix > MANY);
    assert!(in_view(ROWS, ix, vcx), "row {ix}");
    assert_eq!(place(ROWS, 0, vcx), None, "the top is not drawn");

    // The one above is in view already.
    let before = place(ROWS, ix, vcx);
    let near = assets[assets.len() - 2];
    wb.update(vcx, |w, cx| w.reveal(Selection::Asset(near), cx));
    assert_eq!(place(ROWS, ix, vcx), before);
}

#[gpui::test]
fn the_counts_in_the_status_bar_follow_an_edit(cx: &mut TestAppContext) {
    let (wb, vcx) = many_assets(cx);
    let found = |vcx: &mut VisualTestContext| {
        vcx.read_entity(&wb, |w, cx| {
            let s = w.status_snapshot(cx);
            s.errors + s.warnings
        })
    };
    let before = found(vcx);
    wb.update(vcx, |w, cx| {
        let edit = Edit::AddAsset {
            id: AssetId::new_v7(),
            name: "One more".into(),
            properties: vec![0],
        };
        w.apply_edit(&edit, cx);
    });
    let with = found(vcx);
    assert!(with > before, "an asset without a damage scenario");
    wb.update_in(vcx, |w, window, cx| w.run("undo", window, cx));
    assert_eq!(found(vcx), before);
}
