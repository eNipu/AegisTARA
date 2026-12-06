//! Editing on the schematic of the Item definition tab: add a component,
//! connect two boxes, draw a trust boundary, rename and delete with the keys,
//! each one undo step (job 195).
#![cfg(any(target_os = "macos", target_os = "windows"))]

use std::rc::Rc;

use aegis_canvas::Item;
use aegis_client::commands::Edit;
use aegis_client::explorer::{ExplorerKey, Folder, Owner};
use aegis_client::i18n::{Catalog, Language};
use aegis_client::settings::Appearance;
use aegis_model::{ComponentId, ComponentPosition, ElementId};
use aegis_workbench::app::{ItemTab, Workbench, apply_appearance, bind_all};
use gpui::{
    AppContext as _, Entity, Focusable as _, Modifiers, MouseButton, TestAppContext,
    VisualTestContext, point, px,
};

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

fn redo(view: &Entity<Workbench>, cx: &mut VisualTestContext) {
    cx.update(|window, cx| view.update(cx, |w, cx| w.run("redo", window, cx)));
    redraw(cx);
}

fn position_of(
    view: &Entity<Workbench>,
    cx: &mut VisualTestContext,
    id: ComponentId,
) -> Option<ComponentPosition> {
    cx.read_entity(view, |w, _| {
        let p = w.workspace().project();
        p.component(p.component_idx(&id).expect("component"))
            .expect("live")
            .diagram_position()
    })
}

fn rendered_origin(tab: &Entity<ItemTab>, cx: &mut VisualTestContext, at: usize) -> (f32, f32) {
    cx.read_entity(tab, |t, _| {
        let d = t.diagram().expect("diagram");
        d.list
            .items
            .iter()
            .find_map(|i| match i {
                Item::Rect {
                    rect,
                    node: Some(n),
                    ..
                } if *n as usize == at => Some((rect.origin.x, rect.origin.y)),
                _ => None,
            })
            .expect("rendered box")
    })
}

#[gpui::test]
fn drag_box_previews_saves_undoes_and_allows_click(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    let system = empty_system(&view, cx);
    let tab = tab_of(&view, cx, Owner::System(system));
    add_named(&tab, cx);
    let id = boxes(&tab, cx)[0];
    let (orig_x, orig_y) = rendered_origin(&tab, cx, 0);
    assert_eq!(position_of(&view, cx, id), None);

    let hit = cx.debug_bounds("item-hit-0").expect("hit target");
    let start = hit.center();
    let end = point(start.x + px(60.0), start.y + px(35.0));

    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(end, MouseButton::Left, Modifiers::default());
    redraw(cx);
    assert!(
        cx.debug_bounds("item-drag-preview").is_some(),
        "preview outline should appear during drag"
    );
    assert_eq!(
        position_of(&view, cx, id),
        None,
        "project must remain unchanged before release"
    );

    cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::default());
    redraw(cx);
    assert!(cx.debug_bounds("item-drag-preview").is_none());
    let expected = ComponentPosition {
        x: (orig_x + 60.0).round() as u16,
        y: (orig_y + 35.0).round() as u16,
    };
    assert_eq!(position_of(&view, cx, id), Some(expected));

    // Clicking the moved box still selects it.
    cx.update(|_, cx| tab.update(cx, |t, cx| t.pick_box(99, cx)));
    let moved_hit = cx.debug_bounds("item-hit-0").expect("moved hit target");
    cx.simulate_click(moved_hit.center(), Modifiers::default());
    redraw(cx);
    assert_eq!(picked(&tab, cx), Some(id));

    undo(&view, cx);
    assert_eq!(position_of(&view, cx, id), None);
    assert_eq!(rendered_origin(&tab, cx, 0), (orig_x, orig_y));
}

