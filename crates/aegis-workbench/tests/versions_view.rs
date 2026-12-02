//! The Versions tab of a project folder: Save version, Mark baseline, the
//! show-versions command and its messages (job 203, slice 203c).
#![cfg(any(target_os = "macos", target_os = "windows"))]

use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use aegis_client::commands::Edit;
use aegis_client::explorer::{ExplorerKey, Folder, Owner};
use aegis_client::folder::WorkspaceFolder;
use aegis_client::grid::GridSelection;
use aegis_client::i18n::{Catalog, Language};
use aegis_client::settings::Appearance;
use aegis_client::timeline::TimelineRow;
use aegis_client::versions::{HISTORY_DIR, VersionIdentity, VersionStore};
use aegis_model::{Methodology, Project};
use aegis_workbench::app::{VersionsTab, Workbench, apply_appearance, bind_all};
use gpui::{AppContext as _, Entity, TestAppContext, VisualTestContext};

fn scratch(name: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("aegis-versions-view-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    dir
}

fn methodology() -> Arc<Methodology> {
    Arc::new(Methodology::iso21434_r155().expect("builtin"))
}

/// A new empty workspace folder, its lock released at once.
fn other_folder(name: &str) -> PathBuf {
    let dir = scratch(name);
    drop(WorkspaceFolder::create(&dir, &Project::new(methodology())).expect("create"));
    dir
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
    cx.update(|window, cx| window.draw(cx).clear(cx));
    (view, cx)
}

fn save_as(view: &Entity<Workbench>, cx: &mut VisualTestContext, dir: &Path) {
    view.update_in(cx, |w, window, cx| w.save_as(dir, window, cx))
        .expect("save as");
}

fn open_folder(
    view: &Entity<Workbench>,
    cx: &mut VisualTestContext,
    dir: &Path,
) -> Result<(), String> {
    view.update_in(cx, |w, window, cx| w.open_folder(dir, window, cx))
}

fn unsaved(view: &Entity<Workbench>, cx: &mut VisualTestContext) -> bool {
    cx.update(|_, cx| view.read(cx).has_unsaved_changes())
}

fn run(view: &Entity<Workbench>, cx: &mut VisualTestContext, id: &str) {
    view.update_in(cx, |w, window, cx| w.run(id, window, cx));
    cx.run_until_parked();
}

fn tab(view: &Entity<Workbench>, cx: &mut VisualTestContext) -> Option<Entity<VersionsTab>> {
    cx.read_entity(view, |w, _| w.versions_tab().cloned())
}

fn rows(view: &Entity<Workbench>, cx: &mut VisualTestContext) -> Vec<TimelineRow> {
    let tab = tab(view, cx).expect("versions tab");
    cx.read_entity(&tab, |t, _| t.rows().to_vec())
}

fn note(view: &Entity<Workbench>, cx: &mut VisualTestContext) -> String {
    cx.read_entity(view, |w, _| w.note().unwrap_or_default().to_owned())
}

fn save_version(view: &Entity<Workbench>, cx: &mut VisualTestContext, name: &str) -> bool {
    view.update(cx, |w, cx| w.save_version(name, cx))
}

fn mark_baseline(view: &Entity<Workbench>, cx: &mut VisualTestContext, name: &str) -> bool {
    view.update(cx, |w, cx| w.mark_baseline(name, cx))
}

fn store_names(dir: &Path) -> Vec<String> {
    let list = VersionStore::open(dir)
        .expect("store")
        .list()
        .expect("list");
    list.into_iter().map(|v| v.name).collect()
}

#[gpui::test]
fn save_version_keeps_an_open_cell_draft(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    let dir = other_folder("draft");
    open_folder(&view, cx, &dir).expect("open");
    view.update(cx, |w, cx| {
        assert!(w.apply_edit(
            &Edit::AddAsset {
                id: aegis_model::AssetId::new_v7(),
                name: "Initial ECU".into(),
                properties: vec![0],
            },
            cx,
        ));
        w.save(cx).expect("initial save");
    });

    let key = ExplorerKey::Folder(Owner::Project, Folder::Assets);
    view.update_in(cx, |w, window, cx| w.open(key, window, cx));
    cx.run_until_parked();
    let table = cx
        .read_entity(&view, |w, _| w.table_tab(key))
        .expect("assets tab");
    let name_col = cx.read_entity(&table, |t, _| {
        t.visible_columns()
            .iter()
            .position(|c| c.key == "name")
            .expect("name column")
    });
    table.update_in(cx, |t, window, cx| {
        t.set_selection(Some(GridSelection::single(0, name_col)), cx);
        assert!(t.start_edit(window, cx));
        assert!(t.set_editor_text("Typed Without Enter", window, cx));
    });
    cx.run_until_parked();

    assert!(save_version(&view, cx, "Delivery 1"));
    assert!(!unsaved(&view, cx));

    let store = VersionStore::open(&dir).expect("store");
    let list = store.list().expect("list");
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].name, "Delivery 1");
    assert_eq!(list[0].identity, Some(VersionIdentity::of(&methodology())));
    let kept = store.project(&list[0].id, methodology()).expect("project");
    assert!(
        kept.assets()
            .any(|(_, _, a)| a.name() == "Typed Without Enter"),
        "the version must hold the typed cell draft"
    );

    run(&view, cx, "show-versions");
    let shown = rows(&view, cx);
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].status, "Saved on this computer");
    let _ = fs::remove_dir_all(&dir);
}

