//! Find in page (UI-16): the search line over a table or an attack tree. The
//! page that owns the line decides what a hit does: a table shows only the
//! rows that match, a tree goes from one matching step to the next.

use std::rc::Rc;

use super::widgets::said;
use aegis_client::find::{Find, FindError};
use aegis_client::i18n::Catalog;
use gpui::{
    App, AppContext as _, Context, Entity, EventEmitter, Focusable as _, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, Styled as _, Subscription, Window, div, px,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::{ActiveTheme as _, IconName, Sizable as _, h_flex};

/// What the user did in the search line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FindEvent {
    /// The text or the kind of search changed.
    Changed,
    /// Enter: go on to what was found.
    Next,
    /// Escape or the close button.
    Close,
}

/// The search line.
pub struct FindBar {
    input: Entity<InputState>,
    regex: bool,
    find: Option<Find>,
    /// How many entries match, and of how many.
    hits: (usize, usize),
    catalog: Rc<Catalog>,
    _typed: Subscription,
}

impl EventEmitter<FindEvent> for FindBar {}

impl FindBar {
    /// An empty search line that has the keyboard.
    pub fn new(catalog: Rc<Catalog>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let hint = catalog.tr("find-in-page-hint");
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(hint));
        let typed = cx.subscribe(&input, |this: &mut Self, _, ev: &InputEvent, cx| match ev {
            InputEvent::Change => this.compile(cx),
            InputEvent::PressEnter { .. } => cx.emit(FindEvent::Next),
            _ => {}
        });
        let this = Self {
            input,
            regex: false,
            find: None,
            hits: (0, 0),
            catalog,
            _typed: typed,
        };
        this.focus(window, cx);
        this
    }

    /// Gives the line the keyboard, with its text selected.
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        self.input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
    }

    /// Whether the user types here now.
    pub fn has_keys(&self, window: &Window, cx: &App) -> bool {
        self.input.focus_handle(cx).is_focused(window)
    }

    /// What to look for; `None` while the line is empty.
    #[must_use]
    pub fn find(&self) -> Option<&Find> {
        self.find.as_ref()
    }

    /// Says how many of `all` entries match.
    pub fn set_hits(&mut self, matching: usize, all: usize, cx: &mut Context<Self>) {
        self.hits = (matching, all);
        cx.notify();
    }

    fn compile(&mut self, cx: &mut Context<Self>) {
        self.find = Find::new(&self.input.read(cx).value(), self.regex);
        cx.emit(FindEvent::Changed);
        cx.notify();
    }
}

impl Render for FindBar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tr = |id: &str| self.catalog.tr(id);
        let (shown, all) = self.hits;
        let error = self.find.as_ref().and_then(Find::error);
        let (note, ink) = match error {
            Some(e) => {
                let id = match e {
                    FindError::TooLong => "find-in-page-too-long",
                    FindError::Invalid => "find-in-page-invalid",
                    FindError::TooLarge => "find-in-page-too-large",
                };
                (tr(id), cx.theme().danger)
            }
            None if self.find.is_none() => (String::new(), cx.theme().muted_foreground),
            None => {
                let args = [("n", &*shown.to_string()), ("all", &*all.to_string())];
                let text = self.catalog.tr_with("find-in-page-hits", &args);
                (text, cx.theme().muted_foreground)
            }
        };
        let mut regex = Button::new("find-regex")
            .ghost()
            .xsmall()
            .label(".*")
            .tooltip(tr("find-in-page-regex"))
            .on_click(cx.listener(|this, _, _, cx| {
                this.regex = !this.regex;
                this.compile(cx);
            }));
        if self.regex {
            regex = regex.primary();
        }
        let close = Button::new("find-close")
            .ghost()
            .xsmall()
            .icon(IconName::Close)
            .accessibility_label(tr("tab-close"))
            .on_click(cx.listener(|_, _, _, cx| cx.emit(FindEvent::Close)));
        h_flex()
            .id("find-bar")
            .w_full()
            .px_2()
            .py_1()
            .gap_2()
            .items_center()
            .bg(cx.theme().title_bar)
            .border_b_1()
            .border_color(cx.theme().border)
            .capture_key_down(cx.listener(|_, ev: &gpui::KeyDownEvent, _, cx| {
                if ev.keystroke.key == "escape" {
                    cx.stop_propagation();
                    cx.emit(FindEvent::Close);
                }
            }))
            .child(div().w(px(280.)).child(Input::new(&self.input).small()))
            .child(regex)
            .child(div().flex_1().text_xs().text_color(ink).child(said(note)))
            .child(close)
    }
}
