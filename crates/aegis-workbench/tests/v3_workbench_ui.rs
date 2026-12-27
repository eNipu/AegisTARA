//! Headless GPUI tests for the v3 workbench UI upgrades:
//! - Slotted live status bar, separate notice bar, and scope-hazard badges
//! - Interactive Bottom Dock (`Problems` filter & keyboard navigation + `Changes` tab, job 191)
//! - v3 `OverviewTab` (Process Map, initial/residual risk bars, top risks)
//! - Per-tab v3 Breadcrumbs and active table selection/filter telemetry
#![cfg(any(target_os = "macos", target_os = "windows"))]

use std::rc::Rc;

use aegis_canvas::Item;
use aegis_client::attacker_profile::toggle_attacker_type_edit;
use aegis_client::commands::Edit;
use aegis_client::explorer::{ExplorerKey, ExplorerMode, Folder, Owner};
use aegis_client::i18n::{Catalog, Language};
use aegis_client::pages::{overview, problems, process_map};
use aegis_client::palette::{PaletteSection, PaletteTarget, entries as palette_entries, search};
use aegis_client::settings::Appearance;
use aegis_client::systems::{SystemView, system_rows};
use aegis_client::view::{Selection, TableId};
use aegis_model::{AssetId, ComponentId, ElementId, ThreatId};
use aegis_workbench::app::{
    AnalysisPage, BottomTab, ProblemFilter, Workbench, apply_appearance, bind_all,
};
use gpui::{AppContext as _, Entity, Focusable as _, TestAppContext, VisualTestContext};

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

fn english() -> Catalog {
    Catalog::load(Language::En)
}

#[gpui::test]
fn status_bar_tracks_risks_diagnostics_read_only_and_attacker_filter_without_note_clobber(
    cx: &mut TestAppContext,
) {
    let (wb, vcx) = open_workbench(cx, Appearance::Light);
    vcx.run_until_parked();

    let (snap, expected_ov) = vcx.update(|_, cx| {
        let w = wb.read(cx);
        (w.status_snapshot(cx), overview(w.workspace()))
    });
    assert_eq!(snap.errors, expected_ov.errors);
    assert_eq!(snap.warnings, expected_ov.warnings);
    assert!(!snap.risk_pills.is_empty());
    assert!(!snap.attacker_filtered);
    assert_eq!(snap.read_only, None);

    // Excluding an attacker type activates the scope-hazard badge in the status bar.
    let first_attacker_type = vcx.read_entity(&wb, |w, _| {
        w.workspace()
            .project()
            .methodology()
            .attacker_types()
            .next()
    });
    if let Some(attacker_type) = first_attacker_type {
        let edit = vcx.read_entity(&wb, |w, _| {
            toggle_attacker_type_edit(w.workspace().project(), attacker_type)
        });
        assert!(wb.update(vcx, |w, cx| w.apply_edit(&edit, cx)));
        vcx.run_until_parked();

        let filtered_snap = vcx.update(|_, cx| wb.read(cx).status_snapshot(cx));
        assert!(
            filtered_snap.attacker_filtered,
            "excluding an attacker type must activate attacker_filtered hazard"
        );

        // Undo restores default attacker profile.
        vcx.update(|window, cx| {
            wb.update(cx, |w, cx| w.run("undo", window, cx));
        });
        vcx.run_until_parked();
        let restored = vcx.update(|_, cx| wb.read(cx).status_snapshot(cx));
        assert!(!restored.attacker_filtered);
    }

    // Setting read-only and triggering a transient note keeps read-only visible
    // in StatusSnapshot while the note renders separately in the notice bar.
    wb.update(vcx, |w, cx| {
        w.set_read_only(Some("Locked by K. Sato".into()), cx);
    });
    let refused = wb.update(vcx, |w, cx| {
        w.apply_edit(
            &Edit::RenameAsset {
                asset: AssetId::new_v7(),
                name: "Blocked".into(),
            },
            cx,
        )
    });
    assert!(!refused);
    vcx.run_until_parked();

    let (snap_after, note_after) = vcx.update(|_, cx| {
        let w = wb.read(cx);
        (w.status_snapshot(cx), w.note().map(str::to_owned))
    });
    assert_eq!(snap_after.read_only.as_deref(), Some("Locked by K. Sato"));
    assert_eq!(note_after.as_deref(), Some("Locked by K. Sato"));
}

#[gpui::test]
fn bottom_dock_problems_filter_and_keyboard_navigation_opens_target(cx: &mut TestAppContext) {
    let (wb, vcx) = open_workbench(cx, Appearance::Light);
    let bottom = vcx.read_entity(&wb, |w, _| w.bottom_panel());

    // Open bottom dock directly onto Problems tab and focus it.
    vcx.update(|window, cx| {
        wb.update(cx, |w, cx| w.open_bottom_problems(window, cx));
    });
    vcx.run_until_parked();

    let (expected_problems, loaded_problems, active_tab) = vcx.update(|_, cx| {
        let expected = problems(wb.read(cx).workspace());
        let b = bottom.read(cx);
        (expected, b.problems().to_vec(), b.active_tab())
    });
    assert_eq!(active_tab, BottomTab::Problems);
    assert_eq!(loaded_problems.len(), expected_problems.len());

    // Verify severity filters partition all problems cleanly.
    bottom.update(vcx, |b, cx| b.set_filter(ProblemFilter::Errors, cx));
    let err_count = vcx.read_entity(&bottom, |b, _| b.visible_problems().len());
    bottom.update(vcx, |b, cx| b.set_filter(ProblemFilter::Warnings, cx));
    let warn_count = vcx.read_entity(&bottom, |b, _| b.visible_problems().len());
    assert_eq!(err_count + warn_count, expected_problems.len());

    bottom.update(vcx, |b, cx| b.set_filter(ProblemFilter::All, cx));
    vcx.run_until_parked();

    // If there is a problem with a target, keyboard Down + Enter navigates to it.
    if let Some((ix, expected_target)) = expected_problems
        .iter()
        .enumerate()
        .find_map(|(i, p)| p.target.map(|t| (i, t)))
    {
        vcx.update(|window, cx| {
            window.focus(&bottom.read(cx).focus_handle(cx), cx);
        });
        for _ in 0..=ix {
            vcx.simulate_keystrokes("down");
        }
        vcx.run_until_parked();
        assert_eq!(
            vcx.read_entity(&bottom, |b, _| b.selected_problem()),
            Some(ix)
        );
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();

        let inspector_sel = vcx.update(|_, cx| wb.read(cx).inspector().read(cx).selection());
        assert_eq!(inspector_sel, Some(expected_target));
    }
}

#[gpui::test]
fn bottom_dock_changes_tab_tracks_edits_undo_and_read_only(cx: &mut TestAppContext) {
    let (wb, vcx) = open_workbench(cx, Appearance::Dark);
    let bottom = vcx.read_entity(&wb, |w, _| w.bottom_panel());

    bottom.update(vcx, |b, cx| b.set_tab(BottomTab::Changes, cx));
    vcx.run_until_parked();

    let init = vcx.read_entity(&bottom, |b, _| b.changes().clone());
    assert!(!init.unsaved);
    assert!(!init.can_undo);
    assert_eq!(init.current_seq, init.saved_seq);

    // Apply an edit: add a new asset.
    let edit = Edit::AddAsset {
        id: AssetId::new_v7(),
        name: "Session key".into(),
        properties: vec![0],
    };
    assert!(wb.update(vcx, |w, cx| w.apply_edit(&edit, cx)));
    vcx.run_until_parked();

    let after_edit = vcx.read_entity(&bottom, |b, _| b.changes().clone());
    assert!(after_edit.unsaved);
    assert!(after_edit.can_undo);
    assert!(after_edit.current_seq > after_edit.saved_seq);

    // Undo updates redo availability in the Changes tab.
    vcx.update(|window, cx| {
        wb.update(cx, |w, cx| w.run("undo", window, cx));
    });
    vcx.run_until_parked();
    let after_undo = vcx.read_entity(&bottom, |b, _| b.changes().clone());
    assert!(after_undo.can_redo);

    // Read-only propagates into Changes tab.
    wb.update(vcx, |w, cx| {
        w.set_read_only(Some("Expired license".into()), cx);
    });
    vcx.run_until_parked();
    let after_ro = vcx.read_entity(&bottom, |b, _| b.changes().clone());
    assert_eq!(after_ro.read_only.as_deref(), Some("Expired license"));
}

#[gpui::test]
fn overview_tab_renders_process_map_risks_and_refreshes_on_edit(cx: &mut TestAppContext) {
    let (wb, vcx) = open_workbench(cx, Appearance::Light);
    vcx.run_until_parked();

    let ov_tab = vcx
        .read_entity(&wb, |w, _| w.overview_tab())
        .expect("overview tab is open at start");

    let (expected_ov, expected_pm, tab_ov, tab_pm) = vcx.update(|_, cx| {
        let ws = wb.read(cx).workspace();
        let tab = ov_tab.read(cx);
        (
            overview(ws),
            process_map(ws, 0),
            tab.overview().clone(),
            tab.process_boxes().to_vec(),
        )
    });
    assert_eq!(tab_ov, expected_ov);
    assert_eq!(tab_pm, expected_pm);
    assert!(!tab_pm.is_empty());

    // Switch to dark theme and verify rendering stays clean.
    vcx.update(|window, cx| {
        wb.update(cx, |w, cx| w.run("toggle-theme", window, cx));
    });
    vcx.run_until_parked();

    // Add an asset and confirm OverviewTab refreshes its counts live.
    let before_assets = vcx.read_entity(&wb, |w, _| w.workspace().project().asset_count());
    assert!(wb.update(vcx, |w, cx| {
        w.apply_edit(
            &Edit::AddAsset {
                id: AssetId::new_v7(),
                name: "Telemetry token".into(),
                properties: vec![0],
            },
            cx,
        )
    }));
    vcx.run_until_parked();

    let updated_ov = vcx.update(|_, cx| {
        assert_eq!(
            wb.read(cx).workspace().project().asset_count(),
            before_assets + 1
        );
        (
            overview(wb.read(cx).workspace()),
            ov_tab.read(cx).overview().clone(),
        )
    });
    assert_eq!(updated_ov.0, updated_ov.1);
}

#[gpui::test]
fn table_tab_shows_v3_breadcrumb_and_reports_selection_filter_telemetry(cx: &mut TestAppContext) {
    let (wb, vcx) = open_workbench(cx, Appearance::Light);
    vcx.run_until_parked();

    // Open project-level Damage scenarios table.
    let damage_key = ExplorerKey::Folder(Owner::Project, Folder::Damage);
    vcx.update(|window, cx| {
        wb.update(cx, |w, cx| w.open(damage_key, window, cx));
    });
    vcx.run_until_parked();

    let tab = vcx
        .read_entity(&wb, |w, _| w.table_tab(damage_key))
        .expect("damage table tab opened");
    let crumbs: Vec<String> = vcx.read_entity(&tab, |t, _| {
        t.breadcrumb().iter().map(ToString::to_string).collect()
    });
    assert_eq!(
        crumbs.len(),
        3,
        "expected [Project, Scope, Table]: {crumbs:?}"
    );

    // Status bar telemetry reflects active table row count.
    let snap = vcx.update(|_, cx| wb.read(cx).status_snapshot(cx));
    let telem = snap.table.expect("active table telemetry");
    assert!(telem.total_rows > 0);
    assert_eq!(telem.shown_rows, telem.total_rows);
    assert!(!telem.filtered);

    // Focus table and press Down to select row 0 -> selected_rows becomes 1.
    vcx.update(|window, cx| {
        window.focus(&tab.read(cx).focus_handle(cx), cx);
    });
    vcx.simulate_keystrokes("down");
    vcx.run_until_parked();
    let snap_sel = vcx.update(|_, cx| wb.read(cx).status_snapshot(cx));
    assert_eq!(snap_sel.table.expect("telemetry").selected_rows, 1);

    // Filtering by an unmatched string flips filtered == true and shown_rows == 0.
    let name_col = TableId::Damage
        .columns()
        .iter()
        .find(|c| c.key == "name")
        .expect("damage name column")
        .key;
    tab.update(vcx, |t, cx| {
        t.set_column_filter_query(name_col, "zzz-no-match-zzz", cx);
    });
    vcx.run_until_parked();
    let snap_flt = vcx.update(|_, cx| wb.read(cx).status_snapshot(cx));
    let flt = snap_flt.table.expect("telemetry");
    assert!(flt.filtered);
    assert_eq!(flt.shown_rows, 0);

    // Also open a system-scoped Assets table and check its breadcrumb names the system.
    let sys_id = vcx
        .read_entity(&wb, |w, _| system_rows(w.workspace()).first().map(|r| r.id))
        .expect("sample has systems");
    let sys_assets = ExplorerKey::Folder(Owner::System(sys_id), Folder::Assets);
    vcx.update(|window, cx| {
        wb.update(cx, |w, cx| w.open(sys_assets, window, cx));
    });
    vcx.run_until_parked();

    let sys_tab = vcx
        .read_entity(&wb, |w, _| w.table_tab(sys_assets))
        .expect("system assets tab opened");
    let sys_crumbs: Vec<String> = vcx.read_entity(&sys_tab, |t, _| {
        t.breadcrumb().iter().map(ToString::to_string).collect()
    });
    assert_eq!(sys_crumbs.len(), 3);
    assert_ne!(sys_crumbs[1], crumbs[1]);
}

#[gpui::test]
fn explorer_dual_mode_switches_between_project_and_tara_steps(cx: &mut TestAppContext) {
    let (wb, vcx) = open_workbench(cx, Appearance::Light);
    vcx.run_until_parked();

    assert_eq!(
        vcx.read_entity(&wb, |w, _| w.explorer_mode()),
        ExplorerMode::Project
    );

    // Switch to TARA steps mode and confirm step folders appear in process order.
    wb.update(vcx, |w, cx| {
        w.set_explorer_mode(ExplorerMode::TaraSteps, cx);
    });
    vcx.run_until_parked();

    assert_eq!(
        vcx.read_entity(&wb, |w, _| w.explorer_mode()),
        ExplorerMode::TaraSteps
    );
    let tara_rows = vcx.read_entity(&wb, |w, cx| w.explorer_row_count(cx));
    assert!(
        tara_rows >= 8,
        "TARA steps mode must list root + TARA process step folders (got {tara_rows})"
    );

    // Switch back to Project mode and confirm it still renders cleanly.
    wb.update(vcx, |w, cx| {
        w.set_explorer_mode(ExplorerMode::Project, cx);
    });
    vcx.run_until_parked();
    assert_eq!(
        vcx.read_entity(&wb, |w, _| w.explorer_mode()),
        ExplorerMode::Project
    );
}

#[gpui::test]
fn command_palette_v3_supports_commands_only_prefix_and_sections(cx: &mut TestAppContext) {
    let (wb, vcx) = open_workbench(cx, Appearance::Light);
    vcx.run_until_parked();

    let all = vcx.read_entity(&wb, |w, _| {
        let cat = Catalog::load(Language::En);
        palette_entries(Some(w.workspace()), &cat, cfg!(target_os = "macos"))
    });
    assert!(all.iter().any(|e| e.section() == PaletteSection::Elements));
    assert!(all.iter().any(|e| e.section() == PaletteSection::Commands));

    let cmds = search(&all, ">", 20);
    assert!(!cmds.is_empty());
    assert!(cmds.iter().all(|e| {
        matches!(e.target, PaletteTarget::Command(_)) && e.section() == PaletteSection::Commands
    }));

    let save_cmds = search(&all, ">save", 10);
    assert!(!save_cmds.is_empty());
    assert!(
        save_cmds
            .iter()
            .all(|e| matches!(e.target, PaletteTarget::Command(_)))
    );
}

#[gpui::test]
fn tree_tab_renders_canvas_display_list_syncs_inspector_zoom_and_edits(cx: &mut TestAppContext) {
    let (wb, vcx) = open_workbench(cx, Appearance::Light);
    vcx.run_until_parked();

    let (tree_id, root_id) = vcx
        .read_entity(&wb, |w, _| {
            w.workspace()
                .project()
                .attack_trees()
                .next()
                .and_then(|(_, tid, tree)| Some((tid, tree.id_of(tree.root())?)))
        })
        .expect("sample project has an attack tree");

    vcx.update(|window, cx| {
        wb.update(cx, |w, cx| {
            w.open_target(Selection::Tree(tree_id), window, cx);
        });
    });
    vcx.run_until_parked();

    let tree_tab = vcx
        .read_entity(&wb, |w, cx| w.active_tree_tab(cx))
        .expect("opening Selection::Tree activates TreeTab");

    let (initial_nodes, list, initial_zoom) = vcx.read_entity(&tree_tab, |t, _| {
        (t.node_count(), t.display_list(), t.zoom_percent())
    });
    assert!(initial_nodes >= 2);
    assert!(
        list.items
            .iter()
            .any(|i| matches!(i, Item::Rect { node: Some(_), .. })),
        "display list must contain laid-out node rects"
    );
    assert!(
        list.items.iter().any(|i| matches!(i, Item::Curve { .. })),
        "display list must contain cubic Bezier edges"
    );

    // Status bar reports live zoom percentage when TreeTab is active.
    let snap = vcx.read_entity(&wb, |w, cx| w.status_snapshot(cx));
    assert_eq!(snap.tree_zoom, Some(initial_zoom));

    // Zooming updates both TreeTab and StatusSnapshot.
    tree_tab.update(vcx, |t, cx| t.zoom_in(cx));
    vcx.run_until_parked();
    let zoomed = vcx.read_entity(&tree_tab, |t, _| t.zoom_percent());
    assert!(zoomed > initial_zoom);
    assert_eq!(
        vcx.read_entity(&wb, |w, cx| w.status_snapshot(cx))
            .tree_zoom,
        Some(zoomed)
    );

    // Selecting a node on the canvas syncs the Inspector to Selection::TreeNode.
    tree_tab.update(vcx, |t, cx| t.select_node(root_id, cx));
    vcx.run_until_parked();
    let insp_sel = vcx.read_entity(&wb, |w, cx| w.inspector().read(cx).selection());
    assert_eq!(insp_sel, Some(Selection::TreeNode(tree_id, root_id)));

    // Adding a child step updates the scene live, and Undo reverts it cleanly.
    tree_tab.update(vcx, |t, cx| {
        t.add_child(None, "Inject diagnostic frame", cx)
    });
    vcx.run_until_parked();
    assert_eq!(
        vcx.read_entity(&tree_tab, |t, _| t.node_count()),
        initial_nodes + 1
    );

    vcx.update(|window, cx| {
        wb.update(cx, |w, cx| w.run("undo", window, cx));
    });
    vcx.run_until_parked();
    assert_eq!(
        vcx.read_entity(&tree_tab, |t, _| t.node_count()),
        initial_nodes
    );
}

