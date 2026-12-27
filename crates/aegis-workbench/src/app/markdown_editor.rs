//! Logseq-style live-block Markdown editor (job 195, owner Q3): every block
//! renders natively as formatted Markdown; clicking any block edits it inline
//! in-place with live `#` header and `/` slash-command suggestions, smooth
//! keyboard block navigation, and an optional full-document raw Markdown mode.

use std::ops::Range;
use std::rc::Rc;

use aegis_client::i18n::Catalog;
use aegis_client::item_text::{
    EditorSuggestion, Format, MarkdownBlockKind, MarkdownDiagnostic, Mention, SuggestionAction,
    SuggestionTrigger, block_kind, extract_headings, format_change, format_markdown_text,
    indent_line_change, join_markdown_blocks, lint_markdown_text, mention_query, parse_mention,
    smart_enter_change, split_markdown_blocks, suggest_completions, suggestion_query,
};
use aegis_client::phrase::Explain as _;
use aegis_client::spell_check::{MAX_DRAFT_BYTES, SpellError, WordList};
use aegis_client::view::Selection;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    App, AppContext as _, ClickEvent, Context, Entity, EventEmitter, InteractiveElement as _,
    IntoElement, KeyDownEvent, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, Task, Window, div, px,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::input::{
    Enter, InputEvent, MoveDown, MoveUp, Redo, Textarea, TextareaState, Undo,
};
use gpui_component::text::TextView;
use gpui_component::{ActiveTheme as _, Disableable as _, Sizable as _, StyledExt as _};

use super::color;
use super::icons::lucide_icon;
use super::widgets::{Pressable as _, said};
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
            Tool::Checklist => format!("{} (Ctrl/Cmd+Shift+L)", catalog.tr("md-checklist")),
            Tool::Code => format!("{} (Ctrl/Cmd+E)", catalog.tr("md-inline-code")),
            Tool::Link => format!("{} (Ctrl/Cmd+K)", catalog.tr("md-link")),
            Tool::Table => catalog.tr("md-table"),
            Tool::Mention => catalog.tr("md-mention"),
        }
    }
}

/// Lists the elements matching an `@` query.
pub type MentionSource = Rc<dyn Fn(&str, &App) -> Vec<Mention>>;

/// The open `@` mention completion popup.
struct MentionPopup {
    /// The `@query` in the text box.
    range: Range<usize>,
    items: Vec<Mention>,
    /// The highlighted row.
    at: usize,
}

/// The open `#` header or `/` slash-command suggestion popup.
struct SuggestionPopup {
    trigger: SuggestionTrigger,
    range: Range<usize>,
    items: Vec<EditorSuggestion>,
    at: usize,
}

/// Every block of a draft, and which one the text box held.
type BlockStep = (Vec<String>, usize);

/// Oldest undo steps past this are dropped.
const MAX_BLOCK_STEPS: usize = 200;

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

fn push_step(steps: &mut Vec<BlockStep>, step: BlockStep) {
    if steps.len() == MAX_BLOCK_STEPS {
        steps.remove(0);
    }
    steps.push(step);
}

