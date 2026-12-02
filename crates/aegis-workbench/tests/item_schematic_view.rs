//! Editing on the schematic of the Item definition tab: add a component,
//! connect two boxes, draw a trust boundary, rename and delete with the keys,
//! each one undo step (job 195).
#![cfg(any(target_os = "macos", target_os = "windows"))]

use std::rc::Rc;

use aegis_client::commands::Edit;
use aegis_client::explorer::{ExplorerKey, Folder, Owner};
use aegis_client::i18n::{Catalog, Language};
use aegis_client::settings::Appearance;
use aegis_model::{ComponentId, ElementId};
use aegis_workbench::app::{ItemTab, Workbench, apply_appearance, bind_all};
use gpui::{AppContext as _, Entity, Focusable as _, TestAppContext, VisualTestContext};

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

fn derive(view: &Entity<Workbench>, cx: &mut VisualTestContext) -> ElementId {
    let system = cx.update(|_, cx| {
        view.update(cx, |w, cx| {
            let item = w.library().item_by_id("ecu-template").expect("ECU").0;
            w.derive_system(item, cx)
        })
    });
    redraw(cx);
    system.expect("a system")
}

/// A new system without components.
fn empty_system(view: &Entity<Workbench>, cx: &mut VisualTestContext) -> ElementId {
    let id = ElementId::new_v7();
    let edit = Edit::AddSystem {
        id,
        name: "Body".into(),
    };
    let ok = cx.update(|_, cx| view.update(cx, |w, cx| w.apply_edit_skipping(&edit, None, cx)));
    assert!(ok);
    redraw(cx);
    id
}

fn tab_of(view: &Entity<Workbench>, cx: &mut VisualTestContext, owner: Owner) -> Entity<ItemTab> {
    let key = ExplorerKey::Folder(owner, Folder::ItemDefinition);
    cx.update(|window, cx| view.update(cx, |w, cx| w.open(key, window, cx)));
    redraw(cx);
    cx.read_entity(view, |w, _| w.item_tab(key).cloned())
        .expect("item tab")
}

fn boxes(tab: &Entity<ItemTab>, cx: &mut VisualTestContext) -> Vec<ComponentId> {
    cx.read_entity(tab, |t, _| {
        t.diagram()
            .map(|d| d.boxes.iter().map(|b| b.id).collect())
            .unwrap_or_default()
    })
}

fn add_component(tab: &Entity<ItemTab>, cx: &mut VisualTestContext) -> bool {
    let ok = cx.update(|window, cx| tab.update(cx, |t, cx| t.add_component(window, cx)));
    redraw(cx);
    ok
}

/// Adds a component and commits its default name.
fn add_named(tab: &Entity<ItemTab>, cx: &mut VisualTestContext) {
    assert!(add_component(tab, cx));
    cx.update(|_, cx| tab.update(cx, |t, cx| t.cancel_rename(cx)));
    redraw(cx);
}

fn picked(tab: &Entity<ItemTab>, cx: &mut VisualTestContext) -> Option<ComponentId> {
    cx.read_entity(tab, |t, _| t.picked().map(|b| b.id))
}

fn pick(tab: &Entity<ItemTab>, cx: &mut VisualTestContext, n: usize) {
    cx.update(|_, cx| tab.update(cx, |t, cx| t.pick_box(n, cx)));
    redraw(cx);
}

fn edit(
    tab: &Entity<ItemTab>,
    cx: &mut VisualTestContext,
    f: impl FnOnce(&mut ItemTab, &mut gpui::Context<ItemTab>) -> bool,
) -> bool {
    let ok = cx.update(|_, cx| tab.update(cx, f));
    redraw(cx);
    ok
}

#[gpui::test]
fn a_component_is_added_into_the_tab_system(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    let system = derive(&view, cx);
    let tab = tab_of(&view, cx, Owner::System(system));
    let before = cx.read_entity(&view, |w, _| w.workspace().project().clone());
    let count = boxes(&tab, cx).len();
    assert!(add_component(&tab, cx));
    assert_eq!(boxes(&tab, cx).len(), count + 1);
    let id = picked(&tab, cx).expect("the new box is picked");
    let (in_system, name) = cx.read_entity(&view, |w, _| {
        let p = w.workspace().project();
        let idx = p.component_idx(&id).expect("added");
        let name = p.component(idx).map(|c| c.name().to_owned());
        (p.component_system(idx), name)
    });
    assert_eq!(in_system, Some(system));
    assert_eq!(name.as_deref(), Some("New component"));

    cx.update(|window, cx| tab.update(cx, |t, cx| t.set_rename_text("Gateway", window, cx)));
    assert!(edit(&tab, cx, |t, cx| t.commit_rename(cx)));
    let name = cx.read_entity(&view, |w, _| {
        let p = w.workspace().project();
        let idx = p.component_idx(&id).expect("still there");
        p.component(idx).map(|c| c.name().to_owned())
    });
    assert_eq!(name.as_deref(), Some("Gateway"));
    assert!(cx.read_entity(&tab, |t, _| {
        t.picked().is_some_and(|b| b.label.ends_with("Gateway"))
    }));

    undo(&view, cx);
    undo(&view, cx);
    assert!(cx.read_entity(&view, |w, _| *w.workspace().project() == before));
}