#[gpui::test]
fn tree_tab_keyboard_navigation_moves_selection_and_pans(cx: &mut TestAppContext) {
    use aegis_canvas::Direction;
    let (wb, vcx) = open_workbench(cx, Appearance::Light);
    vcx.run_until_parked();
    let tree_id = vcx
        .read_entity(&wb, |w, _| {
            w.workspace()
                .project()
                .attack_trees()
                .next()
                .map(|(_, id, _)| id)
        })
        .expect("sample has a tree");
    vcx.update(|window, cx| {
        wb.update(cx, |w, cx| {
            w.open_target(Selection::Tree(tree_id), window, cx)
        });
    });
    vcx.run_until_parked();
    let tab = vcx
        .read_entity(&wb, |w, cx| w.active_tree_tab(cx))
        .expect("tree tab");
    tab.update(vcx, |t, cx| t.navigate(Direction::Right, cx));
    vcx.run_until_parked();
    let first = vcx.read_entity(&tab, |t, _| t.selected_node());
    assert!(first.is_some());
    tab.update(vcx, |t, cx| t.navigate(Direction::Left, cx));
    vcx.run_until_parked();
    let back = vcx.read_entity(&tab, |t, _| t.selected_node());
    assert_ne!(first, back);
    let z = vcx.read_entity(&tab, |t, _| t.zoom_percent());
    tab.update(vcx, |t, cx| t.zoom_out(cx));
    assert!(vcx.read_entity(&tab, |t, _| t.zoom_percent()) < z);
}

#[gpui::test]
fn tree_tab_sibling_insert_and_reorder_undo(cx: &mut TestAppContext) {
    use aegis_canvas::Direction;
    let (wb, vcx) = open_workbench(cx, Appearance::Light);
    vcx.run_until_parked();
    let tree_id = vcx
        .read_entity(&wb, |w, _| {
            w.workspace()
                .project()
                .attack_trees()
                .next()
                .map(|(_, id, _)| id)
        })
        .expect("tree");
    vcx.update(|window, cx| {
        wb.update(cx, |w, cx| {
            w.open_target(Selection::Tree(tree_id), window, cx)
        });
    });
    vcx.run_until_parked();
    let tab = vcx
        .read_entity(&wb, |w, cx| w.active_tree_tab(cx))
        .expect("tab");
    tab.update(vcx, |t, cx| t.navigate(Direction::Right, cx));
    let n = vcx.read_entity(&tab, |t, _| t.node_count());
    tab.update(vcx, |t, cx| t.add_sibling("Sibling step", cx));
    vcx.run_until_parked();
    assert_eq!(vcx.read_entity(&tab, |t, _| t.node_count()), n + 1);
    tab.update(vcx, |t, cx| t.move_selected(1, cx));
    vcx.run_until_parked();
    vcx.update(|window, cx| {
        wb.update(cx, |w, cx| {
            w.run("undo", window, cx);
            w.run("undo", window, cx);
        });
    });
    vcx.run_until_parked();
    assert_eq!(vcx.read_entity(&tab, |t, _| t.node_count()), n);
}

#[gpui::test]
fn reports_tab_form_drives_the_live_preview(cx: &mut TestAppContext) {
    use aegis_client::report::{Classification, ReportLanguage};
    let (wb, vcx) = open_workbench(cx, Appearance::Light);
    vcx.run_until_parked();
    assert!(vcx.read_entity(&wb, |w, _| w.reports_tab().is_none()));
    vcx.update(|window, cx| wb.update(cx, |w, cx| w.run("show-reports", window, cx)));
    vcx.run_until_parked();
    let tab = vcx
        .read_entity(&wb, |w, _| w.reports_tab().cloned())
        .expect("reports tab");
    let titles = |vcx: &mut VisualTestContext| {
        vcx.read_entity(&tab, |t, _| {
            t.preview()
                .sections
                .iter()
                .map(|s| s.title.clone())
                .collect::<Vec<_>>()
        })
    };
    let all = titles(vcx);
    assert!(all.len() > 3, "{all:?}");
    let risk_rows = vcx.read_entity(&tab, |t, _| {
        t.preview().sections.iter().map(|s| s.rows).sum::<usize>()
    });
    assert!(risk_rows > 0);

    tab.update(vcx, |t, cx| t.set_section("risks", false, cx));
    tab.update(vcx, |t, cx| t.set_section("attack_trees", false, cx));
    let fewer = titles(vcx);
    assert!(fewer.len() < all.len(), "{fewer:?} vs {all:?}");

    tab.update(vcx, |t, cx| {
        t.set_language(ReportLanguage::Japanese, cx);
        t.set_classification(Classification::Secret, cx);
    });
    let (lang, mark) = vcx.read_entity(&tab, |t, _| {
        (t.profile().language, t.profile().branding.classification)
    });
    assert_eq!(lang, ReportLanguage::Japanese);
    assert_eq!(mark, Classification::Secret);
    assert_ne!(titles(vcx), fewer, "language changes the headings");

    // Showing the tab again reuses it; closing it forgets it.
    vcx.update(|window, cx| wb.update(cx, |w, cx| w.run("show-reports", window, cx)));
    vcx.run_until_parked();
    vcx.update(|window, cx| wb.update(cx, |w, cx| w.run("close-tab", window, cx)));
    vcx.run_until_parked();
    assert!(vcx.read_entity(&wb, |w, _| w.reports_tab().is_none()));
}

#[gpui::test]
fn analysis_tabs_edit_attacker_profile_and_conditions_with_undo(cx: &mut TestAppContext) {
    use aegis_client::attacker_profile::{reset_edit, toggle_attacker_type_edit};
    let (wb, vcx) = open_workbench(cx, Appearance::Light);
    vcx.run_until_parked();
    let condition = aegis_model::ConditionId::new_v7();
    vcx.update(|window, cx| {
        wb.update(cx, |w, cx| {
            assert!(w.apply_edit(
                &Edit::AddCondition {
                    id: condition,
                    name: "Debug port fitted".into(),
                },
                cx,
            ));
            for folder in [Folder::Configurations, Folder::AttackerProfile] {
                w.open(ExplorerKey::Folder(Owner::Project, folder), window, cx);
            }
        });
    });
    vcx.run_until_parked();
    let tab = vcx
        .read_entity(&wb, |w, _| {
            w.analysis_tab(AnalysisPage::AttackerProfile).cloned()
        })
        .expect("attacker profile tab");
    let config = vcx
        .read_entity(&wb, |w, _| {
            w.analysis_tab(AnalysisPage::Configurations).cloned()
        })
        .expect("configurations tab");
    assert_ne!(tab.entity_id(), config.entity_id());
    let (ty, was) = vcx.read_entity(&tab, |t, _| {
        let c = &t.views().attacker.attacker_types[0];
        (c.attacker_type, c.included)
    });
    tab.update(vcx, |t, cx| t.run(|p| toggle_attacker_type_edit(p, ty), cx));
    vcx.run_until_parked();
    let now = vcx.read_entity(&tab, |t, _| t.views().attacker.attacker_types[0].included);
    assert_ne!(now, was);
    assert!(!vcx.read_entity(&tab, |t, _| t.views().attacker.is_default));

    // Undo from the workbench refreshes the tab it did not skip.
    vcx.update(|window, cx| wb.update(cx, |w, cx| w.run("undo", window, cx)));
    vcx.run_until_parked();
    let undone = vcx.read_entity(&tab, |t, _| t.views().attacker.attacker_types[0].included);
    assert_eq!(undone, was);

    tab.update(vcx, |t, cx| t.run(|_| reset_edit(), cx));
    assert!(vcx.read_entity(&tab, |t, _| t.views().attacker.is_default));

    let present = |vcx: &mut VisualTestContext| {
        vcx.read_entity(&config, |t, _| {
            t.views()
                .configuration
                .rows
                .iter()
                .find(|r| r.id == condition)
                .expect("test condition")
                .present
        })
    };
    let before = present(vcx);
    config.update(vcx, |t, cx| t.set_condition(condition, !before, cx));
    assert_eq!(present(vcx), !before);
    vcx.update(|window, cx| wb.update(cx, |w, cx| w.run("undo", window, cx)));
    vcx.run_until_parked();
    assert_eq!(present(vcx), before);
}

#[gpui::test]
fn project_settings_navigation_preserves_risks_and_workspace_replacement_closes_tabs(
    cx: &mut TestAppContext,
) {
    let (wb, vcx) = open_workbench(cx, Appearance::Light);
    let model = |vcx: &mut VisualTestContext| {
        vcx.read_entity(&wb, |w, _| {
            let ws = w.workspace();
            let project = ws.project();
            let risks = [
                "Spoof a remote command to the TCU",
                "Tamper with the TCU firmware image",
            ]
            .map(|name| {
                let (_, id, _) = project
                    .threat_scenarios()
                    .find(|(_, _, threat)| threat.name() == name)
                    .expect("known sample threat");
                (
                    project.evaluate_risk(id).expect("inherent risk"),
                    project.evaluate_residual_risk(id).expect("residual risk"),
                )
            });
            (
                ws.confirmed_seq(),
                project.snapshot_digest().expect("digest"),
                risks,
            )
        })
    };
    let before = model(vcx);
    vcx.update(|window, cx| wb.update(cx, |w, cx| w.run("show-settings", window, cx)));
    vcx.run_until_parked();
    let settings = vcx
        .read_entity(&wb, |w, _| w.project_settings_tab().cloned())
        .expect("project settings tab");
    assert_eq!(model(vcx), before);

    let language_tags = |vcx: &mut VisualTestContext| {
        vcx.read_entity(&wb, |w, _| w.workspace().project().languages().to_vec())
    };
    let original = language_tags(vcx);
    vcx.update(|_, cx| {
        wb.update(cx, |w, cx| {
            assert!(w.apply_edit(
                &Edit::SetProjectLanguages {
                    langs: vec![" en ".into(), "ja".into()],
                },
                cx
            ));
        })
    });
    assert_eq!(
        language_tags(vcx)
            .iter()
            .map(AsRef::as_ref)
            .collect::<Vec<&str>>(),
        ["en", "ja"]
    );
    assert_eq!(model(vcx).2, before.2);
    vcx.update(|window, cx| wb.update(cx, |w, cx| w.run("undo", window, cx)));
    assert_eq!(language_tags(vcx), original);
    assert_eq!(model(vcx).2, before.2);

    vcx.update(|window, cx| {
        wb.update(cx, |w, cx| {
            for folder in [Folder::Configurations, Folder::AttackerProfile] {
                w.open(ExplorerKey::Folder(Owner::Project, folder), window, cx);
            }
            let methodology = w.workspace().project().methodology().clone();
            let project = aegis_model::Project::new(methodology);
            w.show_project(project, "Replacement project", None, window, cx);
        });
    });
    vcx.run_until_parked();
    vcx.read_entity(&wb, |w, cx| {
        assert_eq!(w.project_name(), "Replacement project");
        assert!(w.project_settings_tab().is_none());
        assert!(w.analysis_tab(AnalysisPage::Configurations).is_none());
        assert!(w.analysis_tab(AnalysisPage::AttackerProfile).is_none());
        for folder in [
            Folder::ProjectSettings,
            Folder::Configurations,
            Folder::AttackerProfile,
        ] {
            assert!(!w.has_tab(ExplorerKey::Folder(Owner::Project, folder), cx));
        }
    });
    vcx.update(|window, cx| wb.update(cx, |w, cx| w.run("show-settings", window, cx)));
    let reopened = vcx
        .read_entity(&wb, |w, _| w.project_settings_tab().map(|t| t.entity_id()))
        .expect("replacement project settings tab");
    assert_ne!(reopened, settings.entity_id());
}

#[gpui::test]
fn item_definition_folder_opens_the_schematic_and_it_follows_edits(cx: &mut TestAppContext) {
    let (wb, vcx) = open_workbench(cx, Appearance::Light);
    vcx.run_until_parked();
    let key = ExplorerKey::Folder(Owner::Project, Folder::ItemDefinition);
    vcx.update(|window, cx| wb.update(cx, |w, cx| w.open(key, window, cx)));
    vcx.run_until_parked();
    let tab = vcx
        .read_entity(&wb, |w, _| w.item_tab(key).cloned())
        .expect("item tab");
    let (parts, flows, items) = vcx.read_entity(&tab, |t, _| {
        let d = t.diagram().expect("the sample has components");
        (d.components, d.flows, d.list.len())
    });
    assert!(parts > 0 && items > parts, "{parts} {items}");
    let expected = vcx.read_entity(&wb, |w, _| w.workspace().project().components().count());
    assert_eq!(parts, expected);

    vcx.update(|_, cx| {
        wb.update(cx, |w, cx| {
            let id = aegis_model::ComponentId::new_v7();
            let edit = Edit::AddComponent {
                id,
                name: "Gateway".into(),
                parent: None,
            };
            assert!(w.apply_edit(&edit, cx));
        })
    });
    vcx.run_until_parked();
    let after = vcx.read_entity(&tab, |t, _| t.diagram().map(|d| (d.components, d.flows)));
    assert_eq!(after, Some((parts + 1, flows)));
}

#[gpui::test]
fn tree_tab_library_drawer_searches_and_inserts_with_undo(cx: &mut TestAppContext) {
    let (wb, vcx) = open_workbench(cx, Appearance::Light);
    vcx.run_until_parked();
    let tree_id = vcx
        .read_entity(&wb, |w, _| {
            w.workspace()
                .project()
                .attack_trees()
                .next()
                .map(|(_, id, _)| id)
        })
        .expect("tree");
    vcx.update(|window, cx| {
        wb.update(cx, |w, cx| {
            w.open_target(Selection::Tree(tree_id), window, cx)
        });
    });
    vcx.run_until_parked();
    let tab = vcx
        .read_entity(&wb, |w, cx| w.active_tree_tab(cx))
        .expect("tab");
    assert!(vcx.read_entity(&tab, |t, _| t.library().is_none()));
    tab.update(vcx, |t, cx| t.toggle_library(cx));
    let all = vcx.read_entity(&tab, |t, _| {
        t.library().expect("open").rows(&english()).len()
    });
    assert!(all > 1, "the demo pack lists items");

    tab.update(vcx, |t, cx| t.library_search("zzz-no-such-item", cx));
    assert_eq!(
        vcx.read_entity(&tab, |t, _| t.library().unwrap().rows(&english()).len()),
        0
    );
    tab.update(vcx, |t, cx| t.library_search("", cx));
    assert_eq!(
        vcx.read_entity(&tab, |t, _| t.library().unwrap().rows(&english()).len()),
        all
    );

    let n = vcx.read_entity(&tab, |t, _| t.node_count());
    tab.update(vcx, |t, cx| {
        t.library_pick(Some(0), cx);
        t.insert_library(cx);
    });
    vcx.run_until_parked();
    assert!(vcx.read_entity(&tab, |t, _| t.node_count()) > n);

    vcx.update(|window, cx| wb.update(cx, |w, cx| w.run("undo", window, cx)));
    vcx.run_until_parked();
    assert_eq!(vcx.read_entity(&tab, |t, _| t.node_count()), n);

    tab.update(vcx, |t, cx| t.toggle_library(cx));
    assert!(vcx.read_entity(&tab, |t, _| t.library().is_none()));
}

#[gpui::test]
fn open_beside_puts_the_tab_in_a_new_group_to_the_right(cx: &mut TestAppContext) {
    let (wb, vcx) = open_workbench(cx, Appearance::Light);
    vcx.run_until_parked();
    let tree_id = vcx
        .read_entity(&wb, |w, _| {
            w.workspace()
                .project()
                .attack_trees()
                .next()
                .map(|(_, id, _)| id)
        })
        .expect("tree");
    vcx.update(|window, cx| {
        wb.update(cx, |w, cx| {
            w.open_target(Selection::Tree(tree_id), window, cx)
        });
    });
    vcx.run_until_parked();
    assert_eq!(vcx.read_entity(&wb, |w, cx| w.center_group_count(cx)), 1);

    let problems = ExplorerKey::Folder(Owner::Project, Folder::Problems);
    vcx.update(|window, cx| wb.update(cx, |w, cx| w.open_beside(problems, window, cx)));
    vcx.run_until_parked();
    assert_eq!(vcx.read_entity(&wb, |w, cx| w.center_group_count(cx)), 2);
    // The tree tab is still open and still the active tab of the first group.
    assert!(
        vcx.read_entity(&wb, |w, cx| w.active_tree_tab(cx))
            .is_some()
    );
}

