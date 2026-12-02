//! The Excel import tab in the workbench (job 231, slice 231b): it opens
//! with a live preview, a bad file leaves a note and no tab, sheet and
//! column choices and project edits update the preview, and closing the
//! tab or showing another project forgets it. Import adds the preview as
//! one undo step, and is refused in a read-only project or with nothing
//! new (slice 231c).
#![cfg(any(target_os = "macos", target_os = "windows"))]

use std::rc::Rc;
use std::sync::Arc;

use aegis_client::commands::Edit;
use aegis_client::excel_import::ExcelField;
use aegis_client::i18n::{Catalog, Language};
use aegis_client::settings::Appearance;
use aegis_model::{AssetId, Methodology, Project};
use aegis_workbench::app::{ExcelImportTab, Workbench, apply_appearance, bind_all};
use gpui::{AppContext as _, Entity, Modifiers, TestAppContext, VisualTestContext};

fn open_workbench(
    cx: &mut TestAppContext,
    appearance: Appearance,
) -> (Entity<Workbench>, &mut VisualTestContext) {
    cx.update(|cx| {
        gpui_component::init(cx);
        bind_all(cx);
    });
    let catalog = Rc::new(Catalog::load(Language::En));
    cx.add_window_view(|window, cx| {
        apply_appearance(appearance, window, cx);
        Workbench::new(catalog, appearance, None, window, cx)
    })
}

fn methodology() -> Arc<Methodology> {
    Arc::new(Methodology::iso21434_r155().expect("methodology"))
}

fn workbook() -> Vec<u8> {
    aegis_client::report::report_workbook_xlsx(&aegis_workbench::sample::workbench_sample())
}

/// A workbench showing an empty project named `name`.
fn empty_workbench(cx: &mut TestAppContext) -> (Entity<Workbench>, &mut VisualTestContext) {
    let (wb, vcx) = open_workbench(cx, Appearance::Light);
    vcx.run_until_parked();
    show_empty(&wb, vcx, "Empty");
    (wb, vcx)
}

fn show_empty(wb: &Entity<Workbench>, vcx: &mut VisualTestContext, name: &str) {
    vcx.update(|window, cx| {
        wb.update(cx, |w, cx| {
            w.show_project(Project::new(methodology()), name, None, window, cx);
        });
    });
    vcx.run_until_parked();
}

fn open(wb: &Entity<Workbench>, vcx: &mut VisualTestContext, name: &str, bytes: Vec<u8>) -> bool {
    let ok = vcx
        .update(|window, cx| wb.update(cx, |w, cx| w.open_excel_import(name, bytes, window, cx)));
    vcx.run_until_parked();
    ok
}

fn tab(wb: &Entity<Workbench>, vcx: &mut VisualTestContext) -> Entity<ExcelImportTab> {
    vcx.read_entity(wb, |w, _| w.excel_import_tab().cloned())
        .expect("excel import tab")
}

fn assets_to_add(tab: &Entity<ExcelImportTab>, vcx: &mut VisualTestContext) -> usize {
    vcx.read_entity(tab, |t, _| {
        t.screen().preview().expect("preview").assets_to_add
    })
}

fn threats_to_add(tab: &Entity<ExcelImportTab>, vcx: &mut VisualTestContext) -> usize {
    vcx.read_entity(tab, |t, _| {
        t.screen().preview().expect("preview").threats_to_add
    })
}

/// The project's asset and threat scenario counts.
fn counts(wb: &Entity<Workbench>, vcx: &mut VisualTestContext) -> (usize, usize) {
    vcx.read_entity(wb, |w, _| {
        let p = w.workspace().project();
        (p.asset_count(), p.threat_scenario_count())
    })
}

fn apply(wb: &Entity<Workbench>, vcx: &mut VisualTestContext) -> bool {
    let ok = vcx.update(|window, cx| wb.update(cx, |w, cx| w.apply_excel_import(window, cx)));
    vcx.run_until_parked();
    ok
}

fn run(wb: &Entity<Workbench>, vcx: &mut VisualTestContext, id: &str) {
    vcx.update(|window, cx| wb.update(cx, |w, cx| w.run(id, window, cx)));
    vcx.run_until_parked();
}

fn note(wb: &Entity<Workbench>, vcx: &mut VisualTestContext) -> Option<String> {
    vcx.read_entity(wb, |w, _| w.note().map(str::to_owned))
}

