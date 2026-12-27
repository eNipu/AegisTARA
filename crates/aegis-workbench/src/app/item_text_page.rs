//! The Text page of the Item definition tab (job 195): the Description and
//! Scope texts in Markdown editors, one undo step per commit.

use std::rc::Rc;

use aegis_client::commands::Edit;
use aegis_client::explorer::Owner;
use aegis_client::item_text::mention_candidates;
use aegis_model::{AssumptionId, ElementId, ElementRef};
use gpui::prelude::FluentBuilder as _;
use gpui::{
    App, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _, Subscription,
    Window, div,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::{Disableable as _, Sizable as _, h_flex};

use super::color;
use super::item_tab::ItemTab;
use super::markdown_editor::{MarkdownEditor, MarkdownEditorEvent, MentionSource};
use super::widgets::{Pressable as _, said, section_heading};
use super::workbench::ItemView;
use crate::theme::Tokens;

/// One text of the Text page, read from the workbench.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextSectionView {
    /// What the text belongs to.
    pub target: ElementRef,
    /// Section heading.
    pub title: SharedString,
    /// Whether the text belongs to the whole project.
    pub project_wide: bool,
    /// The stored Markdown.
    pub text: String,
    /// The Markdown shown, mentions with current labels.
    pub display: String,
}

/// One function or assumption of the Text page, read from the workbench.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntryView {
    /// What the entry's description belongs to.
    pub target: ElementRef,
    /// `"<visual id> <name>"`.
    pub label: SharedString,
    /// The name alone.
    pub name: String,
    /// The stored Markdown description.
    pub text: String,
    /// The Markdown shown, mentions with current labels.
    pub display: String,
}

/// One function or assumption and its editor.
pub(super) struct EntrySlot {
    view: EntryView,
    editor: Entity<MarkdownEditor>,
    _sub: Subscription,
}

/// The rename of one entry: its target, input and subscription.
pub(super) type EntryRename = (ElementRef, Entity<InputState>, Subscription);

/// One text and its editor.
pub(super) struct TextSlot {
    view: TextSectionView,
    pub(super) editor: Entity<MarkdownEditor>,
    _sub: Subscription,
}

impl ItemTab {
    /// Shows `views`; an editor already shown for a target is kept, so an
    /// open draft survives a refresh.
    pub fn set_texts(
        &mut self,
        views: Vec<TextSectionView>,
        read_only: bool,
        cx: &mut Context<Self>,
    ) {
        let mut old = std::mem::take(&mut self.texts);
        for (n, view) in views.into_iter().enumerate() {
            let slot = match old.iter().position(|s| s.view.target == view.target) {
                Some(i) => {
                    let mut slot = old.swap_remove(i);
                    slot.view = view;
                    slot
                }
                None => {
                    let (max, catalog) = (view.target.max_chars(), self.catalog.clone());
                    let editor = cx
                        .new(|cx| MarkdownEditor::new(format!("item-text-{n}"), max, catalog, cx));
                    let sub = cx.subscribe(&editor, Self::on_text_event);
                    TextSlot {
                        view,
                        editor,
                        _sub: sub,
                    }
                }
            };
            let (text, display) = (slot.view.text.clone(), slot.view.display.clone());
            let source = self.mention_source();
            slot.editor.update(cx, |e, cx| {
                e.set_text(text, display, cx);
                e.set_read_only(read_only, cx);
                e.set_mention_source(source);
            });
            self.texts.push(slot);
        }
        cx.notify();
    }

    /// The editors on the Text page, with what each text belongs to.
    #[must_use]
    pub fn text_editors(&self) -> Vec<(ElementRef, Entity<MarkdownEditor>)> {
        self.texts
            .iter()
            .map(|s| (s.view.target, s.editor.clone()))
            .collect()
    }

