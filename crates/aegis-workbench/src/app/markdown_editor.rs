//! One Markdown editor for every text (job 195, owner Q3): formatted until
//! clicked, then the Markdown in a text box with a toolbar.

use std::ops::Range;
use std::rc::Rc;

use aegis_client::i18n::Catalog;
use aegis_client::item_text::{Format, format_change, parse_mention};
use aegis_client::view::Selection;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    App, AppContext as _, ClickEvent, Context, Entity, EventEmitter, InteractiveElement as _,
    IntoElement, KeyDownEvent, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::input::{Enter, Textarea, TextareaState};
use gpui_component::text::TextView;
use gpui_component::{ActiveTheme as _, Sizable as _};

use super::color;
use crate::theme::{Tokens, dark, light};

/// What the editor reports to its host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MarkdownEditorEvent {
    /// The text changed to this Markdown.
    Commit(String),
    /// A mention link was clicked.
    Open(Selection),
    /// Editing started.
    Began,
}

/// One toolbar button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    /// `**bold**`.
    Bold,
    /// `_italic_`.
    Italic,
    /// `## ` heading.
    Heading,
    /// `- ` list.
    Bullets,
    /// `1. ` list.
    Numbers,
    /// `[text](url)`.
    Link,
    /// A two-column table.
    Table,
    /// `@` to mention an element.
    Mention,
}

impl Tool {
    /// Every tool, in toolbar order.
    pub const ALL: [Tool; 8] = [
        Tool::Bold,
        Tool::Italic,
        Tool::Heading,
        Tool::Bullets,
        Tool::Numbers,
        Tool::Link,
        Tool::Table,
        Tool::Mention,
    ];

    /// Message id of the button label.
    fn label(self) -> &'static str {
        match self {
            Tool::Bold => "md-bold",
            Tool::Italic => "md-italic",
            Tool::Heading => "md-heading",
            Tool::Bullets => "md-bullets",
            Tool::Numbers => "md-numbers",
            Tool::Link => "md-link",
            Tool::Table => "md-table",
            Tool::Mention => "md-mention",
        }
    }
}

/// A Markdown text shown formatted; click to edit it.
pub struct MarkdownEditor {
    id: SharedString,
    catalog: Rc<Catalog>,
    max_chars: usize,
    text: String,
    display: String,
    editing: bool,
    source: bool,
    read_only: bool,
    input: Option<Entity<TextareaState>>,
    error: Option<SharedString>,
    light: Tokens,
    dark: Tokens,
}

impl EventEmitter<MarkdownEditorEvent> for MarkdownEditor {}

impl MarkdownEditor {
    /// An empty editor; `id` keeps element ids unique when a view holds
    /// several editors.
    pub fn new(
        id: impl Into<SharedString>,
        max_chars: usize,
        catalog: Rc<Catalog>,
        _cx: &mut Context<Self>,
    ) -> Self {
        Self {
            id: id.into(),
            catalog,
            max_chars,
            text: String::new(),
            display: String::new(),
            editing: false,
            source: false,
            read_only: false,
            input: None,
            error: None,
            light: light(),
            dark: dark(),
        }
    }

    /// The stored Markdown.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The Markdown shown while not editing.
    #[must_use]
    pub fn display(&self) -> &str {
        &self.display
    }

    /// Whether the text box is open.
    #[must_use]
    pub fn is_editing(&self) -> bool {
        self.editing
    }

    /// Whether the plain Markdown switch is on.
    #[must_use]
    pub fn is_source(&self) -> bool {
        self.source
    }

    /// Why the last commit was refused.
    #[must_use]
    pub fn error(&self) -> Option<&SharedString> {
        self.error.as_ref()
    }

    /// The text box value while editing.
    #[must_use]
    pub fn draft(&self, cx: &App) -> Option<String> {
        self.input.as_ref().map(|i| i.read(cx).value().to_string())
    }