#[gpui::test]
fn opening_a_workbook_shows_the_preview(cx: &mut TestAppContext) {
    let (wb, vcx) = empty_workbench(cx);
    assert!(vcx.read_entity(&wb, |w, _| w.excel_import_tab().is_none()));
    assert!(open(&wb, vcx, "tara.xlsx", workbook()));
    let tab = tab(&wb, vcx);
    let threats = vcx.read_entity(&tab, |t, _| {
        t.screen().preview().expect("preview").threats_to_add
    });
    assert!(threats > 0);
    assert_eq!(
        vcx.read_entity(&tab, |t, _| t.screen().file_name().to_owned()),
        "tara.xlsx"
    );
}

#[gpui::test]
fn a_bad_file_leaves_a_note_and_no_tab(cx: &mut TestAppContext) {
    let (wb, vcx) = empty_workbench(cx);
    assert!(!open(&wb, vcx, "bad.xlsx", b"nope".to_vec()));
    let note = vcx.read_entity(&wb, |w, _| w.note().map(str::to_owned));
    assert!(
        note.as_deref().is_some_and(|n| n.contains("bad.xlsx")),
        "{note:?}"
    );
    assert!(vcx.read_entity(&wb, |w, _| w.excel_import_tab().is_none()));
}

#[gpui::test]
fn sheet_and_column_choices_update_the_screen(cx: &mut TestAppContext) {
    let (wb, vcx) = empty_workbench(cx);
    assert!(open(&wb, vcx, "tara.xlsx", workbook()));
    let tab = tab(&wb, vcx);

    tab.update(vcx, |t, cx| t.toggle_field(ExcelField::Component, cx));
    assert_eq!(
        vcx.read_entity(&tab, |t, _| t.expanded()),
        Some(ExcelField::Component)
    );
    tab.update(vcx, |t, cx| t.toggle_field(ExcelField::Component, cx));
    assert_eq!(vcx.read_entity(&tab, |t, _| t.expanded()), None);

    tab.update(vcx, |t, cx| t.toggle_field(ExcelField::Component, cx));
    tab.update(vcx, |t, cx| t.set_column(ExcelField::Component, None, cx));
    assert_eq!(vcx.read_entity(&tab, |t, _| t.expanded()), None);
    let col = vcx.read_entity(&tab, |t, _| t.screen().mapping().component_col);
    assert_eq!(col, None);

    let components = methodology().element_names().component.plural.to_string();
    tab.update(vcx, |t, cx| t.choose_sheet(&components, cx));
    let active = vcx.read_entity(&tab, |t, _| t.screen().active_sheet().map(str::to_owned));
    assert_eq!(active.as_deref(), Some(components.as_str()));
}

#[gpui::test]
fn a_project_edit_refreshes_the_preview(cx: &mut TestAppContext) {
    let (wb, vcx) = empty_workbench(cx);
    let bytes = workbook();
    assert!(open(&wb, vcx, "tara.xlsx", bytes.clone()));
    let tab = tab(&wb, vcx);
    tab.update(vcx, |t, cx| t.choose_sheet("Risk register", cx));
    let a = assets_to_add(&tab, vcx);
    assert!(a > 0);

    let asset_col = vcx
        .read_entity(&tab, |t, _| t.screen().mapping().asset_col)
        .expect("asset column");
    let data = aegis_client::excel::read_workbook(&bytes).expect("workbook");
    let sheet = data
        .sheets
        .iter()
        .find(|s| s.name == "Risk register")
        .expect("risk register");
    let name = sheet
        .rows
        .iter()
        .filter_map(|(_, cells)| cells.get(asset_col))
        .find(|c| !c.trim().is_empty())
        .expect("an asset name")
        .clone();

    let edit = Edit::AddAsset {
        id: AssetId::new_v7(),
        name,
        properties: vec![0],
    };
    let applied = vcx.update(|_, cx| wb.update(cx, |w, cx| w.apply_edit(&edit, cx)));
    vcx.run_until_parked();
    assert!(applied);
    assert_eq!(assets_to_add(&tab, vcx), a - 1);
}

