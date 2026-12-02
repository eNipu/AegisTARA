//! Functions and assumptions on the Text page of the Item definition tab:
//! add, rename, describe and remove, each one undo step (job 195).
#![cfg(any(target_os = "macos", target_os = "windows"))]

use std::rc::Rc;

use aegis_client::explorer::{ExplorerKey, Folder, Owner};
use aegis_client::i18n::{Catalog, Language};
use aegis_client::settings::Appearance;
use aegis_model::{ComponentId, ElementId, ElementRef, LinkTarget};
use aegis_workbench::app::{ItemPage, ItemTab, Workbench, apply_appearance, bind_all};
use gpui::{AppContext as _, Entity, TestAppContext, VisualTestContext};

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

fn tab_of(view: &Entity<Workbench>, cx: &mut VisualTestContext, owner: Owner) -> Entity<ItemTab> {
    let key = ExplorerKey::Folder(owner, Folder::ItemDefinition);
    cx.update(|window, cx| view.update(cx, |w, cx| w.open(key, window, cx)));
    redraw(cx);
    cx.read_entity(view, |w, _| w.item_tab(key).cloned())
        .expect("item tab")
}

fn add_function(tab: &Entity<ItemTab>, cx: &mut VisualTestContext) -> bool {
    let ok = cx.update(|window, cx| tab.update(cx, |t, cx| t.add_function(window, cx)));
    redraw(cx);
    ok
}

fn add_assumption(tab: &Entity<ItemTab>, cx: &mut VisualTestContext) -> bool {
    let ok = cx.update(|window, cx| tab.update(cx, |t, cx| t.add_assumption(window, cx)));
    redraw(cx);
    ok
}

fn function_ids(tab: &Entity<ItemTab>, cx: &mut VisualTestContext) -> Vec<ElementRef> {
    cx.read_entity(tab, |t, _| t.functions().iter().map(|f| f.target).collect())
}

fn rename(
    tab: &Entity<ItemTab>,
    cx: &mut VisualTestContext,
    target: ElementRef,
    name: &str,
) -> bool {
    let began = cx.update(|window, cx| tab.update(cx, |t, cx| t.begin_rename(target, window, cx)));
    assert!(began);
    cx.update(|window, cx| tab.update(cx, |t, cx| t.set_rename_text(name, window, cx)));
    let ok = cx.update(|_, cx| tab.update(cx, |t, cx| t.commit_rename(cx)));
    redraw(cx);
    ok
}

fn remove(tab: &Entity<ItemTab>, cx: &mut VisualTestContext, target: ElementRef) -> bool {
    let ok = cx.update(|_, cx| tab.update(cx, |t, cx| t.remove_entry(target, cx)));
    redraw(cx);
    ok
}

#[gpui::test]
fn a_function_needs_a_picked_component_on_a_system_tab(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    let system = derive(&view, cx);
    let tab = tab_of(&view, cx, Owner::System(system));
    assert!(!add_function(&tab, cx));
    assert!(function_ids(&tab, cx).is_empty());

    cx.update(|_, cx| tab.update(cx, |t, cx| t.pick_box(0, cx)));
    let picked: ComponentId = cx
        .read_entity(&tab, |t, _| t.picked().map(|b| b.id))
        .expect("a picked box");
    assert!(add_function(&tab, cx));
    let ids = function_ids(&tab, cx);
    let [ElementRef::Element(id)] = ids[..] else {
        panic!("one function, got {ids:?}");
    };
    let links = cx.read_entity(&view, |w, _| {
        w.workspace()
            .project()
            .element(id)
            .map(|e| e.links().to_vec())
            .unwrap_or_default()
    });
    assert!(links.contains(&LinkTarget::Component(picked)));

    undo(&view, cx);
    assert!(function_ids(&tab, cx).is_empty());
}

#[gpui::test]
fn rename_describe_and_remove_a_function_with_undo(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    let tab = tab_of(&view, cx, Owner::Project);
    // Drawn on the Text page, so the rename input and the lists render.
    cx.update(|_, cx| tab.update(cx, |t, cx| t.set_page(ItemPage::Text, cx)));
    redraw(cx);
    assert!(add_function(&tab, cx));
    let ids = function_ids(&tab, cx);
    let [target @ ElementRef::Element(id)] = ids[..] else {
        panic!("one function, got {ids:?}");
    };
    assert!(rename(&tab, cx, target, "Brake request"));
    let f = cx.read_entity(&tab, |t, _| t.functions());
    assert_eq!(f[0].name, "Brake request");
    assert!(f[0].label.ends_with("Brake request"));

    let ed = cx
        .read_entity(&tab, |t, _| t.entry_editors())
        .into_iter()
        .find(|(t, _)| *t == target)
        .expect("its editor")
        .1;
    cx.update(|window, cx| ed.update(cx, |e, cx| e.begin_edit(window, cx)));
    cx.update(|window, cx| ed.update(cx, |e, cx| e.set_draft("Requests **braking**.", window, cx)));
    cx.update(|_, cx| ed.update(cx, |e, cx| e.commit(cx)));
    redraw(cx);
    let text = |cx: &mut VisualTestContext| {
        cx.read_entity(&view, |w, _| {
            w.workspace()
                .project()
                .description(ElementRef::Element(id))
                .map(str::to_owned)
        })
    };
    assert_eq!(text(cx).as_deref(), Some("Requests **braking**."));

    assert!(remove(&tab, cx, target));
    assert!(function_ids(&tab, cx).is_empty());
    assert_eq!(text(cx), None);
    undo(&view, cx);
    assert_eq!(function_ids(&tab, cx), [target]);
    assert_eq!(text(cx).as_deref(), Some("Requests **braking**."));
}

#[gpui::test]
fn assumptions_add_rename_remove_with_undo(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    let tab = tab_of(&view, cx, Owner::Project);
    let before = cx.read_entity(&tab, |t, _| t.assumptions().len());
    assert!(add_assumption(&tab, cx));
    let list = cx.read_entity(&tab, |t, _| t.assumptions());
    assert_eq!(list.len(), before + 1);
    let target = list.last().expect("the new one").target;
    assert!(matches!(target, ElementRef::Assumption(_)));
    assert!(rename(&tab, cx, target, "Debug port is locked"));
    let name = |cx: &mut VisualTestContext| {
        cx.read_entity(&tab, |t, _| {
            t.assumptions()
                .into_iter()
                .find(|a| a.target == target)
                .map(|a| a.name)
        })
    };
    assert_eq!(name(cx).as_deref(), Some("Debug port is locked"));
    assert!(remove(&tab, cx, target));
    assert_eq!(cx.read_entity(&tab, |t, _| t.assumptions().len()), before);
    undo(&view, cx);
    assert_eq!(name(cx).as_deref(), Some("Debug port is locked"));
}

#[gpui::test]
fn the_unassigned_tab_lists_an_unlinked_function(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    let system = derive(&view, cx);
    let unassigned = tab_of(&view, cx, Owner::Unassigned);
    assert!(add_function(&unassigned, cx));
    let ids = function_ids(&unassigned, cx);
    assert_eq!(ids.len(), 1);
    let derived = tab_of(&view, cx, Owner::System(system));
    assert!(function_ids(&derived, cx).is_empty());
}
