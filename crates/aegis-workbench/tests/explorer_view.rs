//! The explorer dock driven from the keyboard: open a tab, move a component
//! to another system and undo it, with the keys of the command table.
#![cfg(any(target_os = "macos", target_os = "windows"))]

use std::rc::Rc;

use aegis_client::command_table::command;
use aegis_client::explorer::{ExplorerKey, Folder, Owner};
use aegis_client::i18n::{Catalog, Language};
use aegis_client::settings::Appearance;
use aegis_client::systems::system_rows;
use aegis_client::view::Selection;
use aegis_workbench::app::{AnalysisPage, Workbench, apply_appearance, bind_all};
use gpui::{AppContext as _, Entity, TestAppContext, VisualTestContext};

fn keys(id: &str) -> String {
    command(id)
        .and_then(|c| c.keys_for(cfg!(target_os = "macos")))
        .expect("the command has keys")
}

fn press(cx: &mut VisualTestContext, id: &str) {
    cx.simulate_keystrokes(&keys(id));
    cx.run_until_parked();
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

#[gpui::test]
fn keys_move_the_selection_and_open_a_tab(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    // Root, then Overview, then Project definition.
    press(cx, "explorer-down");
    press(cx, "explorer-down");
    let selected = cx.update(|_, cx| view.read(cx).state().selected);
    let definition = ExplorerKey::Folder(Owner::Project, Folder::ProjectDefinition);
    assert_eq!(selected, Some(definition));
    assert!(!cx.update(|_, cx| view.read(cx).has_tab(definition, cx)));
    press(cx, "open-selected");
    assert!(cx.update(|_, cx| view.read(cx).has_tab(definition, cx)));
    let shown = cx.update(|_, cx| view.read(cx).explorer_row_count(cx));
    assert!(shown > 3, "{shown}");
}

#[gpui::test]
fn keys_open_reuse_and_close_each_project_leaf(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    for (folder, page) in [
        (Folder::Configurations, Some(AnalysisPage::Configurations)),
        (Folder::AttackerProfile, Some(AnalysisPage::AttackerProfile)),
        (Folder::ProjectSettings, None),
    ] {
        let key = ExplorerKey::Folder(Owner::Project, folder);
        press(cx, "focus-explorer");
        let rows = cx.read_entity(&view, |w, cx| w.explorer_row_count(cx));
        for _ in 0..rows {
            if cx.read_entity(&view, |w, _| w.state().selected) == Some(key) {
                break;
            }
            press(cx, "explorer-down");
        }
        assert_eq!(cx.read_entity(&view, |w, _| w.state().selected), Some(key));
        let entity = |cx: &mut VisualTestContext| {
            cx.read_entity(&view, |w, _| match page {
                Some(page) => w.analysis_tab(page).map(|tab| tab.entity_id()),
                None => w.project_settings_tab().map(|tab| tab.entity_id()),
            })
        };
        assert!(entity(cx).is_none());
        press(cx, "open-selected");
        let first = entity(cx).expect("opened the correct tab");
        assert!(cx.read_entity(&view, |w, cx| w.has_tab(key, cx)));
        press(cx, "focus-explorer");
        press(cx, "open-selected");
        if page.is_none() {
            cx.update(|window, cx| {
                view.update(cx, |w, cx| w.run("show-settings", window, cx));
            });
        }
        assert_eq!(entity(cx), Some(first));
        press(cx, "close-tab");
        assert!(entity(cx).is_none());
        assert!(!cx.read_entity(&view, |w, cx| w.has_tab(key, cx)));
    }
}

#[gpui::test]
fn pick_up_and_drop_moves_a_component_and_undo_restores(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    let (tcu, gateway) = cx.update(|_, cx| {
        let ws = view.read(cx).workspace();
        let tcu = ws
            .project()
            .components()
            .find(|(_, _, c)| c.name() == "Telematics unit")
            .map(|(_, id, _)| id)
            .expect("component");
        let gw = system_rows(ws).into_iter().find(|r| r.name == "Gateway");
        (tcu, gw.expect("Gateway").id)
    });
    let components = ExplorerKey::Folder(Owner::System(gateway), Folder::Components);
    let count = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| view.read(cx).row(components).and_then(|r| r.count))
    };
    assert_eq!(count(cx), Some(1));

    view.update(cx, |w, cx| w.reveal(Selection::Component(tcu), cx));
    press(cx, "pick-up");
    assert!(cx.update(|_, cx| view.read(cx).picked()).is_some());
    view.update(cx, |w, cx| w.select(ExplorerKey::System(gateway), cx));
    press(cx, "drop-here");
    assert_eq!(count(cx), Some(2));
    assert_eq!(cx.update(|_, cx| view.read(cx).picked()), None);

    press(cx, "undo");
    assert_eq!(count(cx), Some(1));
    press(cx, "redo");
    assert_eq!(count(cx), Some(2));
}