#[gpui::test]
fn an_empty_system_gets_its_first_component(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    let system = empty_system(&view, cx);
    let tab = tab_of(&view, cx, Owner::System(system));
    assert!(cx.read_entity(&tab, |t, _| t.diagram().is_none()));
    assert!(add_component(&tab, cx));
    assert_eq!(boxes(&tab, cx).len(), 1);
}

#[gpui::test]
fn connect_two_boxes_with_a_flow(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    let system = empty_system(&view, cx);
    let tab = tab_of(&view, cx, Owner::System(system));
    add_named(&tab, cx);
    add_named(&tab, cx);
    let ids = boxes(&tab, cx);
    assert_eq!(ids.len(), 2);
    pick(&tab, cx, 0);
    assert!(edit(&tab, cx, |t, cx| t.begin_connect(cx)));
    assert_eq!(cx.read_entity(&tab, |t, _| t.connecting()), Some(ids[0]));
    assert!(!edit(&tab, cx, |t, cx| t.connect_to(0, cx)));
    assert!(edit(&tab, cx, |t, cx| t.connect_to(1, cx)));
    assert_eq!(cx.read_entity(&tab, |t, _| t.connecting()), None);

    let ends = |cx: &mut VisualTestContext| {
        cx.read_entity(&view, |w, _| {
            let p = w.workspace().project();
            p.data_flows()
                .map(|(_, _, f)| (p.component_id(f.from()), p.component_id(f.to())))
                .collect::<Vec<_>>()
        })
    };
    assert_eq!(ends(cx), [(Some(ids[0]), Some(ids[1]))]);
    let rows = cx.read_entity(&tab, |t, cx| t.flow_rows(cx));
    assert_eq!(rows.len(), 1);
    assert!(rows[0].1.ends_with("New component → New component"));

    let flow = rows[0].0;
    assert!(edit(&tab, cx, |t, cx| t.remove_flow(flow, cx)));
    assert!(ends(cx).is_empty());
    assert!(cx.read_entity(&tab, |t, cx| t.flow_rows(cx)).is_empty());
    undo(&view, cx);
    assert_eq!(ends(cx).len(), 1);
    undo(&view, cx);
    assert!(ends(cx).is_empty());
}

#[gpui::test]
fn boundary_and_membership(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    let system = empty_system(&view, cx);
    let tab = tab_of(&view, cx, Owner::System(system));
    add_named(&tab, cx);
    pick(&tab, cx, 0);
    let before = cx.read_entity(&view, |w, _| w.workspace().project().clone());
    assert!(cx.read_entity(&tab, |t, cx| t.boundary_rows(cx)).is_empty());
    assert!(edit(&tab, cx, |t, cx| t.add_boundary(cx)));
    let rows = cx.read_entity(&tab, |t, cx| t.boundary_rows(cx));
    assert_eq!(rows.len(), 1);
    let (id, ref name, member) = rows[0];
    assert_eq!(name, "Trust boundary");
    assert!(member);

    assert!(edit(&tab, cx, |t, cx| t.set_member(id, false, cx)));
    let members = cx.read_entity(&view, |w, _| {
        let p = w.workspace().project();
        let idx = p.trust_boundary_idx(&id).expect("kept");
        p.trust_boundary(idx).map(|b| b.components().len())
    });
    assert_eq!(members, Some(0));
    let rows = cx.read_entity(&tab, |t, cx| t.boundary_rows(cx));
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].0, id);
    assert!(!rows[0].2);

    undo(&view, cx);
    undo(&view, cx);
    assert!(cx.read_entity(&view, |w, _| *w.workspace().project() == before));
}

#[gpui::test]
fn keys_rename_and_delete(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    let system = derive(&view, cx);
    let tab = tab_of(&view, cx, Owner::System(system));
    cx.update(|window, cx| window.focus(&tab.read(cx).focus_handle(cx), cx));
    redraw(cx);
    cx.simulate_keystrokes("down");
    redraw(cx);
    let first = boxes(&tab, cx)[0];
    assert_eq!(picked(&tab, cx), Some(first));

    cx.simulate_keystrokes("f2");
    redraw(cx);
    cx.simulate_input("Brake ECU");
    cx.simulate_keystrokes("enter");
    redraw(cx);
    let name = cx.read_entity(&view, |w, _| {
        let p = w.workspace().project();
        let idx = p.component_idx(&first).expect("still there");
        p.component(idx).map(|c| c.name().to_owned())
    });
    assert_eq!(name.as_deref(), Some("Brake ECU"));
    assert!(cx.update(|window, cx| tab.read(cx).focus_handle(cx).is_focused(window)));

    let before = cx.read_entity(&view, |w, _| w.workspace().project().clone());
    cx.simulate_keystrokes("delete");
    redraw(cx);
    assert!(!boxes(&tab, cx).contains(&first));
    assert_eq!(picked(&tab, cx), None);
    undo(&view, cx);
    assert!(cx.read_entity(&view, |w, _| *w.workspace().project() == before));
}
