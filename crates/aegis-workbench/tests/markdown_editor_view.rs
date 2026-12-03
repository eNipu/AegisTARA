//! The Markdown editor component (job 195, slice 195c): click to edit,
//! toolbar, length limit, keys, read-only and the Markdown switch.
#![cfg(any(target_os = "macos", target_os = "windows"))]

use std::cell::RefCell;
use std::rc::Rc;

use aegis_client::i18n::{Catalog, Language};
use aegis_workbench::app::{MarkdownEditor, MarkdownEditorEvent, Tool, bind_all};
use gpui::{AppContext as _, Entity, TestAppContext, VisualTestContext};

type Log = Rc<RefCell<Vec<MarkdownEditorEvent>>>;

fn redraw(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
}

fn open(cx: &mut TestAppContext) -> (Entity<MarkdownEditor>, Log, &mut VisualTestContext) {
    cx.update(|cx| {
        gpui_component::init(cx);
        bind_all(cx);
    });
    let (view, cx) = cx.add_window_view(|_, cx| {
        MarkdownEditor::new("t", 20, Rc::new(Catalog::load(Language::En)), cx)
    });
    let log: Log = Rc::default();
    let sink = log.clone();
    cx.update(|_, cx| {
        cx.subscribe(&view, move |_, ev: &MarkdownEditorEvent, _| {
            sink.borrow_mut().push(ev.clone());
        })
        .detach();
    });
    redraw(cx);
    (view, log, cx)
}

fn begin(view: &Entity<MarkdownEditor>, cx: &mut VisualTestContext) -> bool {
    let ok = cx.update(|w, cx| view.update(cx, |e, cx| e.begin_edit(w, cx)));
    redraw(cx);
    ok
}

fn draft(view: &Entity<MarkdownEditor>, cx: &mut VisualTestContext, text: &str) {
    cx.update(|w, cx| view.update(cx, |e, cx| e.set_draft(text, w, cx)));
    redraw(cx);
}

fn commit(view: &Entity<MarkdownEditor>, cx: &mut VisualTestContext) -> bool {
    let ok = cx.update(|_, cx| view.update(cx, |e, cx| e.commit(cx)));
    redraw(cx);
    ok
}

fn tool(
    view: &Entity<MarkdownEditor>,
    cx: &mut VisualTestContext,
    range: std::ops::Range<usize>,
    t: Tool,
) -> String {
    cx.update(|w, cx| {
        view.update(cx, |e, cx| {
            e.select(range, cx);
            e.apply_tool(t, w, cx);
        });
    });
    redraw(cx);
    cx.read_entity(view, |e, cx| e.draft(cx)).expect("draft")
}

fn editing(view: &Entity<MarkdownEditor>, cx: &mut VisualTestContext) -> bool {
    cx.read_entity(view, |e, _| e.is_editing())
}

fn commits(log: &Log) -> Vec<String> {
    log.borrow()
        .iter()
        .filter_map(|e| match e {
            MarkdownEditorEvent::Commit(s) => Some(s.clone()),
            _ => None,
        })
        .collect()
}

#[gpui::test]
fn click_edit_and_commit(cx: &mut TestAppContext) {
    let (view, log, cx) = open(cx);
    cx.update(|_, cx| view.update(cx, |e, cx| e.set_text("a".into(), "a".into(), cx)));
    assert!(begin(&view, cx));
    assert_eq!(log.borrow().as_slice(), [MarkdownEditorEvent::Began]);
    draft(&view, cx, "a **b**");
    assert!(commit(&view, cx));
    assert_eq!(commits(&log), ["a **b**"]);
    assert_eq!(cx.read_entity(&view, |e, _| e.text().to_owned()), "a **b**");
    assert!(!editing(&view, cx));

    log.borrow_mut().clear();
    assert!(begin(&view, cx));
    assert!(commit(&view, cx));
    assert!(commits(&log).is_empty());
}

