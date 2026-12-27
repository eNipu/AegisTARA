//! External references editor inside the Traceability tab (TRC-01).

use std::rc::Rc;

use aegis_client::commands::Edit;
use aegis_client::i18n::Catalog;
use aegis_client::traceability::trace_target_label;
use aegis_model::{
    ElementRef, ExternalRef, ExternalSystem, MAX_EXTERNAL_KEY_CHARS, MAX_EXTERNAL_REFS,
    MAX_EXTERNAL_TITLE_CHARS, MAX_EXTERNAL_URL_BYTES,
};
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, SharedString, StatefulInteractiveElement as _, Styled as _,
    Subscription, WeakEntity, Window, div, px,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::{ActiveTheme as _, Disableable as _, Sizable as _, h_flex, v_flex};

use super::color;
use super::trace_targets::find_targets;
use super::widgets::{Pressable as _, said, styled_chip};
use super::workbench::Workbench;
use crate::theme::{Tokens, dark, light};

struct RowDraft {
    editing: Option<(usize, ExternalRef)>,
    baseline: Vec<ExternalRef>,
    system: ExternalSystem,
    key: Entity<InputState>,
    title: Entity<InputState>,
    url: Entity<InputState>,
    error: Option<String>,
}

/// Interactive editor for one owner's external references inside Traceability.
pub struct ExternalRefsEditor {
    catalog: Rc<Catalog>,
    workbench: WeakEntity<Workbench>,
    search: Entity<InputState>,
    matches: Vec<(ElementRef, String)>,
    selected: Option<ElementRef>,
    selected_label: Option<String>,
    saved_refs: Vec<ExternalRef>,
    read_only: bool,
    draft: Option<RowDraft>,
    _subscriptions: Vec<Subscription>,
}

fn system_label(system: ExternalSystem, words: &Catalog) -> String {
    let name = match system {
        ExternalSystem::Finding => return words.tr("external-finding"),
        ExternalSystem::Jira => "Jira",
        ExternalSystem::Polarion => "Polarion",
        ExternalSystem::Jama => "JAMA",
        ExternalSystem::ReqIf => "ReqIF",
        ExternalSystem::Url => "URL",
        _ => system.key(),
    };
    name.to_owned()
}

fn build_next_refs(
    baseline: &[ExternalRef],
    editing: Option<&(usize, ExternalRef)>,
    system: ExternalSystem,
    key: String,
    title: String,
    url: String,
) -> Option<Vec<ExternalRef>> {
    let ok_text =
        |s: &str, max: usize| !s.chars().any(char::is_control) && s.chars().count() <= max;
    let url_ok = url.is_empty()
        || (url.len() <= MAX_EXTERNAL_URL_BYTES
            && url.bytes().all(|b| b.is_ascii_graphic())
            && ["https://", "http://"]
                .iter()
                .any(|s| url.len() > s.len() && url.starts_with(s)));
    if key.is_empty()
        || !ok_text(&key, MAX_EXTERNAL_KEY_CHARS)
        || !ok_text(&title, MAX_EXTERNAL_TITLE_CHARS)
        || !url_ok
    {
        return None;
    }
    let synced_ms = match editing {
        Some((_, o))
            if o.system == system
                && o.key.as_ref() == key
                && o.title.as_ref() == title
                && o.url.as_ref() == url =>
        {
            o.synced_ms
        }
        _ => None,
    };
    let row = ExternalRef {
        system,
        key: key.into(),
        title: title.into(),
        url: url.into(),
        synced_ms,
    };
    let mut next = baseline.to_vec();
    match editing {
        Some((idx, _)) => *next.get_mut(*idx)? = row,
        None if next.len() >= MAX_EXTERNAL_REFS => return None,
        None => next.push(row),
    }
    let dup = next.iter().enumerate().any(|(i, r)| {
        next[..i]
            .iter()
            .any(|o| o.system == r.system && o.key == r.key)
    });
    (!dup).then_some(next)
}

