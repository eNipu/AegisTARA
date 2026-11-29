//! A system from a template through the palette, and its integration
//! properties answered on the Item definition tab, with undo (job 211).
#![cfg(any(target_os = "macos", target_os = "windows"))]

use std::rc::Rc;

use aegis_client::command_table::command;
use aegis_client::explorer::{ExplorerKey, Folder, Owner};
use aegis_client::i18n::{Catalog, Language};
use aegis_client::settings::Appearance;
use aegis_model::{ConditionId, ElementId, ElementKind};
use aegis_workbench::app::{Workbench, apply_appearance, bind_all};
use gpui::{AppContext as _, Entity, TestAppContext, VisualTestContext};

fn redraw(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
}

fn press(cx: &mut VisualTestContext, keys: &str) {
    cx.simulate_keystrokes(keys);
    redraw(cx);
}

fn open_palette(cx: &mut VisualTestContext) {
    let keys = command("palette")
        .and_then(|c| c.keys_for(cfg!(target_os = "macos")))
        .expect("the palette has keys");
    press(cx, &keys);
}

/// Types `text` word by word, a space key between words.
fn type_text(cx: &mut VisualTestContext, text: &str) {
    for (i, word) in text.split(' ').enumerate() {
        if i > 0 {
            cx.simulate_keystrokes("space");
        }
        cx.simulate_input(word);
        redraw(cx);
    }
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

/// The live system named `name`.
fn system_named(
    view: &Entity<Workbench>,
    cx: &mut VisualTestContext,
    name: &str,
) -> Option<ElementId> {
    cx.update(|_, cx| {
        view.read(cx)
            .workspace()
            .project()
            .elements(ElementKind::System)
            .find(|(_, e)| e.name() == name)
            .map(|(id, _)| id)
    })
}

fn new_from_template(view: &Entity<Workbench>, cx: &mut VisualTestContext) {
    open_palette(cx);
    assert!(cx.update(|_, cx| view.read(cx).palette_open()));
    type_text(cx, "New system from template");
    press(cx, "enter");
    assert!(!cx.update(|_, cx| view.read(cx).palette_open()));
}

fn undo(view: &Entity<Workbench>, cx: &mut VisualTestContext) {
    cx.update(|window, cx| view.update(cx, |w, cx| w.run("undo", window, cx)));
    redraw(cx);
}

fn present(view: &Entity<Workbench>, cx: &mut VisualTestContext, c: ConditionId) -> bool {
    cx.update(|_, cx| {
        let p = view.read(cx).workspace().project();
        p.condition_idx(&c)
            .and_then(|i| p.condition(i))
            .expect("the condition is live")
            .present()
    })
}

fn open_item_definition(
    view: &Entity<Workbench>,
    cx: &mut VisualTestContext,
    system: ElementId,
) -> Entity<aegis_workbench::app::ItemTab> {
    let key = ExplorerKey::Folder(Owner::System(system), Folder::ItemDefinition);
    cx.update(|window, cx| view.update(cx, |w, cx| w.open(key, window, cx)));
    redraw(cx);
    cx.read_entity(view, |w, _| w.item_tab(key).cloned())
        .expect("item tab")
}

#[gpui::test]
fn the_palette_makes_a_system_from_a_template_and_undo_removes_it(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    assert_eq!(system_named(&view, cx, "ECU"), None);
    new_from_template(&view, cx);
    let ecu = system_named(&view, cx, "ECU").expect("a system named ECU");
    let selected = cx.update(|_, cx| view.read(cx).state().selected);
    assert_eq!(selected, Some(ExplorerKey::System(ecu)));

    new_from_template(&view, cx);
    let second = system_named(&view, cx, "ECU (2)").expect("a system named ECU (2)");
    let selected = cx.update(|_, cx| view.read(cx).state().selected);
    assert_eq!(selected, Some(ExplorerKey::System(second)));

    undo(&view, cx);
    assert_eq!(system_named(&view, cx, "ECU (2)"), None);
    assert_eq!(system_named(&view, cx, "ECU"), Some(ecu));
}

#[gpui::test]
fn the_item_definition_strip_switches_answers_with_undo(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    new_from_template(&view, cx);
    let ecu = system_named(&view, cx, "ECU").expect("a system named ECU");
    let tab = open_item_definition(&view, cx, ecu);
    let rows = cx.read_entity(&tab, |t, _| t.integration().expect("a strip").rows.clone());
    let got: Vec<(&str, bool)> = rows.iter().map(|r| (r.label.as_str(), r.present)).collect();
    assert_eq!(
        got,
        [
            ("Physical diagnostic access (OBD)", true),
            ("Wireless interfaces: LTE", true),
            ("Wireless interfaces: Bluetooth", false),
            ("Software update over the air", true),
            ("Debug port (JTAG) reachable in production", false),
        ]
    );
    let obd = rows[0].condition;

    cx.update(|_, cx| tab.update(cx, |t, cx| t.toggle_integration(0, cx)));
    redraw(cx);
    let row0 = cx.read_entity(&tab, |t, _| t.integration().map(|s| s.rows[0].present));
    assert_eq!(row0, Some(false));
    assert!(!present(&view, cx, obd));

    undo(&view, cx);
    let row0 = cx.read_entity(&tab, |t, _| t.integration().map(|s| s.rows[0].present));
    assert_eq!(row0, Some(true));
    assert!(present(&view, cx, obd));
}

#[gpui::test]
fn a_system_without_a_template_shows_no_strip(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    let system = cx
        .update(|_, cx| {
            view.read(cx)
                .workspace()
                .project()
                .elements(ElementKind::System)
                .next()
                .map(|(id, _)| id)
        })
        .expect("the sample has a system");
    let tab = open_item_definition(&view, cx, system);
    assert_eq!(cx.read_entity(&tab, |t, _| t.integration().cloned()), None);
}
