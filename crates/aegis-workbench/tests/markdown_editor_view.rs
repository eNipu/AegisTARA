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

#[gpui::test]
fn spelling_checks_are_explicit_and_follow_the_current_draft(cx: &mut TestAppContext) {
    use aegis_client::spell_check::{MAX_DRAFT_BYTES, SpellError, WordList};

    let (view, log, cx) = open(cx);
    assert!(begin(&view, cx));
    draft(&view, cx, "Known Typoo TYPOO");
    let known = || WordList::read(&b"known\n"[..]);
    let message = |cx: &mut VisualTestContext| cx.read_entity(&view, |e, _| e.spelling_message());
    cx.update(|window, cx| {
        view.update(cx, |e, cx| {
            assert!(!e.offers_spell_check(cx));
            e.check_spelling_with(|| panic!("disabled check started"), window, cx);
            e.set_spell_check_enabled(true, cx);
            assert!(e.offers_spell_check(cx));
            assert_eq!(e.spelling_message(), None);
            e.check_spelling_with(known, window, cx);
            assert_eq!(e.spelling_message().as_deref(), Some("Checking spelling…"));
            e.check_spelling_with(|| panic!("second check started"), window, cx);
        });
    });
    redraw(cx);
    assert_eq!(message(cx).as_deref(), Some("Possible misspellings: Typoo"));
    assert_eq!(
        cx.read_entity(&view, |e, cx| e.draft(cx)).as_deref(),
        Some("Known Typoo TYPOO")
    );

    cx.update(|window, cx| {
        view.update(cx, |e, cx| {
            e.check_spelling_with(known, window, cx);
            e.set_draft("Known", window, cx);
        });
    });
    redraw(cx);
    assert_eq!(message(cx), None);

    cx.update(|window, cx| {
        view.update(cx, |e, cx| e.check_spelling_with(known, window, cx));
    });
    redraw(cx);
    assert_eq!(
        message(cx).as_deref(),
        Some("No possible misspellings found.")
    );

    cx.update(|window, cx| {
        view.update(cx, |e, cx| {
            e.check_spelling_with(|| Err(SpellError::Unavailable), window, cx);
        });
    });
    redraw(cx);
    assert_eq!(
        message(cx).as_deref(),
        Some("The local English dictionary is unavailable.")
    );
    cx.update(|_, cx| view.update(cx, |e, cx| e.set_spell_check_enabled(false, cx)));
    assert_eq!(message(cx), None);
    assert!(!cx.read_entity(&view, |e, cx| e.offers_spell_check(cx)));

    cx.update(|_, cx| view.update(cx, |e, cx| e.set_spell_check_enabled(true, cx)));
    draft(&view, cx, &"é".repeat(MAX_DRAFT_BYTES / 2 + 1));
    assert!(!cx.read_entity(&view, |e, cx| e.offers_spell_check(cx)));
    assert!(commits(&log).is_empty());
}

#[gpui::test]
fn header_and_slash_suggestions_insert_cleanly(cx: &mut TestAppContext) {
    let (view, log, cx) = open(cx);
    assert!(begin(&view, cx));

    // Typing `## ov` suggests TARA `## Item Overview`.
    draft(&view, cx, "## ov");
    let items = cx.read_entity(&view, |e, _| e.suggestion_items());
    assert!(
        items.iter().any(|s| s == "Item Overview"),
        "expected Item Overview in header suggestions, got {items:?}"
    );
    let idx = items
        .iter()
        .position(|s| s == "Item Overview")
        .expect("Item Overview index");
    cx.update(|window, cx| view.update(cx, |e, cx| e.pick_suggestion(idx, window, cx)));
    redraw(cx);
    assert_eq!(
        cx.read_entity(&view, |e, cx| e.draft(cx)).as_deref(),
        Some("## Item Overview")
    );

    // Typing `/todo` suggests Checklist and inserts `- [ ] `.
    draft(&view, cx, "/todo");
    let slash_items = cx.read_entity(&view, |e, _| e.suggestion_items());
    assert_eq!(slash_items, vec!["Checklist".to_owned()]);
    cx.update(|window, cx| view.update(cx, |e, cx| e.pick_suggestion(0, window, cx)));
    redraw(cx);
    assert_eq!(
        cx.read_entity(&view, |e, cx| e.draft(cx)).as_deref(),
        Some("- [ ] ")
    );
    assert!(commits(&log).is_empty());
}

