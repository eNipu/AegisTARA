//! The Text page of the Item definition tab: Description and Scope editors,
//! one undo step per commit and `@` mentions (job 195).
#![cfg(any(target_os = "macos", target_os = "windows"))]

use std::rc::Rc;

use aegis_client::commands::Edit;
use aegis_client::explorer::{ExplorerKey, Folder, Owner};
use aegis_client::i18n::{Catalog, Language};
use aegis_client::pages::selection_visual_id;
use aegis_client::settings::Appearance;
use aegis_client::view::Selection;
use aegis_model::{ComponentId, ElementId, ElementRef};
use aegis_workbench::app::{
    ItemPage, ItemTab, MarkdownEditor, Workbench, apply_appearance, bind_all,
};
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

fn open_item_definition(
    view: &Entity<Workbench>,
    cx: &mut VisualTestContext,
    system: ElementId,
) -> Entity<ItemTab> {
    let key = ExplorerKey::Folder(Owner::System(system), Folder::ItemDefinition);
    cx.update(|window, cx| view.update(cx, |w, cx| w.open(key, window, cx)));
    redraw(cx);
    cx.read_entity(view, |w, _| w.item_tab(key).cloned())
        .expect("item tab")
}

fn editors(tab: &Entity<ItemTab>, cx: &mut VisualTestContext) -> Vec<Entity<MarkdownEditor>> {
    cx.read_entity(tab, |t, _| t.text_editors())
        .into_iter()
        .map(|(_, e)| e)
        .collect()
}

fn text_page(tab: &Entity<ItemTab>, cx: &mut VisualTestContext) {
    cx.update(|_, cx| tab.update(cx, |t, cx| t.set_page(ItemPage::Text, cx)));
    redraw(cx);
}

fn begin(editor: &Entity<MarkdownEditor>, cx: &mut VisualTestContext) {
    cx.update(|window, cx| editor.update(cx, |e, cx| e.begin_edit(window, cx)));
    redraw(cx);
}

fn draft(editor: &Entity<MarkdownEditor>, cx: &mut VisualTestContext, text: &str) {
    cx.update(|window, cx| editor.update(cx, |e, cx| e.set_draft(text, window, cx)));
    redraw(cx);
}

fn commit(editor: &Entity<MarkdownEditor>, cx: &mut VisualTestContext) {
    cx.update(|_, cx| editor.update(cx, |e, cx| e.commit(cx)));
    redraw(cx);
}

fn description(
    view: &Entity<Workbench>,
    cx: &mut VisualTestContext,
    at: ElementRef,
) -> Option<String> {
    cx.read_entity(view, |w, _| {
        w.workspace().project().description(at).map(str::to_owned)
    })
}

fn display(editor: &Entity<MarkdownEditor>, cx: &mut VisualTestContext) -> String {
    cx.read_entity(editor, |e, _| e.display().to_owned())
}

fn edit(view: &Entity<Workbench>, cx: &mut VisualTestContext, edit: &Edit) {
    let ok = cx.update(|_, cx| view.update(cx, |w, cx| w.apply_edit(edit, cx)));
    assert!(ok);
    redraw(cx);
}

#[gpui::test]
fn text_page_lists_the_owner_texts(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    let system = derive(&view, cx);
    let tab = open_item_definition(&view, cx, system);
    let targets = cx.read_entity(&tab, |t, _| {
        t.text_editors()
            .into_iter()
            .map(|(t, _)| t)
            .collect::<Vec<_>>()
    });
    assert_eq!(
        targets,
        [ElementRef::Element(system), ElementRef::ItemScope]
    );
    assert_eq!(cx.read_entity(&tab, |t, _| t.page()), ItemPage::Schematic);
    cx.update(|_, cx| tab.update(cx, |t, cx| t.set_page(ItemPage::Text, cx)));
    redraw(cx);
    assert_eq!(cx.read_entity(&tab, |t, _| t.page()), ItemPage::Text);

    let key = ExplorerKey::Folder(Owner::Project, Folder::ItemDefinition);
    cx.update(|window, cx| view.update(cx, |w, cx| w.open(key, window, cx)));
    redraw(cx);
    let project = cx
        .read_entity(&view, |w, _| w.item_tab(key).cloned())
        .expect("project item tab");
    let targets = cx.read_entity(&project, |t, _| {
        t.text_editors()
            .into_iter()
            .map(|(t, _)| t)
            .collect::<Vec<_>>()
    });
    assert_eq!(
        targets,
        [ElementRef::ItemDescription, ElementRef::ItemScope]
    );
}