#[gpui::test]
fn inspector_if_switched_off_card_previews_and_applies_with_undo(cx: &mut TestAppContext) {
    let (wb, vcx) = open_workbench(cx, Appearance::Light);
    vcx.run_until_parked();
    let id = aegis_model::ConditionId::new_v7();
    vcx.update(|_, cx| {
        wb.update(cx, |w, cx| {
            let edit = Edit::AddCondition {
                id,
                name: "Debug port fitted".into(),
            };
            assert!(w.apply_edit(&edit, cx));
        })
    });
    vcx.update(|_, cx| {
        wb.update(cx, |w, cx| {
            w.select_element(Some(Selection::Condition(id)), cx)
        })
    });
    vcx.run_until_parked();
    let inspector = vcx.read_entity(&wb, |w, _| w.inspector().clone());
    assert!(vcx.read_entity(&inspector, |i, _| i.if_switched_off().is_some()));

    inspector.update(vcx, |i, cx| i.switch_off(cx));
    vcx.run_until_parked();
    assert!(vcx.read_entity(&inspector, |i, _| i.if_switched_off().is_none()));
    let present = vcx.read_entity(&wb, |w, _| {
        let p = w.workspace().project();
        p.condition(p.condition_idx(&id).unwrap())
            .unwrap()
            .present()
    });
    assert!(!present);

    vcx.update(|window, cx| wb.update(cx, |w, cx| w.run("undo", window, cx)));
    vcx.run_until_parked();
    assert!(vcx.read_entity(&inspector, |i, _| i.if_switched_off().is_some()));
}

#[gpui::test]
fn status_bar_risk_pill_filters_risks_table_by_exact_residual_level(cx: &mut TestAppContext) {
    let (wb, vcx) = open_workbench(cx, Appearance::Light);
    vcx.run_until_parked();

    let pill = vcx
        .read_entity(&wb, |w, cx| w.status_snapshot(cx).risk_pills)
        .into_iter()
        .find(|p| p.count > 0)
        .expect("sample has at least one rated residual risk");

    vcx.update(|window, cx| {
        wb.update(cx, |w, cx| w.open_risks_filtered(&pill.label, window, cx));
    });
    vcx.run_until_parked();

    let risks_key = ExplorerKey::Folder(Owner::Project, Folder::Risks);
    let tab = vcx
        .read_entity(&wb, |w, _| w.table_tab(risks_key))
        .expect("risks table opened");

    let (shown, after_texts, active) = vcx.read_entity(&tab, |t, _| {
        let after_ix = TableId::Risks
            .columns()
            .iter()
            .position(|c| c.key == "after")
            .expect("after column exists");
        let texts: Vec<String> = (0..t.visible_row_count())
            .filter_map(|r| {
                t.displayed_row(r)
                    .and_then(|row| row.cells.get(after_ix))
                    .map(|c| c.text.clone())
            })
            .collect();
        (t.visible_row_count(), texts, t.filters().is_active())
    });
    assert!(active);
    assert_eq!(shown, pill.count);
    assert!(after_texts.iter().all(|t| t == &pill.label));

    // Clicking the same risk pill again toggles the filter back off.
    vcx.update(|window, cx| {
        wb.update(cx, |w, cx| w.open_risks_filtered(&pill.label, window, cx));
    });
    vcx.run_until_parked();
    let (unfiltered_active, unfiltered_rows) = vcx.read_entity(&tab, |t, _| {
        (t.filters().is_active(), t.visible_row_count())
    });
    assert!(!unfiltered_active);
    assert!(unfiltered_rows >= shown);
}

#[gpui::test]
fn status_bar_tree_zoom_reset_restores_100_percent(cx: &mut TestAppContext) {
    let (wb, vcx) = open_workbench(cx, Appearance::Light);
    vcx.run_until_parked();

    let tree_id = vcx
        .read_entity(&wb, |w, _| {
            w.workspace()
                .project()
                .attack_trees()
                .next()
                .map(|(_, id, _)| id)
        })
        .expect("sample has a tree");
    vcx.update(|window, cx| {
        wb.update(cx, |w, cx| {
            w.open_target(Selection::Tree(tree_id), window, cx)
        });
    });
    vcx.run_until_parked();

    let tab = vcx
        .read_entity(&wb, |w, cx| w.active_tree_tab(cx))
        .expect("active tree tab");
    tab.update(vcx, |t, cx| {
        while t.zoom_percent() <= 100 {
            t.zoom_in(cx);
        }
    });
    vcx.run_until_parked();
    assert!(vcx.read_entity(&tab, |t, _| t.zoom_percent()) > 100);

    wb.update(vcx, |w, cx| w.reset_active_tree_zoom(cx));
    vcx.run_until_parked();
    assert_eq!(vcx.read_entity(&tab, |t, _| t.zoom_percent()), 100);
    assert_eq!(
        vcx.read_entity(&wb, |w, cx| w.status_snapshot(cx))
            .tree_zoom,
        Some(100)
    );
}

#[gpui::test]
fn reports_tab_system_scope_and_exports_write_valid_files(cx: &mut TestAppContext) {
    use aegis_client::report::{ExportKind, ReportOptions};

    let (wb, vcx) = open_workbench(cx, Appearance::Light);
    vcx.run_until_parked();

    vcx.update(|window, cx| wb.update(cx, |w, cx| w.run("show-reports", window, cx)));
    vcx.run_until_parked();
    let tab = vcx
        .read_entity(&wb, |w, _| w.reports_tab().cloned())
        .expect("reports tab");

    let systems = vcx.read_entity(&wb, |w, _| w.system_names());
    assert!(!systems.is_empty(), "sample project has systems");
    let first_sys = systems[0].clone();

    tab.update(vcx, |t, cx| t.toggle_system(&first_sys, cx));
    vcx.run_until_parked();
    assert_eq!(
        vcx.read_entity(&tab, |t, _| t.profile().filters.systems.clone()),
        vec![first_sys.clone()]
    );

    tab.update(vcx, |t, cx| t.clear_systems(cx));
    vcx.run_until_parked();
    assert!(vcx.read_entity(&tab, |t, _| t.profile().filters.systems.is_empty()));

    tab.update(vcx, |t, cx| t.toggle_system("Missing fixture system", cx));
    vcx.read_entity(&tab, |t, _| {
        assert!(t.preview().title.contains("Missing fixture system"));
        assert!(t.preview().sections.is_empty());
        assert_eq!(t.profile().filters.systems, ["Missing fixture system"]);
    });
    let stale = ReportOptions {
        profile: vcx.read_entity(&tab, |t, _| t.profile().clone()),
        ..ReportOptions::default()
    };
    tab.update(vcx, |t, cx| t.clear_systems(cx));

    let dir = std::env::temp_dir().join(format!("aegis-reports-export-{}", AssetId::new_v7()));
    std::fs::create_dir_all(&dir).expect("create temp export dir");
    let folder = dir.join("saved");
    let other = dir.join("other");
    let refused = dir.join("refused.html");
    let mut opts = ReportOptions {
        profile: vcx.read_entity(&tab, |t, _| t.profile().clone()),
        ..ReportOptions::default()
    };
    opts.profile.filters.systems.push(first_sys.clone());
    let refusal = vcx.read_entity(&wb, |w, _| {
        w.export_report_to_path(ExportKind::Report, &opts, &refused)
    });
    assert!(
        refusal
            .expect_err("unsaved project")
            .contains("Save the project")
    );
    assert!(!refused.exists());
    vcx.update(|window, cx| {
        wb.update(cx, |w, cx| {
            w.save_as(&folder, window, cx).expect("save fixture");
            w.save_as(&other, window, cx)
                .expect("save alternate folder");
            w.open_folder(&folder, window, cx).expect("open fixture");
            assert!(w.reports_tab().is_none());
        })
    });
    let refusal = vcx.read_entity(&wb, |w, _| {
        w.export_report_to_path(ExportKind::Report, &stale, &refused)
    });
    assert!(
        refusal
            .expect_err("stale scope")
            .contains("Missing fixture system")
    );
    assert!(!refused.exists());

    for (kind, prefix) in [
        (ExportKind::Report, "<"),
        (ExportKind::ReportPdf, "%PDF"),
        (ExportKind::ReportXlsx, "PK"),
    ] {
        let out = dir.join(format!("report.{}", kind.extension()));
        let written = vcx
            .read_entity(&wb, |w, _| w.export_report_to_path(kind, &opts, &out))
            .expect("export succeeds");
        let bytes = std::fs::read(&out).expect("read exported file");
        assert_eq!(written, bytes.len());
        assert!(
            bytes.starts_with(prefix.as_bytes()),
            "{:?} output should start with {prefix:?}",
            kind
        );
    }

    let csv_out = dir.join("risks.csv");
    let csv_len = vcx
        .read_entity(&wb, |w, _| {
            w.export_report_to_path(ExportKind::RiskRegister, &opts, &csv_out)
        })
        .expect("csv export succeeds");
    let csv_text = std::fs::read_to_string(&csv_out).expect("read csv");
    assert_eq!(csv_len, csv_text.len());
    let digest = vcx.read_entity(&wb, |w, _| {
        w.workspace().project().snapshot_digest().expect("digest")
    });
    assert!(csv_text.contains("Saved snapshot"));
    assert!(csv_text.contains(&digest));
    assert!(csv_text.contains(&first_sys));

    let prompt = |vcx: &mut VisualTestContext| {
        vcx.update(|window, cx| {
            wb.update(cx, |w, cx| {
                w.export_report(ExportKind::RiskRegister, opts.clone(), window, cx);
            })
        });
        vcx.run_until_parked();
    };
    prompt(vcx);
    vcx.simulate_new_path_selection(|_| None);
    vcx.run_until_parked();
    assert!(!folder.join("saved.csv").exists());
    assert_eq!(
        std::fs::read_to_string(&csv_out).expect("read csv"),
        csv_text
    );

    prompt(vcx);
    vcx.update(|window, cx| {
        wb.update(cx, |w, cx| {
            w.open_folder(&other, window, cx).expect("switch folder");
            w.open_folder(&folder, window, cx).expect("reopen fixture");
        })
    });
    vcx.simulate_new_path_selection(|_| Some(refused.clone()));
    vcx.run_until_parked();
    assert!(!refused.exists(), "a replacement invalidates the picker");

    prompt(vcx);
    let reopened = dir.join("reopened.csv");
    vcx.simulate_new_path_selection(|_| Some(reopened.clone()));
    vcx.run_until_parked();
    let reopened_csv = std::fs::read_to_string(&reopened).expect("picked export");
    assert!(reopened_csv.contains("Saved snapshot"));
    assert!(reopened_csv.contains(&digest));

    assert!(wb.update(vcx, |w, cx| w.apply_edit(
        &Edit::AddAsset {
            id: AssetId::new_v7(),
            name: "Unsaved report edit".into(),
            properties: vec![0],
        },
        cx
    )));
    let refusal = vcx.read_entity(&wb, |w, _| {
        w.export_report_to_path(ExportKind::Report, &opts, &refused)
    });
    assert!(
        refusal
            .expect_err("unsaved edit")
            .contains("Save the project")
    );
    assert!(!refused.exists());

    let _ = std::fs::remove_dir_all(&dir);
}

/// Opens the sample's first attack tree with the keyboard on the canvas.
fn focused_tree_tab(
    cx: &mut TestAppContext,
) -> (
    Entity<Workbench>,
    Entity<aegis_workbench::app::TreeTab>,
    &mut VisualTestContext,
) {
    let (wb, vcx) = open_workbench(cx, Appearance::Light);
    vcx.run_until_parked();
    let tree_id = vcx
        .read_entity(&wb, |w, _| {
            w.workspace()
                .project()
                .attack_trees()
                .next()
                .map(|(_, id, _)| id)
        })
        .expect("sample has a tree");
    vcx.update(|window, cx| {
        wb.update(cx, |w, cx| {
            w.open_target(Selection::Tree(tree_id), window, cx)
        });
    });
    vcx.run_until_parked();
    let tab = vcx
        .read_entity(&wb, |w, cx| w.active_tree_tab(cx))
        .expect("tree tab");
    vcx.update(|window, cx| {
        let handle = tab.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
    });
    vcx.run_until_parked();
    (wb, tab, vcx)
}

#[gpui::test]
fn tree_detail_pins_keep_card_bounds_and_auto_follows_zoom(cx: &mut TestAppContext) {
    use gpui::Modifiers;

    let (wb, tab, vcx) = focused_tree_tab(cx);
    let (tree_id, root, rated_index, rated, factor_count) = vcx.read_entity(&wb, |w, _| {
        let project = w.workspace().project();
        let (_, tree_id, tree) = project.attack_trees().next().expect("sample tree");
        let (index, rated, _) = tree
            .iter()
            .find(|(_, _, n)| n.label() == "Downgrade the connection to 2G")
            .expect("rated sample step");
        (
            tree_id,
            tree.id_of(tree.root()).expect("root"),
            index.index() as u32,
            rated,
            project.methodology().feasibility_factors().len(),
        )
    });
    assert!(factor_count > 0);
    let card: &'static str = format!("tree-committed-node-{rated}").leak();
    let factors: Vec<&'static str> = (0..factor_count)
        .map(|index| &*format!("tree-detail-factor-{rated}-{index}").leak())
        .collect();
    let feasibility: &'static str = format!("tree-detail-feasibility-{rated}-0").leak();
    let root_details: Vec<&'static str> = ["feasibility", "risk"]
        .into_iter()
        .flat_map(|group| {
            (0..2).map(move |index| &*format!("tree-detail-{group}-{root}-{index}").leak())
        })
        .collect();
    let draw = |vcx: &mut VisualTestContext| {
        vcx.run_until_parked();
        vcx.update(|window, cx| window.draw(cx).clear(cx));
    };
    let cycle = |vcx: &mut VisualTestContext| {
        let button = vcx
            .debug_bounds("tree-detail-mode")
            .expect("detail control");
        vcx.simulate_click(button.center(), Modifiers::default());
        draw(vcx);
    };
    let rect = |vcx: &mut VisualTestContext| {
        vcx.read_entity(&tab, |t, _| {
            t.display_list()
                .items
                .into_iter()
                .find_map(|item| match item {
                    Item::Rect {
                        rect,
                        node: Some(v),
                        ..
                    } if v == rated_index => Some(rect),
                    _ => None,
                })
                .expect("rated step in the display list")
        })
    };
    let zoom = |vcx: &mut VisualTestContext| vcx.read_entity(&tab, |t, _| t.zoom_percent());

    tab.update(vcx, |t, cx| t.fit(cx));
    while zoom(vcx) >= 80 {
        tab.update(vcx, |t, cx| t.zoom_out(cx));
    }
    draw(vcx);
    let canvas = vcx.debug_bounds("tree-canvas").expect("canvas");
    let actual = vcx.debug_bounds(card).expect("rated card");
    let projected = rect(vcx);
    for (actual, expected) in [
        (f32::from(actual.left() - canvas.left()), projected.origin.x),
        (f32::from(actual.top() - canvas.top()), projected.origin.y),
        (f32::from(actual.size.width), projected.size.w),
        (f32::from(actual.size.height), projected.size.h),
    ] {
        assert!((actual - expected).abs() <= 1.0, "{actual} vs {expected}");
    }
    assert!(vcx.debug_bounds(factors[0]).is_none());
    cycle(vcx); // Pinned Compact
    assert_eq!(vcx.debug_bounds(card), Some(actual));
    assert!(vcx.debug_bounds(factors[0]).is_none());
    cycle(vcx); // Pinned Factors
    assert_eq!(vcx.debug_bounds(card), Some(actual));
    assert!(
        factors
            .iter()
            .all(|selector| vcx.debug_bounds(selector).is_some())
    );
    assert!(vcx.debug_bounds(feasibility).is_none());
    cycle(vcx); // Pinned Full
    assert_eq!(vcx.debug_bounds(card), Some(actual));
    assert!(
        factors
            .iter()
            .all(|selector| vcx.debug_bounds(selector).is_some())
    );
    assert!(
        root_details
            .iter()
            .all(|selector| vcx.debug_bounds(selector).is_some())
    );

    let pinned_zoom = zoom(vcx);
    tab.update(vcx, |t, cx| t.pan(5.0, 5.0, cx));
    draw(vcx);
    assert_ne!(rect(vcx).origin, projected.origin);
    assert_eq!(zoom(vcx), pinned_zoom);
    assert!(vcx.debug_bounds(feasibility).is_some());

    vcx.update(|_, cx| {
        wb.update(cx, |w, cx| {
            assert!(w.apply_edit(
                &Edit::RenameTreeNode {
                    tree: tree_id,
                    node: rated,
                    label: "Downgrade to 2G".into(),
                },
                cx,
            ));
        });
    });
    draw(vcx);
    assert!(vcx.debug_bounds(feasibility).is_some());

    vcx.update(|window, cx| {
        wb.update(cx, |w, cx| {
            w.set_read_only(Some("Locked for review".into()), cx);
            tab.update(cx, |t, cx| {
                t.refresh(
                    Vec::new(),
                    None,
                    w.workspace(),
                    &Default::default(),
                    true,
                    cx,
                );
                t.open_menu(rated, window, cx);
                assert!(t.menu_actions().is_empty());
            });
        });
    });
    draw(vcx);
    assert!(vcx.debug_bounds(feasibility).is_some());
    cycle(vcx); // Auto, still below the first threshold
    assert!(vcx.debug_bounds(factors[0]).is_none());

    let center = vcx.debug_bounds(card).expect("rated card").center();
    tab.update(vcx, |t, cx| {
        t.pan(
            f32::from(canvas.center().x - center.x),
            f32::from(canvas.center().y - center.y),
            cx,
        );
    });
    while zoom(vcx) < 82 {
        tab.update(vcx, |t, cx| t.zoom_in(cx));
    }
    draw(vcx);
    assert!(vcx.debug_bounds(factors[0]).is_some());
    assert!(vcx.debug_bounds(feasibility).is_none());
    while zoom(vcx) < 122 {
        tab.update(vcx, |t, cx| t.zoom_in(cx));
    }
    draw(vcx);
    assert!(vcx.debug_bounds(feasibility).is_some());
    cycle(vcx); // Pinned Compact
    assert!(vcx.debug_bounds(factors[0]).is_none());
    tab.update(vcx, |t, cx| t.zoom_in(cx));
    draw(vcx);
    assert!(vcx.debug_bounds(card).is_some());
    assert!(vcx.debug_bounds(factors[0]).is_none());
}

