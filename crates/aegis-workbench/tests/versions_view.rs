//! The Versions tab of a project folder: Save version, Mark baseline, the
//! show-versions command and its messages (job 203, slice 203c); Compare
//! and Restore (203d).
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
use aegis_client::systems::SystemView;
use aegis_client::timeline::TimelineRow;
use aegis_client::versions::{HISTORY_DIR, VersionIdentity, VersionStore};
use aegis_client::view::Selection;
use aegis_model::{AssetId, ComponentId, ElementId, Methodology, Project, ThreatId};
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
    open_in(cx, Language::En)
}

fn open_in(
    cx: &mut TestAppContext,
    language: Language,
) -> (Entity<Workbench>, &mut VisualTestContext) {
    cx.update(|cx| {
        gpui_component::init(cx);
        bind_all(cx);
    });
    let catalog = Rc::new(Catalog::load(language));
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

fn answer(cx: &mut VisualTestContext, button: &str) {
    cx.simulate_prompt_answer(button);
    cx.run_until_parked();
}

/// The `Project::save` bytes of `project`.
fn saved(project: &Project) -> Vec<u8> {
    let mut bytes = Vec::new();
    project.save(&mut bytes).expect("save bytes");
    bytes
}

fn current_bytes(view: &Entity<Workbench>, cx: &mut VisualTestContext) -> Vec<u8> {
    cx.read_entity(view, |w, _| saved(w.workspace().project()))
}

fn add_asset(view: &Entity<Workbench>, cx: &mut VisualTestContext, name: &str) {
    view.update(cx, |w, cx| {
        assert!(w.apply_edit(
            &Edit::AddAsset {
                id: aegis_model::AssetId::new_v7(),
                name: name.into(),
                properties: vec![0],
            },
            cx,
        ));
    });
    cx.run_until_parked();
}

/// A new folder holding one asset `asset`, open in `view`, saved.
fn folder_with(
    view: &Entity<Workbench>,
    cx: &mut VisualTestContext,
    name: &str,
    asset: &str,
) -> PathBuf {
    let dir = other_folder(name);
    open_folder(view, cx, &dir).expect("open");
    add_asset(view, cx, asset);
    view.update(cx, |w, cx| w.save(cx)).expect("save");
    dir
}

/// Opens the Versions tab, selects the newest version and returns its id.
fn select_newest(view: &Entity<Workbench>, cx: &mut VisualTestContext) -> String {
    view.update_in(cx, |w, window, cx| w.show_versions(window, cx));
    let id = rows(view, cx)[0].id.clone();
    let tab = tab(view, cx).expect("versions tab");
    tab.update(cx, |t, cx| t.select(&id, cx));
    id
}

fn compare(view: &Entity<Workbench>, cx: &mut VisualTestContext, id: &str) -> bool {
    view.update(cx, |w, cx| w.compare_version(id, cx))
}

fn restore(view: &Entity<Workbench>, cx: &mut VisualTestContext, id: &str) -> bool {
    let done = view.update_in(cx, |w, window, cx| w.restore_version(id, window, cx));
    cx.run_until_parked();
    done
}

/// The comparison's lines as (kind, text).
fn diff_lines(view: &Entity<Workbench>, cx: &mut VisualTestContext) -> Vec<(String, String)> {
    let tab = tab(view, cx).expect("versions tab");
    cx.read_entity(&tab, |t, _| {
        t.comparison()
            .map(|c| {
                c.lines
                    .iter()
                    .map(|l| (l.kind.clone(), l.text.clone()))
                    .collect()
            })
            .unwrap_or_default()
    })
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

#[gpui::test]
fn traceability_graph_follows_baseline_comparison(cx: &mut TestAppContext) {
    graph_follows_comparison(cx, Language::En);
}

#[gpui::test]
fn the_graph_follows_the_comparison_in_a_japanese_window_too(cx: &mut TestAppContext) {
    graph_follows_comparison(cx, Language::Ja);
}

fn graph_follows_comparison(cx: &mut TestAppContext, language: Language) {
    let (view, cx) = open_in(cx, language);
    let dir = other_folder(&format!("trace-comparison-{language:?}"));
    open_folder(&view, cx, &dir).expect("open");
    let system = ElementId::new_v7();
    let other = ElementId::new_v7();
    let component = ComponentId::new_v7();
    let asset = AssetId::new_v7();
    let edited = ThreatId::new_v7();
    let untouched = ThreatId::new_v7();
    let removed = ThreatId::new_v7();
    let added = ThreatId::new_v7();
    let threat = |id, name: &str| Edit::AddThreat {
        id,
        name: name.into(),
        asset,
        category: 0,
    };
    let apply = |cx: &mut VisualTestContext, edits: &[Edit]| {
        view.update(cx, |w, cx| {
            for edit in edits {
                assert!(w.apply_edit(edit, cx), "{edit:?}");
            }
        });
    };
    apply(
        cx,
        &[
            Edit::AddSystem {
                id: system,
                name: "Brake".into(),
            },
            Edit::AddSystem {
                id: other,
                name: "Steering".into(),
            },
            Edit::AddComponent {
                id: component,
                name: "Controller".into(),
                parent: None,
            },
            Edit::MoveToSystem {
                components: vec![component],
                system: Some(system),
            },
            Edit::AddAssetBound {
                id: asset,
                name: "Brake commands".into(),
                properties: (0..6).collect(),
                component,
            },
            threat(edited, "Commands modified"),
            threat(untouched, "Commands disclosed"),
            threat(removed, "Commands delayed"),
        ],
    );
    assert!(save_version(&view, cx, "Release A"));
    let id = select_newest(&view, cx);
    assert!(mark_baseline(&view, cx, "Release A"));
    apply(
        cx,
        &[
            Edit::RemoveThreat { threat: removed },
            threat(added, "Commands blocked"),
            Edit::SetThreatFeasibility {
                threat: added,
                level: Some(0),
            },
        ],
    );
    let open_graph = |cx: &mut VisualTestContext| {
        run(&view, cx, "show-traceability");
        let graph = cx
            .read_entity(&view, |w, _| w.trace_tab().cloned())
            .expect("traceability tab");
        graph.update(cx, |t, cx| {
            t.set_graph_mode(true, cx);
            t.set_system_view(SystemView::only(system), cx);
        });
        graph
    };
    let graph = open_graph(cx);
    let added_key = Some("trace-baseline-added");
    let edited_target = Selection::Threat(edited);
    let added_target = Selection::Threat(added);
    graph.update(cx, |t, cx| {
        let index = t
            .graph()
            .boxes
            .iter()
            .position(|(column, target, _)| (*column, *target) == (1, added_target))
            .expect("added threat box");
        t.light_box(u32::try_from(index).expect("box index"), cx);
    });
    assert!(compare(&view, cx, &id));
    let versions = tab(&view, cx).expect("versions tab");
    cx.read_entity(&versions, |t, _| {
        let lines = &t.comparison().expect("comparison").lines;
        assert!(!lines.is_empty());
        for line in lines {
            assert_eq!(line.kind.is_ascii(), language == Language::En, "{line:?}");
        }
    });
    cx.read_entity(&graph, |t, _| {
        assert_eq!(t.baseline_name(), Some("Release A"));
        assert!(t.lit_box().is_some());
        for column in [1, 2] {
            assert_eq!(t.baseline_mark(column, added_target), added_key);
            assert_eq!(t.baseline_mark(column, Selection::Threat(untouched)), None);
            assert_eq!(t.baseline_mark(column, Selection::Threat(removed)), None);
        }
        assert!(t.graph().boxes.iter().any(|(column, target, _)| {
            (*column, *target) == (1, Selection::Threat(untouched))
        }));
    });
    graph.update(cx, |t, cx| t.set_system_view(SystemView::only(other), cx));
    assert_eq!(
        cx.read_entity(&graph, |t, _| t.baseline_mark(1, added_target)),
        None
    );
    graph.update(cx, |t, cx| t.set_system_view(SystemView::only(system), cx));

    apply(
        cx,
        &[Edit::RenameThreat {
            threat: edited,
            name: "Commands altered".into(),
        }],
    );
    cx.read_entity(&graph, |t, _| {
        assert_eq!(
            t.baseline_mark(1, edited_target),
            Some("trace-baseline-changed")
        );
        assert_eq!(t.baseline_mark(2, edited_target), None);
    });
    apply(
        cx,
        &[Edit::SetThreatFeasibility {
            threat: edited,
            level: Some(0),
        }],
    );
    assert_eq!(
        cx.read_entity(&graph, |t, _| t.baseline_mark(2, edited_target)),
        Some("trace-baseline-risk")
    );
    run(&view, cx, "undo");
    run(&view, cx, "undo");
    cx.read_entity(&graph, |t, _| {
        assert_eq!(t.baseline_mark(1, edited_target), None);
        assert_eq!(t.baseline_mark(2, edited_target), None);
    });

    run(&view, cx, "close-tab");
    assert!(cx.read_entity(&view, |w, _| w.trace_tab().is_none()));
    let graph = open_graph(cx);
    cx.read_entity(&graph, |t, _| {
        assert_eq!(t.baseline_name(), Some("Release A"));
        assert_eq!(t.baseline_mark(2, added_target), added_key);
    });
    view.update(cx, |w, cx| w.stop_comparing(cx));
    cx.read_entity(&graph, |t, _| {
        assert_eq!(t.baseline_name(), None);
        assert_eq!(t.baseline_mark(2, added_target), None);
    });
    assert!(compare(&view, cx, &id));
    run(&view, cx, "show-versions");
    run(&view, cx, "close-tab");
    assert!(tab(&view, cx).is_none());
    cx.read_entity(&graph, |t, _| {
        assert_eq!(t.baseline_name(), None);
        assert_eq!(t.baseline_mark(1, added_target), None);
    });
    let _ = fs::remove_dir_all(&dir);
}

#[gpui::test]
fn compare_follows_edits(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    let dir = folder_with(&view, cx, "compare", "Main ECU");
    assert!(save_version(&view, cx, "V1"));
    add_asset(&view, cx, "Spare ECU");
    let id = select_newest(&view, cx);
    assert!(compare(&view, cx, &id));
    let tab = tab(&view, cx).expect("versions tab");
    assert_eq!(
        cx.read_entity(&tab, |t, _| t.compared_id().map(str::to_owned)),
        Some(id)
    );
    let lines = diff_lines(&view, cx);
    assert!(
        lines
            .iter()
            .any(|(kind, text)| kind == "Added" && text.contains("Spare ECU")),
        "{lines:?}"
    );

    run(&view, cx, "undo");
    let lines = diff_lines(&view, cx);
    assert!(
        !lines.iter().any(|(_, text)| text.contains("Spare ECU")),
        "{lines:?}"
    );
    view.update(cx, |w, cx| w.stop_comparing(cx));
    assert!(cx.read_entity(&tab, |t, _| t.comparison().is_none()));
    let _ = fs::remove_dir_all(&dir);
}

#[gpui::test]
fn restore_brings_back_the_version_and_keeps_the_state_before(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    let dir = folder_with(&view, cx, "restore", "Kept");
    assert!(save_version(&view, cx, "V1"));
    let bytes_v1 = current_bytes(&view, cx);
    add_asset(&view, cx, "Spare ECU");
    let id = select_newest(&view, cx);

    assert!(restore(&view, cx, &id));
    assert!(!cx.read_entity(&view, |w, _| w.workspace().can_undo()));
    assert!(!unsaved(&view, cx));
    assert_eq!(
        note(&view, cx),
        "Restored \"V1\". The state before it is kept as a version."
    );
    assert!(tab(&view, cx).is_some());
    assert_eq!(current_bytes(&view, cx), bytes_v1);

    let store = VersionStore::open(&dir).expect("store");
    let list = store.list().expect("list");
    let names: Vec<_> = list.iter().map(|v| v.name.as_str()).collect();
    assert_eq!(names, ["Restored \"V1\"", "Before restoring \"V1\"", "V1"]);
    let before = store.project(&list[1].id, methodology()).expect("before");
    assert!(before.assets().any(|(_, _, a)| a.name() == "Spare ECU"));
    drop(store);

    let elsewhere = other_folder("restore-elsewhere");
    open_folder(&view, cx, &elsewhere).expect("open other");
    let (folder, project) = WorkspaceFolder::open(&dir, methodology()).expect("reopen");
    drop(folder);
    assert_eq!(saved(&project), bytes_v1);
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::remove_dir_all(&elsewhere);
}

#[gpui::test]
fn restore_and_compare_refuse_other_methodology_content(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    let dir = folder_with(&view, cx, "other-content", "Main ECU");
    assert!(!dir.join(HISTORY_DIR).exists());
    let files = cx
        .read_entity(&view, |w, _| w.workspace().project().to_workspace_files())
        .expect("files");
    let identity = VersionIdentity {
        methodology_digest: "sha256:00".into(),
        ..VersionIdentity::of(&methodology())
    };
    VersionStore::open(&dir)
        .expect("store")
        .save(&files, "Foreign", "someone", 1_000, &identity)
        .expect("save")
        .expect("a first version is always saved");
    add_asset(&view, cx, "Spare ECU");
    let before = current_bytes(&view, cx);

    let id = select_newest(&view, cx);
    let row = rows(&view, cx)[0].clone();
    assert!(!row.can_compare && !row.can_restore);
    assert!(row.why_not.is_some());

    assert!(!restore(&view, cx, &id));
    assert!(
        note(&view, cx).contains("methodology"),
        "{}",
        note(&view, cx)
    );
    assert!(!compare(&view, cx, &id));
    assert!(
        note(&view, cx).contains("methodology"),
        "{}",
        note(&view, cx)
    );
    assert_eq!(store_names(&dir), ["Foreign"]);
    assert_eq!(current_bytes(&view, cx), before);
    assert!(
        unsaved(&view, cx),
        "a refused restore must not save the folder"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[gpui::test]
fn read_only_compares_but_does_not_restore(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    let dir = folder_with(&view, cx, "read-only-compare", "Main ECU");
    assert!(save_version(&view, cx, "V1"));
    add_asset(&view, cx, "Spare ECU");
    let id = select_newest(&view, cx);
    view.update(cx, |w, cx| {
        w.set_read_only(Some("Licence expired".into()), cx);
    });
    assert!(compare(&view, cx, &id));
    assert!(!restore(&view, cx, &id));
    assert_eq!(note(&view, cx), "Licence expired");
    assert_eq!(store_names(&dir), ["V1"]);
    let _ = fs::remove_dir_all(&dir);
}

#[gpui::test]
fn restore_asks_first(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    let dir = folder_with(&view, cx, "ask", "Main ECU");
    assert!(save_version(&view, cx, "V1"));
    add_asset(&view, cx, "Spare ECU");
    select_newest(&view, cx);

    view.update_in(cx, |w, window, cx| w.ask_restore_version(window, cx));
    answer(cx, "Cancel");
    assert_eq!(store_names(&dir).len(), 1);
    assert!(unsaved(&view, cx));

    view.update_in(cx, |w, window, cx| w.ask_restore_version(window, cx));
    answer(cx, "Restore");
    assert!(
        note(&view, cx).starts_with("Restored"),
        "{}",
        note(&view, cx)
    );
    assert_eq!(store_names(&dir).len(), 3);
    let _ = fs::remove_dir_all(&dir);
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
    "versions-compare",
    "versions-compared-with",
    "trace-baseline-added",
    "trace-baseline-changed",
    "trace-baseline-risk",
    "versions-stop-compare",
    "versions-restore",
    "versions-restore-title",
    "versions-restore-detail",
    "versions-restore-confirm",
    "versions-restore-cancel",
    "versions-before-restore",
    "versions-restored-name",
    "versions-restored",
    "versions-server-no-restore",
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