#[gpui::test]
fn a_closed_dock_stays_closed_on_the_next_start(cx: &mut TestAppContext) {
    use aegis_client::settings::Settings;
    use gpui_component::dock::DockPlacement;

    let dir = std::env::temp_dir().join(format!("aegis-wb-layout-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let path = Settings::path_in(&dir);
    cx.update(gpui_component::init);
    let start = |cx: &mut TestAppContext| {
        let (catalog, path) = (Rc::new(Catalog::load(Language::En)), path.clone());
        let (view, cx) = cx.add_window_view(|window, cx| {
            Workbench::new(catalog, Appearance::Light, Some(path), window, cx)
        });
        let area = cx.update(|_, cx| view.read(cx).area().clone());
        (area, cx.clone())
    };
    let (area, mut first) = start(cx);
    assert!(first.update(|_, cx| area.read(cx).is_dock_open(DockPlacement::Left)));
    first.update(|window, cx| {
        area.update(cx, |a, cx| a.toggle_dock(DockPlacement::Left, window, cx));
    });
    first.run_until_parked();
    let stored = Settings::load(&path).workbench_layout("sample");
    assert_eq!(stored.map(|l| l.left_open), Some(false));

    let (area, mut second) = start(cx);
    assert!(!second.update(|_, cx| area.read(cx).is_dock_open(DockPlacement::Left)));
    assert!(second.update(|_, cx| area.read(cx).is_dock_open(DockPlacement::Right)));
    let _ = std::fs::remove_dir_all(&dir);
}

#[gpui::test]
fn toggle_system_kind_marks_the_selected_system_and_undo_restores(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    let brake = cx.update(|_, cx| {
        let ws = view.read(cx).workspace();
        let row = system_rows(ws).into_iter().find(|r| r.name == "Brake ECU");
        row.expect("Brake ECU").id
    });
    let key = ExplorerKey::System(brake);
    let icon =
        |cx: &mut VisualTestContext| cx.update(|_, cx| view.read(cx).row(key).map(|r| r.icon));
    let toggle = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| view.update(cx, |w, cx| w.run("toggle-system-kind", window, cx)));
        cx.run_until_parked();
    };
    let saved = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let mut out = Vec::new();
            view.read(cx)
                .workspace()
                .project()
                .save(&mut out)
                .expect("save");
            out
        })
    };
    assert_eq!(icon(cx), Some("square"));
    view.update(cx, |w, cx| w.select(key, cx));
    toggle(cx);
    assert_eq!(icon(cx), Some("external-link"));
    press(cx, "undo");
    assert_eq!(icon(cx), Some("square"));

    let before = saved(cx);
    view.update(cx, |w, cx| w.select(ExplorerKey::Root, cx));
    toggle(cx);
    assert_eq!(saved(cx), before);
    assert_eq!(icon(cx), Some("square"));
}

fn system_names(view: &Entity<Workbench>, cx: &mut VisualTestContext) -> Vec<String> {
    let rows = cx.update(|_, cx| system_rows(view.read(cx).workspace()));
    rows.into_iter().map(|r| r.name).collect()
}