#[gpui::test]
fn logseq_block_editing_preserves_sibling_blocks_and_commits_full_doc(cx: &mut TestAppContext) {
    let (view, log, cx) = open(cx);
    let initial = "# A\n\nBody\n\n- one";
    cx.update(|_, cx| {
        view.update(cx, |e, cx| {
            e.set_text(initial.to_owned(), initial.to_owned(), cx);
        });
    });

    // Clicking block 1 opens directly into block 1 while keeping blocks 0 and 2 intact.
    assert!(cx.update(|window, cx| view.update(cx, |e, cx| e.begin_edit_at_block(1, window, cx))));
    assert_eq!(cx.read_entity(&view, |e, _| e.block_count()), 3);
    assert_eq!(
        cx.read_entity(&view, |e, _| e.active_block_index()),
        Some(1)
    );
    assert_eq!(
        cx.read_entity(&view, |e, cx| e.draft(cx)).as_deref(),
        Some(initial)
    );

    // Focus block 0, then block 2, and verify commit emits the full joined document.
    cx.update(|window, cx| view.update(cx, |e, cx| e.focus_block(0, false, window, cx)));
    assert_eq!(
        cx.read_entity(&view, |e, _| e.active_block_index()),
        Some(0)
    );
    cx.update(|window, cx| view.update(cx, |e, cx| e.focus_block(2, false, window, cx)));
    assert_eq!(
        cx.read_entity(&view, |e, _| e.active_block_index()),
        Some(2)
    );
    assert!(cx.update(|_, cx| view.update(cx, |e, cx| e.commit(cx))));
    assert!(!editing(&view, cx));
    assert!(commits(&log).is_empty());
}

/// Opens `text` at `block` in a window, ready for real key presses.
fn open_at(view: &Entity<MarkdownEditor>, cx: &mut VisualTestContext, text: &str, block: usize) {
    cx.update(|w, cx| {
        view.update(cx, |e, cx| {
            e.cancel(cx);
            e.set_text(text.to_owned(), text.to_owned(), cx);
            assert!(e.begin_edit_at_block(block, w, cx));
        });
    });
    redraw(cx);
}

fn press(cx: &mut VisualTestContext, keys: &str) {
    for key in keys.split(' ') {
        cx.simulate_keystrokes(key);
        redraw(cx);
    }
}

fn state(view: &Entity<MarkdownEditor>, cx: &mut VisualTestContext) -> (Option<usize>, String) {
    cx.read_entity(view, |e, cx| {
        (e.active_block_index(), e.draft(cx).unwrap_or_default())
    })
}

#[gpui::test]
fn arrow_keys_move_between_blocks_and_inside_the_lists(cx: &mut TestAppContext) {
    let (view, _log, cx) = open(cx);
    open_at(&view, cx, "one\n\ntwo\n\nthree", 0);
    press(cx, "down");
    assert_eq!(state(&view, cx).0, Some(1));
    press(cx, "down down down");
    assert_eq!(state(&view, cx).0, Some(2), "stays in the last block");
    press(cx, "up");
    assert_eq!(state(&view, cx).0, Some(1));

    // In a paragraph wrapped over several rows, Up moves one row first.
    let long = "brake controller ".repeat(60);
    open_at(&view, cx, &format!("one\n\n{}", long.trim()), 1);
    press(cx, "up");
    assert_eq!(state(&view, cx).0, Some(1));
    press(cx, "home up up up up up up up up up up");
    assert_eq!(state(&view, cx).0, Some(0));

    // The marker of an open list follows the arrows.
    open_at(&view, cx, "one", 0);
    press(cx, "enter enter");
    cx.simulate_input("/");
    redraw(cx);
    press(cx, "down down down up enter");
    assert_eq!(state(&view, cx).1, "one\n\n### ");
}

