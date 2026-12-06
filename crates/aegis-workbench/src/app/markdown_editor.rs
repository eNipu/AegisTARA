//! One Markdown editor for every text (job 195, owner Q3): formatted until
//! clicked, then the Markdown in a text box with a toolbar.

use std::ops::Range;
use std::rc::Rc;

use aegis_client::i18n::Catalog;
use aegis_client::item_text::{
    Format, MarkdownDiagnostic, Mention, format_change, format_markdown_text, indent_line_change,
    lint_markdown_text, mention_query, parse_mention, smart_enter_change,
};
use aegis_client::spell_check::{MAX_DRAFT_BYTES, SpellError, WordList};
use aegis_client::view::Selection;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    App, AppContext as _, ClickEvent, Context, Entity, EventEmitter, InteractiveElement as _,
    IntoElement, KeyDownEvent, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, Task, Window, div,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::input::{Enter, InputEvent, Textarea, TextareaState};
use gpui_component::text::TextView;
use gpui_component::{ActiveTheme as _, Disableable as _, Sizable as _};

use super::color;
use super::icons::lucide_icon;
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
    /// `- [ ] ` checklist.
    Checklist,
    /// `` `code` `` inline code.
    Code,
    /// `[text](url)`.
    Link,
    /// A two-column table.
    Table,
    /// `@` to mention an element.
    Mention,
}

impl Tool {
    /// Every tool, in toolbar order.
    pub const ALL: [Tool; 10] = [
        Tool::Bold,
        Tool::Italic,
        Tool::Heading,
        Tool::Bullets,
        Tool::Numbers,
        Tool::Checklist,
        Tool::Code,
        Tool::Link,
        Tool::Table,
        Tool::Mention,
    ];

    /// Lucide SVG icon name for this tool.
    fn icon_name(self) -> &'static str {
        match self {
            Tool::Bold => "bold",
            Tool::Italic => "italic",
            Tool::Heading => "heading",
            Tool::Bullets => "list",
            Tool::Numbers => "list-ordered",
            Tool::Checklist => "list-todo",
            Tool::Code => "code",
            Tool::Link => "link",
            Tool::Table => "table",
            Tool::Mention => "at-sign",
        }
    }

    /// Tooltip label for this tool.
    fn tooltip(self, catalog: &Catalog) -> String {
        match self {
            Tool::Bold => format!("{} (Ctrl/Cmd+B)", catalog.tr("md-bold")),
            Tool::Italic => format!("{} (Ctrl/Cmd+I)", catalog.tr("md-italic")),
            Tool::Heading => catalog.tr("md-heading"),
            Tool::Bullets => catalog.tr("md-bullets"),
            Tool::Numbers => catalog.tr("md-numbers"),
            Tool::Checklist => "Checklist (Ctrl/Cmd+Shift+L)".to_owned(),
            Tool::Code => "Inline code (Ctrl/Cmd+E)".to_owned(),
            Tool::Link => format!("{} (Ctrl/Cmd+K)", catalog.tr("md-link")),
            Tool::Table => catalog.tr("md-table"),
            Tool::Mention => catalog.tr("md-mention"),
        }
    }
}

/// Lists the elements matching an `@` query.
pub type MentionSource = Rc<dyn Fn(&str, &App) -> Vec<Mention>>;

/// The open `@` list.
struct MentionPopup {
    /// The `@query` in the text box.
    range: Range<usize>,
    items: Vec<Mention>,
    /// The highlighted row.
    at: usize,
}

fn system_dictionary() -> Result<WordList, SpellError> {
    #[cfg(target_os = "macos")]
    {
        const PATH: &str = "/usr/share/dict/words";
        let unavailable = |_| SpellError::Unavailable;
        if !std::fs::metadata(PATH).map_err(unavailable)?.is_file() {
            return Err(SpellError::Unavailable);
        }
        let file = std::fs::File::open(PATH).map_err(unavailable)?;
        if !file.metadata().map_err(unavailable)?.is_file() {
            return Err(SpellError::Unavailable);
        }
        WordList::read(file)
    }
    #[cfg(not(target_os = "macos"))]
    Err(SpellError::Unavailable)
}