fn redraw(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
}

#[gpui::test]
fn a_new_system_is_named_right_away(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    let before = system_names(&view, cx).len();
    cx.update(|window, cx| view.update(cx, |w, cx| w.run("new-system", window, cx)));
    redraw(cx);
    cx.simulate_input("Camera");
    cx.simulate_keystrokes("enter");
    redraw(cx);
    let names = system_names(&view, cx);
    assert_eq!(names.len(), before + 1);
    assert!(names.contains(&"Camera".to_owned()), "{names:?}");
    // The name and the system are two undo steps.
    press(cx, "undo");
    press(cx, "undo");
    assert_eq!(system_names(&view, cx).len(), before);

    // Escape keeps the name the system was made with.
    cx.update(|window, cx| view.update(cx, |w, cx| w.run("new-system", window, cx)));
    redraw(cx);
    cx.simulate_input("Radar");
    cx.simulate_keystrokes("escape");
    redraw(cx);
    let names = system_names(&view, cx);
    assert_eq!(names.len(), before + 1);
    assert!(!names.contains(&"Radar".to_owned()), "{names:?}");
    press(cx, "undo");
    assert_eq!(system_names(&view, cx).len(), before);
}

#[gpui::test]
fn the_menu_of_a_row_opens_on_a_right_click_and_runs_its_command(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    let before = system_names(&view, cx).len();
    // The first row is the project: Open, then New system.
    let row = cx.debug_bounds("explorer-row-0").expect("the project row");
    let at = row.center();
    cx.simulate_mouse_down(at, gpui::MouseButton::Right, gpui::Modifiers::none());
    cx.simulate_mouse_up(at, gpui::MouseButton::Right, gpui::Modifiers::none());
    redraw(cx);
    let selected = cx.update(|_, cx| view.read(cx).state().selected);
    assert_eq!(selected, Some(ExplorerKey::Root));
    cx.simulate_keystrokes("down down enter");
    redraw(cx);
    assert_eq!(system_names(&view, cx).len(), before + 1);
}

#[gpui::test]
fn close_other_and_close_all_tabs_preserve_side_docks(cx: &mut TestAppContext) {
    use gpui_component::dock::DockPlacement;

    let (view, cx) = open(cx);
    // Open two additional center tabs alongside Overview.
    cx.update(|window, cx| {
        view.update(cx, |w, cx| {
            w.run("show-settings", window, cx);
            w.run("show-reports", window, cx);
        });
    });
    cx.run_until_parked();

    let settings_entity = cx
        .read_entity(&view, |w, _| {
            w.project_settings_tab().map(|tab| tab.entity_id().as_u64())
        })
        .expect("project settings tab open");
    assert!(cx.read_entity(&view, |w, cx| {
        w.has_tab(ExplorerKey::Folder(Owner::Project, Folder::Overview), cx)
    }));

    // Close Others keeps only Project Settings.
    cx.update(|window, cx| {
        view.update(cx, |w, cx| w.close_other_tabs(settings_entity, window, cx));
    });
    cx.run_until_parked();
    assert!(!cx.read_entity(&view, |w, cx| {
        w.has_tab(ExplorerKey::Folder(Owner::Project, Folder::Overview), cx)
    }));
    assert!(cx.read_entity(&view, |w, _| w.project_settings_tab().is_some()));

    // Close All closes the remaining center tab while leaving side docks open.
    cx.update(|window, cx| {
        view.update(cx, |w, cx| w.close_all_tabs(window, cx));
    });
    cx.run_until_parked();
    assert!(cx.read_entity(&view, |w, _| w.project_settings_tab().is_none()));
    let area = cx.read_entity(&view, |w, _| w.area().clone());
    assert!(cx.update(|_, cx| area.read(cx).is_dock_open(DockPlacement::Left)));
    assert!(cx.update(|_, cx| area.read(cx).is_dock_open(DockPlacement::Right)));
}
