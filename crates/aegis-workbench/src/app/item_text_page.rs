//! The Text page of the Item definition tab (job 195): the Description and
//! Scope texts in Markdown editors, one undo step per commit.

use std::rc::Rc;

use aegis_client::commands::Edit;
use aegis_client::item_text::mention_candidates;
use aegis_model::ElementRef;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AppContext as _, Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, Window, div,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::{Sizable as _, h_flex};

use super::color;
use super::item_tab::ItemTab;
use super::markdown_editor::{MarkdownEditor, MarkdownEditorEvent, MentionSource};
use super::widgets::section_heading;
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

    /// Whether the plain Markdown switch is on.
    #[must_use]
    pub fn source(&self) -> bool {
        self.source
    }

    /// Switches every text to plain Markdown (on) or back (off, storing).
    pub fn set_source(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.source = on;
        for slot in &self.texts {
            slot.editor.update(cx, |e, cx| e.set_source(on, window, cx));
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
                let Some(slot) = self.texts.iter().find(|s| s.editor == editor) else {
                    return;
                };
                let Some(wb) = self.workbench.upgrade() else {
                    return;
                };
                let edit = Edit::SetDescription {
                    target: slot.view.target,
                    text: text.clone(),
                };
                let me = cx.entity_id();
                wb.update(cx, |w, cx| w.apply_edit_skipping(&edit, Some(me), cx));
                self.reload(cx);
            }
            MarkdownEditorEvent::Began => {
                if self.source {
                    return;
                }
                for slot in &self.texts {
                    if slot.editor != editor {
                        slot.editor.update(cx, |e, cx| {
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
        self.set_diagram(view.project_name, view.diagram, cx);
        self.set_integration(view.strip, cx);
        self.set_review(view.review, cx);
        self.set_texts(view.texts, view.read_only, cx);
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
                                    .child(self.catalog.tr("item-project-wide")),
                            )
                        }),
                )
                .child(s.editor.clone())
        });
        div()
            .id("item-text-page")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p_3()
            .flex()
            .flex_col()
            .gap_4()
            .child(header)
            .children(sections)
    }
}