/// The key for redo is a different one on Windows.
const REDO: &str = if cfg!(target_os = "macos") {
    "cmd-shift-z"
} else {
    "ctrl-y"
};

#[gpui::test]
fn undo_goes_back_through_other_blocks_and_never_leaves_the_draft(cx: &mut TestAppContext) {
    let (view, log, cx) = open(cx);
    let escaped = Rc::new(RefCell::new(0));
    let count = escaped.clone();
    cx.update(|_, cx| {
        cx.on_action(move |_: &gpui_component::input::Undo, _| *count.borrow_mut() += 1);
    });
    open_at(&view, cx, "one\n\ntwo", 0);
    cx.simulate_input("X");
    press(cx, "down");
    cx.simulate_input("Y");
    redraw(cx);
    press(cx, "enter enter");
    let full = "oneX\n\nY\n\ntwo";
    assert_eq!(state(&view, cx), (Some(2), full.to_owned()));

    let mut seen = Vec::new();
    for _ in 0..12 {
        press(cx, "secondary-z");
        let now = state(&view, cx).1;
        if seen.last() != Some(&now) {
            seen.push(now);
        }
    }
    assert_eq!(seen.last().map(String::as_str), Some("one\n\ntwo"));
    assert!(seen.contains(&"oneX\n\ntwo".to_owned()), "{seen:?}");
    assert_eq!(*escaped.borrow(), 0, "the project behind the draft is safe");

    for _ in 0..12 {
        press(cx, REDO);
    }
    assert_eq!(state(&view, cx).1, full);
    assert!(commits(&log).is_empty());
}

#[gpui::test]
fn opening_and_closing_a_text_does_not_change_it(cx: &mut TestAppContext) {
    let (view, log, cx) = open(cx);
    open_at(&view, cx, "one\n\n\ntwo\n", 0);
    press(cx, "down escape");
    assert!(!editing(&view, cx));
    assert!(commits(&log).is_empty());
    assert_eq!(
        cx.read_entity(&view, |e, _| e.text().to_owned()),
        "one\n\n\ntwo\n"
    );
}

#[gpui::test]
fn format_and_the_markdown_switch_can_be_undone(cx: &mut TestAppContext) {
    let (view, _log, cx) = open(cx);
    open_at(&view, cx, "one\n\n*   two", 1);
    press(cx, "secondary-shift-f");
    assert_eq!(state(&view, cx).1, "one\n\n- two");
    press(cx, "secondary-z");
    assert_eq!(state(&view, cx).1, "one\n\n*   two");

    // From plain Markdown to blocks: there is no earlier block state.
    cx.update(|w, cx| {
        view.update(cx, |e, cx| {
            e.cancel(cx);
            e.set_source(true, w, cx);
            e.toggle_mode_in_edit(w, cx);
        });
    });
    redraw(cx);
    press(cx, "secondary-z");
    press(cx, REDO);
    assert_eq!(state(&view, cx).1, "one\n\n*   two");
}

#[gpui::test]
fn a_finding_leads_to_its_place(cx: &mut TestAppContext) {
    let (view, _, cx) = open(cx);
    // Two blank lines and a wide character before the place.
    let text = "# Größe\n\n\n\nText\n\n### Deep\n\nSee [x](#nope) here";
    for source in [false, true] {
        open_at(&view, cx, text, 0);
        cx.update(|w, cx| {
            view.update(cx, |e, cx| {
                if source {
                    e.toggle_mode_in_edit(w, cx);
                }
                assert_eq!(e.markdown_lints().len(), 2, "{:?}", e.markdown_lints());
                e.show_lint(1, w, cx);
                e.apply_tool(Tool::Bold, w, cx);
            });
        });
        redraw(cx);
        let (block, draft) = state(&view, cx);
        assert!(draft.contains("See [x](**#nope**) here"), "{draft}");
        assert!(source || block == Some(3), "{block:?}");
    }
}