/// A Markdown text shown formatted; click to edit it.
pub struct MarkdownEditor {
    id: SharedString,
    catalog: Rc<Catalog>,
    max_chars: usize,
    text: String,
    display: String,
    editing: bool,
    preview: bool,
    source: bool,
    source_default: bool,
    spell_check: bool,
    draft_generation: u64,
    spell_task: Option<(u64, Task<()>)>,
    spell_result: Option<Result<Vec<String>, SpellError>>,
    read_only: bool,
    input: Option<(Entity<TextareaState>, Subscription)>,
    mentions: Option<MentionSource>,
    popup: Option<MentionPopup>,
    md_lints: Vec<MarkdownDiagnostic>,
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
            preview: false,
            source: false,
            source_default: false,
            spell_check: false,
            draft_generation: 0,
            spell_task: None,
            spell_result: None,
            read_only: false,
            input: None,
            mentions: None,
            popup: None,
            md_lints: Vec::new(),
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

    /// Whether the live formatted preview pane is shown while editing.
    #[must_use]
    pub fn is_preview(&self) -> bool {
        self.preview
    }

    /// Toggles the live formatted preview pane while editing.
    pub fn toggle_preview(&mut self, cx: &mut Context<Self>) {
        self.preview = !self.preview;
        cx.notify();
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
        self.input
            .as_ref()
            .map(|(i, _)| i.read(cx).value().to_string())
    }

    /// Where the `@` list gets its elements.
    pub fn set_mention_source(&mut self, source: MentionSource) {
        self.mentions = Some(source);
    }

    /// The labels of the open `@` list; empty when it is closed.
    #[must_use]
    pub fn mention_items(&self) -> Vec<String> {
        self.popup
            .as_ref()
            .map(|p| p.items.iter().map(|m| m.label.clone()).collect())
            .unwrap_or_default()
    }

    /// Replaces the `@query` with mention `n` of the list and a space.
    pub fn pick_mention(&mut self, n: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(popup) = self.popup.take() else {
            return;
        };
        let (Some(m), Some((input, _))) = (popup.items.get(n), &self.input) else {
            return;
        };
        let text = SharedString::from(format!("{} ", m.markdown));
        input.update(cx, |s, cx| {
            s.set_selected_range(popup.range, cx);
            s.replace(text, window, cx);
            s.focus(window, cx);
        });
        cx.notify();
    }

    /// Recomputes the `@` list after the text box changed.
    fn on_input(&mut self, input: Entity<TextareaState>, ev: &InputEvent, cx: &mut Context<Self>) {
        if !matches!(ev, InputEvent::Change) {
            return;
        }
        self.invalidate_spelling();
        let (value, cursor) = {
            let s = input.read(cx);
            (s.value().to_string(), s.cursor())
        };
        self.md_lints = lint_markdown_text(&value);
        self.popup = match (mention_query(&value, cursor), &self.mentions) {
            (Some((range, query)), Some(source)) => {
                let items = source(query, cx);
                (!items.is_empty()).then_some(MentionPopup {
                    range,
                    items,
                    at: 0,
                })
            }
            _ => None,
        };
        cx.notify();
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

    /// Sets the mode for the next ordinary draft.
    pub fn set_source_default(&mut self, source_default: bool) {
        self.source_default = source_default;
    }

    /// Enables the spelling action without running a check.
    pub fn set_spell_check_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.spell_check != enabled {
            self.spell_check = enabled;
            self.invalidate_spelling();
            cx.notify();
        }
    }

    fn invalidate_spelling(&mut self) {
        self.draft_generation = self.draft_generation.wrapping_add(1);
        self.spell_result = None;
    }

    /// Whether this draft can show the spelling action.
    #[must_use]
    pub fn offers_spell_check(&self, cx: &App) -> bool {
        self.spell_check
            && self.editing
            && self
                .input
                .as_ref()
                .is_some_and(|(input, _)| input.read(cx).value().len() <= MAX_DRAFT_BYTES)
    }