impl ExternalRefsEditor {
    /// Creates the editor child bound to `workbench`.
    pub(super) fn new(
        catalog: Rc<Catalog>,
        workbench: WeakEntity<Workbench>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let ph = SharedString::from(catalog.tr("picker-placeholder"));
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(ph));
        let mut subscriptions = vec![cx.subscribe(&search, |this, _, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                this.refresh(cx);
            }
        })];
        if let Some(wb) = workbench.upgrade() {
            subscriptions.push(cx.observe(&wb, |this: &mut Self, wb, cx| {
                let q = this.search.read(cx).value().to_string();
                this.sync(wb.read(cx), &q);
                cx.notify();
            }));
        }
        let mut editor = Self {
            catalog,
            workbench,
            search,
            matches: Vec::new(),
            selected: None,
            selected_label: None,
            saved_refs: Vec::new(),
            read_only: false,
            draft: None,
            _subscriptions: subscriptions,
        };
        editor.refresh(cx);
        editor
    }

    /// Current owner search matches.
    #[must_use]
    pub fn matches(&self) -> &[(ElementRef, String)] {
        &self.matches
    }

    /// Currently selected owner, if any.
    #[must_use]
    pub fn selected(&self) -> Option<ElementRef> {
        self.selected
    }

    /// Saved external references of the selected owner.
    #[must_use]
    pub fn saved_refs(&self) -> &[ExternalRef] {
        &self.saved_refs
    }

    /// Whether a row draft is currently open.
    #[must_use]
    pub fn has_draft(&self) -> bool {
        self.draft.is_some()
    }

    /// Current inline draft error, if any.
    #[must_use]
    pub fn draft_error(&self) -> Option<&str> {
        self.draft.as_ref().and_then(|d| d.error.as_deref())
    }

    /// Whether editing is disabled by a read-only workspace.
    #[must_use]
    pub fn read_only(&self) -> bool {
        self.read_only
    }

    /// Updates the owner search input and recomputes matches.
    pub fn set_search_query(&mut self, query: &str, window: &mut Window, cx: &mut Context<Self>) {
        let v = query.to_owned();
        self.search.update(cx, |s, cx| s.set_value(v, window, cx));
        self.refresh(cx);
    }

    /// Selects `target`, clearing any active draft if the owner changed.
    pub fn select_owner(&mut self, target: ElementRef, cx: &mut Context<Self>) {
        if self.selected != Some(target) {
            self.selected = Some(target);
            self.draft = None;
        }
        self.refresh(cx);
    }

    /// Opens a draft to add (`None`) or edit row `Some(index)` on the selected owner.
    pub fn start_draft(
        &mut self,
        index: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.read_only {
            return false;
        }
        let (Some(target), Some(wb)) = (self.selected, self.workbench.upgrade()) else {
            return false;
        };
        let (baseline, editing) = {
            let project = wb.read(cx).workspace().project();
            if trace_target_label(project, target, &self.catalog).is_none() {
                return false;
            }
            let refs = project.external_refs(target).to_vec();
            let editing = match index {
                Some(i) => {
                    let Some(original) = refs.get(i).cloned() else {
                        return false;
                    };
                    Some((i, original))
                }
                None => None,
            };
            (refs, editing)
        };
        let (sys, k, t, u) = match &editing {
            Some((_, o)) => (
                o.system,
                o.key.to_string(),
                o.title.to_string(),
                o.url.to_string(),
            ),
            None => (
                ExternalSystem::Jira,
                String::new(),
                String::new(),
                String::new(),
            ),
        };
        let (kph, tph, uph) = (
            SharedString::from(self.catalog.tr("external-key")),
            SharedString::from(self.catalog.tr("document-title")),
            SharedString::from(self.catalog.tr("document-link")),
        );
        self.draft = Some(RowDraft {
            editing,
            baseline,
            system: sys,
            key: cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(kph)
                    .default_value(k)
            }),
            title: cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(tph)
                    .default_value(t)
            }),
            url: cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(uph)
                    .default_value(u)
            }),
            error: None,
        });
        cx.notify();
        true
    }

    /// Updates the open draft's system and text fields.
    pub fn set_draft(
        &mut self,
        system: ExternalSystem,
        key: &str,
        title: &str,
        url: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(d) = &mut self.draft else {
            return;
        };
        d.system = system;
        let (k, t, u) = (key.to_owned(), title.to_owned(), url.to_owned());
        d.key.update(cx, |s, cx| s.set_value(k, window, cx));
        d.title.update(cx, |s, cx| s.set_value(t, window, cx));
        d.url.update(cx, |s, cx| s.set_value(u, window, cx));
        d.error = None;
        cx.notify();
    }

    /// Discards the open draft without mutating the project.
    pub fn cancel_draft(&mut self, cx: &mut Context<Self>) {
        if self.draft.take().is_some() {
            cx.notify();
        }
    }

    /// Validates and commits the open draft through [`Workbench::apply_edit`].
    pub fn apply_draft(&mut self, cx: &mut Context<Self>) -> bool {
        let (Some(target), Some(d), Some(wb)) =
            (self.selected, self.draft.as_ref(), self.workbench.upgrade())
        else {
            return false;
        };
        let key = d.key.read(cx).value().trim().to_owned();
        let title = d.title.read(cx).value().trim().to_owned();
        let url = d.url.read(cx).value().trim().to_owned();
        let next = {
            let project = wb.read(cx).workspace().project();
            if trace_target_label(project, target, &self.catalog).is_none()
                || project.external_refs(target) != d.baseline.as_slice()
            {
                None
            } else {
                build_next_refs(&d.baseline, d.editing.as_ref(), d.system, key, title, url)
            }
        };
        let ok = next.is_some_and(|refs| {
            wb.update(cx, |w, cx| {
                w.apply_edit(&Edit::SetExternalRefs { target, refs }, cx)
            })
        });
        if ok {
            self.draft = None;
            self.refresh(cx);
        } else if let Some(d) = &mut self.draft {
            d.error = Some(self.catalog.tr("external-ref-error"));
            cx.notify();
        }
        ok
    }

    /// Removes saved row `index` on the selected owner through [`Workbench::apply_edit`].
    pub fn remove_ref(&mut self, index: usize, cx: &mut Context<Self>) -> bool {
        let (Some(target), Some(wb)) = (self.selected, self.workbench.upgrade()) else {
            return false;
        };
        let refs = {
            let project = wb.read(cx).workspace().project();
            if trace_target_label(project, target, &self.catalog).is_none() {
                return false;
            }
            let mut next = project.external_refs(target).to_vec();
            if index >= next.len() {
                return false;
            }
            next.remove(index);
            next
        };
        let ok = wb.update(cx, |w, cx| {
            w.apply_edit(&Edit::SetExternalRefs { target, refs }, cx)
        });
        if ok {
            self.draft = None;
            self.refresh(cx);
        }
        ok
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        if let Some(wb) = self.workbench.upgrade() {
            let q = self.search.read(cx).value().to_string();
            self.sync(wb.read(cx), &q);
            cx.notify();
        }
    }

    fn sync(&mut self, wb: &Workbench, query: &str) {
        self.read_only = wb.read_only().is_some();
        let project = wb.workspace().project();
        self.matches = find_targets(project, &self.catalog, query, None);
        if let Some(target) = self.selected
            && let Some(label) = trace_target_label(project, target, &self.catalog)
        {
            self.selected_label = Some(label);
            self.saved_refs = project.external_refs(target).to_vec();
        } else {
            self.selected = None;
            self.selected_label = None;
            self.saved_refs.clear();
            self.draft = None;
        }
    }

    fn render_draft(&self, d: &RowDraft, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let systems: Vec<_> = ExternalSystem::ALL
            .iter()
            .enumerate()
            .map(|(i, &sys)| {
                let (bg, bd) = if d.system == sys {
                    (color(&t.accent_wash), color(&t.accent))
                } else {
                    (color(&t.surface), color(&t.line))
                };
                styled_chip(bg, bd)
                    .id(("external-ref-system", i))
                    .cursor_pointer()
                    .child(said(system_label(sys, &self.catalog)))
                    .pressable()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(dr) = &mut this.draft {
                            dr.system = sys;
                            dr.error = None;
                            cx.notify();
                        }
                    }))
            })
            .collect();
        v_flex()
            .id("external-refs-draft")
            .gap_2()
            .p_2()
            .border_1()
            .border_color(color(&t.line_strong))
            .bg(color(&t.surface))
            .child(h_flex().flex_wrap().gap_1().children(systems))
            .child(
                h_flex()
                    .gap_2()
                    .child(Input::new(&d.key).small())
                    .child(Input::new(&d.title).small())
                    .child(Input::new(&d.url).small()),
            )
            .when_some(d.error.clone(), |el, msg| {
                el.child(div().text_xs().text_color(color(&t.error)).child(said(msg)))
            })
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        Button::new("external-refs-apply")
                            .primary()
                            .xsmall()
                            .label(self.catalog.tr("grid-apply"))
                            .disabled(self.read_only)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.apply_draft(cx);
                            })),
                    )
                    .child(
                        Button::new("external-refs-cancel")
                            .ghost()
                            .xsmall()
                            .label(self.catalog.tr("workbench-leave-cancel"))
                            .on_click(cx.listener(|this, _, _, cx| this.cancel_draft(cx))),
                    ),
            )
            .into_any_element()
    }
}