    /// Shows the functions and assumptions, each with its editor; an editor
    /// already shown for a target is kept.
    pub fn set_entries(
        &mut self,
        functions: Vec<EntryView>,
        assumptions: Vec<EntryView>,
        read_only: bool,
        cx: &mut Context<Self>,
    ) {
        self.read_only = read_only;
        let (old_f, old_a) = (
            std::mem::take(&mut self.functions),
            std::mem::take(&mut self.assumptions),
        );
        self.functions = self.entry_slots(old_f, functions, read_only, cx);
        self.assumptions = self.entry_slots(old_a, assumptions, read_only, cx);
        if let Some((t, ..)) = &self.renaming
            && !self.rename_shown(*t)
        {
            self.renaming = None;
        }
        cx.notify();
    }

    fn entry_slots(
        &mut self,
        mut old: Vec<EntrySlot>,
        views: Vec<EntryView>,
        read_only: bool,
        cx: &mut Context<Self>,
    ) -> Vec<EntrySlot> {
        let mut out = Vec::new();
        for view in views {
            let slot = match old.iter().position(|s| s.view.target == view.target) {
                Some(i) => {
                    let mut slot = old.swap_remove(i);
                    slot.view = view;
                    slot
                }
                None => {
                    let n = self.entry_seq;
                    self.entry_seq += 1;
                    let (max, catalog) = (view.target.max_chars(), self.catalog.clone());
                    let editor = cx
                        .new(|cx| MarkdownEditor::new(format!("item-entry-{n}"), max, catalog, cx));
                    let _sub = cx.subscribe(&editor, Self::on_text_event);
                    EntrySlot { view, editor, _sub }
                }
            };
            let (text, display) = (slot.view.text.clone(), slot.view.display.clone());
            let source = self.mention_source();
            slot.editor.update(cx, |e, cx| {
                e.set_text(text, display, cx);
                e.set_read_only(read_only, cx);
                e.set_mention_source(source);
            });
            out.push(slot);
        }
        out
    }

    /// The editors of the functions, then of the assumptions.
    #[must_use]
    pub fn entry_editors(&self) -> Vec<(ElementRef, Entity<MarkdownEditor>)> {
        self.entries()
            .map(|s| (s.view.target, s.editor.clone()))
            .collect()
    }

    /// The functions on show.
    #[must_use]
    pub fn functions(&self) -> Vec<EntryView> {
        self.functions.iter().map(|s| s.view.clone()).collect()
    }

    /// The assumptions on show.
    #[must_use]
    pub fn assumptions(&self) -> Vec<EntryView> {
        self.assumptions.iter().map(|s| s.view.clone()).collect()
    }

    fn entries(&self) -> impl Iterator<Item = &EntrySlot> {
        self.functions.iter().chain(&self.assumptions)
    }

    fn entry_view(&self, target: ElementRef) -> Option<&EntryView> {
        self.entries().map(|s| &s.view).find(|v| v.target == target)
    }

    /// Whether `target` is still on show: a drawn component box or a listed
    /// function or assumption.
    fn rename_shown(&self, target: ElementRef) -> bool {
        match target {
            ElementRef::Component(id) => self
                .diagram()
                .is_some_and(|d| d.boxes.iter().any(|b| b.id == id)),
            _ => self.entry_view(target).is_some(),
        }
    }

    /// The current name of a drawn component or a listed entry.
    fn current_name(&self, target: ElementRef, cx: &App) -> Option<String> {
        if !self.rename_shown(target) {
            return None;
        }
        let ElementRef::Component(id) = target else {
            return self.entry_view(target).map(|v| v.name.clone());
        };
        let wb = self.workbench.upgrade()?;
        let project = wb.read(cx).workspace().project();
        let c = project.component(project.component_idx(&id)?)?;
        Some(c.name().to_owned())
    }

    /// Every editor of the Text page.
    pub(super) fn all_editors(&self) -> Vec<Entity<MarkdownEditor>> {
        let texts = self.texts.iter().map(|s| s.editor.clone());
        texts
            .chain(self.entries().map(|s| s.editor.clone()))
            .collect()
    }

