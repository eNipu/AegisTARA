//! Headless GPUI tests for find in page (UI-16) and for back and forward
//! (UI-15).
#![cfg(any(target_os = "macos", target_os = "windows"))]

use std::rc::Rc;

use aegis_client::explorer::{ExplorerKey, Folder, Owner};
use aegis_client::i18n::{Catalog, Language};
use aegis_client::settings::Appearance;
use aegis_client::view::Selection;
use aegis_model::{AssetId, NodeId, ThreatId, TreeId};
use aegis_workbench::app::{TableTab, Workbench, apply_appearance, bind_all};
use gpui::{AppContext as _, Entity, TestAppContext, VisualTestContext};

const FIND: &str = if cfg!(target_os = "macos") {
    "cmd-f"
} else {
    "ctrl-f"
};
const BACK: &str = if cfg!(target_os = "macos") {
    "cmd-["
} else {
    "alt-left"
};
const FORWARD: &str = if cfg!(target_os = "macos") {
    "cmd-]"
} else {
    "alt-right"
};

const fn page(folder: Folder) -> ExplorerKey {
    ExplorerKey::Folder(Owner::Project, folder)
}

fn open_workbench(cx: &mut TestAppContext) -> (Entity<Workbench>, &mut VisualTestContext) {
    cx.update(|cx| {
        gpui_component::init(cx);
        bind_all(cx);
    });
    let catalog = Rc::new(Catalog::load(Language::En));
    let (wb, vcx) = cx.add_window_view(|window, cx| {
        apply_appearance(Appearance::Light, window, cx);
        Workbench::new(catalog, Appearance::Light, None, window, cx)
    });
    draw(vcx);
    (wb, vcx)
}

fn draw(vcx: &mut VisualTestContext) {
    vcx.run_until_parked();
    vcx.update(|window, cx| window.draw(cx).clear(cx));
}

fn open(wb: &Entity<Workbench>, key: ExplorerKey, vcx: &mut VisualTestContext) {
    wb.update_in(vcx, |w, window, cx| w.open(key, window, cx));
    draw(vcx);
}

fn go(wb: &Entity<Workbench>, to: Selection, vcx: &mut VisualTestContext) {
    wb.update_in(vcx, |w, window, cx| w.open_target(to, window, cx));
    draw(vcx);
}

fn press(keys: &str, vcx: &mut VisualTestContext) {
    vcx.simulate_keystrokes(keys);
    draw(vcx);
}

fn table(
    wb: &Entity<Workbench>,
    key: ExplorerKey,
    vcx: &mut VisualTestContext,
) -> Entity<TableTab> {
    vcx.read_entity(wb, |w, _| w.table_tab(key))
        .expect("the table is open")
}

/// The first attack tree of the sample and its steps.
fn first_tree(
    wb: &Entity<Workbench>,
    vcx: &mut VisualTestContext,
) -> (TreeId, Vec<(NodeId, String)>) {
    vcx.read_entity(wb, |w, _| {
        let project = w.workspace().project();
        let (_, id, tree) = project.attack_trees().next().expect("a tree");
        let steps = tree.iter().map(|(_, id, n)| (id, n.label().to_owned()));
        (id, steps.collect())
    })
}

#[gpui::test]
fn find_shows_only_the_rows_that_match(cx: &mut TestAppContext) {
    let (wb, vcx) = open_workbench(cx);
    let key = page(Folder::Threats);
    open(&wb, key, vcx);
    let tab = table(&wb, key, vcx);
    let all = vcx.read_entity(&tab, |t, _| t.visible_row_count());
    let first = vcx.read_entity(&tab, |t, _| {
        t.displayed_row(0).expect("a row").cells[0].text.clone()
    });
    let undo = vcx.read_entity(&wb, |w, _| w.has_unsaved_changes());

    press(FIND, vcx);
    vcx.simulate_input(&first.to_lowercase());
    draw(vcx);
    assert_eq!(vcx.read_entity(&tab, |t, _| t.visible_row_count()), 1);

    // Typing, also Backspace, stays in the search line.
    press("backspace", vcx);
    assert!(vcx.read_entity(&tab, |t, _| t.visible_row_count()) >= 1);
    assert_eq!(vcx.read_entity(&wb, |w, _| w.has_unsaved_changes()), undo);

    // Enter goes to the rows, Escape in the line shows all rows again.
    press("enter", vcx);
    assert!(vcx.read_entity(&tab, |t, _| t.selection().is_some()));
    press(FIND, vcx);
    press("escape", vcx);
    vcx.read_entity(&tab, |t, _| {
        assert_eq!(t.visible_row_count(), all);
        assert!(t.find_bar().is_none());
    });
}