#[gpui::test]
fn close_tab_and_another_project_close_the_import(cx: &mut TestAppContext) {
    let (wb, vcx) = empty_workbench(cx);
    assert!(open(&wb, vcx, "tara.xlsx", workbook()));
    vcx.update(|window, cx| wb.update(cx, |w, cx| w.run("close-tab", window, cx)));
    vcx.run_until_parked();
    assert!(vcx.read_entity(&wb, |w, _| w.excel_import_tab().is_none()));

    assert!(open(&wb, vcx, "tara.xlsx", workbook()));
    assert!(vcx.read_entity(&wb, |w, _| w.excel_import_tab().is_some()));
    show_empty(&wb, vcx, "Other");
    assert!(vcx.read_entity(&wb, |w, _| w.excel_import_tab().is_none()));
}

#[gpui::test]
fn the_close_button_closes_the_drawn_tab(cx: &mut TestAppContext) {
    let (wb, vcx) = empty_workbench(cx);
    assert!(open(&wb, vcx, "tara.xlsx", workbook()));
    let tab = tab(&wb, vcx);
    tab.update(vcx, |t, cx| t.toggle_field(ExcelField::Asset, cx));
    vcx.update(|window, cx| window.draw(cx).clear(cx));
    let button = vcx
        .debug_bounds("excel-import-close")
        .expect("close button is drawn");
    vcx.simulate_click(button.center(), Modifiers::default());
    vcx.run_until_parked();
    assert!(vcx.read_entity(&wb, |w, _| w.excel_import_tab().is_none()));
}

#[gpui::test]
fn an_import_is_one_undo_step(cx: &mut TestAppContext) {
    let (wb, vcx) = empty_workbench(cx);
    assert!(open(&wb, vcx, "tara.xlsx", workbook()));
    let tab = tab(&wb, vcx);
    let (a, t) = (assets_to_add(&tab, vcx), threats_to_add(&tab, vcx));
    assert!(a > 0 && t > 0);

    assert!(apply(&wb, vcx));
    assert_eq!(counts(&wb, vcx), (a, t));
    let sample: Vec<String> = aegis_workbench::sample::workbench_sample()
        .project()
        .threat_scenarios()
        .map(|(_, _, s)| s.name().to_lowercase())
        .collect();
    let imported: Vec<String> = vcx.read_entity(&wb, |w, _| {
        w.workspace()
            .project()
            .threat_scenarios()
            .map(|(_, _, s)| s.name().to_lowercase())
            .collect()
    });
    for name in &imported {
        assert!(sample.contains(name), "{name} is not a sample threat");
    }
    assert!(vcx.read_entity(&wb, |w, _| w.excel_import_tab().is_none()));
    let shown = note(&wb, vcx);
    assert!(
        shown.as_deref().is_some_and(|n| n.contains("tara.xlsx")),
        "{shown:?}"
    );

    run(&wb, vcx, "undo");
    assert_eq!(counts(&wb, vcx), (0, 0));
    run(&wb, vcx, "redo");
    assert_eq!(counts(&wb, vcx), (a, t));
}

#[gpui::test]
fn a_read_only_project_refuses_the_import(cx: &mut TestAppContext) {
    let (wb, vcx) = empty_workbench(cx);
    assert!(open(&wb, vcx, "tara.xlsx", workbook()));
    vcx.update(|_, cx| {
        wb.update(cx, |w, cx| {
            w.set_read_only(Some("Locked for test".into()), cx)
        });
    });
    assert!(!apply(&wb, vcx));
    assert_eq!(counts(&wb, vcx), (0, 0));
    assert_eq!(note(&wb, vcx).as_deref(), Some("Locked for test"));
    assert!(vcx.read_entity(&wb, |w, _| w.excel_import_tab().is_some()));
}

#[gpui::test]
fn nothing_to_import_is_refused_with_a_note(cx: &mut TestAppContext) {
    let (wb, vcx) = empty_workbench(cx);
    assert!(open(&wb, vcx, "tara.xlsx", workbook()));
    let tab = tab(&wb, vcx);
    tab.update(vcx, |t, cx| t.choose_sheet("Overview", cx));
    assert!(!vcx.read_entity(&tab, |t, _| t.screen().can_apply()));
    assert!(!apply(&wb, vcx));
    assert_eq!(counts(&wb, vcx), (0, 0));
    assert_eq!(note(&wb, vcx).as_deref(), Some("Nothing new to import."));
}