    pub(super) fn set_editor_preferences(
        &self,
        source_default: bool,
        spell_check: bool,
        cx: &mut Context<Self>,
    ) {
        for editor in self.all_editors() {
            editor.update(cx, |e, cx| {
                e.set_source_default(source_default);
                e.set_spell_check_enabled(spell_check, cx);
            });
        }
    }

    /// Whether a function can be added: a system tab needs a picked component.
    fn can_add_function(&self) -> bool {
        !self.read_only && (!matches!(self.owner, Owner::System(_)) || self.picked().is_some())
    }

    /// Applies `edit` and reads the tab again; `false` when refused.
    pub(super) fn run_entry_edit(&mut self, edit: Edit, cx: &mut Context<Self>) -> bool {
        let Some(wb) = self.workbench.upgrade() else {
            return false;
        };
        let me = cx.entity_id();
        let ok = wb.update(cx, |w, cx| w.apply_edit_skipping(&edit, Some(me), cx));
        if ok {
            self.reload(cx);
        }
        ok
    }

    /// Adds a function linked to the picked component and starts its rename.
    pub fn add_function(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.can_add_function() {
            return false;
        }
        let id = ElementId::new_v7();
        let edit = Edit::AddFunction {
            id,
            name: self.catalog.tr("item-function-new"),
            component: self.picked().map(|b| b.id),
        };
        self.run_entry_edit(edit, cx) && self.begin_rename(ElementRef::Element(id), window, cx)
    }

    /// Adds an assumption and starts its rename.
    pub fn add_assumption(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.read_only {
            return false;
        }
        let id = AssumptionId::new_v7();
        let edit = Edit::AddAssumption {
            id,
            name: self.catalog.tr("item-assumption-new"),
            holds: true,
        };
        self.run_entry_edit(edit, cx) && self.begin_rename(ElementRef::Assumption(id), window, cx)
    }

    /// Opens the rename input on a listed function or assumption, or on a
    /// drawn component.
    pub fn begin_rename(
        &mut self,
        target: ElementRef,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.read_only {
            return false;
        }
        let Some(name) = self.current_name(target, cx) else {
            return false;
        };
        let input = cx.new(|cx| InputState::new(window, cx).default_value(name));
        input.update(cx, |s, cx| {
            s.focus(window, cx);
            s.select_all(window, cx);
        });
        let sub = cx.subscribe_in(&input, window, |this, _, ev: &InputEvent, _, cx| {
            if let InputEvent::PressEnter { .. } = ev {
                this.commit_rename(cx);
            }
        });
        self.renaming = Some((target, input, sub));
        cx.notify();
        true
    }