#[gpui::test]
fn a_commit_is_one_undo_step(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    let system = derive(&view, cx);
    let tab = open_item_definition(&view, cx, system);
    let ed = editors(&tab, cx).remove(0);
    let target = ElementRef::Element(system);
    begin(&ed, cx);
    draft(&ed, cx, "The **ECU**.");
    commit(&ed, cx);
    assert_eq!(
        description(&view, cx, target).as_deref(),
        Some("The **ECU**.")
    );
    assert_eq!(
        cx.read_entity(&ed, |e, _| e.text().to_owned()),
        "The **ECU**."
    );
    undo(&view, cx);
    assert_eq!(description(&view, cx, target), None);
    assert_eq!(cx.read_entity(&ed, |e, _| e.text().to_owned()), "");
}

#[gpui::test]
fn starting_another_text_commits_the_open_one(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    let system = derive(&view, cx);
    let tab = open_item_definition(&view, cx, system);
    let eds = editors(&tab, cx);
    begin(&eds[0], cx);
    draft(&eds[0], cx, "Engine control.");
    begin(&eds[1], cx);
    assert_eq!(
        description(&view, cx, ElementRef::Element(system)).as_deref(),
        Some("Engine control.")
    );
    assert!(!cx.read_entity(&eds[0], |e, _| e.is_editing()));
    assert!(cx.read_entity(&eds[1], |e, _| e.is_editing()));
}

#[gpui::test]
fn mention_is_listed_picked_and_follows_a_rename(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    let system = derive(&view, cx);
    let tab = open_item_definition(&view, cx, system);
    let (component, vid, name): (ComponentId, String, String) = cx.read_entity(&view, |w, _| {
        let p = w.workspace().project();
        let (_, id, c) = p
            .components()
            .find(|(_, _, c)| c.system() == Some(system))
            .expect("a component");
        let vid = selection_visual_id(p, Selection::Component(id));
        (id, vid, c.name().to_owned())
    });
    text_page(&tab, cx);
    let ed = editors(&tab, cx).remove(0);
    begin(&ed, cx);
    cx.simulate_input(&format!("See @{vid}"));
    redraw(cx);
    let label = format!("{vid} {name}");
    let items = cx.read_entity(&ed, |e, _| e.mention_items());
    let n = items.iter().position(|i| *i == label).expect("listed");
    cx.update(|window, cx| ed.update(cx, |e, cx| e.pick_mention(n, window, cx)));
    redraw(cx);
    assert!(cx.read_entity(&ed, |e, _| e.mention_items()).is_empty());
    commit(&ed, cx);
    assert!(display(&ed, cx).contains(&label));

    edit(
        &view,
        cx,
        &Edit::RenameComponent {
            component,
            name: "Brain box".into(),
        },
    );
    assert!(display(&ed, cx).contains(&format!("{vid} Brain box")));
    edit(&view, cx, &Edit::RemoveComponent { component });
    assert!(display(&ed, cx).contains("(removed)"));
    undo(&view, cx);
    assert!(display(&ed, cx).contains(&format!("{vid} Brain box")));
}

#[gpui::test]
fn escape_closes_the_mention_list_without_a_commit(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    let system = derive(&view, cx);
    let tab = open_item_definition(&view, cx, system);
    text_page(&tab, cx);
    let ed = editors(&tab, cx).remove(0);
    begin(&ed, cx);
    cx.simulate_input("@");
    redraw(cx);
    assert!(!cx.read_entity(&ed, |e, _| e.mention_items()).is_empty());
    cx.simulate_keystrokes("escape");
    redraw(cx);
    assert!(cx.read_entity(&ed, |e, _| e.mention_items()).is_empty());
    assert!(cx.read_entity(&ed, |e, _| e.is_editing()));
    assert_eq!(description(&view, cx, ElementRef::Element(system)), None);
}

#[gpui::test]
fn source_switch_opens_every_text(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    let system = derive(&view, cx);
    let tab = open_item_definition(&view, cx, system);
    let eds = editors(&tab, cx);
    let editing = |cx: &mut VisualTestContext| {
        eds.iter()
            .map(|e| cx.read_entity(e, |e, _| e.is_editing()))
            .collect::<Vec<_>>()
    };
    cx.update(|window, cx| tab.update(cx, |t, cx| t.set_source(true, window, cx)));
    redraw(cx);
    assert!(cx.read_entity(&tab, |t, _| t.source()));
    assert_eq!(editing(cx), [true, true]);
    cx.update(|window, cx| tab.update(cx, |t, cx| t.set_source(false, window, cx)));
    redraw(cx);
    assert_eq!(editing(cx), [false, false]);
}
