//! What a screen reader gets from the window (269).
#![cfg(any(target_os = "macos", target_os = "windows"))]

use std::rc::Rc;

use aegis_client::demo::demo_workspace;
use aegis_client::explorer::{ExplorerKey, Folder, Owner};
use aegis_client::grid::GridSelection;
use aegis_client::i18n::{Catalog, Language};
use aegis_client::settings::Appearance;
use aegis_client::view::Selection;
use aegis_model::{NodeId, Project, TreeId};
use aegis_workbench::app::{Workbench, apply_appearance, bind_all};
use gpui::{AppContext as _, Entity, Focusable as _, Modifiers, TestAppContext, VisualTestContext};
use serde_json::Value;

const ASSETS: ExplorerKey = ExplorerKey::Folder(Owner::Project, Folder::Assets);
const PAGES: [Folder; 12] = [
    Folder::Overview,
    Folder::ItemDefinition,
    Folder::Configurations,
    Folder::AttackerProfile,
    Folder::ProjectSettings,
    Folder::Assets,
    Folder::Damage,
    Folder::Threats,
    Folder::Trees,
    Folder::Risks,
    Folder::Goals,
    Folder::Problems,
];
/// Icon buttons of the dock library, which has no way to name them.
const DOCK: [&str; 3] = ["\"menu\"", "\"toggle-dock:", "\"close-tab\""];

/// The window as a screen reader gets it.
struct Heard(Value);

impl Heard {
    fn nodes(&self) -> impl Iterator<Item = (&String, &Value)> {
        self.0["nodes"].as_object().expect("nodes").iter()
    }

    /// What is said for a node: its label, or the texts in it.
    fn name(&self, node: &Value) -> String {
        let aria = &node["aria"];
        let own = aria["label"]
            .as_str()
            .or_else(|| match aria["role"].as_str() {
                Some("Label") => aria["value"].as_str(),
                _ => None,
            });
        own.map(str::to_owned).unwrap_or_else(|| {
            let children = node["children"].as_array().into_iter().flatten();
            let texts: Vec<String> = children
                .map(|id| &self.0["nodes"][id.as_str().expect("id")])
                .filter(|child| child["aria"]["role"] == "Label")
                .map(|child| self.name(child))
                .collect();
            texts.join(" ")
        })
    }

    fn names(&self, role: &str) -> Vec<String> {
        self.nodes()
            .filter(|(_, n)| n["aria"]["role"] == role)
            .map(|(_, n)| self.name(n))
            .collect()
    }

    /// The name of the node the screen reader stands on.
    fn at(&self) -> String {
        let id = &self.0["active_descendant_focus"];
        id.as_str()
            .map(|id| self.name(&self.0["nodes"][id]))
            .unwrap_or_default()
    }
}

fn demo(
    language: Language,
    cx: &mut TestAppContext,
) -> (Entity<Workbench>, &mut VisualTestContext) {
    cx.update(|cx| {
        gpui_component::init(cx);
        bind_all(cx);
    });
    let project = demo_workspace(language).project().clone();
    let (wb, vcx) = cx.add_window_view(|window, cx| {
        apply_appearance(Appearance::Light, window, cx);
        let catalog = Rc::new(Catalog::load(language));
        Workbench::new(catalog, Appearance::Light, None, window, cx)
    });
    wb.update_in(vcx, |w, window, cx| {
        w.show_project(project, "Demo", None, window, cx);
    });
    vcx.simulate_accessibility_activation();
    (wb, vcx)
}

/// Draws a frame in which only the outermost view changed.
fn hear(wb: &Entity<Workbench>, vcx: &mut VisualTestContext) -> Heard {
    vcx.run_until_parked();
    wb.update(vcx, |_, cx| cx.notify());
    vcx.run_until_parked();
    let json = vcx.update(|window, _| window.debug_a11y_tree_json());
    Heard(serde_json::from_str(&json.expect("a screen reader is on")).expect("json"))
}