#[gpui::test]
fn toolbar_changes_the_draft(cx: &mut TestAppContext) {
    let (view, _log, cx) = open(cx);
    assert!(begin(&view, cx));
    draft(&view, cx, "brake");
    assert_eq!(tool(&view, cx, 0..5, Tool::Bold), "**brake**");
    draft(&view, cx, "one\ntwo");
    assert_eq!(tool(&view, cx, 0..7, Tool::Bullets), "- one\n- two");
    draft(&view, cx, "x");
    assert_eq!(tool(&view, cx, 1..1, Tool::Mention), "x@");
}

#[gpui::test]
fn too_long_is_refused_with_a_message(cx: &mut TestAppContext) {
    let (view, log, cx) = open(cx);
    assert!(begin(&view, cx));
    draft(&view, cx, &"x".repeat(21));
    assert!(!commit(&view, cx));
    assert!(editing(&view, cx));
    let error = cx.read_entity(&view, |e, _| e.error().cloned());
    assert!(error.expect("error").contains("21"));
    assert!(commits(&log).is_empty());
}

#[gpui::test]
fn keys_commit(cx: &mut TestAppContext) {
    let (view, log, cx) = open(cx);
    assert!(begin(&view, cx));
    cx.simulate_input("xy");
    redraw(cx);
    cx.simulate_keystrokes("escape");
    redraw(cx);
    assert_eq!(commits(&log), ["xy"]);
    assert!(!editing(&view, cx));

    assert!(begin(&view, cx));
    cx.simulate_input("z");
    redraw(cx);
    let key = if cfg!(target_os = "macos") {
        "cmd-enter"
    } else {
        "ctrl-enter"
    };
    cx.simulate_keystrokes(key);
    redraw(cx);
    assert_eq!(commits(&log), ["xy", "xyz"]);
    assert!(!editing(&view, cx));
}

#[gpui::test]
fn read_only_does_not_edit(cx: &mut TestAppContext) {
    let (view, _log, cx) = open(cx);
    cx.update(|_, cx| view.update(cx, |e, cx| e.set_read_only(true, cx)));
    redraw(cx);
    assert!(!begin(&view, cx));
}

#[gpui::test]
fn source_switch_opens_and_commits(cx: &mut TestAppContext) {
    let (view, log, cx) = open(cx);
    cx.update(|w, cx| view.update(cx, |e, cx| e.set_source(true, w, cx)));
    redraw(cx);
    assert!(editing(&view, cx));
    draft(&view, cx, "src");
    cx.update(|w, cx| view.update(cx, |e, cx| e.set_source(false, w, cx)));
    redraw(cx);
    assert_eq!(commits(&log), ["src"]);
    assert!(!editing(&view, cx));
}

#[gpui::test]
fn render_smoke(cx: &mut TestAppContext) {
    let (view, _log, cx) = open(cx);
    cx.update(|_, cx| {
        view.update(cx, |e, cx| {
            e.set_text("**a** [x](https://example.com)".into(), "**a**".into(), cx);
        });
    });
    redraw(cx);
    assert!(begin(&view, cx));
    draft(&view, cx, &"y".repeat(30));
    assert!(!commit(&view, cx));
    redraw(cx);
}

#[gpui::test]
fn source_default_applies_to_the_next_draft_and_allows_manual_override(cx: &mut TestAppContext) {
    let (view, log, cx) = open(cx);
    assert!(begin(&view, cx));
    draft(&view, cx, "rendered draft");
    cx.update(|_, cx| view.update(cx, |e, _| e.set_source_default(true)));
    assert!(!begin(&view, cx));
    assert!(commit(&view, cx));
    assert!(!editing(&view, cx));

    assert!(begin(&view, cx));
    assert_eq!(
        cx.read_entity(&view, |e, cx| e.draft(cx)).as_deref(),
        Some("rendered draft")
    );
    draft(&view, cx, "source draft");
    assert!(commit(&view, cx));
    assert!(editing(&view, cx));
    draft(&view, cx, "manual exit");
    cx.update(|w, cx| view.update(cx, |e, cx| e.set_source(false, w, cx)));
    redraw(cx);
    assert!(!editing(&view, cx));
    assert_eq!(
        commits(&log),
        ["rendered draft", "source draft", "manual exit"]
    );
    assert!(begin(&view, cx));
    assert!(cx.read_entity(&view, |e, _| e.is_source()));
}