impl Render for ExternalRefsEditor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = if cx.theme().is_dark() {
            dark()
        } else {
            light()
        };
        let matches: Vec<_> = self
            .matches
            .iter()
            .enumerate()
            .map(|(i, &(target, ref label))| {
                div()
                    .id(("external-refs-match", i))
                    .px_2()
                    .py_1()
                    .text_xs()
                    .cursor_pointer()
                    .when(self.selected == Some(target), |d| {
                        d.bg(color(&t.accent_wash))
                    })
                    .child(said(label.clone()))
                    .pressable()
                    .on_click(cx.listener(move |this, _, _, cx| this.select_owner(target, cx)))
            })
            .collect();
        let rows: Vec<_> = self
            .saved_refs
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let sync = match r.synced_ms {
                    Some(ms) => self
                        .catalog
                        .tr_with("external-ref-synced", &[("ms", &ms.to_string())]),
                    None => self.catalog.tr("external-ref-manual"),
                };
                h_flex()
                    .id(("external-ref-row", i))
                    .gap_2()
                    .px_2()
                    .py_1()
                    .text_xs()
                    .child(said(system_label(r.system, &self.catalog)))
                    .child(said(r.key.to_string()))
                    .child(said(r.title.to_string()))
                    .child(said(r.url.to_string()))
                    .child(div().text_color(color(&t.ink_muted)).child(said(sync)))
                    .child(
                        Button::new(("external-ref-edit", i))
                            .ghost()
                            .xsmall()
                            .label(self.catalog.tr("app-settings-keymap-edit"))
                            .disabled(self.read_only)
                            .on_click(cx.listener(move |this, _, w, cx| {
                                this.start_draft(Some(i), w, cx);
                            })),
                    )
                    .child(
                        Button::new(("external-ref-remove", i))
                            .ghost()
                            .xsmall()
                            .label(self.catalog.tr("server-delete"))
                            .disabled(self.read_only)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.remove_ref(i, cx);
                            })),
                    )
            })
            .collect();
        let draft_el = self.draft.as_ref().map(|d| self.render_draft(d, &t, cx));
        let heading = self
            .selected_label
            .clone()
            .unwrap_or_else(|| self.catalog.tr("external-ref-select"));
        let empty = |k: &str| {
            div()
                .p_2()
                .text_xs()
                .text_color(color(&t.ink_muted))
                .child(said(self.catalog.tr(k)))
        };

        h_flex()
            .id("external-refs-editor")
            .items_stretch()
            .flex_1()
            .min_h_0()
            .gap_3()
            .p_3()
            .child(
                v_flex()
                    .w(px(260.0))
                    .min_h_0()
                    .gap_2()
                    .child(Input::new(&self.search).small())
                    .child(
                        div()
                            .id("external-refs-matches")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .when(self.matches.is_empty(), |d| d.child(empty("picker-empty")))
                            .children(matches),
                    ),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .gap_2()
                    .child(
                        h_flex()
                            .id("external-refs-selected")
                            .justify_between()
                            .child(div().text_sm().child(said(heading)))
                            .child(
                                Button::new("external-refs-add")
                                    .primary()
                                    .xsmall()
                                    .label(self.catalog.tr("external-ref-add"))
                                    .disabled(
                                        self.read_only
                                            || self.selected.is_none()
                                            || self.saved_refs.len() >= MAX_EXTERNAL_REFS,
                                    )
                                    .on_click(cx.listener(|this, _, w, cx| {
                                        this.start_draft(None, w, cx);
                                    })),
                            ),
                    )
                    .children(draft_el)
                    .child(
                        div()
                            .id("external-refs-list")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .when(self.selected.is_some() && self.saved_refs.is_empty(), |d| {
                                d.child(empty("external-ref-empty"))
                            })
                            .children(rows),
                    ),
            )
    }
}