#[gpui::test]
fn saving_unchanged_adds_nothing(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    let dir = other_folder("unchanged");
    open_folder(&view, cx, &dir).expect("open");
    assert!(save_version(&view, cx, "First"));
    assert!(!save_version(&view, cx, "Again"));
    assert_eq!(
        note(&view, cx),
        "Nothing changed since the last version, so no new version was saved."
    );
    assert_eq!(store_names(&dir), ["First"]);

    view.update_in(cx, |w, window, cx| w.show_versions(window, cx));
    assert_eq!(rows(&view, cx).len(), 1);
    let fresh = scratch("unchanged-new");
    save_as(&view, cx, &fresh);
    assert!(
        rows(&view, cx).is_empty(),
        "a new folder starts its own history"
    );
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::remove_dir_all(&fresh);
}

#[gpui::test]
fn a_baseline_labels_the_selected_version_once(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    let dir = other_folder("baseline");
    open_folder(&view, cx, &dir).expect("open");
    assert!(save_version(&view, cx, "Delivery 1"));
    view.update_in(cx, |w, window, cx| w.show_versions(window, cx));

    assert!(!mark_baseline(&view, cx, "Release A"));
    assert_eq!(note(&view, cx), "Select a version first.");

    let id = rows(&view, cx)[0].id.clone();
    let tab = tab(&view, cx).expect("versions tab");
    tab.update(cx, |t, cx| t.select(&id, cx));
    assert!(mark_baseline(&view, cx, "Release A"));
    assert_eq!(rows(&view, cx)[0].baselines, ["Release A"]);
    assert!(cx.read_entity(&tab, |t, _| t.selected().is_some()));

    assert!(!mark_baseline(&view, cx, "Release A"));
    assert!(
        note(&view, cx).contains("already exists"),
        "{}",
        note(&view, cx)
    );
    assert_eq!(rows(&view, cx)[0].baselines, ["Release A"]);
    let _ = fs::remove_dir_all(&dir);
}

#[gpui::test]
fn the_sample_and_a_read_only_project_cannot_save(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    let need_folder =
        "Versions are kept with the project folder. Save the project to a folder first.";
    assert!(!save_version(&view, cx, "Sample"));
    assert_eq!(note(&view, cx), need_folder);
    view.update_in(cx, |w, window, cx| w.show_versions(window, cx));
    let tab = tab(&view, cx).expect("versions tab");
    assert!(cx.read_entity(&tab, |t, _| t.locked()));
    assert_eq!(
        cx.read_entity(&tab, |t, _| t.banner().map(str::to_owned)),
        Some(need_folder.to_owned())
    );

    let dir = other_folder("read-only");
    open_folder(&view, cx, &dir).expect("open");
    view.update(cx, |w, cx| {
        w.set_read_only(Some("Licence expired".into()), cx);
    });
    assert!(!save_version(&view, cx, "Locked"));
    assert_eq!(note(&view, cx), "Licence expired");
    view.update_in(cx, |w, window, cx| w.show_versions(window, cx));
    assert!(rows(&view, cx).is_empty());
    assert!(
        !dir.join(HISTORY_DIR).exists(),
        "neither a refused save nor looking may create a history"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[gpui::test]
fn close_tab_closes_versions(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    run(&view, cx, "show-versions");
    assert!(tab(&view, cx).is_some());
    run(&view, cx, "close-tab");
    assert!(tab(&view, cx).is_none());
}

/// Every message id added by job 203's Versions tab; 203d and 203e append
/// theirs.
const NEW_IDS: &[&str] = &[
    "cmd-show-versions",
    "cmd-show-versions-tip",
    "versions-empty",
    "versions-name",
    "versions-save",
    "versions-baseline",
    "versions-need-folder",
    "versions-server-keeps",
    "versions-default-name",
    "versions-saved",
    "versions-nothing-new",
    "versions-pick",
    "versions-name-needed",
    "versions-baseline-saved",
];

#[test]
fn every_new_message_is_translated() {
    for lang in Language::all() {
        let catalog = Catalog::load(lang);
        for id in NEW_IDS {
            let text = catalog.tr(id);
            assert!(!text.starts_with('['), "{lang:?} misses {id}: {text}");
        }
    }
}