/// The text of every node of the sample's first tree.
fn tree_labels(wb: &Entity<Workbench>, vcx: &mut VisualTestContext) -> Vec<String> {
    vcx.read_entity(wb, |w, _| {
        let (_, _, tree) = w.workspace().project().attack_trees().next().expect("tree");
        tree.iter().map(|(_, _, n)| n.label().to_owned()).collect()
    })
}

#[gpui::test]
fn tree_tab_renames_in_place_and_typing_is_not_a_shortcut(cx: &mut TestAppContext) {
    use aegis_canvas::Direction;
    let (wb, tab, vcx) = focused_tree_tab(cx);
    tab.update(vcx, |t, cx| t.navigate(Direction::Right, cx));
    vcx.run_until_parked();
    let before = tree_labels(&wb, vcx);
    let nodes = vcx.read_entity(&tab, |t, _| t.node_count());

    // Backspace and Escape inside the editor delete text, never the node.
    vcx.simulate_keystrokes("f2");
    assert!(vcx.read_entity(&tab, |t, _| t.is_renaming()));
    vcx.simulate_keystrokes("backspace");
    assert_eq!(vcx.read_entity(&tab, |t, _| t.node_count()), nodes);
    assert!(vcx.read_entity(&wb, |w, _| w.has_unsaved_changes()));
    vcx.simulate_keystrokes("escape");
    assert!(!vcx.read_entity(&tab, |t, _| t.is_renaming()));
    assert_eq!(tree_labels(&wb, vcx), before);
    assert!(!vcx.read_entity(&wb, |w, _| w.has_unsaved_changes()));

    // F2, type, Enter renames once and stays closed; undo restores.
    vcx.simulate_keystrokes("f2");
    vcx.update(|window, cx| {
        tab.update(cx, |t, cx| t.set_rename_text("Renamed here", window, cx));
    });
    vcx.simulate_keystrokes("enter");
    assert!(!vcx.read_entity(&tab, |t, _| t.is_renaming()));
    let after = tree_labels(&wb, vcx);
    assert_eq!(after.iter().filter(|l| *l == "Renamed here").count(), 1);
    vcx.update(|window, cx| wb.update(cx, |w, cx| w.run("undo", window, cx)));
    vcx.run_until_parked();
    assert_eq!(tree_labels(&wb, vcx), before);
}

#[gpui::test]
fn saving_commits_a_rename_that_was_not_entered(cx: &mut TestAppContext) {
    use aegis_canvas::Direction;
    let (wb, tab, vcx) = focused_tree_tab(cx);
    tab.update(vcx, |t, cx| t.navigate(Direction::Right, cx));
    vcx.run_until_parked();
    vcx.simulate_keystrokes("f2");
    vcx.update(|window, cx| {
        tab.update(cx, |t, cx| t.set_rename_text("Kept by saving", window, cx));
    });
    assert!(vcx.read_entity(&wb, |w, _| w.has_unsaved_changes()));

    let dir = std::env::temp_dir().join(format!("aegis-tree-rename-{}", AssetId::new_v7()));
    vcx.update(|window, cx| wb.update(cx, |w, cx| w.save_as(&dir, window, cx)))
        .expect("saves");
    vcx.run_until_parked();
    assert!(!vcx.read_entity(&tab, |t, _| t.is_renaming()));
    assert!(tree_labels(&wb, vcx).iter().any(|l| l == "Kept by saving"));
    assert!(!vcx.read_entity(&wb, |w, _| w.has_unsaved_changes()));
    std::fs::remove_dir_all(&dir).expect("removes the test folder");
}

#[gpui::test]
fn tree_tab_node_menu_works_by_keyboard(cx: &mut TestAppContext) {
    use aegis_workbench::app::NodeAction;
    let (wb, tab, vcx) = focused_tree_tab(cx);
    let root = vcx.read_entity(&wb, |w, _| {
        let (_, _, tree) = w.workspace().project().attack_trees().next().expect("tree");
        tree.id_of(tree.root()).expect("root")
    });
    tab.update(vcx, |t, cx| t.select_node(root, cx));
    vcx.run_until_parked();
    let nodes = vcx.read_entity(&tab, |t, _| t.node_count());

    vcx.simulate_keystrokes("shift-f10");
    let actions = vcx.read_entity(&tab, |t, _| t.menu_actions());
    assert_eq!(actions.get(1), Some(&NodeAction::AddStep));
    assert!(!actions.contains(&NodeAction::Delete), "the root stays");
    vcx.simulate_keystrokes("escape");
    assert!(vcx.read_entity(&tab, |t, _| t.menu_actions()).is_empty());

    vcx.simulate_keystrokes("shift-f10 down enter");
    vcx.run_until_parked();
    assert_eq!(vcx.read_entity(&tab, |t, _| t.node_count()), nodes + 1);
    assert!(vcx.read_entity(&tab, |t, _| t.menu_actions()).is_empty());
}

#[gpui::test]
fn dragging_the_canvas_pans_it(cx: &mut TestAppContext) {
    use gpui::{Modifiers, MouseButton, point, px};
    let (_wb, tab, vcx) = focused_tree_tab(cx);
    let first = |vcx: &mut VisualTestContext| {
        vcx.read_entity(&tab, |t, _| {
            t.display_list()
                .items
                .iter()
                .find_map(|i| match i {
                    Item::Rect {
                        rect,
                        node: Some(_),
                        ..
                    } => Some(rect.origin),
                    _ => None,
                })
                .expect("a node")
        })
    };
    let before = first(vcx);
    let canvas = vcx.debug_bounds("tree-canvas").expect("canvas is drawn");
    // The bottom right corner holds no node.
    let from = point(canvas.right() - px(8.), canvas.bottom() - px(8.));
    let to = point(from.x - px(40.), from.y - px(25.));
    vcx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
    vcx.simulate_mouse_move(to, MouseButton::Left, Modifiers::default());
    vcx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
    let after = first(vcx);
    assert!((after.x - (before.x - 40.0)).abs() < 0.5);
    assert!((after.y - (before.y - 25.0)).abs() < 0.5);
    // Moving without the button does nothing.
    vcx.simulate_mouse_move(from, None, Modifiers::default());
    assert_eq!(first(vcx), after);
}

#[gpui::test]
fn typing_in_the_library_search_filters_and_leaves_the_tree_alone(cx: &mut TestAppContext) {
    use aegis_canvas::Direction;
    let (_wb, tab, vcx) = focused_tree_tab(cx);
    tab.update(vcx, |t, cx| t.navigate(Direction::Right, cx));
    tab.update(vcx, |t, cx| t.toggle_library(cx));
    vcx.run_until_parked();
    let nodes = vcx.read_entity(&tab, |t, _| t.node_count());
    vcx.update(|window, cx| {
        let input = tab.read(cx).library_search_input().expect("field").clone();
        input.update(cx, |s, cx| s.focus(window, cx));
    });
    vcx.run_until_parked();
    vcx.simulate_input("zzzz");
    vcx.simulate_keystrokes("backspace");
    vcx.run_until_parked();
    assert_eq!(
        vcx.read_entity(&tab, |t, _| t
            .library()
            .expect("open")
            .rows(&english())
            .len()),
        0
    );
    assert_eq!(vcx.read_entity(&tab, |t, _| t.node_count()), nodes);
}

#[gpui::test]
fn traceability_tab_lists_every_threat_follows_edits_and_opens_a_row(cx: &mut TestAppContext) {
    let (wb, vcx) = open_workbench(cx, Appearance::Light);
    vcx.run_until_parked();
    vcx.update(|window, cx| wb.update(cx, |w, cx| w.run("show-traceability", window, cx)));
    vcx.run_until_parked();
    let tab = vcx
        .read_entity(&wb, |w, _| w.trace_tab().cloned())
        .expect("tab");
    let threats = vcx.read_entity(&wb, |w, _| {
        w.workspace().project().threat_scenarios().count()
    });
    let rows = vcx.read_entity(&tab, |t, _| t.matrix().rows.clone());
    assert!(threats > 1);
    assert_eq!(rows.len(), threats);

    // An edit that removes a threat shows up in the open matrix.
    let first = rows[0].target;
    let Selection::Threat(id) = first else {
        panic!("a matrix row is a threat");
    };
    assert!(wb.update(vcx, |w, cx| {
        w.apply_edit(&Edit::RemoveThreat { threat: id }, cx)
    }));
    vcx.run_until_parked();
    assert_eq!(
        vcx.read_entity(&tab, |t, _| t.matrix().rows.len()),
        threats - 1
    );

    // Keyboard: down, down, up, Enter opens that threat.
    vcx.update(|window, cx| {
        let handle = tab.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
    });
    vcx.run_until_parked();
    let second = vcx.read_entity(&tab, |t, _| t.matrix().rows[0].target);
    vcx.simulate_keystrokes("down down up enter");
    vcx.run_until_parked();
    assert_eq!(vcx.read_entity(&tab, |t, _| t.selected()), Some(0));
    let shown = vcx.update(|_, cx| wb.read(cx).inspector().read(cx).selection());
    assert_eq!(shown, Some(second));
}

#[gpui::test]
fn what_if_previews_without_changing_then_applies_as_one_undo_step(cx: &mut TestAppContext) {
    let (wb, vcx) = open_workbench(cx, Appearance::Light);
    vcx.run_until_parked();
    vcx.update(|window, cx| wb.update(cx, |w, cx| w.run("show-what-if", window, cx)));
    vcx.run_until_parked();
    let tab = vcx
        .read_entity(&wb, |w, _| w.what_if_tab().cloned())
        .expect("tab");
    // A change in the sample that moves at least one risk.
    let pick = vcx.read_entity(&wb, |w, _| {
        w.what_if_view(&[])
            .choices
            .iter()
            .flat_map(|c| {
                let current = c.current;
                c.options.clone().into_iter().filter(move |&p| p != current)
            })
            .find(|&p| {
                w.what_if_view(&[p])
                    .changes
                    .is_ok_and(|changes| !changes.is_empty())
            })
            .expect("some change moves a risk")
    });
    let seq =
        |vcx: &mut VisualTestContext| vcx.read_entity(&wb, |w, _| w.workspace().confirmed_seq());
    let before = seq(vcx);

    tab.update(vcx, |t, cx| t.toggle(pick, cx));
    assert!(vcx.read_entity(&tab, |t, _| {
        !t.view().changes.as_ref().expect("preview").is_empty()
    }));
    assert_eq!(seq(vcx), before, "a preview writes nothing");
    tab.update(vcx, |t, cx| t.discard(cx));
    assert!(vcx.read_entity(&tab, |t, _| t.view().picks.is_empty()));

    tab.update(vcx, |t, cx| {
        t.toggle(pick, cx);
        t.apply(cx);
    });
    vcx.run_until_parked();
    assert!(seq(vcx) > before);
    assert!(vcx.read_entity(&tab, |t, _| t.view().picks.is_empty()));
    // Applied, so it is no longer offered; one undo offers it again.
    let offered = |vcx: &mut VisualTestContext| {
        vcx.read_entity(&tab, |t, _| t.view().choices.iter().any(|c| c.offers(pick)))
    };
    assert!(!offered(vcx));
    vcx.update(|window, cx| wb.update(cx, |w, cx| w.run("undo", window, cx)));
    vcx.run_until_parked();
    assert!(offered(vcx));
}

#[gpui::test]
fn summary_tab_shows_the_report_summary_and_follows_edits(cx: &mut TestAppContext) {
    let (wb, vcx) = open_workbench(cx, Appearance::Light);
    vcx.run_until_parked();
    vcx.update(|window, cx| wb.update(cx, |w, cx| w.run("show-summary", window, cx)));
    vcx.run_until_parked();
    let tab = vcx
        .read_entity(&wb, |w, _| w.summary_tab().cloned())
        .expect("tab");
    let before = vcx.read_entity(&tab, |t, _| t.blocks().to_vec());
    assert!(before.len() > 1, "the summary has text and tables");

    // Removing every threat changes the numbers the summary prints.
    let threats: Vec<_> = vcx.read_entity(&wb, |w, _| {
        w.workspace()
            .project()
            .threat_scenarios()
            .map(|(_, id, _)| id)
            .collect()
    });
    for threat in threats {
        assert!(wb.update(vcx, |w, cx| {
            w.apply_edit(&Edit::RemoveThreat { threat }, cx)
        }));
    }
    vcx.run_until_parked();
    assert_ne!(vcx.read_entity(&tab, |t, _| t.blocks().to_vec()), before);
}

#[gpui::test]
fn traceability_graph_lights_a_chain_counts_columns_and_opens_a_box(cx: &mut TestAppContext) {
    let (wb, vcx) = open_workbench(cx, Appearance::Light);
    vcx.run_until_parked();
    vcx.update(|window, cx| wb.update(cx, |w, cx| w.run("show-traceability", window, cx)));
    vcx.run_until_parked();
    let tab = vcx
        .read_entity(&wb, |w, _| w.trace_tab().cloned())
        .expect("tab");
    tab.update(vcx, |t, cx| t.set_graph_mode(true, cx));
    vcx.run_until_parked();
    let threats = vcx.read_entity(&wb, |w, _| {
        w.workspace().project().threat_scenarios().count()
    });
    // One threat box and one risk box per threat.
    let all = vcx.read_entity(&tab, |t, _| t.column_counts());
    assert_eq!((all[1], all[2]), ((threats, threats), (threats, threats)));

    // Lighting a threat box narrows the threat column to that one.
    let first_threat = vcx.read_entity(&tab, |t, _| {
        t.graph()
            .boxes
            .iter()
            .position(|(column, _, _)| *column == 1)
            .expect("a threat box")
    });
    let first_threat = u32::try_from(first_threat).expect("small");
    tab.update(vcx, |t, cx| t.light_box(first_threat, cx));
    let lit = vcx.read_entity(&tab, |t, _| t.column_counts());
    assert_eq!(lit[1], (1, threats));
    assert_eq!(lit[2], (1, threats));

    vcx.update(|window, cx| {
        let handle = tab.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
    });
    vcx.run_until_parked();
    let target = vcx.read_entity(&tab, |t, _| t.graph().boxes[first_threat as usize].1);
    vcx.simulate_keystrokes("enter");
    vcx.run_until_parked();
    let shown = vcx.update(|_, cx| wb.read(cx).inspector().read(cx).selection());
    assert_eq!(shown, Some(target));

    // The same box again puts the chain out.
    tab.update(vcx, |t, cx| t.light_box(first_threat, cx));
    assert_eq!(vcx.read_entity(&tab, |t, _| t.lit_box()), None);
}

#[gpui::test]
fn a_schematic_component_lists_its_threats_and_opens_one(cx: &mut TestAppContext) {
    let (wb, vcx) = open_workbench(cx, Appearance::Light);
    vcx.run_until_parked();
    let key = ExplorerKey::Folder(Owner::Project, Folder::ItemDefinition);
    vcx.update(|window, cx| wb.update(cx, |w, cx| w.open(key, window, cx)));
    vcx.run_until_parked();
    let tab = vcx
        .read_entity(&wb, |w, _| w.item_tab(key).cloned())
        .expect("item tab");
    // Put the first threat's asset on the first component.
    let (asset, component) = vcx.read_entity(&wb, |w, _| {
        let p = w.workspace().project();
        let (_, _, threat) = p.threat_scenarios().next().expect("a threat");
        let asset = p.asset_id(threat.asset()).expect("asset");
        let (_, component, _) = p.components().next().expect("a component");
        (asset, component)
    });
    let edit = Edit::SetAssetComponent {
        asset,
        component: Some(component),
    };
    assert!(wb.update(vcx, |w, cx| w.apply_edit(&edit, cx)));
    vcx.run_until_parked();

    // Every threat sits on exactly the component of its asset.
    let boxes = vcx.read_entity(&tab, |t, _| t.diagram().expect("drawn").boxes.clone());
    let expected = vcx.read_entity(&wb, |w, _| {
        let p = w.workspace().project();
        p.threat_scenarios()
            .filter_map(|(_, threat, t)| {
                // An asset may have no component; its threats are on no box.
                let component = p.asset(t.asset())?.component()?;
                Some((p.component_id(component)?, threat))
            })
            .collect::<Vec<_>>()
    });
    assert!(!expected.is_empty());
    for (component, threat) in &expected {
        let b = boxes.iter().find(|b| b.id == *component).expect("box");
        assert_eq!(b.threats.iter().filter(|(t, _)| t == threat).count(), 1);
    }
    let listed: usize = boxes.iter().map(|b| b.threats.len()).sum();
    assert_eq!(listed, expected.len());

    let at = boxes
        .iter()
        .position(|b| !b.threats.is_empty())
        .expect("a component with threats");
    vcx.update(|window, cx| {
        let handle = tab.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
    });
    vcx.run_until_parked();
    for _ in 0..=at {
        vcx.simulate_keystrokes("down");
    }
    assert_eq!(
        vcx.read_entity(&tab, |t, _| t.picked().map(|b| b.id)),
        Some(boxes[at].id)
    );
    vcx.simulate_keystrokes("enter");
    vcx.run_until_parked();
    let shown = vcx.update(|_, cx| wb.read(cx).inspector().read(cx).selection());
    assert_eq!(shown, Some(Selection::Threat(boxes[at].threats[0].0)));
}