#[gpui::test]
fn cancel_click_connect_and_read_only_do_not_save_position(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    let system = empty_system(&view, cx);
    let tab = tab_of(&view, cx, Owner::System(system));
    add_named(&tab, cx);
    add_named(&tab, cx);
    let ids = boxes(&tab, cx);
    let hit = cx.debug_bounds("item-hit-0").expect("hit target");
    let start = hit.center();

    // Escape cancels drag.
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(
        point(start.x + px(40.0), start.y + px(25.0)),
        MouseButton::Left,
        Modifiers::default(),
    );
    redraw(cx);
    assert!(cx.debug_bounds("item-drag-preview").is_some());
    cx.simulate_keystrokes("escape");
    redraw(cx);
    assert!(cx.debug_bounds("item-drag-preview").is_none());
    cx.simulate_mouse_up(
        point(start.x + px(40.0), start.y + px(25.0)),
        MouseButton::Left,
        Modifiers::default(),
    );
    redraw(cx);
    assert_eq!(position_of(&view, cx, ids[0]), None);

    // Releasing outside the canvas cancels drag.
    let canvas = cx.debug_bounds("item-canvas").expect("canvas");
    let outside = point(canvas.left() - px(10.0), canvas.top() - px(10.0));
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(
        point(start.x + px(30.0), start.y + px(20.0)),
        MouseButton::Left,
        Modifiers::default(),
    );
    redraw(cx);
    assert!(cx.debug_bounds("item-drag-preview").is_some());
    cx.simulate_mouse_up(outside, MouseButton::Left, Modifiers::default());
    redraw(cx);
    assert!(cx.debug_bounds("item-drag-preview").is_none());
    assert_eq!(position_of(&view, cx, ids[0]), None);

    // Small movement (< 4px) acts as a click and writes no position.
    let tiny = point(start.x + px(2.0), start.y + px(1.0));
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(tiny, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(tiny, MouseButton::Left, Modifiers::default());
    redraw(cx);
    assert_eq!(picked(&tab, cx), Some(ids[0]));
    assert_eq!(position_of(&view, cx, ids[0]), None);

    // Connect mode does not drag or save position.
    assert!(edit(&tab, cx, |t, cx| t.begin_connect(cx)));
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(
        point(start.x + px(50.0), start.y + px(20.0)),
        MouseButton::Left,
        Modifiers::default(),
    );
    redraw(cx);
    assert!(cx.debug_bounds("item-drag-preview").is_none());
    cx.simulate_mouse_up(
        point(start.x + px(50.0), start.y + px(20.0)),
        MouseButton::Left,
        Modifiers::default(),
    );
    redraw(cx);
    assert_eq!(position_of(&view, cx, ids[0]), None);
    assert!(edit(&tab, cx, |t, cx| {
        t.cancel_connect(cx);
        true
    }));

    // Read-only fixture does not drag or save position.
    cx.update(|_, cx| {
        view.update(cx, |w, cx| {
            w.set_read_only(Some("Read-only fixture".into()), cx);
        });
    });
    redraw(cx);
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(
        point(start.x + px(50.0), start.y + px(20.0)),
        MouseButton::Left,
        Modifiers::default(),
    );
    redraw(cx);
    assert!(cx.debug_bounds("item-drag-preview").is_none());
    cx.simulate_mouse_up(
        point(start.x + px(50.0), start.y + px(20.0)),
        MouseButton::Left,
        Modifiers::default(),
    );
    redraw(cx);
    assert_eq!(position_of(&view, cx, ids[0]), None);
}

#[gpui::test]
fn auto_layout_clears_only_visible_positions_in_one_undo_step(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    let system = empty_system(&view, cx);
    let tab = tab_of(&view, cx, Owner::System(system));
    add_named(&tab, cx);
    add_named(&tab, cx);
    let sys_ids = boxes(&tab, cx);

    // Add a positioned component outside this system view.
    let outside = ComponentId::new_v7();
    for edit in [
        Edit::AddComponent {
            id: outside,
            name: "Outside ECU".into(),
            parent: None,
        },
        Edit::SetComponentPosition {
            component: outside,
            position: Some(ComponentPosition { x: 410, y: 220 }),
        },
        Edit::SetComponentPosition {
            component: sys_ids[0],
            position: Some(ComponentPosition { x: 120, y: 40 }),
        },
        Edit::SetComponentPosition {
            component: sys_ids[1],
            position: Some(ComponentPosition { x: 260, y: 110 }),
        },
    ] {
        assert!(cx.update(|_, cx| view.update(cx, |w, cx| w.apply_edit(&edit, cx))));
    }
    redraw(cx);

    let btn = cx
        .debug_bounds("item-tool-auto-layout")
        .expect("auto-layout button");
    cx.simulate_click(btn.center(), Modifiers::default());
    redraw(cx);
    assert_eq!(position_of(&view, cx, sys_ids[0]), None);
    assert_eq!(position_of(&view, cx, sys_ids[1]), None);
    assert_eq!(
        position_of(&view, cx, outside),
        Some(ComponentPosition { x: 410, y: 220 })
    );

    // Clicking the now-disabled Auto-layout button has no effect.
    let after_reset = cx.read_entity(&view, |w, _| w.workspace().project().clone());
    let btn_disabled = cx
        .debug_bounds("item-tool-auto-layout")
        .expect("disabled button");
    cx.simulate_click(btn_disabled.center(), Modifiers::default());
    redraw(cx);
    assert!(cx.read_entity(&view, |w, _| *w.workspace().project() == after_reset));

    // One undo restores both visible overrides; one redo clears them again.
    undo(&view, cx);
    assert_eq!(
        position_of(&view, cx, sys_ids[0]),
        Some(ComponentPosition { x: 120, y: 40 })
    );
    assert_eq!(
        position_of(&view, cx, sys_ids[1]),
        Some(ComponentPosition { x: 260, y: 110 })
    );
    assert_eq!(
        position_of(&view, cx, outside),
        Some(ComponentPosition { x: 410, y: 220 })
    );

    redo(&view, cx);
    assert_eq!(position_of(&view, cx, sys_ids[0]), None);
    assert_eq!(position_of(&view, cx, sys_ids[1]), None);
    assert_eq!(
        position_of(&view, cx, outside),
        Some(ComponentPosition { x: 410, y: 220 })
    );
}

#[gpui::test]
fn item_schematic_supports_pinch_and_button_zoom(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    let system = derive(&view, cx);
    let tab = tab_of(&view, cx, Owner::System(system));
    assert_eq!(cx.read_entity(&tab, |t, _| t.zoom_percent()), 100);

    tab.update(cx, |t, cx| t.zoom_by_pinch(0.25, cx));
    assert_eq!(cx.read_entity(&tab, |t, _| t.zoom_percent()), 125);

    tab.update(cx, |t, cx| t.zoom_in(cx));
    assert!(cx.read_entity(&tab, |t, _| t.zoom_percent()) > 125);

    tab.update(cx, |t, cx| t.zoom_out(cx));
    tab.update(cx, |t, cx| t.zoom_reset(cx));
    assert_eq!(cx.read_entity(&tab, |t, _| t.zoom_percent()), 100);
    redraw(cx);
}