fn first_tree(p: &Project) -> (TreeId, NodeId) {
    let (_, id, tree) = p.attack_trees().next().expect("a tree");
    (id, tree.id_of(tree.root()).expect("root"))
}

#[gpui::test]
fn every_control_on_every_page_has_a_name(cx: &mut TestAppContext) {
    let (wb, vcx) = demo(Language::Ja, cx);
    let (tree, _) = vcx.read_entity(&wb, |w, _| first_tree(w.workspace().project()));
    let check = |page: &str, vcx: &mut VisualTestContext| {
        let heard = hear(&wb, vcx);
        let nameless: Vec<_> = heard
            .nodes()
            .filter(|(_, n)| {
                let role = n["aria"]["role"].as_str().unwrap_or_default();
                let id = n["element_id"].as_str().unwrap_or_default();
                !matches!(role, "Row" | "TabList" | "TextRun" | "ListBox" | "Group")
                    && !DOCK.iter().any(|dock| id.contains(dock))
                    && heard.name(n).is_empty()
                    && n["aria"]["placeholder"].is_null()
            })
            .map(|(_, n)| format!("{} {}", n["aria"], n["element_id"]))
            .collect();
        assert!(nameless.is_empty(), "{page}: {nameless:#?}");
    };
    for folder in PAGES {
        wb.update_in(vcx, |w, window, cx| {
            w.open(ExplorerKey::Folder(Owner::Project, folder), window, cx);
        });
        check(&format!("{folder:?}"), vcx);
    }
    wb.update_in(vcx, |w, window, cx| {
        w.open_target(Selection::Tree(tree), window, cx);
    });
    check("tree", vcx);
    for command in [
        "find-in-page",
        "show-reports",
        "show-traceability",
        "show-what-if",
        "show-summary",
        "app-settings",
        "show-parties",
        "show-glossary-documents",
        "show-shortcuts",
        "palette",
    ] {
        wb.update_in(vcx, |w, window, cx| w.run(command, window, cx));
        check(command, vcx);
    }
}

#[gpui::test]
fn the_cell_and_the_node_in_use_are_read_out(cx: &mut TestAppContext) {
    let (wb, vcx) = demo(Language::En, cx);
    wb.update_in(vcx, |w, window, cx| w.open(ASSETS, window, cx));
    let table = vcx
        .read_entity(&wb, |w, _| w.table_tab(ASSETS))
        .expect("assets");
    table.update_in(vcx, |t, window, cx| {
        window.focus(&t.focus_handle(cx), cx);
        t.set_selection(Some(GridSelection::single(1, 1)), cx);
    });
    let heard = hear(&wb, vcx);
    assert_eq!(heard.at(), "Asset: Alarm signal");
    let cells = heard.names("GridCell");
    assert!(cells.contains(&"Worst risk: High".to_owned()), "{cells:?}");
    // The page is still there when only something else was drawn.
    assert_eq!(hear(&wb, vcx).names("GridCell"), cells);
    let rows = heard.names("TreeItem");
    assert!(rows.contains(&"Harms, 8".to_owned()), "{rows:?}");
    let controls = ExplorerKey::Folder(Owner::Project, Folder::Controls);
    wb.update_in(vcx, |w, _, cx| w.select(controls, cx));
    let heard = hear(&wb, vcx);
    let (_, picked) = heard
        .nodes()
        .find(|(_, n)| n["aria"]["role"] == "TreeItem" && n["aria"]["selected"] == true)
        .expect("the selected row");
    let place = (
        &picked["aria"]["position_in_set"],
        &picked["aria"]["size_of_set"],
    );
    assert_eq!(place, (&2.into(), &6.into()), "{}", heard.name(picked));

    let (tree, root) = vcx.read_entity(&wb, |w, _| first_tree(w.workspace().project()));
    let tab = wb.update_in(vcx, |w, window, cx| {
        w.open_target(Selection::Tree(tree), window, cx);
        w.active_tree_tab(cx).expect("tree tab")
    });
    tab.update_in(vcx, |t, window, cx| {
        window.focus(&t.focus_handle(cx), cx);
        t.select_node(root, cx);
    });
    let said = hear(&wb, vcx).at();
    assert!(
        said.contains("OR gate with 3 children. Root of the tree. Rating Very low."),
        "{said}"
    );
}