#[gpui::test]
fn the_minimap_shows_only_when_needed_and_can_pan(cx: &mut TestAppContext) {
    use gpui::{Modifiers, MouseButton, point, px};
    let (_wb, tab, vcx) = focused_tree_tab(cx);
    tab.update(vcx, |t, cx| t.fit(cx));
    vcx.run_until_parked();
    assert!(
        vcx.read_entity(&tab, |t, _| t.minimap().is_none()),
        "the whole tree is in view"
    );
    assert!(vcx.debug_bounds("tree-minimap").is_none());

    for _ in 0..6 {
        tab.update(vcx, |t, cx| t.zoom_in(cx));
    }
    vcx.run_until_parked();
    assert!(vcx.read_entity(&tab, |t, _| t.minimap().is_some()));
    let map = vcx.debug_bounds("tree-minimap").expect("drawn");
    let canvas = vcx.debug_bounds("tree-canvas").expect("canvas");
    assert!(map.right() <= canvas.right() && map.bottom() <= canvas.bottom());
    let first = |vcx: &mut VisualTestContext| vcx.read_entity(&tab, |t, _| t.display_list());
    let before = first(vcx);
    vcx.simulate_click(
        point(map.left() + px(10.), map.top() + px(10.)),
        Modifiers::default(),
    );
    vcx.run_until_parked();
    let after_corner = first(vcx);
    assert_ne!(after_corner, before);
    vcx.simulate_click(
        point(map.right() - px(10.), map.bottom() - px(10.)),
        Modifiers::default(),
    );
    vcx.run_until_parked();
    assert_ne!(first(vcx), after_corner);

    let zoom = vcx.read_entity(&tab, |t, _| t.zoom_percent());
    let from = map.center();
    let to = point(map.left() + px(25.), map.top() + px(30.));
    vcx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
    vcx.run_until_parked();
    let after_down = first(vcx);
    vcx.simulate_mouse_move(to, MouseButton::Left, Modifiers::default());
    vcx.run_until_parked();
    let after_drag = first(vcx);
    assert_ne!(after_drag, after_down);
    vcx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
    vcx.simulate_mouse_move(from, None, Modifiers::default());
    vcx.run_until_parked();
    assert_eq!(first(vcx), after_drag);
    assert_eq!(vcx.read_entity(&tab, |t, _| t.zoom_percent()), zoom);
}

#[gpui::test]
fn report_defaults_are_shared_by_the_form_and_preview(cx: &mut TestAppContext) {
    use aegis_client::report::{ReportLanguage, ReportOptions, ReportProfile};
    use aegis_client::settings::Settings;

    cx.update(|cx| {
        gpui_component::init(cx);
        bind_all(cx);
    });
    let dir = std::env::temp_dir().join(format!("aegis-default-profile-{}", AssetId::new_v7()));
    std::fs::create_dir(&dir).expect("profile fixture directory");
    let path = dir.join("settings.json");
    let mut profile = ReportProfile {
        name: "Release cover".into(),
        language: ReportLanguage::Japanese,
        ..ReportProfile::default()
    };
    profile.branding.document_id = "TARA-209".into();
    profile.filters.systems = vec!["System in another project".into()];
    Settings {
        report_profiles: vec![profile.clone()],
        report_profile_name: profile.name.clone(),
        ..Settings::default()
    }
    .save(&path)
    .expect("write preferences");
    let (wb, vcx) = cx.add_window_view(|window, cx| {
        apply_appearance(Appearance::Light, window, cx);
        Workbench::new(
            Rc::new(Catalog::load(Language::En)),
            Appearance::Light,
            Some(path),
            window,
            cx,
        )
    });
    profile.filters.systems.clear();
    let expected = vcx.read_entity(&wb, |w, _| {
        assert_eq!(w.default_report_profile(), profile);
        w.report_preview(&ReportOptions {
            profile: profile.clone(),
            ..ReportOptions::default()
        })
    });
    vcx.update(|window, cx| wb.update(cx, |w, cx| w.run("show-reports", window, cx)));
    vcx.read_entity(&wb, |w, cx| {
        let tab = w.reports_tab().expect("Reports").read(cx);
        assert_eq!(tab.profile(), &profile);
        assert_eq!(tab.preview(), &expected);
    });
    // The settings view renders the same effective profile, labels its
    // workstation source and marks unset cover fields Unrecorded.
    vcx.update(|window, cx| wb.update(cx, |w, cx| w.run("show-settings", window, cx)));
    let sections = vcx.read_entity(&wb, |w, cx| {
        w.project_settings_tab()
            .expect("Project settings")
            .read(cx)
            .sections(cx)
    });
    let rows = |title: &str| {
        sections
            .iter()
            .find(|(t, _)| t == title)
            .expect("section")
            .1
            .clone()
    };
    let cover = rows("Report defaults");
    assert_eq!(cover[0], "Workstation profile: Release cover");
    for expected in [
        "Report language: Japanese",
        "Classification: Confidential",
        "Document ID: TARA-209",
        "Approvers: Unrecorded",
        "Logo: Unrecorded",
        "Cover revision: Unrecorded",
    ] {
        assert!(cover.iter().any(|r| r == expected), "missing {expected}");
    }
    assert!(rows("Languages").contains(&"Report language: Japanese".to_owned()));
    std::fs::remove_dir_all(dir).expect("remove preferences");
}

#[gpui::test]
fn policy_sources_have_localized_scales_and_matching_catalogue_versions(cx: &mut TestAppContext) {
    use aegis_model::library::{LibraryPack, PackMeta};
    use std::sync::Arc;

    let (wb, vcx) = open_workbench(cx, Appearance::Light);
    let demo = LibraryPack::builtin_demo();
    let pack_id = demo.id().to_owned();
    let template = demo.item_by_id("ecu-template").expect("ECU template").0;
    let version = demo.pack_version().to_owned();
    let newer = LibraryPack::new(
        PackMeta {
            id: demo.id().into(),
            title: demo.title().into(),
            pack_version: "99.0.0".into(),
            license: demo.license().into(),
            sources: demo.sources().into(),
        },
        demo.items().to_vec(),
    )
    .expect("updated catalogue");
    vcx.update(|_, cx| {
        wb.update(cx, |w, cx| {
            w.set_library(Arc::new(demo), cx);
            w.derive_system(template, cx).expect("derived system");
            w.set_library(Arc::new(newer), cx);
        })
    });
    vcx.update(|window, cx| wb.update(cx, |w, cx| w.run("show-settings", window, cx)));
    let sections = vcx.read_entity(&wb, |w, cx| {
        w.project_settings_tab()
            .expect("Project settings")
            .read(cx)
            .sections(cx)
    });
    let titles: Vec<_> = sections.iter().map(|(t, _)| t.as_str()).collect();
    assert_eq!(
        titles,
        [
            "General",
            "Methodology and scales",
            "Risk acceptance",
            "Identifiers",
            "Languages",
            "Base library versions",
            "Members and roles",
            "Checks",
            "Report defaults",
        ]
    );
    let rows = |title: &str| {
        sections
            .iter()
            .find(|(t, _)| t == title)
            .expect("section")
            .1
            .clone()
    };
    let general = rows("General");
    assert_eq!(general[0], "Sample project");
    let methodology = rows("Methodology and scales");
    assert!(methodology[0].contains("ISO/SAE 21434 + UN R155"));
    let checksum = methodology[1]
        .strip_prefix("Checksum: ")
        .expect("pinned checksum");
    assert_eq!(checksum.len(), 12);
    assert_eq!(rows("Risk acceptance").len(), 1);
    let identifiers = rows("Identifiers");
    assert!(identifiers[0].contains("SC"));
    assert_eq!(identifiers[1], "At least two digits: T00, D00, SC00");
    let checks = rows("Checks");
    assert!(checks[0].starts_with("Built-in errors flag missing feasibility"));
    assert_eq!(checks.len(), 1);
    // Standalone projects show local access, not hosted management.
    assert_eq!(rows("Members and roles"), ["Local access"]);
    // Installed catalogue, pinned template with a matching available update,
    // and the sample systems without a catalogue pin.
    let library = rows("Base library versions");
    assert_eq!(library[0], format!("Installed: {pack_id} @ 99.0.0"));
    let pinned = library
        .iter()
        .find(|r| r.contains("aegis-demo/ecu-template"))
        .expect("pinned system");
    assert!(pinned.contains(&format!("@ {version}")));
    assert!(pinned.ends_with("Update available: 99.0.0"));
    assert!(library.contains(&"Gateway · No catalogue pin".to_owned()));
    assert!(library.contains(&"Brake ECU · No catalogue pin".to_owned()));
    // The built-in profile source is labelled, distinct from workstation.
    let cover = rows("Report defaults");
    assert_eq!(cover[0], "Built-in profile: Default");
    assert!(cover.contains(&"Report language: English".to_owned()));
    assert!(cover.contains(&"Approvers: Unrecorded".to_owned()));
    // A content-language edit reaches the view; undo restores it; the edit
    // leaves inherent and residual risk of known threats untouched.
    assert_eq!(
        rows("Languages")[0],
        "Content languages: Single-language content"
    );
    let threats = vcx.read_entity(&wb, |w, _| {
        let p = w.workspace().project();
        [
            "Spoof a remote command to the TCU",
            "Tamper with the TCU firmware image",
        ]
        .map(|name| {
            let (_, id, _) = p
                .threat_scenarios()
                .find(|(_, _, t)| t.name() == name)
                .expect("known sample threat");
            (
                id,
                p.evaluate_risk(id).expect("inherent risk"),
                p.evaluate_residual_risk(id).expect("residual risk"),
            )
        })
    });
    let edit = Edit::SetProjectLanguages {
        langs: vec!["en".into(), "ja".into()],
    };
    assert!(wb.update(vcx, |w, cx| w.apply_edit(&edit, cx)));
    vcx.run_until_parked();
    let (langs, after) = vcx.read_entity(&wb, |w, cx| {
        let rows = w
            .project_settings_tab()
            .expect("Project settings")
            .read(cx)
            .sections(cx);
        let langs = rows
            .iter()
            .find(|(t, _)| t == "Languages")
            .expect("section")
            .1
            .clone();
        let p = w.workspace().project();
        let after: Vec<_> = threats
            .iter()
            .map(|(id, _, _)| {
                (
                    p.evaluate_risk(*id).expect("inherent risk"),
                    p.evaluate_residual_risk(*id).expect("residual risk"),
                )
            })
            .collect();
        (langs, after)
    });
    assert_eq!(langs[0], "Content languages: en, ja");
    for ((_, inherent, residual), (i2, r2)) in threats.iter().zip(&after) {
        assert_eq!((inherent, residual), (i2, r2));
    }
    vcx.update(|window, cx| wb.update(cx, |w, cx| w.run("undo", window, cx)));
    vcx.run_until_parked();
    let restored = vcx.read_entity(&wb, |w, cx| {
        w.project_settings_tab()
            .expect("Project settings")
            .read(cx)
            .sections(cx)
            .iter()
            .find(|(t, _)| t == "Languages")
            .expect("section")
            .1
            .clone()
    });
    assert_eq!(restored[0], "Content languages: Single-language content");

    // A Japanese catalog renders localized scales and matrix cells.
    let (ja_wb, ja_vcx) = cx.add_window_view(|window, cx| {
        apply_appearance(Appearance::Light, window, cx);
        Workbench::new(
            Rc::new(Catalog::load(Language::Ja)),
            Appearance::Light,
            None,
            window,
            cx,
        )
    });
    ja_vcx.update(|window, cx| ja_wb.update(cx, |w, cx| w.run("show-settings", window, cx)));
    let ja_sections = ja_vcx.read_entity(&ja_wb, |w, cx| {
        w.project_settings_tab()
            .expect("Project settings")
            .read(cx)
            .sections(cx)
    });
    let ja_rows = |title: &str| {
        ja_sections
            .iter()
            .find(|(t, _)| t == title)
            .expect("section")
            .1
            .clone()
    };
    assert!(ja_rows("方法論と尺度")[0].contains("バージョン"));
    let matrices = ja_vcx.read_entity(&ja_wb, |w, cx| {
        w.project_settings_tab()
            .expect("Project settings")
            .read(cx)
            .matrices(cx)
    });
    let safety = matrices
        .iter()
        .find(|m| m.categories.iter().any(|c| c == "安全性"))
        .expect("safety matrix");
    assert_eq!(safety.axis, "攻撃実現可能性");
    let mut columns = safety.columns.clone();
    columns.sort();
    let mut expected = ["高い", "中", "低い", "極めて低い"].map(str::to_owned);
    expected.sort();
    assert_eq!(columns, expected);
    assert!(safety.rows.iter().any(|(impact, _)| impact == "無視可能"));
    let risks = ["リスク 1", "リスク 2", "リスク 3", "リスク 4", "リスク 5"];
    for (_, cells) in &safety.rows {
        assert!(cells.iter().all(|(risk, _)| risks.contains(&risk.as_str())));
    }
    let ja_cover = ja_rows("レポートの既定値");
    assert_eq!(ja_cover[0], "組み込みプロファイル: Default");
    assert!(ja_cover.contains(&"ロゴ: 未記録".to_owned()));
}

/// A Japanese window shows the pack's Japanese labels, follows every edit and
/// undo, and still writes an English report with the pack's English labels.
#[gpui::test]
fn a_japanese_window_shows_the_packs_japanese_labels(cx: &mut TestAppContext) {
    use aegis_client::report::{ExportKind, ReportOptions};

    cx.update(|cx| {
        gpui_component::init(cx);
        bind_all(cx);
    });
    let (wb, vcx) = cx.add_window_view(|window, cx| {
        apply_appearance(Appearance::Light, window, cx);
        Workbench::new(
            Rc::new(Catalog::load(Language::Ja)),
            Appearance::Light,
            None,
            window,
            cx,
        )
    });
    vcx.run_until_parked();
    let levels = |w: &Workbench| -> Vec<String> {
        w.workspace()
            .project()
            .methodology()
            .risk_levels()
            .map(|(_, _, label)| label.to_owned())
            .collect()
    };
    let shown = vcx.read_entity(&wb, |w, _| levels(w));
    assert!(shown.contains(&"リスク 5".to_owned()), "{shown:?}");
    let pills = vcx.read_entity(&wb, |w, cx| w.status_snapshot(cx).risk_pills);
    assert!(pills.iter().any(|p| p.label == "リスク 5"), "{pills:?}");

    let (asset, before) = vcx.read_entity(&wb, |w, _| {
        let (_, id, asset) = w.workspace().project().assets().next().expect("an asset");
        (id, asset.name().to_owned())
    });
    let name = |w: &Workbench| {
        let project = w.workspace().project();
        let idx = project.asset_idx(&asset).expect("the asset");
        project.asset(idx).expect("the asset").name().to_owned()
    };
    wb.update(vcx, |w, cx| {
        let edit = Edit::RenameAsset {
            asset,
            name: "改名した資産".into(),
        };
        assert!(w.apply_edit(&edit, cx));
        assert_eq!(name(w), "改名した資産");
        assert_eq!(levels(w), shown);
    });
    vcx.update(|window, cx| wb.update(cx, |w, cx| w.run("undo", window, cx)));
    assert_eq!(vcx.read_entity(&wb, |w, _| name(w)), before);

    let dir = std::env::temp_dir().join(format!("aegis-ja-window-{}", AssetId::new_v7()));
    let out = dir.join("report.html");
    vcx.update(|window, cx| {
        wb.update(cx, |w, cx| {
            w.save_as(&dir, window, cx).expect("save the sample");
            w.export_report_to_path(ExportKind::Report, &ReportOptions::default(), &out)
                .expect("an English report");
            assert_eq!(levels(w), shown, "saving keeps the window Japanese");
        })
    });
    let report = std::fs::read_to_string(&out).expect("the report");
    assert!(report.contains("Risk 5"), "English labels in the report");
    assert!(!report.contains("リスク 5"), "no Japanese risk level in it");
    std::fs::remove_dir_all(&dir).expect("clean up");
}