/// A Logseq-style live-block Markdown editor: formatted blocks until clicked,
/// then seamless in-place inline editing with `#` header and `/` slash
/// suggestions.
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
    blocks: Vec<String>,
    active_block: usize,
    /// The blocks when the text box last took one over. The text box forgets
    /// its own history then, so the editor keeps whole-document steps.
    entered: BlockStep,
    undo_steps: Vec<BlockStep>,
    redo_steps: Vec<BlockStep>,
    spell_check: bool,
    draft_generation: u64,
    spell_task: Option<(u64, Task<()>)>,
    spell_result: Option<Result<Vec<String>, SpellError>>,
    read_only: bool,
    input: Option<(Entity<TextareaState>, Subscription)>,
    mentions: Option<MentionSource>,
    popup: Option<MentionPopup>,
    suggestions: Option<SuggestionPopup>,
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
            blocks: Vec::new(),
            active_block: 0,
            entered: BlockStep::default(),
            undo_steps: Vec::new(),
            redo_steps: Vec::new(),
            spell_check: false,
            draft_generation: 0,
            spell_task: None,
            spell_result: None,
            read_only: false,
            input: None,
            mentions: None,
            popup: None,
            suggestions: None,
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

    /// Whether the editor is currently in edit mode.
    #[must_use]
    pub fn is_editing(&self) -> bool {
        self.editing
    }

    /// Whether the live formatted preview pane is shown while editing in source mode.
    #[must_use]
    pub fn is_preview(&self) -> bool {
        self.preview
    }

    /// Toggles the live formatted preview pane while editing in source mode.
    pub fn toggle_preview(&mut self, cx: &mut Context<Self>) {
        self.preview = !self.preview;
        cx.notify();
    }

    /// Whether the plain full-document Markdown source switch is on.
    #[must_use]
    pub fn is_source(&self) -> bool {
        self.source
    }

    /// Index of the currently active block in block-editing mode, or `None`.
    #[must_use]
    pub fn active_block_index(&self) -> Option<usize> {
        (self.editing && !self.source && !self.blocks.is_empty()).then_some(self.active_block)
    }

    /// Number of logical blocks currently held in block-editing mode.
    #[must_use]
    pub fn block_count(&self) -> usize {
        self.blocks.len()
    }

    /// Why the last commit was refused.
    #[must_use]
    pub fn error(&self) -> Option<&SharedString> {
        self.error.as_ref()
    }

    /// The full Markdown draft while editing (joining all blocks in block mode).
    #[must_use]
    pub fn draft(&self, cx: &App) -> Option<String> {
        if !self.editing {
            return None;
        }
        let active_val = self.input.as_ref()?.0.read(cx).value().to_string();
        if self.source || self.blocks.is_empty() {
            return Some(active_val);
        }
        let mut merged = self.blocks.clone();
        if let Some(slot) = merged.get_mut(self.active_block) {
            *slot = active_val;
        }
        Some(join_markdown_blocks(&merged))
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

    /// The labels of the open `#` header or `/` slash-command suggestion popup;
    /// empty when closed.
    #[must_use]
    pub fn suggestion_items(&self) -> Vec<String> {
        self.suggestions
            .as_ref()
            .map(|p| p.items.iter().map(|s| s.label.clone()).collect())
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

    /// Accepts suggestion `n` from the open `#` header or `/` slash-command popup.
    pub fn pick_suggestion(&mut self, n: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(popup) = self.suggestions.take() else {
            return;
        };
        let Some(item) = popup.items.get(n).cloned() else {
            return;
        };
        match item.action {
            SuggestionAction::FormatDocument => {
                if let Some((input, _)) = &self.input {
                    let input = input.clone();
                    input.update(cx, |s, cx| {
                        s.set_selected_range(popup.range, cx);
                        s.replace("", window, cx);
                    });
                }
                self.format_draft(window, cx);
            }
            SuggestionAction::OpenMention => {
                if let Some((input, _)) = &self.input {
                    let input = input.clone();
                    input.update(cx, |s, cx| {
                        s.set_selected_range(popup.range, cx);
                        s.replace("@", window, cx);
                        s.focus(window, cx);
                    });
                }
            }
            SuggestionAction::InsertText => {
                if let Some((input, _)) = &self.input {
                    let input = input.clone();
                    let start = popup.range.start;
                    let caret = start + item.cursor_offset.unwrap_or(item.insert.len());
                    let insert = SharedString::from(item.insert);
                    input.update(cx, |s, cx| {
                        s.set_selected_range(popup.range, cx);
                        s.replace(insert, window, cx);
                        s.set_selected_range(caret..caret, cx);
                        s.focus(window, cx);
                    });
                }
            }
        }
        cx.notify();
    }

    /// Recomputes `@` mentions, `#`/`/` suggestions, and lints after input changes.
    fn on_input(&mut self, _input: Entity<TextareaState>, ev: &InputEvent, cx: &mut Context<Self>) {
        if !matches!(ev, InputEvent::Change) {
            return;
        }
        self.redo_steps.clear();
        self.invalidate_spelling();
        self.refresh_popups(cx);
        cx.notify();
    }

    /// Synchronizes active block text, Weavon lints, `@` mentions, and `#`/`/`
    /// suggestions with the current `TextareaState` value and cursor.
    fn refresh_popups(&mut self, cx: &mut Context<Self>) {
        let Some((input, _)) = &self.input else {
            return;
        };
        let (value, cursor) = {
            let s = input.read(cx);
            (s.value().to_string(), s.cursor())
        };
        if !self.source
            && let Some(slot) = self.blocks.get_mut(self.active_block)
        {
            slot.clone_from(&value);
        }
        let full_doc = self.draft(cx).unwrap_or_else(|| value.clone());
        self.md_lints = lint_markdown_text(&full_doc);

        // `@` element mentions take priority over `#`/`/` suggestions.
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

        if self.popup.is_some() {
            self.suggestions = None;
        } else if let Some((trigger, range, query)) = suggestion_query(&value, cursor) {
            // Collect existing document headings from other blocks (or full doc).
            let mut other_headings = Vec::new();
            if self.source || self.blocks.is_empty() {
                other_headings = extract_headings(&full_doc);
            } else {
                for (idx, blk) in self.blocks.iter().enumerate() {
                    if idx != self.active_block {
                        for h in extract_headings(blk) {
                            if !other_headings
                                .iter()
                                .any(|(_, t): &(u8, String)| t.eq_ignore_ascii_case(&h.1))
                            {
                                other_headings.push(h);
                            }
                        }
                    }
                }
            }
            let items = suggest_completions(trigger, query, &other_headings, &self.catalog);
            self.suggestions = (!items.is_empty()).then_some(SuggestionPopup {
                trigger,
                range,
                items,
                at: 0,
            });
        } else {
            self.suggestions = None;
        }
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
                .draft(cx)
                .is_some_and(|draft| draft.len() <= MAX_DRAFT_BYTES)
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

    /// Opens the editor with the current text. `false` when read-only or
    /// already editing.
    pub fn begin_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.open_draft_at(self.source_default, None, window, cx)
    }

    /// Opens block-editing mode directly focused on block `index`.
    pub fn begin_edit_at_block(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.open_draft_at(self.source_default, Some(index), window, cx)
    }

    fn open_draft_at(
        &mut self,
        source: bool,
        block_idx: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.read_only || self.editing {
            return false;
        }
        self.source = source;
        let (initial_text, min_rows) = if source {
            self.blocks.clear();
            self.active_block = 0;
            (self.text.clone(), 4)
        } else {
            self.blocks = split_markdown_blocks(&self.text);
            let idx = block_idx
                .unwrap_or_else(|| self.blocks.len().saturating_sub(1))
                .min(self.blocks.len().saturating_sub(1));
            self.active_block = idx;
            (self.blocks[idx].clone(), 1)
        };
        let end = initial_text.len();
        let input = cx.new(|cx| TextareaState::new(window, cx).auto_grow(min_rows, 20));
        input.update(cx, |s, cx| {
            s.set_value(SharedString::from(initial_text), window, cx);
            s.set_selected_range(end..end, cx);
            s.focus(window, cx);
        });
        let sub = cx.subscribe(&input, Self::on_input);
        self.input = Some((input, sub));
        self.popup = None;
        self.suggestions = None;
        self.md_lints = lint_markdown_text(&self.text);
        self.error = None;
        self.entered = (self.blocks.clone(), self.active_block);
        self.editing = true;
        cx.emit(MarkdownEditorEvent::Began);
        cx.notify();
        true
    }

    /// Switches the active inline block in block-editing mode.
    pub fn focus_block(
        &mut self,
        idx: usize,
        caret_at_start: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.editing || self.source || self.blocks.is_empty() {
            return;
        }
        self.store_active(cx);
        let target = idx.min(self.blocks.len().saturating_sub(1));
        let caret = if caret_at_start {
            0
        } else {
            self.blocks[target].len()
        };
        self.show_block(target, caret, window, cx);
    }

    /// Loads block `target` into the text box with the caret at `caret`.
    fn show_block(
        &mut self,
        target: usize,
        caret: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.active_block = target;
        self.entered = (self.blocks.clone(), target);
        self.popup = None;
        self.suggestions = None;
        if let Some((input, _)) = &self.input {
            let text = SharedString::from(self.blocks[target].clone());
            input.update(cx, |s, cx| {
                s.set_value(text, window, cx);
                s.set_selected_range(caret..caret, cx);
                s.focus(window, cx);
            });
        }
        cx.notify();
    }

    /// Puts the text box's value in its block. What was typed since the block
    /// was entered becomes one undo step.
    fn store_active(&mut self, cx: &App) {
        if let Some((input, _)) = &self.input
            && let Some(slot) = self.blocks.get_mut(self.active_block)
        {
            *slot = input.read(cx).value().to_string();
        }
        self.note_change();
    }

    /// Makes the last entered state an undo step if the blocks differ from it.
    fn note_change(&mut self) {
        if self.blocks != self.entered.0 {
            let now = (self.blocks.clone(), self.active_block);
            let before = std::mem::replace(&mut self.entered, now);
            // Plain Markdown has no blocks, so there is nothing to go back to.
            if !before.0.is_empty() {
                push_step(&mut self.undo_steps, before);
            }
        }
    }

    /// Undo or redo past what the text box itself remembers. An open draft
    /// keeps the key to itself: it never undoes the project behind it.
    fn step_history(&mut self, undo: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !self.editing {
            cx.propagate();
            return;
        }
        if self.source {
            return;
        }
        let step = if undo {
            self.undo_steps.pop()
        } else {
            self.redo_steps.pop()
        };
        let Some((blocks, active)) = step else {
            return;
        };
        if let Some((input, _)) = &self.input
            && let Some(slot) = self.blocks.get_mut(self.active_block)
        {
            *slot = input.read(cx).value().to_string();
        }
        let now = (
            std::mem::replace(&mut self.blocks, blocks),
            self.active_block,
        );
        push_step(
            if undo {
                &mut self.redo_steps
            } else {
                &mut self.undo_steps
            },
            now,
        );
        let caret = self.blocks[active].len();
        self.show_block(active, caret, window, cx);
    }

    /// Appends a new empty block at the end of the document and focuses it.
    fn append_block(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.editing || self.source {
            return;
        }
        self.store_active(cx);
        push_step(&mut self.undo_steps, self.entered.clone());
        self.blocks.push(String::new());
        self.show_block(self.blocks.len() - 1, 0, window, cx);
    }

    /// Splits the active block at `before_text` / `after_text` and focuses the
    /// newly inserted block right below it.
    fn split_active_block(
        &mut self,
        before_text: String,
        after_text: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.editing || self.source || self.blocks.is_empty() {
            return;
        }
        self.store_active(cx);
        push_step(&mut self.undo_steps, self.entered.clone());
        self.blocks[self.active_block] = before_text;
        let next = self.active_block + 1;
        self.blocks.insert(next, after_text);
        self.show_block(next, 0, window, cx);
    }

    /// Merges the active block back into the end of the previous block.
    fn merge_with_previous_block(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.editing || self.source || self.active_block == 0 {
            return;
        }
        self.store_active(cx);
        push_step(&mut self.undo_steps, self.entered.clone());
        let current = self.blocks.remove(self.active_block);
        let prev = self.active_block - 1;
        let slot = &mut self.blocks[prev];
        if !slot.is_empty() && !current.is_empty() {
            slot.push('\n');
        }
        let caret = slot.len();
        slot.push_str(&current);
        self.show_block(prev, caret, window, cx);
    }

    /// Formats the active Markdown draft using Weavon's AST-verified formatter (D45).
    pub fn format_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(draft) = self.draft(cx) else {
            return;
        };
        let Some(input) = self.input.as_ref().map(|(i, _)| i.clone()) else {
            return;
        };
        match format_markdown_text(&draft) {
            Ok(formatted) => {
                self.error = None;
                self.md_lints = lint_markdown_text(&formatted);
                if self.source || self.blocks.is_empty() {
                    let end = formatted.len();
                    input.update(cx, |s, cx| {
                        s.replace_all(formatted, window, cx);
                        s.set_selected_range(end..end, cx);
                        s.focus(window, cx);
                    });
                } else {
                    self.store_active(cx);
                    self.blocks = split_markdown_blocks(&formatted);
                    self.note_change();
                    let active = self.active_block.min(self.blocks.len() - 1);
                    self.show_block(active, self.blocks[active].len(), window, cx);
                }
                cx.notify();
            }
            Err(err) => {
                self.error = Some(SharedString::from(err.text_in(&self.catalog)));
                cx.notify();
            }
        }
    }

    /// Current Weavon Markdown lint findings for the active draft.
    #[must_use]
    pub fn markdown_lints(&self) -> &[MarkdownDiagnostic] {
        &self.md_lints
    }

    /// Goes to the place of lint finding `ix` and selects it.
    pub fn show_lint(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        // Read again: a block mode draft can be spaced differently from the
        // text the findings came from.
        let Some(mut range) = self
            .draft(cx)
            .and_then(|draft| lint_markdown_text(&draft).get(ix)?.range.clone())
        else {
            return;
        };
        if !self.source {
            let between = join_markdown_blocks(&[String::new(), String::new()]).len();
            let mut target = 0;
            self.store_active(cx);
            while let Some(len) = self.blocks.get(target).map(String::len)
                && range.start > len
                && target + 1 < self.blocks.len()
            {
                range = range.start.saturating_sub(len + between)
                    ..range.end.saturating_sub(len + between);
                target += 1;
            }
            self.focus_block(target, true, window, cx);
            range.end = range
                .end
                .min(self.blocks.get(target).map_or(0, String::len));
        }
        if let Some((input, _)) = &self.input {
            input.update(cx, |s, cx| {
                s.set_selected_range(range, cx);
                s.focus(window, cx);
            });
        }
        cx.notify();
    }

    /// Replaces the draft value, as typing does. In block mode, places `text`
    /// into a single active block so byte offsets in `select` match directly.
    pub fn set_draft(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((input, _)) = &self.input {
            let input = input.clone();
            self.invalidate_spelling();
            if !self.source {
                self.blocks = vec![text.to_owned()];
                self.active_block = 0;
            }
            let end = text.len();
            let text = SharedString::from(text.to_owned());
            input.update(cx, |s, cx| {
                s.set_value(text, window, cx);
                s.set_selected_range(end..end, cx);
            });
            self.refresh_popups(cx);
            cx.notify();
        }
    }

    /// Selects a byte range of the active text box.
    pub fn select(&mut self, range: Range<usize>, cx: &mut Context<Self>) {
        if let Some((input, _)) = &self.input {
            input.update(cx, |s, cx| s.set_selected_range(range, cx));
        }
    }

    /// Applies a toolbar button to the active block/draft as one undo step.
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
        // Blocks are joined with one blank line, so a text with other spacing
        // comes back different although nobody changed it.
        let untouched = draft == self.text
            || (!self.blocks.is_empty()
                && draft == join_markdown_blocks(&split_markdown_blocks(&self.text)));
        if !untouched {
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

    /// Drops the text box and block state.
    fn leave(&mut self) {
        self.invalidate_spelling();
        self.editing = false;
        self.source = false;
        self.blocks.clear();
        self.active_block = 0;
        self.entered = BlockStep::default();
        self.undo_steps.clear();
        self.redo_steps.clear();
        self.input = None;
        self.popup = None;
        self.suggestions = None;
        self.md_lints.clear();
        self.error = None;
    }

    /// The plain Markdown switch: on opens raw full-document Markdown, off commits.
    pub fn set_source(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        if on {
            if self.read_only {
                return;
            }
            if self.editing && !self.source {
                self.store_active(cx);
                let full = join_markdown_blocks(&self.blocks);
                let end = full.len();
                self.source = true;
                self.blocks.clear();
                self.active_block = 0;
                self.popup = None;
                self.suggestions = None;
                let input = cx.new(|cx| TextareaState::new(window, cx).auto_grow(4, 20));
                input.update(cx, |s, cx| {
                    s.set_value(SharedString::from(full), window, cx);
                    s.set_selected_range(end..end, cx);
                    s.focus(window, cx);
                });
                let sub = cx.subscribe(&input, Self::on_input);
                self.input = Some((input, sub));
            } else {
                self.source = true;
                self.open_draft_at(true, None, window, cx);
            }
        } else {
            self.source = false;
            if !self.commit(cx) {
                self.source = true;
            }
        }
        cx.notify();
    }

    /// Toggles between Logseq live-block mode and full-document source mode
    /// while staying in edit mode.
    pub fn toggle_mode_in_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.editing {
            return;
        }
        let full = self.draft(cx).unwrap_or_else(|| self.text.clone());
        self.popup = None;
        self.suggestions = None;
        if self.source {
            self.source = false;
            self.blocks = split_markdown_blocks(&full);
            self.active_block = 0;
            self.note_change();
            let text = self.blocks[0].clone();
            let end = text.len();
            let input = cx.new(|cx| TextareaState::new(window, cx).auto_grow(1, 20));
            input.update(cx, |s, cx| {
                s.set_value(SharedString::from(text), window, cx);
                s.set_selected_range(end..end, cx);
                s.focus(window, cx);
            });
            let sub = cx.subscribe(&input, Self::on_input);
            self.input = Some((input, sub));
        } else {
            self.set_source(true, window, cx);
        }
        cx.notify();
    }

    fn on_key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.editing {
            return;
        }
        let m = ev.keystroke.modifiers;
        let key = ev.keystroke.key.as_str();

        // 1. Mention popup keys (the arrows are in `on_vertical`).
        if let Some(p) = &self.popup {
            match key {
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

        // 2. `#` header / `/` slash-command suggestion popup keys.
        if let Some(p) = &self.suggestions {
            match key {
                "enter" | "tab" => {
                    let at = p.at;
                    self.pick_suggestion(at, window, cx);
                }
                "escape" => self.suggestions = None,
                _ => return,
            }
            cx.notify();
            cx.stop_propagation();
            return;
        }

        // 3. Escape commits (or cancels if validation error is shown).
        if key == "escape" {
            if self.error.is_some() {
                self.cancel(cx);
            } else {
                self.commit(cx);
            }
            cx.stop_propagation();
            return;
        }

        // 4. Primary shortcuts (Cmd/Ctrl + B/I/K/E/Shift+L/Shift+P/Shift+F/Enter).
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

        // 5. Backspace at the start of a block joins it to the one above.
        if key == "backspace"
            && !self.source
            && !m.modified()
            && self.active_block > 0
            && let Some((input, _)) = &self.input
            && input.read(cx).selected_range() == (0..0)
        {
            self.merge_with_previous_block(window, cx);
            cx.stop_propagation();
            return;
        }

        // 6. Tab / Shift-Tab list indentation.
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

    /// The text box binds Up and Down to its own actions, like Enter below:
    /// they move the marker of an open list, or glide to the next block from
    /// the first or last row of this one.
    fn on_vertical(&mut self, down: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !self.editing {
            return;
        }
        let list = match (&mut self.popup, &mut self.suggestions) {
            (Some(p), _) => Some((&mut p.at, p.items.len())),
            (_, Some(p)) => Some((&mut p.at, p.items.len())),
            _ => None,
        };
        if let Some((at, len)) = list {
            *at = if down {
                (*at + 1).min(len.saturating_sub(1))
            } else {
                at.saturating_sub(1)
            };
            cx.notify();
            cx.stop_propagation();
            return;
        }
        if self.source {
            return;
        }
        let Some((input, _)) = &self.input else {
            return;
        };
        let at_edge = {
            let s = input.read(cx);
            let row = |offset| s.display_map().offset_to_display_row(offset, false);
            let edge = if down { row(s.value().len()) } else { 0 };
            s.selected_range().is_empty() && row(s.cursor()) == edge
        };
        let target = if down {
            Some(self.active_block + 1).filter(|n| *n < self.blocks.len())
        } else {
            self.active_block.checked_sub(1)
        };
        if at_edge && let Some(target) = target {
            self.focus_block(target, down, window, cx);
            cx.stop_propagation();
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
        if let Some(p) = &self.popup {
            let at = p.at;
            self.pick_mention(at, window, cx);
            cx.stop_propagation();
            return;
        }
        if let Some(p) = &self.suggestions {
            let at = p.at;
            self.pick_suggestion(at, window, cx);
            cx.stop_propagation();
            return;
        }
        if let Some(input) = self.input.as_ref().map(|(i, _)| i.clone()) {
            let (value, range) = {
                let s = input.read(cx);
                (s.value().to_string(), s.selected_range())
            };
            if range.start == range.end {
                if let Some(change) = smart_enter_change(&value, range.start) {
                    input.update(cx, |s, cx| {
                        s.set_selected_range(change.range, cx);
                        s.replace(change.text, window, cx);
                        s.set_selected_range(change.select, cx);
                    });
                    cx.stop_propagation();
                    return;
                }
                // Logseq-style block split: Enter at the end of a heading block
                // or on an empty trailing line (outside a code fence) glides into
                // a fresh block right below so the heading renders formatted above.
                if !self.source {
                    let cursor = range.start.min(value.len());
                    let kind = block_kind(&value);
                    let is_single_heading = matches!(
                        kind,
                        MarkdownBlockKind::Heading1
                            | MarkdownBlockKind::Heading2
                            | MarkdownBlockKind::Heading3
                            | MarkdownBlockKind::Heading4
                    ) && !value.contains('\n')
                        && !value.trim_start_matches('#').trim().is_empty();
                    let is_double_enter =
                        kind != MarkdownBlockKind::CodeFence && value[..cursor].ends_with('\n');
                    if is_single_heading && cursor == value.len() {
                        self.split_active_block(value, String::new(), window, cx);
                        cx.stop_propagation();
                        return;
                    }
                    if is_double_enter {
                        let before = value[..cursor].trim_end_matches('\n').to_owned();
                        let after = value[cursor..].trim_start_matches('\n').to_owned();
                        self.split_active_block(before, after, window, cx);
                        cx.stop_propagation();
                    }
                }
            }
        }
    }

    fn render_markdown_block(
        &self,
        elem_id: SharedString,
        markdown: String,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let weak = cx.entity().downgrade();
        TextView::markdown(elem_id, SharedString::from(markdown))
            .on_link_click(move |href, _, _, cx| {
                if let Some(sel) = parse_mention(href) {
                    weak.update(cx, |_, cx| cx.emit(MarkdownEditorEvent::Open(sel)))
                        .ok();
                } else if href.starts_with("http://") || href.starts_with("https://") {
                    cx.open_url(href);
                }
            })
            .into_any_element()
    }

    fn render_view(&self, t: &Tokens, cx: &mut Context<Self>) -> gpui::AnyElement {
        let id = &self.id;
        if self.text.trim().is_empty() {
            let block = div()
                .id(SharedString::from(format!("md-view-{id}")))
                .w_full()
                .min_h_6()
                .px_2()
                .py_1()
                .rounded_md()
                .when(!self.read_only, |d| {
                    d.cursor_text().hover(|h| h.bg(color(&t.surface)))
                })
                .pressable()
                .on_click(cx.listener(|s, _: &ClickEvent, window, cx| {
                    s.begin_edit(window, cx);
                }));
            if self.read_only {
                return block.into_any_element();
            }
            return block
                .text_color(color(&t.ink_muted))
                .child(said(self.catalog.tr("md-empty")))
                .into_any_element();
        }

        let blocks = split_markdown_blocks(&self.display);
        let mut stack = div()
            .id(SharedString::from(format!("md-view-{id}")))
            .flex()
            .flex_col()
            .gap_1()
            .w_full();
        for (idx, block_md) in blocks.into_iter().enumerate() {
            let rendered = self.render_markdown_block(
                SharedString::from(format!("md-text-{id}-{idx}")),
                block_md,
                cx,
            );
            let row = div()
                .id(SharedString::from(format!("md-view-block-{id}-{idx}")))
                .flex()
                .items_start()
                .gap_2()
                .w_full()
                .px_1p5()
                .py_0p5()
                .rounded_md()
                .when(!self.read_only, |d| {
                    d.cursor_text()
                        .hover(|h| h.bg(color(&t.surface)))
                        .pressable()
                        .on_click(cx.listener(move |s, _: &ClickEvent, window, cx| {
                            s.begin_edit_at_block(idx, window, cx);
                        }))
                })
                .child(
                    div()
                        .w(px(10.))
                        .pt(px(6.))
                        .flex()
                        .justify_center()
                        .flex_shrink_0()
                        .child(div().w(px(4.)).h(px(4.)).rounded_full().bg(color(&t.line))),
                )
                .child(div().flex_1().min_w_0().child(rendered));
            stack = stack.child(row);
        }
        stack.into_any_element()
    }

    fn render_suggestion_card(
        &self,
        t: &Tokens,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let id = &self.id;
        if let Some(p) = &self.popup {
            let rows = p.items.iter().enumerate().map(|(n, m)| {
                div()
                    .id(SharedString::from(format!("md-mention-{id}-{n}")))
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .py_1()
                    .rounded_sm()
                    .cursor_pointer()
                    .when(n == p.at, |d| d.bg(color(&t.accent_wash)))
                    .hover(|h| h.bg(color(&t.accent_wash)))
                    .child(lucide_icon("at-sign"))
                    .child(div().flex_1().text_sm().child(said(m.label.clone())))
                    .pressable()
                    .on_click(cx.listener(move |s, _, window, cx| s.pick_mention(n, window, cx)))
            });
            return Some(
                super::widgets::fade_in(
                    "md-popup-in",
                    div()
                        .flex()
                        .flex_col()
                        .gap_0p5()
                        .mt_1()
                        .p_1()
                        .rounded_lg()
                        .border_1()
                        .border_color(color(&t.line))
                        .bg(color(&t.raised))
                        .shadow_md()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .px_2()
                                .py_0p5()
                                .text_xs()
                                .text_color(color(&t.ink_muted))
                                .child(said(self.catalog.tr("md-mentions")))
                                .child("↑↓ · Enter/Tab · Esc"),
                        )
                        .children(rows),
                )
                .into_any_element(),
            );
        }

        if let Some(p) = &self.suggestions {
            let heading = self.catalog.tr(match p.trigger {
                SuggestionTrigger::Heading => "md-header-suggestions",
                SuggestionTrigger::Slash => "md-insert-block",
            });
            let rows = p.items.iter().enumerate().map(|(n, item)| {
                div()
                    .id(SharedString::from(format!("md-suggest-{id}-{n}")))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .px_2()
                    .py_1()
                    .rounded_sm()
                    .cursor_pointer()
                    .when(n == p.at, |d| d.bg(color(&t.accent_wash)))
                    .hover(|h| h.bg(color(&t.accent_wash)))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .min_w_0()
                            .child(lucide_icon(item.icon))
                            .child(
                                div()
                                    .text_sm()
                                    .font_medium()
                                    .text_color(color(&t.ink))
                                    .child(said(item.label.clone())),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(color(&t.ink_muted))
                            .child(said(item.detail.clone())),
                    )
                    .pressable()
                    .on_click(cx.listener(move |s, _, window, cx| s.pick_suggestion(n, window, cx)))
            });
            return Some(
                super::widgets::fade_in(
                    "md-popup-in",
                    div()
                        .flex()
                        .flex_col()
                        .gap_0p5()
                        .mt_1()
                        .p_1()
                        .rounded_lg()
                        .border_1()
                        .border_color(color(&t.line))
                        .bg(color(&t.raised))
                        .shadow_md()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .px_2()
                                .py_0p5()
                                .text_xs()
                                .text_color(color(&t.ink_muted))
                                .child(said(heading))
                                .child("↑↓ · Enter/Tab · Esc"),
                        )
                        .children(rows),
                )
                .into_any_element(),
            );
        }

        None
    }

    fn render_edit(&self, t: &Tokens, cx: &mut Context<Self>) -> gpui::AnyElement {
        let id = &self.id;
        let mut left_tools = div().flex().flex_wrap().items_center().gap_0p5();
        for (n, tool) in Tool::ALL.into_iter().enumerate() {
            left_tools = left_tools.child(
                Button::new(SharedString::from(format!("md-tool-{id}-{n}")))
                    .ghost()
                    .xsmall()
                    .icon(lucide_icon(tool.icon_name()))
                    .tooltip(tool.tooltip(&self.catalog))
                    .on_click(cx.listener(move |s, _, window, cx| s.apply_tool(tool, window, cx))),
            );
        }
        let format_btn = Button::new(SharedString::from(format!("md-format-{id}")))
            .ghost()
            .xsmall()
            .icon(lucide_icon("sparkles"))
            .tooltip(format!(
                "{} (Ctrl/Cmd+Shift+F)",
                self.catalog.tr("md-format")
            ))
            .on_click(cx.listener(|s, _, window, cx| s.format_draft(window, cx)));
        let mode_btn = Button::new(SharedString::from(format!("md-mode-{id}")))
            .ghost()
            .xsmall()
            .icon(lucide_icon(if self.source { "pilcrow" } else { "code" }))
            .label(self.catalog.tr(if self.source {
                "md-mode-blocks"
            } else {
                "md-mode-source"
            }))
            .tooltip(self.catalog.tr("md-mode-tip"))
            .on_click(cx.listener(|s, _, window, cx| s.toggle_mode_in_edit(window, cx)));
        left_tools = left_tools.child(format_btn).child(mode_btn);
        if self.source {
            let preview_btn = Button::new(SharedString::from(format!("md-preview-{id}")))
                .ghost()
                .xsmall()
                .icon(lucide_icon("eye"))
                .tooltip(format!(
                    "{} (Ctrl/Cmd+Shift+P)",
                    self.catalog.tr("md-preview-toggle")
                ))
                .when(self.preview, |b| b.primary())
                .on_click(cx.listener(|s, _, _, cx| s.toggle_preview(cx)));
            left_tools = left_tools.child(preview_btn);
        }
        if self.offers_spell_check(cx) {
            left_tools = left_tools.child(
                Button::new(SharedString::from(format!("md-spell-{id}")))
                    .ghost()
                    .xsmall()
                    .label(self.catalog.tr("md-check-spelling"))
                    .disabled(self.spell_task.is_some())
                    .on_click(cx.listener(|s, _, window, cx| {
                        s.check_spelling_with(system_dictionary, window, cx);
                    })),
            );
        }

        let right_actions = div()
            .flex()
            .items_center()
            .gap_1()
            .flex_shrink_0()
            .child(
                Button::new(SharedString::from(format!("md-cancel-{id}")))
                    .ghost()
                    .xsmall()
                    .label(self.catalog.tr("workbench-leave-cancel"))
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.cancel(cx);
                    })),
            )
            .child(
                Button::new(SharedString::from(format!("md-done-{id}")))
                    .primary()
                    .xsmall()
                    .label(self.catalog.tr("md-done"))
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.commit(cx);
                    })),
            );

        let toolbar = div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_1()
            .pb_1()
            .border_b_1()
            .border_color(color(&t.line))
            .child(left_tools)
            .child(right_actions);

        let mut col = div().flex().flex_col().gap_1().w_full().child(toolbar);
        if let Some(message) = self.spelling_message() {
            col = col.child(div().text_sm().child(said(message)));
        }

        if self.source {
            if let Some((input, _)) = &self.input {
                col = col.child(
                    div()
                        .w_full()
                        .font_family(super::widgets::mono_font())
                        .child(Textarea::new(input)),
                );
                if let Some(card) = self.render_suggestion_card(t, cx) {
                    col = col.child(card);
                }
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
                                    .child(said(self.catalog.tr("md-preview"))),
                            )
                            .child(TextView::markdown(
                                SharedString::from(format!("md-live-preview-{id}")),
                                SharedString::from(draft),
                            )),
                    );
                }
            }
        } else {
            let mut block_list = div().flex().flex_col().gap_1().w_full();
            for (idx, block_md) in self.blocks.iter().enumerate() {
                if idx == self.active_block {
                    if let Some((input, _)) = &self.input {
                        let active_val = input.read(cx).value().to_string();
                        let kind = block_kind(&active_val);
                        let styled_input = div()
                            .flex_1()
                            .min_w_0()
                            .map(|d| match kind {
                                MarkdownBlockKind::Heading1 => d.text_xl().font_bold(),
                                MarkdownBlockKind::Heading2 => d.text_lg().font_semibold(),
                                MarkdownBlockKind::Heading3 => d.text_base().font_semibold(),
                                MarkdownBlockKind::Heading4 => d.text_sm().font_semibold(),
                                MarkdownBlockKind::Quote => {
                                    d.italic().text_color(color(&t.ink_muted))
                                }
                                MarkdownBlockKind::CodeFence => d
                                    .font_family(super::widgets::mono_font())
                                    .text_sm()
                                    .px_2()
                                    .py_1()
                                    .rounded_sm()
                                    .bg(color(&t.surface)),
                                _ => d,
                            })
                            .child(Textarea::new(input).appearance(false).bordered(false));

                        let active_row = div()
                            .flex()
                            .flex_col()
                            .w_full()
                            .child(
                                div()
                                    .flex()
                                    .items_start()
                                    .gap_2()
                                    .w_full()
                                    .pl_1p5()
                                    .pr_2()
                                    .py_1()
                                    .rounded_r_md()
                                    .border_l_2()
                                    .border_color(color(&t.accent))
                                    .bg(color(&t.surface))
                                    .child(
                                        div()
                                            .w(px(10.))
                                            .pt(px(7.))
                                            .flex()
                                            .justify_center()
                                            .flex_shrink_0()
                                            .child(
                                                div()
                                                    .w(px(5.))
                                                    .h(px(5.))
                                                    .rounded_full()
                                                    .bg(color(&t.accent)),
                                            ),
                                    )
                                    .child(styled_input),
                            )
                            .when_some(self.render_suggestion_card(t, cx), |d, card| {
                                d.child(div().pl(px(18.)).child(card))
                            });
                        block_list = block_list.child(active_row);
                    }
                } else {
                    let preview_el = if block_md.trim().is_empty() {
                        div()
                            .text_xs()
                            .text_color(color(&t.ink_muted))
                            .child(said(self.catalog.tr("md-empty-block")))
                            .into_any_element()
                    } else {
                        self.render_markdown_block(
                            SharedString::from(format!("md-edit-block-{id}-{idx}")),
                            block_md.clone(),
                            cx,
                        )
                    };
                    let inactive_row = div()
                        .id(SharedString::from(format!("md-edit-row-{id}-{idx}")))
                        .flex()
                        .items_start()
                        .gap_2()
                        .w_full()
                        .px_1p5()
                        .py_0p5()
                        .rounded_md()
                        .cursor_text()
                        .hover(|h| h.bg(color(&t.surface)))
                        .pressable()
                        .on_click(cx.listener(move |s, _: &ClickEvent, window, cx| {
                            s.focus_block(idx, false, window, cx);
                        }))
                        .child(
                            div()
                                .w(px(10.))
                                .pt(px(6.))
                                .flex()
                                .justify_center()
                                .flex_shrink_0()
                                .child(div().w(px(4.)).h(px(4.)).rounded_full().bg(color(&t.line))),
                        )
                        .child(div().flex_1().min_w_0().child(preview_el));
                    block_list = block_list.child(inactive_row);
                }
            }

            let add_block = div()
                .id(SharedString::from(format!("md-add-block-{id}")))
                .flex()
                .items_center()
                .gap_1p5()
                .px_2()
                .py_0p5()
                .rounded_md()
                .cursor_pointer()
                .text_xs()
                .text_color(color(&t.ink_muted))
                .hover(|h| h.bg(color(&t.surface)).text_color(color(&t.ink)))
                .pressable()
                .on_click(cx.listener(|s, _: &ClickEvent, window, cx| {
                    s.append_block(window, cx);
                }))
                .child(said(self.catalog.tr("md-add-block")));

            col = col.child(block_list).child(add_block);
        }

        if !self.md_lints.is_empty() {
            let findings = self.md_lints.iter().take(3).enumerate().map(|(ix, lint)| {
                Button::new(SharedString::from(format!("md-lint-{ix}-{id}")))
                    .ghost()
                    .xsmall()
                    .icon(lucide_icon("triangle-alert"))
                    .text_color(color(&t.warning))
                    .label(lint.text_in(&self.catalog))
                    .tooltip(self.catalog.tr("md-lint-show"))
                    .on_click(cx.listener(move |s, _, window, cx| s.show_lint(ix, window, cx)))
            });
            col = col.child(div().flex().flex_wrap().gap_1().children(findings));
        }

        col.when_some(self.error.clone(), |d, e| {
            d.child(div().text_color(color(&t.error)).child(said(e)))
        })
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
            .capture_action(cx.listener(|s, _: &MoveUp, w, cx| s.on_vertical(false, w, cx)))
            .capture_action(cx.listener(|s, _: &MoveDown, w, cx| s.on_vertical(true, w, cx)))
            .on_action(cx.listener(|s, _: &Undo, w, cx| s.step_history(true, w, cx)))
            .on_action(cx.listener(|s, _: &Redo, w, cx| s.step_history(false, w, cx)))
            .w_full()
            .text_color(color(&t.ink))
            .child(body)
    }
}
