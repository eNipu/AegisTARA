//! Inspector discussion for one stable review target.

use std::rc::Rc;

use aegis_client::i18n::Catalog;
use aegis_client::review::{ReviewAction, ReviewChange};
use aegis_client::time::format_ms_lang;
use aegis_model::ReviewTarget;
use gpui::{
    AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render, Styled as _,
    Subscription, WeakEntity, Window, div,
};
use gpui_component::button::Button;
use gpui_component::input::{Input, InputState};
use gpui_component::{Disableable as _, Sizable as _, StyledExt as _, h_flex, v_flex};

use super::workbench::Workbench;

/// Review discussion and draft for the selected element.
pub struct ReviewThreadBody {
    target: ReviewTarget,
    catalog: Rc<Catalog>,
    workbench: WeakEntity<Workbench>,
    _subscription: Option<Subscription>,
    draft: Option<(Option<String>, Entity<InputState>)>,
    pending: Option<(u64, bool)>,
    error: Option<String>,
}

impl ReviewThreadBody {
    pub(super) fn new(
        target: ReviewTarget,
        catalog: Rc<Catalog>,
        workbench: WeakEntity<Workbench>,
        cx: &mut Context<Self>,
    ) -> Self {
        let subscription = workbench.upgrade().map(|wb| {
            cx.observe(&wb, |body: &mut Self, wb, cx| {
                body.sync_result(wb.read(cx));
                cx.notify();
            })
        });
        Self {
            target,
            catalog,
            workbench,
            _subscription: subscription,
            draft: None,
            pending: None,
            error: None,
        }
    }

    /// The stable identity displayed by this discussion.
    pub fn target(&self) -> ReviewTarget {
        self.target
    }

    /// Localized change status shown next to the note's author and time.
    pub fn note_change_label(&self, workbench: &Workbench, entry_id: &str) -> String {
        self.catalog.tr(match workbench.review_change(entry_id) {
            ReviewChange::Changed => "review-changed",
            ReviewChange::Unchanged => "review-unchanged",
            ReviewChange::Unknown => "review-unknown",
        })
    }

    /// Opens a composer for a new thread or a reply.
    pub fn compose(&mut self, thread: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        if self.pending.is_none() && self.draft.is_none() {
            let placeholder = self.catalog.tr("review-draft");
            self.draft = Some((
                thread,
                cx.new(|cx| InputState::new(window, cx).placeholder(placeholder)),
            ));
            cx.notify();
        }
    }

    /// Returns the active composer.
    pub fn draft(&self) -> Option<&Entity<InputState>> {
        self.draft.as_ref().map(|(_, input)| input)
    }

    /// Submits the active draft.
    pub fn submit(&mut self, cx: &mut Context<Self>) {
        let Some((thread, input)) = &self.draft else {
            return;
        };
        let text = input.read(cx).value().trim().to_owned();
        if text.is_empty() {
            return;
        }
        let action = match thread {
            Some(id) => ReviewAction::Reply {
                thread_id: id.clone(),
                text,
            },
            None => ReviewAction::Start {
                target: self.target,
                text,
            },
        };
        self.send(action, true, cx);
    }

    fn send(&mut self, action: ReviewAction, clears_draft: bool, cx: &mut Context<Self>) {
        if self.pending.is_some() {
            return;
        }
        if let Some(wb) = self.workbench.upgrade() {
            self.error = None;
            match wb.update(cx, |w, cx| w.append_review(action, cx)) {
                Ok(id) => {
                    self.pending = Some((id, clears_draft));
                    self.sync_result(wb.read(cx));
                }
                Err(error) => self.error = Some(error),
            }
            cx.notify();
        }
    }

    fn sync_result(&mut self, wb: &Workbench) {
        if let Some((id, clears_draft)) = self.pending {
            match wb.review_write_result(id) {
                Some(Ok(())) => {
                    self.pending = None;
                    if clears_draft {
                        self.draft = None;
                    }
                }
                Some(Err(error)) => {
                    self.pending = None;
                    self.error = Some(error.clone());
                }
                None if !wb.review_waiting(id) => {
                    self.pending = None;
                    self.error = Some(self.catalog.tr("review-uncertain"));
                }
                None => {}
            }
        }
    }
}