#[gpui::test]
fn traceability_graph_svg(cx: &mut TestAppContext) {
    let (wb, vcx) = open_workbench(cx, Appearance::Light);
    vcx.run_until_parked();
    let included = ElementId::new_v7();
    let excluded = ElementId::new_v7();
    let selected = ThreatId::new_v7();
    wb.update(vcx, |w, cx| {
        for (system, name, threats) in [
            (
                included,
                "Included",
                vec![(selected, "A<&>\""), (ThreatId::new_v7(), "InScope")],
            ),
            (excluded, "Excluded", vec![(ThreatId::new_v7(), "OutScope")]),
        ] {
            let component = ComponentId::new_v7();
            let asset = AssetId::new_v7();
            for edit in [
                Edit::AddSystem {
                    id: system,
                    name: name.into(),
                },
                Edit::AddComponent {
                    id: component,
                    name: format!("{name} controller"),
                    parent: None,
                },
                Edit::MoveToSystem {
                    components: vec![component],
                    system: Some(system),
                },
                Edit::AddAssetBound {
                    id: asset,
                    name: format!("{name} payload"),
                    properties: (0..6).collect(),
                    component,
                },
            ] {
                assert!(w.apply_edit(&edit, cx), "{edit:?}");
            }
            for (id, name) in threats {
                assert!(w.apply_edit(
                    &Edit::AddThreat {
                        id,
                        name: name.into(),
                        asset,
                        category: 0
                    },
                    cx,
                ));
            }
        }
    });
    let dir = std::env::temp_dir().join(format!("aegis-trace-svg-{}", AssetId::new_v7()));
    std::fs::create_dir(&dir).expect("export directory");
    let folder = dir.join("fixture");
    let other = dir.join("alternate");
    vcx.update(|window, cx| {
        wb.update(cx, |w, cx| {
            w.save_as(&folder, window, cx).expect("save fixture");
            w.save_as(&other, window, cx)
                .expect("save alternate folder");
            w.run("show-traceability", window, cx);
        })
    });
    vcx.run_until_parked();
    let tab = vcx
        .read_entity(&wb, |w, _| w.trace_tab().cloned())
        .expect("trace tab");
    let at = tab.update(vcx, |t, cx| {
        t.set_graph_mode(true, cx);
        t.set_system_view(SystemView::only(included), cx);
        let at = t
            .graph()
            .boxes
            .iter()
            .position(|(col, target, _)| *col == 1 && *target == Selection::Threat(selected))
            .expect("selected fixture box");
        let at = u32::try_from(at).expect("fixture box number");
        t.light_box(at, cx);
        at
    });
    let sequence =
        |vcx: &mut VisualTestContext| vcx.read_entity(&wb, |w, _| w.workspace().confirmed_seq());
    let note =
        |vcx: &mut VisualTestContext| vcx.read_entity(&wb, |w, _| w.note().map(str::to_owned));
    let before = sequence(vcx);
    let prompt = |vcx: &mut VisualTestContext| {
        vcx.update(|window, cx| tab.update(cx, |t, cx| t.export_svg(window, cx)));
        vcx.run_until_parked();
    };

    let previous_note = note(vcx);
    prompt(vcx);
    vcx.simulate_new_path_selection(|_| None);
    vcx.run_until_parked();
    assert_eq!(note(vcx), previous_note);

    prompt(vcx);
    // The pending SVG retains the original scope and highlight.
    tab.update(vcx, |t, cx| {
        t.light_box(at, cx);
        t.set_system_view(SystemView::all(), cx);
    });
    let svg_path = dir.join("traceability.svg");
    vcx.simulate_new_path_selection(|_| Some(svg_path.clone()));
    vcx.run_until_parked();
    let svg = std::fs::read_to_string(&svg_path).expect("exported SVG");
    assert!(svg.starts_with("<svg "));
    assert!(svg.contains("A&lt;&amp;&gt;&quot;"));
    assert!(svg.contains("InScope"));
    assert!(!svg.contains("OutScope"));
    assert!(svg.lines().any(|line| {
        line.contains("<path d=\"M ") && line.contains(" C ") && line.contains("stroke=\"#5A3FC0\"")
    }));
    assert_eq!(note(vcx).as_deref(), Some("Traceability SVG exported."));
    assert_eq!(sequence(vcx), before);

    prompt(vcx);
    // An existing regular file cannot also be the destination's parent directory.
    vcx.simulate_new_path_selection(|_| Some(svg_path.join("impossible.svg")));
    vcx.run_until_parked();
    // The note reaches the workbench, which renders it in the notice bar.
    assert!(
        note(vcx)
            .expect("write failure")
            .starts_with("Could not export traceability SVG:")
    );
    assert_eq!(sequence(vcx), before);

    prompt(vcx);
    vcx.update(|window, cx| {
        wb.update(cx, |w, cx| {
            w.open_folder(&folder, window, cx)
                .expect("replace workspace");
            w.run("show-traceability", window, cx);
        })
    });
    let replacement_seq = sequence(vcx);
    let stale = dir.join("stale.svg");
    vcx.simulate_new_path_selection(|_| Some(stale.clone()));
    vcx.run_until_parked();
    assert!(
        !stale.exists(),
        "replacement invalidates the pending picker"
    );
    assert_eq!(sequence(vcx), replacement_seq);
    std::fs::remove_dir_all(dir).expect("remove SVG fixture");
}

#[gpui::test]
fn traceability_graph_filters_systems_and_refreshes_counts(cx: &mut TestAppContext) {
    let (wb, vcx) = open_workbench(cx, Appearance::Light);
    vcx.run_until_parked();
    let starter_threats: Vec<_> = vcx.read_entity(&wb, |w, _| {
        w.workspace()
            .project()
            .threat_scenarios()
            .map(|(_, id, _)| id)
            .collect()
    });
    let brake = ElementId::new_v7();
    let steering = ElementId::new_v7();
    let brake_threat = ThreatId::new_v7();
    let steering_threat = ThreatId::new_v7();
    let steering_asset = AssetId::new_v7();
    wb.update(vcx, |w, cx| {
        for threat in starter_threats {
            assert!(w.apply_edit(&Edit::RemoveThreat { threat }, cx));
        }
        for (system, name, asset, threat) in [
            (brake, "Brake fixture", AssetId::new_v7(), brake_threat),
            (
                steering,
                "Steering fixture",
                steering_asset,
                steering_threat,
            ),
        ] {
            let component = ComponentId::new_v7();
            for edit in [
                Edit::AddSystem {
                    id: system,
                    name: name.into(),
                },
                Edit::AddComponent {
                    id: component,
                    name: format!("{name} controller"),
                    parent: None,
                },
                Edit::MoveToSystem {
                    components: vec![component],
                    system: Some(system),
                },
                Edit::AddAssetBound {
                    id: asset,
                    name: format!("{name} data"),
                    properties: (0..6).collect(),
                    component,
                },
                Edit::AddThreat {
                    id: threat,
                    name: format!("{name} threat"),
                    asset,
                    category: 0,
                },
            ] {
                assert!(w.apply_edit(&edit, cx), "{edit:?}");
            }
        }
    });
    vcx.update(|window, cx| wb.update(cx, |w, cx| w.run("show-traceability", window, cx)));
    vcx.run_until_parked();
    let tab = vcx
        .read_entity(&wb, |w, _| w.trace_tab().cloned())
        .expect("tab");
    tab.update(vcx, |t, cx| t.set_graph_mode(true, cx));

    let check = |vcx: &mut VisualTestContext, visible: &[ThreatId], project: &[ThreatId]| {
        vcx.read_entity(&tab, |t, _| {
            let targets = |ids: &[ThreatId]| {
                let mut ids = ids.to_vec();
                ids.sort_unstable();
                ids.into_iter().map(Selection::Threat).collect::<Vec<_>>()
            };
            for col in [1, 2] {
                let mut boxes: Vec<_> = t
                    .graph()
                    .boxes
                    .iter()
                    .filter(|(column, _, _)| *column == col)
                    .map(|(_, target, _)| *target)
                    .collect();
                boxes.sort_unstable_by_key(|target| match target {
                    Selection::Threat(id) => *id,
                    _ => panic!("unexpected graph target"),
                });
                assert_eq!(boxes, targets(visible));
            }
            let mut rows: Vec<_> = t.matrix().rows.iter().map(|row| row.target).collect();
            rows.sort_unstable_by_key(|target| match target {
                Selection::Threat(id) => *id,
                _ => panic!("unexpected matrix target"),
            });
            assert_eq!(rows, targets(visible));
            let count = (
                if t.lit_box().is_some() {
                    1
                } else {
                    visible.len()
                },
                project.len(),
            );
            assert_eq!(t.column_counts(), [(0, 0), count, count, (0, 0), (0, 0)]);
        });
    };
    let both = [brake_threat, steering_threat];
    assert!(vcx.read_entity(&tab, |t, _| t.system_view().is_all()));
    check(vcx, &both, &both);
    tab.update(vcx, |t, cx| {
        t.set_system_view(SystemView::only(brake), cx);
        let at = t
            .graph()
            .boxes
            .iter()
            .position(|(col, target, _)| *col == 1 && *target == Selection::Threat(brake_threat))
            .expect("brake threat box");
        t.light_box(u32::try_from(at).expect("small graph"), cx);
    });
    check(vcx, &[brake_threat], &both);
    tab.update(vcx, |t, cx| {
        t.set_system_view(t.system_view().toggled(steering), cx)
    });
    vcx.read_entity(&tab, |t, _| {
        let at = t.lit_box().expect("brake threat remains highlighted");
        let (column, target, _) = &t.graph().boxes[at as usize];
        assert_eq!((*column, *target), (1, Selection::Threat(brake_threat)));
    });
    check(vcx, &both, &both);
    tab.update(vcx, |t, cx| {
        t.set_system_view(t.system_view().toggled(brake), cx)
    });
    assert_eq!(vcx.read_entity(&tab, |t, _| t.lit_box()), None);
    check(vcx, &[steering_threat], &both);

    let added = ThreatId::new_v7();
    assert!(wb.update(vcx, |w, cx| w.apply_edit(
        &Edit::AddThreat {
            id: added,
            name: "Second steering fixture threat".into(),
            asset: steering_asset,
            category: 0,
        },
        cx
    )));
    let all = [brake_threat, steering_threat, added];
    vcx.read_entity(&tab, |t, _| {
        assert_eq!(t.system_view(), &SystemView::only(steering))
    });
    check(vcx, &[steering_threat, added], &all);
    tab.update(vcx, |t, cx| t.set_system_view(SystemView::all(), cx));
    assert!(vcx.read_entity(&tab, |t, _| t.system_view().is_all()));
    check(vcx, &all, &all);

    tab.update(vcx, |t, cx| t.set_system_view(SystemView::only(brake), cx));
    assert!(wb.update(vcx, |w, cx| {
        w.apply_edit(&Edit::RemoveSystem { system: brake }, cx)
    }));
    assert!(vcx.read_entity(&tab, |t, _| t.system_view().is_all()));
    check(vcx, &all, &all);
}