    /// Runs a spelling check with the supplied local dictionary loader.
    pub fn check_spelling_with(
        &mut self,
        load: impl FnOnce() -> Result<WordList, SpellError> + Send + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.offers_spell_check(cx) || self.spell_task.is_some() {
            return;
        }
        let Some(draft) = self.draft(cx) else {
            return;
        };
        let generation = self.draft_generation;
        let worker = cx
            .background_executor()
            .spawn(async move { load().map(|words| words.unknown_words(&draft)) });
        self.spell_result = None;
        let task = cx.spawn_in(window, async move |this, cx| {
            let result = worker.await;
            let _ = this.update_in(cx, |editor, _, cx| {
                editor.spell_task = None;
                if editor.draft_generation == generation {
                    editor.spell_result = Some(result);
                }
                cx.notify();
            });
        });
        self.spell_task = Some((generation, task));
        cx.notify();
    }

    /// The localized status for the current draft, if a check was requested.
    #[must_use]
    pub fn spelling_message(&self) -> Option<String> {
        match &self.spell_result {
            Some(Ok(words)) if words.is_empty() => Some(self.catalog.tr("md-spelling-clear")),
            Some(Ok(words)) => Some(
                self.catalog
                    .tr_with("md-spelling-findings", &[("words", &words.join(", "))]),
            ),
            Some(Err(SpellError::Unavailable)) => Some(self.catalog.tr("md-spelling-unavailable")),
            None => self
                .spell_task
                .as_ref()
                .filter(|(generation, _)| *generation == self.draft_generation)
                .map(|_| self.catalog.tr("md-spelling-checking")),
        }
    }