impl Render for ReviewThreadBody {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tr = |key| self.catalog.tr(key);
        let mut body = v_flex()
            .gap_2()
            .child(div().font_semibold().child(tr("review-discussion")));
        let Some(wb) = self.workbench.upgrade() else {
            return body;
        };
        let workbench = wb.read(cx);
        let available = workbench.can_add_review() && self.pending.is_none();
        let composing = self.draft.is_some();
        match workbench.review_threads_for(self.target) {
            Ok(threads) => {
                for (i, thread) in threads.enumerate() {
                    let Some(first) = thread.notes.first() else {
                        continue;
                    };
                    let reply = first.thread_id.clone();
                    let thread_id = reply.clone();
                    let (status, verb, action) = if thread.open {
                        (
                            "review-open",
                            "review-resolve",
                            ReviewAction::Resolve { thread_id },
                        )
                    } else {
                        (
                            "review-resolved",
                            "review-reopen",
                            ReviewAction::Reopen { thread_id },
                        )
                    };
                    body = body.child(
                        v_flex()
                            .gap_1()
                            .child(div().font_semibold().child(tr(status)))
                            .children(thread.notes.iter().map(|note| {
                                let status = self.note_change_label(workbench, &note.entry_id);
                                let when = format_ms_lang(note.created_ms, self.catalog.language());
                                v_flex()
                                    .child(
                                        div()
                                            .text_xs()
                                            .child(format!("{} · {when} · {status}", note.author)),
                                    )
                                    .child(div().child(note.text.clone()))
                            }))
                            .child(
                                h_flex()
                                    .gap_1()
                                    .child(
                                        Button::new(("review-reply", i))
                                            .small()
                                            .label(tr("review-reply"))
                                            .disabled(!available || composing)
                                            .on_click(cx.listener(move |body, _, window, cx| {
                                                body.compose(Some(reply.clone()), window, cx);
                                            })),
                                    )
                                    .child(
                                        Button::new(("review-state", i))
                                            .small()
                                            .label(tr(verb))
                                            .disabled(!available)
                                            .on_click(cx.listener(move |body, _, _, cx| {
                                                body.send(action.clone(), false, cx);
                                            })),
                                    ),
                            ),
                    );
                }
            }
            Err(error) => {
                body = body.child(div().child(tr("review-read-error")).child(error.to_owned()));
            }
        }
        if workbench.review_threads().is_err() || self.error.is_some() {
            body = body.child(
                Button::new("review-refresh")
                    .small()
                    .label(tr("review-refresh"))
                    .on_click(cx.listener(|body, _, _, cx| {
                        if let Some(wb) = body.workbench.upgrade() {
                            wb.update(cx, Workbench::refresh_reviews);
                        }
                    })),
            );
        }
        if let Some(input) = self.draft() {
            body = body
                .child(Input::new(input).disabled(self.pending.is_some()))
                .child(
                    h_flex()
                        .gap_1()
                        .child(
                            Button::new("review-submit")
                                .small()
                                .label(tr("review-submit"))
                                .disabled(!available)
                                .on_click(cx.listener(|body, _, _, cx| body.submit(cx))),
                        )
                        .child(
                            Button::new("review-cancel")
                                .small()
                                .label(tr("review-cancel"))
                                .disabled(self.pending.is_some())
                                .on_click(cx.listener(|body, _, _, cx| {
                                    body.draft = None;
                                    cx.notify();
                                })),
                        ),
                );
        } else {
            body = body.child(
                Button::new("review-start")
                    .small()
                    .label(tr("review-start"))
                    .disabled(!available)
                    .on_click(cx.listener(|body, _, window, cx| body.compose(None, window, cx))),
            );
        }
        body.children(self.error.clone().map(|error| div().child(error)))
    }
}