    /// Stores the text and what to show for it; an open draft is kept.
    pub fn set_text(&mut self, text: String, display: String, cx: &mut Context<Self>) {
        self.text = text;
        self.display = display;
        cx.notify();
    }

    /// Turning read-only while editing leaves editing without a commit.
    pub fn set_read_only(&mut self, read_only: bool, cx: &mut Context<Self>) {
        self.read_only = read_only;
        if read_only {
            self.cancel(cx);
        }
        cx.notify();
    }

    /// Opens the text box with the current text. `false` when read-only or
    /// already editing.
    pub fn begin_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.read_only || self.editing {
            return false;
        }
        let (text, end) = (SharedString::from(self.text.clone()), self.text.len());
        let input = cx.new(|cx| TextareaState::new(window, cx).auto_grow(4, 20));
        // Caret at the end, so typing adds to the text.
        input.update(cx, |s, cx| {
            s.set_value(text, window, cx);
            s.set_selected_range(end..end, cx);
            s.focus(window, cx);
        });
        self.input = Some(input);
        self.error = None;
        self.editing = true;
        cx.emit(MarkdownEditorEvent::Began);
        cx.notify();
        true
    }

    /// Replaces the text box value, as typing does.
    pub fn set_draft(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(input) = &self.input {
            let text = SharedString::from(text.to_owned());
            input.update(cx, |s, cx| s.set_value(text, window, cx));
        }
    }

    /// Selects a byte range of the text box.
    pub fn select(&mut self, range: Range<usize>, cx: &mut Context<Self>) {
        if let Some(input) = &self.input {
            input.update(cx, |s, cx| s.set_selected_range(range, cx));
        }
    }

    /// Applies a toolbar button to the draft as one undo step.
    pub fn apply_tool(&mut self, tool: Tool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(input) = self.input.clone() else {
            return;
        };
        if tool == Tool::Mention {
            input.update(cx, |s, cx| {
                s.insert("@", window, cx);
                s.focus(window, cx);
            });
            return;
        }
        let (label, header) = (
            self.catalog.tr("md-link-text"),
            self.catalog.tr("md-table-column"),
        );
        let format = match tool {
            Tool::Bold => Format::Bold,
            Tool::Italic => Format::Italic,
            Tool::Heading => Format::Heading,
            Tool::Bullets => Format::BulletList,
            Tool::Numbers => Format::NumberedList,
            Tool::Link => Format::Link { label: &label },
            Tool::Table | Tool::Mention => Format::Table { header: &header },
        };
        let (value, range) = {
            let s = input.read(cx);
            (s.value().to_string(), s.selected_range())
        };
        let change = format_change(&value, range, format);
        input.update(cx, |s, cx| {
            s.set_selected_range(change.range, cx);
            s.replace(change.text, window, cx);
            s.set_selected_range(change.select, cx);
            s.focus(window, cx);
        });
    }

    /// Stores the draft. Refused (`false`, still editing) when it is too
    /// long. Leaves editing unless the Markdown switch is on.
    pub fn commit(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(draft) = self.draft(cx) else {
            return true;
        };
        let count = draft.chars().count();
        if count > self.max_chars {
            let (count, max) = (count.to_string(), self.max_chars.to_string());
            let msg = self
                .catalog
                .tr_with("md-too-long", &[("count", &count), ("max", &max)]);
            self.error = Some(msg.into());
            cx.notify();
            return false;
        }
        self.error = None;
        if draft != self.text {
            self.text.clone_from(&draft);
            cx.emit(MarkdownEditorEvent::Commit(draft));
        }
        if !self.source {
            self.leave();
        }
        cx.notify();
        true
    }

    /// Leaves editing without a commit.
    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        if self.editing {
            self.leave();
            cx.notify();
        }
    }

    /// Drops the text box.
    fn leave(&mut self) {
        self.editing = false;
        self.source = false;
        self.input = None;
        self.error = None;
    }

    /// The plain Markdown switch: on opens the text box, off commits.
    pub fn set_source(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        if on {
            if self.read_only {
                return;
            }
            self.source = true;
            self.begin_edit(window, cx);
        } else {
            self.source = false;
            if !self.commit(cx) {
                self.source = true;
            }
        }
        cx.notify();
    }

    fn on_key(&mut self, ev: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if !self.editing {
            return;
        }
        let m = ev.keystroke.modifiers;
        let key = ev.keystroke.key.as_str();
        if key == "escape" || (key == "enter" && (m.platform || m.control)) {
            self.commit(cx);
            cx.stop_propagation();
        }
    }

    /// The text box binds the platform Enter to its own action, which runs
    /// before any key-down listener; catch it on the way down instead.
    fn on_enter(&mut self, action: &Enter, _: &mut Window, cx: &mut Context<Self>) {
        if self.editing && action.secondary {
            self.commit(cx);
            cx.stop_propagation();
        }
    }

    fn render_view(&self, t: &Tokens, cx: &mut Context<Self>) -> gpui::AnyElement {
        let id = &self.id;
        let block = div()
            .id(SharedString::from(format!("md-view-{id}")))
            .w_full()
            .min_h_6()
            .when(!self.read_only, |d| d.cursor_text())
            .on_click(cx.listener(|s, _: &ClickEvent, window, cx| {
                s.begin_edit(window, cx);
            }));
        if self.text.trim().is_empty() {
            if self.read_only {
                return block.into_any_element();
            }
            return block
                .text_color(color(&t.ink_muted))
                .child(self.catalog.tr("md-empty"))
                .into_any_element();
        }
        let weak = cx.entity().downgrade();
        let view = TextView::markdown(
            SharedString::from(format!("md-text-{id}")),
            SharedString::from(self.display.clone()),
        )
        .on_link_click(move |href, _, _, cx| {
            if let Some(sel) = parse_mention(href) {
                weak.update(cx, |_, cx| cx.emit(MarkdownEditorEvent::Open(sel)))
                    .ok();
            } else if href.starts_with("http://") || href.starts_with("https://") {
                cx.open_url(href);
            }
        });
        block.child(view).into_any_element()
    }

    fn render_edit(&self, t: &Tokens, cx: &mut Context<Self>) -> gpui::AnyElement {
        let id = &self.id;
        let mut tools = div().flex().flex_wrap().gap_1();
        for (n, tool) in Tool::ALL.into_iter().enumerate() {
            tools = tools.child(
                Button::new(SharedString::from(format!("md-tool-{id}-{n}")))
                    .ghost()
                    .small()
                    .label(self.catalog.tr(tool.label()))
                    .on_click(cx.listener(move |s, _, window, cx| s.apply_tool(tool, window, cx))),
            );
        }
        let mut col = div().flex().flex_col().gap_1().child(tools);
        if let Some(input) = &self.input {
            col = col.child(Textarea::new(input));
        }
        col.when_some(self.error.clone(), |d, e| {
            d.child(div().text_color(color(&t.error)).child(e))
        })
        .child(
            div().flex().justify_end().child(
                Button::new(SharedString::from(format!("md-done-{id}")))
                    .small()
                    .label(self.catalog.tr("md-done"))
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.commit(cx);
                    })),
            ),
        )
        .into_any_element()
    }
}

impl Render for MarkdownEditor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = if cx.theme().is_dark() {
            &self.dark
        } else {
            &self.light
        }
        .clone();
        let body = if self.editing {
            self.render_edit(&t, cx)
        } else {
            self.render_view(&t, cx)
        };
        div()
            .id(SharedString::from(format!("md-{}", self.id)))
            .capture_key_down(cx.listener(Self::on_key))
            .capture_action(cx.listener(Self::on_enter))
            .w_full()
            .text_color(color(&t.ink))
            .child(body)
    }
}