#[gpui::test]
fn glossary_documents_opens_from_outputs_edits_both_lists_and_respects_read_only(
    cx: &mut TestAppContext,
) {
    use std::sync::Arc;

    use aegis_client::commands::ProjectListField;
    use aegis_client::pages::ProjectListKind;
    use aegis_client::workspace::Workspace;
    use aegis_model::{AttrValue, ElementKind};
    use gpui::Modifiers;

    let (wb, vcx) = open_workbench(cx, Appearance::Light);
    let draw = |vcx: &mut VisualTestContext| {
        vcx.run_until_parked();
        vcx.update(|window, cx| window.draw(cx).clear(cx));
    };
    let click = |vcx: &mut VisualTestContext, selector: &'static str| {
        let bounds = vcx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("missing {selector}"));
        vcx.simulate_click(bounds.center(), Modifiers::default());
        draw(vcx);
    };
    draw(vcx);

    let action = vcx
        .debug_bounds("overview-glossary-documents")
        .expect("Outputs glossary action");
    vcx.simulate_click(action.center(), Modifiers::default());
    draw(vcx);

    let tab = vcx
        .read_entity(&wb, |w, _| w.glossary_documents_tab().cloned())
        .expect("glossary and documents tab opened from Outputs");
    assert_eq!(
        vcx.read_entity(&tab, |t, _| t.active()),
        ProjectListKind::Glossary
    );
    assert!(
        vcx.debug_bounds("glossary-documents-tab-glossary")
            .is_some(),
        "Outputs glossary action should render the glossary panel immediately"
    );
    assert!(
        !vcx.read_entity(&wb, |w, cx| {
            w.has_tab(ExplorerKey::Folder(Owner::Project, Folder::Goals), cx)
        }),
        "nested glossary click must not propagate to open Goals"
    );

    // Clicking the rest of the Outputs card still opens Goals.
    wb.update_in(vcx, |w, window, cx| {
        w.open(
            ExplorerKey::Folder(Owner::Project, Folder::Overview),
            window,
            cx,
        );
    });
    draw(vcx);
    let card = vcx
        .debug_bounds("overview-outputs-card")
        .expect("Outputs card");
    let nested = vcx
        .debug_bounds("overview-glossary-documents")
        .expect("Outputs glossary action");
    let card_body = gpui::point(card.origin.x + gpui::px(8.), card.origin.y + gpui::px(8.));
    assert!(!nested.contains(&card_body));
    vcx.simulate_click(card_body, Modifiers::default());
    draw(vcx);
    assert!(
        vcx.read_entity(&wb, |w, cx| {
            w.has_tab(ExplorerKey::Folder(Owner::Project, Folder::Goals), cx)
        }),
        "clicking the Outputs card outside the nested action should still open Goals"
    );
    assert!(
        vcx.debug_bounds("glossary-documents-tab-glossary")
            .is_none(),
        "Goals tab should hide the glossary panel until re-selected"
    );

    // Switch away to Assets while leaving the glossary panel open, then select it
    // through the command palette and assert the original panel becomes active again.
    wb.update_in(vcx, |w, window, cx| {
        w.open(
            ExplorerKey::Folder(Owner::Project, Folder::Assets),
            window,
            cx,
        );
    });
    draw(vcx);
    assert!(
        vcx.debug_bounds("glossary-documents-tab-glossary")
            .is_none(),
        "Assets tab should hide the glossary panel until re-selected"
    );
    wb.update_in(vcx, |w, window, cx| {
        w.run("focus-explorer", window, cx);
        w.run("palette", window, cx);
    });
    draw(vcx);
    assert!(vcx.read_entity(&wb, |w, _| w.palette_open()));
    vcx.simulate_input(">Glossary and documents");
    vcx.run_until_parked();
    draw(vcx);
    vcx.simulate_keystrokes("enter");
    vcx.run_until_parked();
    draw(vcx);
    assert!(!vcx.read_entity(&wb, |w, _| w.palette_open()));
    let same = vcx
        .read_entity(&wb, |w, _| w.glossary_documents_tab().cloned())
        .expect("same tab");
    assert_eq!(same.entity_id(), tab.entity_id());
    assert!(
        vcx.debug_bounds("glossary-documents-tab-glossary")
            .is_some(),
        "palette command should re-activate the existing glossary panel"
    );

    // Rendered tab buttons switch between Glossary and Related documents.
    let docs_btn = vcx
        .debug_bounds("glossary-documents-tab-documents")
        .expect("Documents tab button");
    vcx.simulate_click(docs_btn.center(), Modifiers::default());
    draw(vcx);
    assert_eq!(
        vcx.read_entity(&tab, |t, _| t.active()),
        ProjectListKind::Documents
    );
    let glossary_btn = vcx
        .debug_bounds("glossary-documents-tab-glossary")
        .expect("Glossary tab button");
    vcx.simulate_click(glossary_btn.center(), Modifiers::default());
    draw(vcx);
    assert_eq!(
        vcx.read_entity(&tab, |t, _| t.active()),
        ProjectListKind::Glossary
    );

    // Glossary: refused blank add keeps draft open; cancel discards it.
    click(vcx, "glossary-documents-add");
    assert!(vcx.read_entity(&tab, |t, _| t.has_draft()));
    vcx.simulate_keystrokes("enter");
    draw(vcx);
    assert!(vcx.read_entity(&tab, |t, _| t.has_draft()));
    assert!(vcx.read_entity(&wb, |w, _| w.note().is_some()));
    vcx.simulate_input("Discarded");
    click(vcx, "glossary-documents-cancel");
    assert!(!vcx.read_entity(&tab, |t, _| t.has_draft()));
    vcx.read_entity(&wb, |w, _| {
        assert_eq!(
            w.workspace().project().elements(ElementKind::Term).count(),
            0
        );
    });

    // Glossary: add, edit name/description/Japanese, clear optional field, undo/redo, remove.
    click(vcx, "glossary-documents-add");
    vcx.simulate_input("ECU");
    click(vcx, "glossary-documents-add");
    assert!(
        vcx.read_entity(&tab, |t, _| t.active_rows().is_empty()),
        "typing is transient until submitted"
    );
    click(vcx, "glossary-documents-apply");
    let term_id = vcx.read_entity(&tab, |t, _| {
        assert!(!t.has_draft());
        assert_eq!(t.active_rows().len(), 1);
        assert_eq!(t.active_rows()[0].1[0], "ECU");
        t.active_rows()[0].0
    });

    click(vcx, "glossary-documents-cell-0-ECU");
    assert!(vcx.read_entity(&tab, |t, _| t.has_draft()));
    vcx.simulate_input("Discarded");
    vcx.simulate_keystrokes("escape");
    draw(vcx);
    assert!(!vcx.read_entity(&tab, |t, _| t.has_draft()));
    assert!(vcx.update(|window, cx| tab.focus_handle(cx).is_focused(window)));
    vcx.read_entity(&wb, |w, _| {
        let term = w.workspace().project().element(term_id).expect("term");
        assert_eq!(term.name(), "ECU");
    });

    click(vcx, "glossary-documents-cell-0-ECU");
    assert!(vcx.read_entity(&tab, |t, _| t.has_draft()));
    vcx.simulate_input("Gateway ECU");
    draw(vcx);
    click(vcx, "glossary-documents-cell-1-—");
    click(vcx, "glossary-documents-apply");
    assert!(!vcx.read_entity(&tab, |t, _| t.has_draft()));

    click(vcx, "glossary-documents-cell-0-Gateway ECU");
    vcx.simulate_input("Unapplied name");
    click(vcx, "glossary-documents-tab-documents");
    assert!(vcx.debug_bounds("glossary-documents-apply").is_none());
    click(vcx, "glossary-documents-tab-glossary");
    assert!(
        vcx.debug_bounds("glossary-documents-cell-0-Gateway ECU")
            .is_some()
    );
    assert!(!vcx.read_entity(&tab, |t, _| t.has_draft()));

    for (field, val) in [
        (ProjectListField::Description, "Central vehicle router"),
        (ProjectListField::Japanese, "ゲートウェイ"),
    ] {
        assert!(tab.update_in(vcx, |t, window, cx| {
            t.begin_edit(term_id, field, window, cx)
        }));
        tab.update_in(vcx, |t, window, cx| t.set_draft_text(val, window, cx));
        assert!(tab.update(vcx, |t, cx| t.apply_draft(cx)));
    }
    let visual_id = vcx.read_entity(&wb, |w, _| {
        let p = w.workspace().project();
        let (_, elem) = p
            .elements(ElementKind::Term)
            .find(|(id, _)| *id == term_id)
            .expect("term in model");
        assert_eq!(elem.name(), "Gateway ECU");
        assert_eq!(
            elem.attribute("description"),
            Some(&AttrValue::Text("Central vehicle router".into()))
        );
        assert_eq!(
            elem.attribute("ja"),
            Some(&AttrValue::Text("ゲートウェイ".into()))
        );
        p.element_visual_id(term_id).unwrap_or_default()
    });
    vcx.read_entity(&tab, |t, _| {
        assert_eq!(
            t.active_rows(),
            &[(
                term_id,
                vec![
                    "Gateway ECU".into(),
                    "Central vehicle router".into(),
                    "ゲートウェイ".into(),
                    visual_id.clone(),
                ]
            )]
        );
    });

    // Clear optional field (Japanese).
    assert!(tab.update_in(vcx, |t, window, cx| {
        t.begin_edit(term_id, ProjectListField::Japanese, window, cx)
    }));
    tab.update_in(vcx, |t, window, cx| t.set_draft_text("", window, cx));
    assert!(tab.update(vcx, |t, cx| t.apply_draft(cx)));
    vcx.read_entity(&wb, |w, _| {
        let (_, elem) = w
            .workspace()
            .project()
            .elements(ElementKind::Term)
            .find(|(id, _)| *id == term_id)
            .expect("term");
        assert_eq!(elem.attribute("ja"), None);
    });
    vcx.read_entity(&tab, |t, _| assert_eq!(t.active_rows()[0].1[2], ""));

    // External revision (undo) invalidates an open draft and restores the cleared value.
    assert!(tab.update_in(vcx, |t, window, cx| {
        t.begin_edit(term_id, ProjectListField::Description, window, cx)
    }));
    tab.update_in(vcx, |t, window, cx| t.set_draft_text("Stale", window, cx));
    draw(vcx);
    wb.update_in(vcx, |w, window, cx| w.run("focus-explorer", window, cx));
    let explorer_focus = vcx.update(|window, cx| window.focused(cx).expect("explorer focus"));
    wb.update_in(vcx, |w, window, cx| w.run("undo", window, cx));
    draw(vcx);
    assert!(vcx.update(|window, _| explorer_focus.is_focused(window)));
    vcx.read_entity(&tab, |t, _| {
        assert!(!t.has_draft(), "external revision clears open draft");
        assert_eq!(t.active_rows()[0].1[2], "ゲートウェイ");
    });
    wb.update_in(vcx, |w, window, cx| w.run("redo", window, cx));
    vcx.read_entity(&tab, |t, _| assert_eq!(t.active_rows()[0].1[2], ""));

    // Remove the glossary row through the rendered control, then restore it with undo.
    draw(vcx);
    click(vcx, "glossary-documents-remove-0");
    assert!(vcx.read_entity(&tab, |t, _| t.active_rows().is_empty()));
    wb.update_in(vcx, |w, window, cx| w.run("undo", window, cx));
    assert_eq!(vcx.read_entity(&tab, |t, _| t.active_rows().len()), 1);

    // Switch to Related documents via rendered button and edit all fields including inert link text.
    draw(vcx);
    let docs_btn = vcx
        .debug_bounds("glossary-documents-tab-documents")
        .expect("Documents tab button");
    vcx.simulate_click(docs_btn.center(), Modifiers::default());
    draw(vcx);
    assert_eq!(
        vcx.read_entity(&tab, |t, _| t.active()),
        ProjectListKind::Documents
    );

    assert!(tab.update_in(vcx, |t, window, cx| t.begin_add(window, cx)));
    tab.update_in(vcx, |t, window, cx| {
        t.set_draft_text("ISO 21434", window, cx)
    });
    assert!(tab.update(vcx, |t, cx| t.apply_draft(cx)));
    let doc_id = vcx.read_entity(&tab, |t, _| {
        assert_eq!(t.active_rows().len(), 1);
        t.active_rows()[0].0
    });
    let inert_link = "https://example.invalid/<script>alert(1)</script>";
    for (field, val) in [
        (ProjectListField::Name, "ISO/SAE 21434"),
        (ProjectListField::DocumentId, "ISO-21434"),
        (ProjectListField::Version, "2021"),
        (ProjectListField::Link, inert_link),
    ] {
        assert!(tab.update_in(vcx, |t, window, cx| {
            t.begin_edit(doc_id, field, window, cx)
        }));
        tab.update_in(vcx, |t, window, cx| t.set_draft_text(val, window, cx));
        assert!(tab.update(vcx, |t, cx| t.apply_draft(cx)));
    }
    vcx.read_entity(&wb, |w, _| {
        let (_, elem) = w
            .workspace()
            .project()
            .elements(ElementKind::Document)
            .find(|(id, _)| *id == doc_id)
            .expect("document in model");
        assert_eq!(elem.name(), "ISO/SAE 21434");
        assert_eq!(
            elem.attribute("document-id"),
            Some(&AttrValue::Text("ISO-21434".into()))
        );
        assert_eq!(
            elem.attribute("version"),
            Some(&AttrValue::Text("2021".into()))
        );
        assert_eq!(
            elem.attribute("link"),
            Some(&AttrValue::Text(inert_link.into()))
        );
    });
    vcx.read_entity(&tab, |t, _| {
        assert_eq!(
            t.active_rows(),
            &[(
                doc_id,
                vec![
                    "ISO/SAE 21434".into(),
                    "ISO-21434".into(),
                    "2021".into(),
                    inert_link.into(),
                ]
            )]
        );
    });

    // Clear optional field (Version) and verify undo/redo preserves active Documents tab.
    assert!(tab.update_in(vcx, |t, window, cx| {
        t.begin_edit(doc_id, ProjectListField::Version, window, cx)
    }));
    tab.update_in(vcx, |t, window, cx| t.set_draft_text("", window, cx));
    assert!(tab.update(vcx, |t, cx| t.apply_draft(cx)));
    vcx.read_entity(&tab, |t, _| assert_eq!(t.active_rows()[0].1[2], ""));
    wb.update_in(vcx, |w, window, cx| w.run("undo", window, cx));
    vcx.read_entity(&tab, |t, _| {
        assert_eq!(t.active(), ProjectListKind::Documents);
        assert_eq!(t.active_rows()[0].1[2], "2021");
    });
    wb.update_in(vcx, |w, window, cx| w.run("redo", window, cx));
    vcx.read_entity(&tab, |t, _| {
        assert_eq!(t.active(), ProjectListKind::Documents);
        assert_eq!(t.active_rows()[0].1[2], "");
    });
    vcx.read_entity(&wb, |w, _| {
        let elem = w
            .workspace()
            .project()
            .element(doc_id)
            .expect("document row present after version clear redo");
        assert_eq!(elem.attribute("version"), None);
    });

    // Read-only mode shows both lists and refuses all mutations on both kinds.
    assert!(tab.update_in(vcx, |t, window, cx| t.begin_add(window, cx)));
    draw(vcx);
    wb.update_in(vcx, |w, window, cx| w.run("focus-explorer", window, cx));
    wb.update(vcx, |w, cx| {
        w.set_read_only(Some("Read-only fixture".into()), cx)
    });
    draw(vcx);
    assert!(vcx.update(|window, _| explorer_focus.is_focused(window)));
    vcx.read_entity(&tab, |t, _| {
        assert!(t.read_only());
        assert!(!t.has_draft());
    });
    let note_before_clicks = vcx.read_entity(&wb, |w, _| w.note().map(str::to_owned));
    assert_ne!(note_before_clicks.as_deref(), Some("Read-only fixture"));
    for (selector, list, cells) in [
        (
            "glossary-documents-tab-glossary",
            ProjectListKind::Glossary,
            &[
                "glossary-documents-cell-0-Gateway ECU",
                "glossary-documents-cell-1-Central vehicle router",
                "glossary-documents-cell-2-—",
            ][..],
        ),
        (
            "glossary-documents-tab-documents",
            ProjectListKind::Documents,
            &[
                "glossary-documents-cell-0-ISO/SAE 21434",
                "glossary-documents-cell-1-ISO-21434",
                "glossary-documents-cell-2-—",
                "glossary-documents-cell-3-https://example.invalid/<script>alert(1)</script>",
            ][..],
        ),
    ] {
        click(vcx, selector);
        assert_eq!(vcx.read_entity(&tab, |t, _| t.active()), list);
        click(vcx, "glossary-documents-add");
        for &cell in cells {
            click(vcx, cell);
        }
        click(vcx, "glossary-documents-remove-0");
        assert!(vcx.debug_bounds("glossary-documents-apply").is_none());
        assert_eq!(
            vcx.read_entity(&wb, |w, _| w.note().map(str::to_owned)),
            note_before_clicks,
            "disabled controls should not invoke mutation handlers"
        );
    }
    assert!(!tab.update_in(vcx, |t, window, cx| t.begin_add(window, cx)));
    assert!(!tab.update_in(vcx, |t, window, cx| {
        t.begin_edit(doc_id, ProjectListField::Link, window, cx)
    }));
    assert!(!tab.update(vcx, |t, cx| t.remove_row(doc_id, cx)));
    assert_eq!(
        vcx.read_entity(&wb, |w, _| w.note().map(str::to_owned)),
        Some("Read-only fixture".into())
    );
    tab.update(vcx, |t, cx| t.set_active(ProjectListKind::Glossary, cx));
    assert_eq!(vcx.read_entity(&tab, |t, _| t.active_rows().len()), 1);
    assert!(!tab.update_in(vcx, |t, window, cx| t.begin_add(window, cx)));
    assert!(!tab.update_in(vcx, |t, window, cx| {
        t.begin_edit(term_id, ProjectListField::Name, window, cx)
    }));
    assert!(!tab.update(vcx, |t, cx| t.remove_row(term_id, cx)));
    wb.update(vcx, |w, cx| w.set_read_only(None, cx));
    assert!(!vcx.read_entity(&tab, |t, _| t.read_only()));

    // Remove document row after switching back, and verify undo/redo on the open tab.
    tab.update(vcx, |t, cx| t.set_active(ProjectListKind::Documents, cx));
    assert!(tab.update(vcx, |t, cx| t.remove_row(doc_id, cx)));
    assert!(vcx.read_entity(&tab, |t, _| t.active_rows().is_empty()));
    wb.update_in(vcx, |w, window, cx| w.run("undo", window, cx));
    vcx.read_entity(&tab, |t, _| {
        assert_eq!(t.active(), ProjectListKind::Documents);
        assert_eq!(t.active_rows().len(), 1);
        assert_eq!(t.active_rows()[0].0, doc_id);
    });
    wb.update_in(vcx, |w, window, cx| w.run("redo", window, cx));
    vcx.read_entity(&tab, |t, _| {
        assert_eq!(t.active(), ProjectListKind::Documents);
        assert!(t.active_rows().is_empty());
    });
    vcx.read_entity(&wb, |w, _| {
        assert!(w.workspace().project().element(doc_id).is_none());
    });

    // Closing discards unapplied drafts and reopening starts fresh on Glossary.
    assert!(tab.update_in(vcx, |t, window, cx| t.begin_add(window, cx)));
    wb.update_in(vcx, |w, window, cx| w.run("close-tab", window, cx));
    assert!(vcx.read_entity(&wb, |w, _| w.glossary_documents_tab().is_none()));
    wb.update_in(vcx, |w, window, cx| {
        w.run("show-glossary-documents", window, cx);
    });
    let reopened = vcx
        .read_entity(&wb, |w, _| w.glossary_documents_tab().cloned())
        .expect("reopened tab");
    vcx.read_entity(&reopened, |t, _| {
        assert!(!t.has_draft());
        assert_eq!(t.active(), ProjectListKind::Glossary);
        assert_eq!(t.active_rows().len(), 1);
    });

    // Project replacement removes the panel and discards old project data.
    let fresh = vcx.read_entity(&wb, |w, _| {
        Workspace::empty(Arc::clone(w.workspace().project().methodology()))
            .project()
            .clone()
    });
    wb.update_in(vcx, |w, window, cx| {
        w.show_project(fresh, "Fresh project", None, window, cx);
    });
    assert!(vcx.read_entity(&wb, |w, _| w.glossary_documents_tab().is_none()));
    wb.update_in(vcx, |w, window, cx| {
        w.run("show-glossary-documents", window, cx);
    });
    let replaced = vcx
        .read_entity(&wb, |w, _| w.glossary_documents_tab().cloned())
        .expect("tab on fresh project");
    vcx.read_entity(&replaced, |t, _| {
        assert!(t.rows(ProjectListKind::Glossary).is_empty());
        assert!(t.rows(ProjectListKind::Documents).is_empty());
    });
}

fn requirement_editor_fields_project(
    cx: &mut TestAppContext,
    declared_choices: bool,
) -> (Entity<Workbench>, &mut VisualTestContext) {
    use std::sync::Arc;

    use aegis_model::{Methodology, Project};
    use serde_json::json;

    cx.update(|cx| {
        gpui_component::init(cx);
        bind_all(cx);
    });
    let (wb, vcx) = cx.add_window_view(|window, cx| {
        apply_appearance(Appearance::Light, window, cx);
        Workbench::new(
            Rc::new(Catalog::load(Language::Ja)),
            Appearance::Light,
            None,
            window,
            cx,
        )
    });
    let mut pack: serde_json::Value =
        serde_json::from_str(Methodology::iso21434_r155_pack()).expect("built-in pack JSON");
    let definition = pack["methodology"].as_object_mut().expect("definition");
    definition.remove("translations");
    definition.remove("verification_methods");
    definition.remove("verification_results");
    if declared_choices {
        definition.insert(
            "verification_methods".into(),
            json!([{"key": "bench", "label": "Bench test"}]),
        );
        definition.insert(
            "verification_results".into(),
            json!([{"key": "pass", "label": "Pass"}]),
        );
        definition.insert(
            "translations".into(),
            json!({"ja": {
                "verification_methods": {"bench": "実機試験"},
                "verification_results": {"pass": "合格"}
            }}),
        );
    }
    let project = Project::new(Arc::new(
        Methodology::read_pack(pack.to_string().as_bytes()).expect("fixture pack"),
    ));
    wb.update_in(vcx, |w, window, cx| {
        w.show_project(project, "Requirements fixture", None, window, cx);
        w.run("show-traceability", window, cx);
    });
    (wb, vcx)
}

fn requirement_editor_fields_draw(vcx: &mut VisualTestContext) {
    vcx.run_until_parked();
    vcx.update(|window, cx| window.draw(cx).clear(cx));
}

fn requirement_editor_fields_click(vcx: &mut VisualTestContext, selector: &'static str) {
    requirement_editor_fields_draw(vcx);
    let bounds = vcx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("missing {selector}"));
    vcx.simulate_click(bounds.center(), gpui::Modifiers::default());
    requirement_editor_fields_draw(vcx);
}