#[gpui::test]
fn the_keyboard_goes_from_the_explorer_into_every_page(cx: &mut TestAppContext) {
    let (wb, vcx) = demo(Language::En, cx);
    let (tree, _) = vcx.read_entity(&wb, |w, _| first_tree(w.workspace().project()));
    let tree = ExplorerKey::Element(Owner::Project, Folder::Trees, Selection::Tree(tree));
    for key in PAGES
        .map(|f| ExplorerKey::Folder(Owner::Project, f))
        .into_iter()
        .chain([tree])
    {
        wb.update_in(vcx, |w, window, cx| {
            w.run("focus-explorer", window, cx);
            w.select(key, cx);
        });
        vcx.run_until_parked();
        let explorer = vcx.update(|window, cx| window.focused(cx));
        vcx.simulate_keystrokes("enter");
        vcx.update(|window, cx| {
            let page = window.focused(cx);
            assert_ne!(page, explorer, "{key:?} takes the keyboard");
            window.focus_next(cx);
            let next = window.focused(cx).expect("a control");
            let page = page.expect("a page");
            assert!(next != page && page.contains(&next, window), "{key:?}");
        });
    }
    // The keyboard is on a control of a page that closes.
    wb.update_in(vcx, |w, window, cx| w.run("close-tab", window, cx));
    vcx.run_until_parked();
    let page = vcx.update(|window, cx| window.focused(cx)).expect("a page");
    vcx.update(|window, cx| {
        window.focus_next(cx);
        assert!(page.contains_focused(window, cx), "the page shown now");
    });
}

#[gpui::test]
fn a_button_in_a_page_and_the_page_share_the_keyboard(cx: &mut TestAppContext) {
    let (wb, vcx) = demo(Language::En, cx);
    let (id, _) = vcx.read_entity(&wb, |w, _| first_tree(w.workspace().project()));
    let tree = wb.update_in(vcx, |w, window, cx| {
        w.open_target(Selection::Tree(id), window, cx);
        w.run("focus-explorer", window, cx);
        w.active_tree_tab(cx).expect("tree tab")
    });
    vcx.run_until_parked();
    // The arrow keys walk the tree after a click on a button above it.
    let button = vcx.debug_bounds("tree-detail-mode").expect("button");
    vcx.simulate_click(button.center(), Modifiers::default());
    assert!(tree.update_in(vcx, |t, window, cx| t.focus_handle(cx).is_focused(window)));

    // Enter on a button of a table page is not for the chosen cell.
    wb.update_in(vcx, |w, window, cx| w.open(ASSETS, window, cx));
    let table = vcx
        .read_entity(&wb, |w, _| w.table_tab(ASSETS))
        .expect("assets");
    table.update_in(vcx, |t, window, cx| {
        window.focus(&t.focus_handle(cx), cx);
        t.set_selection(Some(GridSelection::single(1, 1)), cx);
        window.focus_next(cx);
    });
    vcx.run_until_parked();
    vcx.simulate_keystrokes("enter");
    assert!(
        !vcx.read_entity(&table, |t, _| t.is_editing()),
        "the button"
    );
    table.update_in(vcx, |t, window, cx| window.focus(&t.focus_handle(cx), cx));
    vcx.run_until_parked();
    vcx.simulate_keystrokes("enter");
    assert!(vcx.read_entity(&table, |t, _| t.is_editing()), "the cell");
}