    /// Replaces the text of the open rename without committing it.
    pub fn set_rename_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((_, input, _)) = &self.renaming {
            let text = text.to_owned();
            input.update(cx, |s, cx| s.set_value(text, window, cx));
        }
    }

    /// Applies the rename; a refused one keeps the input open (`false`).
    pub fn commit_rename(&mut self, cx: &mut Context<Self>) -> bool {
        let Some((target, input, _)) = &self.renaming else {
            return false;
        };
        let target = *target;
        let name = input.read(cx).value().to_string();
        let changed = self.current_name(target, cx).is_some_and(|n| n != name);
        if changed {
            let edit = match target {
                ElementRef::Element(function) => Edit::RenameFunction { function, name },
                ElementRef::Assumption(assumption) => Edit::RenameAssumption { assumption, name },
                ElementRef::Component(component) => Edit::RenameComponent { component, name },
                _ => return false,
            };
            if !self.run_entry_edit(edit, cx) {
                return false;
            }
        }
        self.cancel_rename(cx);
        true
    }

    /// Closes the rename input and drops its text; the tab takes the focus
    /// back on its next draw.
    pub fn cancel_rename(&mut self, cx: &mut Context<Self>) {
        if self.renaming.take().is_some() {
            self.refocus = true;
            cx.notify();
        }
    }

    /// Removes a listed function or assumption with its description.
    pub fn remove_entry(&mut self, target: ElementRef, cx: &mut Context<Self>) -> bool {
        if self.read_only || self.entry_view(target).is_none() {
            return false;
        }
        let edit = match target {
            ElementRef::Element(function) => Edit::RemoveFunction { function },
            ElementRef::Assumption(assumption) => Edit::RemoveAssumption { assumption },
            _ => return false,
        };
        self.run_entry_edit(edit, cx)
    }

    /// Whether the plain Markdown switch is on.
    #[must_use]
    pub fn source(&self) -> bool {
        self.source
    }

    /// Switches every text to plain Markdown (on) or back (off, storing).
    pub fn set_source(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.source = on;
        for editor in self.all_editors() {
            editor.update(cx, |e, cx| e.set_source(on, window, cx));
        }
        cx.notify();
    }

    /// Elements matching an `@` query, from the workbench's project.
    fn mention_source(&self) -> MentionSource {
        let wb = self.workbench.clone();
        Rc::new(move |query, cx| {
            wb.upgrade()
                .map(|w| mention_candidates(w.read(cx).workspace(), query, 8))
                .unwrap_or_default()
        })
    }

    fn on_text_event(
        &mut self,
        editor: Entity<MarkdownEditor>,
        ev: &MarkdownEditorEvent,
        cx: &mut Context<Self>,
    ) {
        match ev {
            MarkdownEditorEvent::Commit(text) => {
                let text_target = self.texts.iter().find(|s| s.editor == editor);
                let target = text_target.map(|s| s.view.target).or_else(|| {
                    let mut all = self.entries();
                    all.find(|s| s.editor == editor).map(|s| s.view.target)
                });
                let Some(target) = target else {
                    return;
                };
                let Some(wb) = self.workbench.upgrade() else {
                    return;
                };
                let edit = Edit::SetDescription {
                    target,
                    text: text.clone(),
                };
                let me = cx.entity_id();
                wb.update(cx, |w, cx| {
                    if w.apply_edit_skipping(&edit, Some(me), cx) {
                        w.autosave_markdown(cx);
                    }
                });
                self.reload(cx);
            }
            MarkdownEditorEvent::Began => {
                if self.source {
                    return;
                }
                for other in self.all_editors() {
                    if other != editor {
                        other.update(cx, |e, cx| {
                            if e.is_editing() {
                                e.commit(cx);
                            }
                        });
                    }
                }
            }
            MarkdownEditorEvent::Open(sel) => {
                let (sel, wb, window) = (*sel, self.workbench.clone(), self.window);
                // The workbench may refresh this tab while it opens the element.
                cx.defer(move |cx| {
                    let _ = window.update(cx, |_, window, cx| {
                        wb.update(cx, |w, cx| w.open_target(sel, window, cx))
                    });
                });
            }
        }
    }

    /// Reads everything this tab shows from the workbench again.
    pub(super) fn reload(&mut self, cx: &mut Context<Self>) {
        let Some(wb) = self.workbench.upgrade() else {
            return;
        };
        let view = wb.read(cx).item_view(self.owner);
        self.apply_view(view, cx);
    }

    /// Shows `view`.
    pub(super) fn apply_view(&mut self, view: ItemView, cx: &mut Context<Self>) {
        self.base_marks = view.base_marks;
        self.set_diagram(view.project_name, view.diagram, cx);
        self.set_integration(view.strip, cx);
        self.set_review(view.review, cx);
        self.set_texts(view.texts, view.read_only, cx);
        self.set_entries(view.functions, view.assumptions, view.read_only, cx);
        self.set_editor_preferences(view.source_default, view.spell_check, cx);
    }

    /// The Text page: the Markdown switch, then each text under its heading.
    pub(super) fn text_page(&self, t: &Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = color(&t.ink_muted);
        let source = Button::new("item-text-source")
            .small()
            .label(self.catalog.tr("md-source"));
        let source = if self.source {
            source.primary()
        } else {
            source.ghost()
        };
        let header =
            h_flex()
                .justify_end()
                .child(source.on_click(cx.listener(|this, _, window, cx| {
                    let on = !this.source;
                    this.set_source(on, window, cx);
                })));
        let sections = self.texts.iter().map(|s| {
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    h_flex()
                        .gap_2()
                        .child(section_heading(s.view.title.clone(), muted))
                        .when(s.view.project_wide, |d| {
                            d.child(
                                div()
                                    .text_xs()
                                    .text_color(muted)
                                    .child(said(self.catalog.tr("item-project-wide"))),
                            )
                        }),
                )
                .child(s.editor.clone())
        });
        let functions =
            self.entry_section("item-section-functions", false, 0, &self.functions, t, cx);
        let assumptions = self.entry_section(
            "item-section-assumptions",
            true,
            self.functions.len(),
            &self.assumptions,
            t,
            cx,
        );
        div()
            .id("item-text-page")
            .capture_key_down(cx.listener(|this, ev: &gpui::KeyDownEvent, _, cx| {
                if this.renaming.is_some() && ev.keystroke.key == "escape" {
                    this.cancel_rename(cx);
                    cx.stop_propagation();
                }
            }))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p_3()
            .flex()
            .flex_col()
            .gap_4()
            .child(header)
            .children(sections)
            .child(functions)
            .child(assumptions)
    }

    /// A Functions or Assumptions section: each entry with its label (click
    /// renames), a remove button and its editor, then the add button.
    fn entry_section(
        &self,
        title: &str,
        project_wide: bool,
        first: usize,
        slots: &[EntrySlot],
        t: &Tokens,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let (ink, muted) = (color(&t.ink), color(&t.ink_muted));
        let rows = slots.iter().enumerate().map(|(i, slot)| {
            let (target, n) = (slot.view.target, first + i);
            let label = match &self.renaming {
                Some((r, input, _)) if *r == target => div()
                    .w_64()
                    .child(Input::new(input).small())
                    .into_any_element(),
                _ => div()
                    .id(SharedString::from(format!("item-entry-label-{n}")))
                    .cursor_pointer()
                    .text_sm()
                    .text_color(ink)
                    .child(said(slot.view.label.clone()))
                    .pressable()
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.begin_rename(target, window, cx);
                    }))
                    .into_any_element(),
            };
            let remove = Button::new(SharedString::from(format!("item-entry-remove-{n}")))
                .ghost()
                .xsmall()
                .label(self.catalog.tr("item-entry-remove"))
                .disabled(self.read_only)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.remove_entry(target, cx);
                }));
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(h_flex().gap_2().child(label).child(remove))
                .child(slot.editor.clone())
        });
        let functions = title == "item-section-functions";
        let (add_id, add_label) = if functions {
            ("item-function-add", "item-function-add")
        } else {
            ("item-assumption-add", "item-assumption-add")
        };
        let enabled = !self.read_only && (!functions || self.can_add_function());
        let add = Button::new(add_id)
            .small()
            .label(self.catalog.tr(add_label))
            .disabled(!enabled)
            .on_click(cx.listener(move |this, _, window, cx| {
                if functions {
                    this.add_function(window, cx);
                } else {
                    this.add_assumption(window, cx);
                }
            }));
        let hint = functions && !self.read_only && !self.can_add_function();
        div()
            .id(SharedString::from(title.to_owned()))
            .flex()
            .flex_col()
            .gap_2()
            .child(
                h_flex()
                    .gap_2()
                    .child(section_heading(self.catalog.tr(title), muted))
                    .when(project_wide, |d| {
                        d.child(
                            div()
                                .text_xs()
                                .text_color(muted)
                                .child(said(self.catalog.tr("item-project-wide"))),
                        )
                    }),
            )
            .children(rows)
            .child(h_flex().gap_2().child(add).when(hint, |d| {
                d.child(
                    div()
                        .id("item-function-pick")
                        .text_xs()
                        .text_color(muted)
                        .child(said(self.catalog.tr("item-function-pick"))),
                )
            }))
    }
}