#[gpui::test]
fn requirement_editor_fields_edit_records_and_store_pack_keys(cx: &mut TestAppContext) {
    use aegis_client::commands::VerificationField::{Method, Result};
    use aegis_model::{AttrValue, ElementKind, ElementRef};

    let (wb, vcx) = requirement_editor_fields_project(cx, true);
    let tab = vcx
        .read_entity(&wb, |w, _| w.trace_tab().cloned())
        .expect("Traceability");
    let editor = vcx.read_entity(&tab, |t, _| t.requirements_editor().clone());
    let click = requirement_editor_fields_click;
    click(vcx, "trace-mode-requirements");
    assert!(vcx.debug_bounds("trace-requirements-editor").is_some());
    let type_draft = |vcx: &mut VisualTestContext, text: &str| {
        editor.update_in(vcx, |e, window, cx| e.set_draft_text(text, window, cx));
    };
    let first = |vcx: &mut VisualTestContext, kind| {
        vcx.read_entity(&wb, |w, _| {
            w.workspace()
                .project()
                .elements(kind)
                .next()
                .expect("added record")
                .0
        })
    };

    click(vcx, "trace-add-requirement");
    click(vcx, "trace-apply");
    assert!(
        vcx.debug_bounds("trace-apply").is_some(),
        "invalid name keeps the draft"
    );
    type_draft(vcx, "Authenticate updates");
    click(vcx, "trace-apply");
    let requirement = first(vcx, ElementKind::Requirement);
    click(vcx, "trace-description");
    type_draft(vcx, "Validate the signature.\nReject an unsigned update.");
    click(vcx, "trace-apply");
    click(vcx, "trace-allocate");

    click(vcx, "trace-add-verification");
    type_draft(vcx, "Test update rejection");
    click(vcx, "trace-apply");
    let verification = first(vcx, ElementKind::Verification);
    assert!(wb.update(vcx, |w, cx| {
        w.apply_edit(
            &Edit::SetVerificationField {
                id: verification,
                field: Method,
                value: "legacy-review".into(),
            },
            cx,
        )
    }));
    vcx.read_entity(&editor, |e, cx| {
        assert_eq!(
            e.verification_choices(Method, cx),
            [("bench".into(), "実機試験".into())]
        );
        assert_eq!(
            e.verification_choices(Result, cx),
            [("pass".into(), "合格".into())]
        );
    });
    click(vcx, "trace-result-1");
    click(vcx, "trace-rename");
    type_draft(vcx, "Discard this");
    click(vcx, "trace-cancel");
    vcx.read_entity(&wb, |w, _| {
        let project = w.workspace().project();
        let req = project.element(requirement).expect("requirement");
        assert_eq!(req.name(), "Authenticate updates");
        assert_eq!(
            req.attribute("allocated-item"),
            Some(&AttrValue::Choice("yes".into()))
        );
        assert_eq!(
            project.description(ElementRef::Element(requirement)),
            Some("Validate the signature.\nReject an unsigned update.")
        );
        let ver = project.element(verification).expect("verification");
        assert_eq!(ver.name(), "Test update rejection");
        assert_eq!(
            ver.attribute("method"),
            Some(&AttrValue::Text("legacy-review".into()))
        );
        assert_eq!(
            ver.attribute("result"),
            Some(&AttrValue::Choice("pass".into()))
        );
    });
    click(vcx, "trace-method-1");
    click(vcx, "trace-result-0");
    click(vcx, "trace-rename");
    type_draft(vcx, "Test unsigned updates");
    click(vcx, "trace-apply");
    vcx.read_entity(&wb, |w, _| {
        let ver = w
            .workspace()
            .project()
            .element(verification)
            .expect("verification");
        assert_eq!(ver.name(), "Test unsigned updates");
        assert_eq!(
            ver.attribute("method"),
            Some(&AttrValue::Choice("bench".into()))
        );
        assert_eq!(ver.attribute("result"), None);
    });

    click(vcx, "trace-rename");
    type_draft(vcx, "Discard when selecting a different list");
    editor.update_in(vcx, |e, window, cx| {
        e.select(ElementKind::Requirement, requirement, window, cx)
    });
    requirement_editor_fields_draw(vcx);
    assert!(vcx.debug_bounds("trace-apply").is_none());
    editor.update_in(vcx, |e, window, cx| {
        e.select(ElementKind::Verification, verification, window, cx)
    });
    click(vcx, "trace-rename");
    type_draft(vcx, "Forbidden rename");
    vcx.update(|window, cx| {
        wb.update(cx, |w, cx| {
            w.set_read_only(Some("Review access".into()), cx)
        });
        assert!(!editor.update(cx, |e, cx| e.apply_draft(window, cx)));
    });
    requirement_editor_fields_draw(vcx);
    assert!(vcx.debug_bounds("trace-requirements-detail").is_some());
    assert!(vcx.debug_bounds("trace-rename").is_none());
    assert!(vcx.debug_bounds("trace-add-requirement").is_none());
    assert!(vcx.debug_bounds("trace-apply").is_none());
    vcx.read_entity(&wb, |w, _| {
        assert_eq!(
            w.workspace()
                .project()
                .element(verification)
                .expect("verification")
                .name(),
            "Test unsigned updates"
        );
    });
    click(vcx, "trace-mode-graph");
    assert!(vcx.read_entity(&tab, |t, _| t.graph_mode()));
    assert!(vcx.debug_bounds("trace-requirements-editor").is_none());
    click(vcx, "trace-mode-requirements");
    click(vcx, "trace-mode-matrix");
    assert!(!vcx.read_entity(&tab, |t, _| t.graph_mode()));
    assert!(vcx.debug_bounds("trace-requirements-editor").is_none());
}

#[gpui::test]
fn requirement_editor_fields_allow_free_text_and_remove_records(cx: &mut TestAppContext) {
    use aegis_model::{AttrValue, ElementKind};

    let (wb, vcx) = requirement_editor_fields_project(cx, false);
    let tab = vcx
        .read_entity(&wb, |w, _| w.trace_tab().cloned())
        .expect("Traceability");
    let editor = vcx.read_entity(&tab, |t, _| t.requirements_editor().clone());
    tab.update(vcx, |t, cx| t.show_requirements(cx));
    let click = requirement_editor_fields_click;
    for (selector, value) in [
        ("trace-add-verification", "Workshop review"),
        ("method", "Manual inspection"),
        ("result", "Needs a second reviewer"),
    ] {
        click(vcx, selector);
        editor.update_in(vcx, |e, window, cx| e.set_draft_text(value, window, cx));
        click(vcx, "trace-apply");
    }
    let id = vcx.read_entity(&wb, |w, _| {
        let (id, record) = w
            .workspace()
            .project()
            .elements(ElementKind::Verification)
            .next()
            .expect("added verification");
        assert_eq!(record.name(), "Workshop review");
        assert_eq!(
            record.attribute("method"),
            Some(&AttrValue::Text("Manual inspection".into()))
        );
        assert_eq!(
            record.attribute("result"),
            Some(&AttrValue::Text("Needs a second reviewer".into()))
        );
        id
    });
    click(vcx, "trace-remove");
    assert!(vcx.read_entity(&wb, |w, _| w.workspace().project().element(id).is_none()));
}

#[gpui::test]
fn requirement_editor_links_follow_the_selected_record_and_undo(cx: &mut TestAppContext) {
    use aegis_model::ElementKind::{Requirement, Verification};
    use aegis_model::LinkTarget::{Component, Control, Goal, Requirement as Requires};
    use aegis_model::{AttrValue, ControlId, GoalId};

    let (wb, vcx) = requirement_editor_fields_project(cx, false);
    let tab = vcx.read_entity(&wb, |w, _| w.trace_tab().cloned()).unwrap();
    let editor = vcx.read_entity(&tab, |t, _| t.requirements_editor().clone());
    tab.update(vcx, |t, cx| t.show_requirements(cx));
    let (req, other, ver) = (
        ElementId::new_v7(),
        ElementId::new_v7(),
        ElementId::new_v7(),
    );
    let (ecu, gateway) = (ComponentId::new_v7(), ComponentId::new_v7());
    let (goal, control) = (GoalId::new_v7(), ControlId::new_v7());
    let apply = |vcx: &mut VisualTestContext, edit: Edit| {
        assert!(wb.update(vcx, |w, cx| w.apply_edit(&edit, cx)));
    };
    for (kind, id, name) in [
        (Requirement, req, "Authenticate updates"),
        (Requirement, other, "Record update failures"),
        (Verification, ver, "Review updates"),
    ] {
        apply(
            vcx,
            Edit::AddRequirementRecord {
                kind,
                id,
                name: name.into(),
            },
        );
    }
    for (id, name) in [(ecu, "ECU"), (gateway, "Gateway")] {
        apply(
            vcx,
            Edit::AddComponent {
                id,
                name: name.into(),
                parent: None,
            },
        );
    }
    apply(
        vcx,
        Edit::AddGoal {
            id: goal,
            name: "Trusted updates".into(),
        },
    );
    apply(
        vcx,
        Edit::AddControl {
            id: control,
            name: "Signature check".into(),
        },
    );

    let select = |vcx: &mut VisualTestContext, kind, id| {
        editor.update_in(vcx, |e, window, cx| e.select(kind, id, window, cx));
        requirement_editor_fields_draw(vcx);
    };
    let click = requirement_editor_fields_click;
    let row = |target| format!("trace-target-{target:?}");
    let toggle =
        |vcx: &mut VisualTestContext, target| click(vcx, format!("{}-toggle", row(target)).leak());
    let shown =
        |vcx: &mut VisualTestContext, target| vcx.debug_bounds(row(target).leak()).is_some();
    let read_links = |vcx: &mut VisualTestContext, id| {
        vcx.read_entity(&wb, |w, _| {
            w.workspace()
                .project()
                .element(id)
                .unwrap()
                .links()
                .to_vec()
        })
    };
    let undo = |vcx: &mut VisualTestContext| {
        wb.update_in(vcx, |w, window, cx| w.run("undo", window, cx));
        requirement_editor_fields_draw(vcx);
    };

    select(vcx, Requirement, req);
    assert!(shown(vcx, Goal(goal)));
    assert!(!shown(vcx, Requires(other)));
    assert!(!shown(vcx, Control(control)));
    toggle(vcx, Goal(goal));
    click(vcx, "trace-target-controls");
    toggle(vcx, Control(control));
    click(vcx, "trace-target-components");
    wb.update(vcx, |w, cx| {
        w.select_element(Some(Selection::Component(ecu)), cx)
    });
    toggle(vcx, Component(ecu));
    toggle(vcx, Component(gateway));
    click(vcx, "trace-allocate");
    let allocated = [
        Component(ecu),
        Component(gateway),
        Goal(goal),
        Control(control),
    ];
    let mut expected = allocated.to_vec();
    expected.sort_unstable();
    assert_eq!(read_links(vcx, req), expected);
    assert!(read_links(vcx, other).is_empty());
    vcx.read_entity(&wb, |w, _| {
        assert_eq!(
            w.workspace()
                .project()
                .element(req)
                .unwrap()
                .attribute("allocated-item"),
            Some(&AttrValue::Choice("yes".into()))
        );
    });

    vcx.read_entity(&wb, |w, cx| {
        let id = w.workspace().project().element_visual_id(req).unwrap();
        let inspector = w.inspector().read(cx).view().unwrap();
        assert!(
            inspector
                .fields
                .iter()
                .any(|field| field.value == format!("{id} · Authenticate updates"))
        );
    });

    click(vcx, "trace-target-filter");
    vcx.simulate_input("no matches");
    requirement_editor_fields_draw(vcx);
    assert!(shown(vcx, Component(ecu)));
    toggle(vcx, Component(ecu));
    assert!(
        !shown(vcx, Component(ecu)),
        "the filter excludes the unlinked target"
    );
    assert_eq!(
        read_links(vcx, req),
        expected
            .iter()
            .copied()
            .filter(|&t| t != Component(ecu))
            .collect::<Vec<_>>()
    );
    undo(vcx);
    assert!(shown(vcx, Component(ecu)));
    assert_eq!(read_links(vcx, req), expected);
    apply(vcx, Edit::RemoveComponent { component: ecu });
    requirement_editor_fields_draw(vcx);
    assert!(!shown(vcx, Component(ecu)));
    assert!(!read_links(vcx, req).contains(&Component(ecu)));
    undo(vcx);
    assert!(shown(vcx, Component(ecu)));
    assert_eq!(read_links(vcx, req), expected);

    select(vcx, Verification, ver);
    assert!(vcx.debug_bounds("trace-target-goals").is_none());
    assert!(!shown(vcx, Goal(goal)));
    assert!(!shown(vcx, Control(control)));
    assert!(!shown(vcx, Component(ecu)));
    toggle(vcx, Requires(req));
    toggle(vcx, Requires(other));
    let mut verified = [Requires(req), Requires(other)];
    verified.sort_unstable();
    assert_eq!(read_links(vcx, ver), verified);
    assert_eq!(read_links(vcx, req), expected);
    assert!(read_links(vcx, other).is_empty());

    wb.update(vcx, |w, cx| {
        w.set_read_only(Some("Review access".into()), cx)
    });
    requirement_editor_fields_draw(vcx);
    assert!(shown(vcx, Requires(req)));
    assert!(shown(vcx, Requires(other)));
    assert!(
        vcx.debug_bounds(format!("{}-toggle", row(Requires(req))).leak())
            .is_none()
    );
    let seq = vcx.read_entity(&wb, |w, _| w.workspace().confirmed_seq());
    assert!(!editor.update(vcx, |e, cx| e.set_link(
        Verification,
        ver,
        Requires(req),
        false,
        cx
    )));
    assert_eq!(read_links(vcx, ver), verified);
    assert_eq!(
        vcx.read_entity(&wb, |w, _| w.workspace().confirmed_seq()),
        seq
    );
}

#[gpui::test]
fn requirement_editor_links_restore_removed_requirement(cx: &mut TestAppContext) {
    use aegis_model::ElementKind::{Requirement, Verification};
    use aegis_model::LinkTarget;

    let (wb, vcx) = requirement_editor_fields_project(cx, false);
    let tab = vcx.read_entity(&wb, |w, _| w.trace_tab().cloned()).unwrap();
    let editor = vcx.read_entity(&tab, |t, _| t.requirements_editor().clone());
    tab.update(vcx, |t, cx| t.show_requirements(cx));
    let (req, ver) = (ElementId::new_v7(), ElementId::new_v7());
    for (kind, id, name) in [
        (Requirement, req, "Retain records"),
        (Verification, ver, "Audit records"),
    ] {
        assert!(wb.update(vcx, |w, cx| {
            w.apply_edit(
                &Edit::AddRequirementRecord {
                    kind,
                    id,
                    name: name.into(),
                },
                cx,
            )
        }));
    }
    let target = LinkTarget::Requirement(req);
    editor.update_in(vcx, |e, window, cx| e.select(Verification, ver, window, cx));
    assert!(editor.update(vcx, |e, cx| e.set_link(Verification, ver, target, true, cx)));
    let selector: &'static str = format!("trace-target-{target:?}").leak();
    requirement_editor_fields_draw(vcx);
    assert!(vcx.debug_bounds(selector).is_some());

    assert!(wb.update(vcx, |w, cx| {
        w.apply_edit(
            &Edit::RemoveRequirementRecord {
                kind: Requirement,
                id: req,
            },
            cx,
        )
    }));
    requirement_editor_fields_draw(vcx);
    assert!(vcx.debug_bounds(selector).is_none());
    vcx.read_entity(&wb, |w, _| {
        let project = w.workspace().project();
        assert!(project.element(req).is_none());
        assert!(project.element(ver).unwrap().links().is_empty());
    });

    wb.update_in(vcx, |w, window, cx| w.run("undo", window, cx));
    requirement_editor_fields_draw(vcx);
    assert!(vcx.debug_bounds(selector).is_some());
    vcx.read_entity(&wb, |w, _| {
        let project = w.workspace().project();
        assert!(project.element(req).is_some());
        assert_eq!(project.element(ver).unwrap().links(), &[target]);
    });
}

#[gpui::test]
fn tree_tab_supports_pinch_zoom(cx: &mut TestAppContext) {
    let (_wb, tab, vcx) = focused_tree_tab(cx);
    let before = vcx.read_entity(&tab, |t, _| t.zoom_percent());
    tab.update(vcx, |t, cx| t.zoom_by_pinch(0.25, cx));
    let zoomed_in = vcx.read_entity(&tab, |t, _| t.zoom_percent());
    assert!(zoomed_in > before, "positive pinch delta should zoom in");

    tab.update(vcx, |t, cx| t.zoom_by_pinch(-0.25, cx));
    let zoomed_out = vcx.read_entity(&tab, |t, _| t.zoom_percent());
    assert!(
        zoomed_out < zoomed_in,
        "negative pinch delta should zoom out"
    );

    tab.update(vcx, |t, cx| t.zoom_reset(cx));
    assert_eq!(vcx.read_entity(&tab, |t, _| t.zoom_percent()), 100);
}

/// Parties and conditions could once only come from an import: this adds
/// both from the window, starting at the explorer.
#[gpui::test]
fn parties_and_conditions_are_added_from_the_window(cx: &mut TestAppContext) {
    use aegis_client::pages::ProjectListKind;
    use gpui::Modifiers;

    let (wb, vcx) = open_workbench(cx, Appearance::Light);
    let draw = |vcx: &mut VisualTestContext| {
        vcx.run_until_parked();
        vcx.update(|window, cx| window.draw(cx).clear(cx));
    };
    let click = |vcx: &mut VisualTestContext, selector: String| {
        let bounds = vcx
            .debug_bounds(Box::leak(selector.clone().into_boxed_str()))
            .unwrap_or_else(|| panic!("missing {selector}"));
        vcx.simulate_click(bounds.center(), Modifiers::default());
        draw(vcx);
    };
    draw(vcx);
    wb.update_in(vcx, |w, window, cx| {
        w.open(
            ExplorerKey::Folder(Owner::Project, Folder::Parties),
            window,
            cx,
        );
    });
    draw(vcx);
    let tab = vcx
        .read_entity(&wb, |w, _| w.glossary_documents_tab().cloned())
        .expect("the parties open in the project lists");

    for (switch, list, name, column, value) in [
        (
            "glossary-documents-tab-parties",
            ProjectListKind::Parties,
            "Bosch",
            1,
            "supplier",
        ),
        (
            "glossary-documents-tab-conditions",
            ProjectListKind::Conditions,
            "OBD port fitted",
            1,
            "false",
        ),
    ] {
        click(vcx, switch.into());
        let count = vcx.read_entity(&tab, |t, _| {
            assert_eq!(t.active(), list);
            t.active_rows().len()
        });
        click(vcx, "glossary-documents-add".into());
        vcx.simulate_input(name);
        click(vcx, "glossary-documents-apply".into());
        let row = vcx.read_entity(&tab, |t, _| {
            assert_eq!(t.active_rows().len(), count + 1);
            t.active_rows()
                .iter()
                .position(|(_, cells)| cells[0] == name)
                .expect("the new row")
        });
        click(
            vcx,
            format!("glossary-documents-choice-{}-{value}", row * 4 + column),
        );
        assert_eq!(
            vcx.read_entity(&tab, |t, _| t.active_rows()[row].1[column].clone()),
            value
        );
        click(vcx, format!("glossary-documents-remove-{row}"));
        assert_eq!(
            vcx.read_entity(&tab, |t, _| t.active_rows().len()),
            count,
            "{list:?} row is gone again"
        );
    }
}