#[gpui::test]
fn find_on_an_attack_tree_goes_from_step_to_step(cx: &mut TestAppContext) {
    let (wb, vcx) = open_workbench(cx);
    let (tree, steps) = first_tree(&wb, vcx);
    go(&wb, Selection::Tree(tree), vcx);
    let (id, label) = steps.last().expect("a step").clone();
    press(FIND, vcx);
    vcx.simulate_input(&label);
    draw(vcx);
    let selected = vcx.read_entity(&wb, |w, cx| w.inspector().read(cx).selection());
    assert_eq!(selected, Some(Selection::TreeNode(tree, id)));
    let count = vcx.read_entity(&wb, |w, cx| {
        w.active_tree_tab(cx).expect("tree").read(cx).node_count()
    });
    press("enter", vcx);
    press("backspace", vcx);
    let after = vcx.read_entity(&wb, |w, cx| {
        w.active_tree_tab(cx).expect("tree").read(cx).node_count()
    });
    assert_eq!(count, after, "Backspace deletes a letter, not a step");
}

#[gpui::test]
fn back_and_forward_restore_the_page_and_the_entry(cx: &mut TestAppContext) {
    let (wb, vcx) = open_workbench(cx);
    let (asset, threat): (AssetId, ThreatId) = vcx.read_entity(&wb, |w, _| {
        let p = w.workspace().project();
        let asset = p.assets().next().expect("an asset").1;
        let threat = p.threat_scenarios().next().expect("a threat").1;
        (asset, threat)
    });
    let (tree, steps) = first_tree(&wb, vcx);
    let step = Selection::TreeNode(tree, steps.last().expect("a step").0);
    let places = [Selection::Asset(asset), Selection::Threat(threat), step];
    for to in places {
        go(&wb, to, vcx);
    }
    let on = |vcx: &mut VisualTestContext| {
        vcx.read_entity(&wb, |w, cx| w.inspector().read(cx).selection())
    };
    assert_eq!(on(vcx), Some(step));
    let tab = vcx
        .read_entity(&wb, |w, cx| w.active_tree_tab(cx))
        .expect("tree");
    assert_eq!(
        vcx.read_entity(&tab, |t, _| t.selected_node()),
        Some(steps.last().expect("a step").0)
    );

    // Back passes the pages as they were, whatever lies between two entries.
    let mut seen = Vec::new();
    for _ in 0..12 {
        press(BACK, vcx);
        seen.push(on(vcx));
    }
    let order: Vec<_> = [Selection::Threat(threat), Selection::Asset(asset)]
        .map(|s| seen.iter().position(|x| *x == Some(s)))
        .into();
    assert!(order[0].is_some() && order[0] < order[1], "{seen:?}");

    for _ in 0..12 {
        press(FORWARD, vcx);
    }
    assert_eq!(on(vcx), Some(step));
    assert!(
        vcx.read_entity(&wb, |w, cx| w.active_tree_tab(cx))
            .is_some()
    );
}

#[gpui::test]
fn back_opens_a_closed_page_and_skips_a_removed_entry(cx: &mut TestAppContext) {
    use aegis_client::commands::Edit;
    let (wb, vcx) = open_workbench(cx);
    let threats: Vec<ThreatId> = vcx.read_entity(&wb, |w, _| {
        let threats = w.workspace().project().threat_scenarios();
        threats.map(|(_, id, _)| id).take(2).collect()
    });
    go(&wb, Selection::Threat(threats[0]), vcx);
    go(&wb, Selection::Threat(threats[1]), vcx);
    open(&wb, page(Folder::Assets), vcx);
    wb.update_in(vcx, |w, window, cx| {
        w.run("close-tab", window, cx);
        w.apply_edit(&Edit::RemoveThreat { threat: threats[1] }, cx);
    });
    draw(vcx);
    for _ in 0..12 {
        press(BACK, vcx);
        let on = vcx.read_entity(&wb, |w, cx| w.inspector().read(cx).selection());
        assert_ne!(on, Some(Selection::Threat(threats[1])));
        if on == Some(Selection::Threat(threats[0])) {
            return;
        }
    }
    panic!("back never reached the first threat");
}