    /// Opens the text box with the current text. `false` when read-only or
    /// already editing.
    pub fn begin_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.open_draft(self.source_default, window, cx)
    }

    fn open_draft(&mut self, source: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.read_only || self.editing {
            return false;
        }
        self.source = source;
        let (text, end) = (SharedString::from(self.text.clone()), self.text.len());
        let input = cx.new(|cx| TextareaState::new(window, cx).auto_grow(4, 20));
        // Caret at the end, so typing adds to the text.
        input.update(cx, |s, cx| {
            s.set_value(text, window, cx);
            s.set_selected_range(end..end, cx);
            s.focus(window, cx);
        });
        let sub = cx.subscribe(&input, Self::on_input);
        self.input = Some((input, sub));
        self.popup = None;
        self.md_lints = lint_markdown_text(&self.text);
        self.error = None;
        self.editing = true;
        cx.emit(MarkdownEditorEvent::Began);
        cx.notify();
        true
    }

    /// Formats the active Markdown draft using Weavon's AST-verified formatter (D45).
    pub fn format_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(input) = self.input.as_ref().map(|(i, _)| i.clone()) else {
            return;
        };
        let draft = input.read(cx).value().to_string();
        match format_markdown_text(&draft) {
            Ok(formatted) => {
                self.error = None;
                self.md_lints = lint_markdown_text(&formatted);
                let end = formatted.len();
                input.update(cx, |s, cx| {
                    s.set_value(SharedString::from(formatted), window, cx);
                    s.set_selected_range(end..end, cx);
                    s.focus(window, cx);
                });
                cx.notify();
            }
            Err(err) => {
                self.error = Some(SharedString::from(err));
                cx.notify();
            }
        }
    }

    /// Current Weavon Markdown lint findings for the active draft.
    #[must_use]
    pub fn markdown_lints(&self) -> &[MarkdownDiagnostic] {
        &self.md_lints
    }

    /// Replaces the text box value, as typing does.
    pub fn set_draft(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((input, _)) = &self.input {
            let input = input.clone();
            self.invalidate_spelling();
            let text = SharedString::from(text.to_owned());
            input.update(cx, |s, cx| s.set_value(text, window, cx));
            cx.notify();
        }
    }

    /// Selects a byte range of the text box.
    pub fn select(&mut self, range: Range<usize>, cx: &mut Context<Self>) {
        if let Some((input, _)) = &self.input {
            input.update(cx, |s, cx| s.set_selected_range(range, cx));
        }
    }

    /// Applies a toolbar button to the draft as one undo step.
    pub fn apply_tool(&mut self, tool: Tool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(input) = self.input.as_ref().map(|(i, _)| i.clone()) else {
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
            Tool::Checklist => Format::TaskList,
            Tool::Code => Format::InlineCode,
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
        self.invalidate_spelling();
        self.editing = false;
        self.source = false;
        self.input = None;
        self.popup = None;
        self.md_lints.clear();
        self.error = None;
    }

    /// The plain Markdown switch: on opens the text box, off commits.
    pub fn set_source(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        if on {
            if self.read_only {
                return;
            }
            self.source = true;
            self.open_draft(true, window, cx);
        } else {
            self.source = false;
            if !self.commit(cx) {
                self.source = true;
            }
        }
        cx.notify();
    }

    fn on_key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.editing {
            return;
        }
        let m = ev.keystroke.modifiers;
        let key = ev.keystroke.key.as_str();
        if let Some(p) = &mut self.popup {
            let last = p.items.len().saturating_sub(1);
            match key {
                "down" => p.at = (p.at + 1).min(last),
                "up" => p.at = p.at.saturating_sub(1),
                "enter" | "tab" => {
                    let at = p.at;
                    self.pick_mention(at, window, cx);
                }
                "escape" => self.popup = None,
                _ => return,
            }
            cx.notify();
            cx.stop_propagation();
            return;
        }
        if key == "escape" {
            if self.error.is_some() {
                self.cancel(cx);
            } else {
                self.commit(cx);
            }
            cx.stop_propagation();
            return;
        }
        let primary = (m.platform || m.control) && !m.alt;
        if primary && key == "enter" {
            self.commit(cx);
            cx.stop_propagation();
            return;
        }
        if primary {
            let tool = match (key, m.shift) {
                ("b", false) => Some(Tool::Bold),
                ("i", false) => Some(Tool::Italic),
                ("k", false) => Some(Tool::Link),
                ("e", false) => Some(Tool::Code),
                ("l", true) => Some(Tool::Checklist),
                ("p", true) => {
                    self.toggle_preview(cx);
                    cx.stop_propagation();
                    return;
                }
                ("f", true) => {
                    self.format_draft(window, cx);
                    cx.stop_propagation();
                    return;
                }
                _ => None,
            };
            if let Some(tool) = tool {
                self.apply_tool(tool, window, cx);
                cx.stop_propagation();
                return;
            }
        }
        if key == "tab"
            && !m.platform
            && !m.control
            && !m.alt
            && let Some(input) = self.input.as_ref().map(|(i, _)| i.clone())
        {
            let (value, range) = {
                let s = input.read(cx);
                (s.value().to_string(), s.selected_range())
            };
            if let Some(change) = indent_line_change(&value, range, m.shift) {
                input.update(cx, |s, cx| {
                    s.set_selected_range(change.range, cx);
                    s.replace(change.text, window, cx);
                    s.set_selected_range(change.select, cx);
                });
                cx.stop_propagation();
            }
        }
    }

    /// The text box binds the platform Enter to its own action, which runs
    /// before any key-down listener; catch it on the way down instead.
    fn on_enter(&mut self, action: &Enter, window: &mut Window, cx: &mut Context<Self>) {
        if !self.editing {
            return;
        }
        if action.secondary {
            self.commit(cx);
            cx.stop_propagation();
            return;
        }
        if self.popup.is_some() {
            return;
        }
        if let Some(input) = self.input.as_ref().map(|(i, _)| i.clone()) {
            let (value, range) = {
                let s = input.read(cx);
                (s.value().to_string(), s.selected_range())
            };
            if range.start == range.end
                && let Some(change) = smart_enter_change(&value, range.start)
            {
                input.update(cx, |s, cx| {
                    s.set_selected_range(change.range, cx);
                    s.replace(change.text, window, cx);
                    s.set_selected_range(change.select, cx);
                });
                cx.stop_propagation();
            }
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
        let mut tools = div().flex().flex_wrap().items_center().gap_1();
        for (n, tool) in Tool::ALL.into_iter().enumerate() {
            tools = tools.child(
                Button::new(SharedString::from(format!("md-tool-{id}-{n}")))
                    .ghost()
                    .small()
                    .icon(lucide_icon(tool.icon_name()))
                    .tooltip(tool.tooltip(&self.catalog))
                    .on_click(cx.listener(move |s, _, window, cx| s.apply_tool(tool, window, cx))),
            );
        }
        let format_btn = Button::new(SharedString::from(format!("md-format-{id}")))
            .ghost()
            .small()
            .icon(lucide_icon("sparkles"))
            .tooltip("Format Markdown with Weavon (Ctrl/Cmd+Shift+F)")
            .on_click(cx.listener(|s, _, window, cx| s.format_draft(window, cx)));
        let preview_btn = Button::new(SharedString::from(format!("md-preview-{id}")))
            .ghost()
            .small()
            .icon(lucide_icon("eye"))
            .tooltip("Toggle live preview (Ctrl/Cmd+Shift+P)")
            .when(self.preview, |b| b.primary())
            .on_click(cx.listener(|s, _, _, cx| s.toggle_preview(cx)));
        tools = tools.child(format_btn).child(preview_btn);
        if self.offers_spell_check(cx) {
            tools = tools.child(
                Button::new(SharedString::from(format!("md-spell-{id}")))
                    .ghost()
                    .small()
                    .label(self.catalog.tr("md-check-spelling"))
                    .disabled(self.spell_task.is_some())
                    .on_click(cx.listener(|s, _, window, cx| {
                        s.check_spelling_with(system_dictionary, window, cx);
                    })),
            );
        }
        let mut col = div().flex().flex_col().gap_1().child(tools);
        if let Some(message) = self.spelling_message() {
            col = col.child(div().text_sm().child(message));
        }
        if let Some((input, _)) = &self.input {
            col = col.child(Textarea::new(input));
            if self.preview {
                let draft = input.read(cx).value().to_string();
                col = col.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .p_2()
                        .rounded_md()
                        .border_1()
                        .border_color(color(&t.line))
                        .bg(color(&t.surface))
                        .child(
                            div()
                                .text_xs()
                                .text_color(color(&t.ink_muted))
                                .child("Live preview"),
                        )
                        .child(TextView::markdown(
                            SharedString::from(format!("md-live-preview-{id}")),
                            SharedString::from(draft),
                        )),
                );
            }
        }
        if let Some(p) = &self.popup {
            let rows = p.items.iter().enumerate().map(|(n, m)| {
                div()
                    .id(SharedString::from(format!("md-mention-{id}-{n}")))
                    .px_2()
                    .py_0p5()
                    .cursor_pointer()
                    .when(n == p.at, |d| d.bg(color(&t.accent_wash)))
                    .child(m.label.clone())
                    .on_click(cx.listener(move |s, _, window, cx| s.pick_mention(n, window, cx)))
            });
            col = col.child(
                div()
                    .flex()
                    .flex_col()
                    .border_1()
                    .border_color(color(&t.line))
                    .bg(color(&t.raised))
                    .text_sm()
                    .children(rows),
            );
        }
        if !self.md_lints.is_empty() {
            let summary = self
                .md_lints
                .iter()
                .take(3)
                .map(|d| format!("{}: {}", d.code, d.message))
                .collect::<Vec<_>>()
                .join(" · ");
            col = col.child(div().text_xs().text_color(color(&t.warning)).child(summary));
        }
        col.when_some(self.error.clone(), |d, e| {
            d.child(div().text_color(color(&t.error)).child(e))
        })
        .child(
            div()
                .flex()
                .justify_end()
                .gap_1()
                .child(
                    Button::new(SharedString::from(format!("md-cancel-{id}")))
                        .ghost()
                        .small()
                        .label("Cancel")
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.cancel(cx);
                        })),
                )
                .child(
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
