//! Project-wide open review queue and inline fallback discussion (`REV-02`).

use std::rc::Rc;

use aegis_client::i18n::Catalog;
use aegis_client::pages::selection_visual_id;
use aegis_client::review::selection_for_target;
use aegis_client::table::selection_label;
use aegis_client::traceability::selection_exists;
use aegis_client::view::Selection;
use aegis_model::{ElementKind, ElementRef, Project, ReviewTarget};
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AppContext as _, Context, Entity, FocusHandle, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, SharedString, StatefulInteractiveElement as _, Styled as _,
    Subscription, WeakEntity, Window, div, px,
};
use gpui_component::button::Button;
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::{ActiveTheme as _, Sizable as _, StyledExt as _, h_flex, v_flex};

use super::color;
use super::panels::dock_panel;
use super::review_thread::ReviewThreadBody;
use super::widgets::{
    HoldsKeyboard as _, Pressable as _, breadcrumb_bar, columns, said, section_heading,
};
use super::workbench::Workbench;
use crate::theme::{Tokens, dark, light};

const MAX_PICKER_TARGETS: usize = 200;

/// How many matches of the target search are shown at once.
const SHOWN_TARGETS: usize = 8;

const FALLBACK_KINDS: [ElementKind; 7] = [
    ElementKind::System,
    ElementKind::Function,
    ElementKind::Requirement,
    ElementKind::Verification,
    ElementKind::MisuseCase,
    ElementKind::Term,
    ElementKind::Document,
];

/// One row in the Reviews tab queue or resolved fallback list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewQueueItem {
    /// Stable thread ID (opening note's entry ID).
    pub thread_id: String,
    /// Display label for the target, or the localized unavailable label.
    pub label: String,
    /// Author of the opening note.
    pub author: String,
    /// Opening note text.
    pub text: String,
    /// Live inspector selection when the target can be navigated to directly.
    pub navigate: Option<Selection>,
    /// Parsed stable target, when this build understands it.
    pub target: Option<ReviewTarget>,
}

/// One target offered by the bounded fallback target picker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewTargetChoice {
    /// Stable review target identity (public ID for elements).
    pub target: ReviewTarget,
    /// Human-readable label shown in the picker.
    pub label: String,
}

fn join_label(vid: String, label: String) -> String {
    if vid.is_empty() {
        label
    } else if label.is_empty() {
        vid
    } else {
        format!("{vid} · {label}")
    }
}

fn nonselectable_label(
    project: &Project,
    target: ReviewTarget,
    catalog: &Catalog,
) -> Option<String> {
    let ReviewTarget::Element(elem) = target else {
        return None;
    };
    match elem {
        ElementRef::Project => Some(catalog.tr("review-target-project")),
        ElementRef::ItemDescription => Some(catalog.tr("item-description")),
        ElementRef::ItemScope => Some(catalog.tr("item-scope")),
        ElementRef::Element(id) => project.element(id).map(|e| {
            join_label(
                project.element_visual_id(id).unwrap_or_default(),
                e.name().to_owned(),
            )
        }),
        _ => None,
    }
}

fn build_picker_targets(project: &Project, catalog: &Catalog) -> Vec<ReviewTargetChoice> {
    let mut out = vec![
        ReviewTargetChoice {
            target: ReviewTarget::Element(ElementRef::Project),
            label: catalog.tr("review-target-project"),
        },
        ReviewTargetChoice {
            target: ReviewTarget::Element(ElementRef::ItemDescription),
            label: catalog.tr("item-description"),
        },
        ReviewTargetChoice {
            target: ReviewTarget::Element(ElementRef::ItemScope),
            label: catalog.tr("item-scope"),
        },
    ];
    for kind in FALLBACK_KINDS {
        for (id, elem) in project.elements(kind) {
            if out.len() >= MAX_PICKER_TARGETS {
                return out;
            }
            out.push(ReviewTargetChoice {
                target: ReviewTarget::Element(ElementRef::Element(id)),
                label: join_label(
                    project.element_visual_id(id).unwrap_or_default(),
                    elem.name().to_owned(),
                ),
            });
        }
    }
    out
}

/// Project-wide open review queue with inline fallback discussions.
pub struct ReviewsTab {
    focus_handle: FocusHandle,
    title: SharedString,
    project_name: SharedString,
    catalog: Rc<Catalog>,
    workbench: WeakEntity<Workbench>,
    _subscription: Option<Subscription>,
    open_items: Vec<ReviewQueueItem>,
    resolved_fallback: Vec<ReviewQueueItem>,
    picker_targets: Vec<ReviewTargetChoice>,
    target_search: Option<Entity<InputState>>,
    show_resolved: bool,
    inline: Option<Entity<ReviewThreadBody>>,
    read_error: Option<String>,
    light: Tokens,
    dark: Tokens,
}

dock_panel!(ReviewsTab, "ReviewsTab");

impl ReviewsTab {
    /// Builds the Reviews tab subscribed to `workbench`.
    pub(super) fn new(
        title: SharedString,
        catalog: Rc<Catalog>,
        workbench: WeakEntity<Workbench>,
        wb: &Workbench,
        cx: &mut Context<Self>,
    ) -> Self {
        let subscription = workbench.upgrade().map(|wb| {
            cx.observe(&wb, |tab: &mut Self, wb, cx| {
                tab.sync(wb.read(cx));
                cx.notify();
            })
        });
        let mut tab = Self {
            focus_handle: cx.focus_handle(),
            title,
            project_name: SharedString::default(),
            catalog,
            workbench,
            _subscription: subscription,
            open_items: Vec::new(),
            resolved_fallback: Vec::new(),
            picker_targets: Vec::new(),
            target_search: None,
            show_resolved: false,
            inline: None,
            read_error: None,
            light: light(),
            dark: dark(),
        };
        tab.sync(wb);
        tab
    }

    fn sync(&mut self, wb: &Workbench) {
        let catalog = &self.catalog;
        let (name, picker, open_items, resolved_fallback, read_error) = {
            let project = wb.workspace().project();
            let name = SharedString::from(wb.project_name().to_owned());
            let picker = build_picker_targets(project, catalog);
            match wb.review_threads() {
                Err(err) => (name, picker, Vec::new(), Vec::new(), Some(err.to_owned())),
                Ok(threads) => {
                    let mut open_items = Vec::new();
                    let mut resolved_fallback = Vec::new();
                    for thread in threads {
                        let Some(first) = thread.notes.first() else {
                            continue;
                        };
                        let parsed = first.target.parse::<ReviewTarget>().ok();
                        let (navigate, label) = match parsed {
                            Some(target) => match selection_for_target(target) {
                                Some(sel) if selection_exists(project, sel) => (
                                    Some(sel),
                                    join_label(
                                        selection_visual_id(project, sel),
                                        selection_label(project, sel),
                                    ),
                                ),
                                _ => (
                                    None,
                                    nonselectable_label(project, target, catalog)
                                        .unwrap_or_else(|| catalog.tr("review-gone")),
                                ),
                            },
                            None => (None, catalog.tr("review-gone")),
                        };
                        let item = ReviewQueueItem {
                            thread_id: first.thread_id.clone(),
                            label,
                            author: first.author.clone(),
                            text: first.text.clone(),
                            navigate,
                            target: parsed,
                        };
                        if thread.open {
                            open_items.push(item);
                        } else if item.navigate.is_none() {
                            resolved_fallback.push(item);
                        }
                    }
                    (name, picker, open_items, resolved_fallback, None)
                }
            }
        };
        self.project_name = name;
        self.picker_targets = picker;
        self.open_items = open_items;
        self.resolved_fallback = resolved_fallback;
        self.read_error = read_error;
    }

    /// Requests a fresh reload of the project's review notes.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        if let Some(wb) = self.workbench.upgrade() {
            wb.update(cx, Workbench::refresh_reviews);
        }
    }

    /// Open threads across all project systems in stable record order.
    #[must_use]
    pub fn open_items(&self) -> &[ReviewQueueItem] {
        &self.open_items
    }

    /// Resolved threads for targets without a selectable inspector.
    #[must_use]
    pub fn resolved_fallback(&self) -> &[ReviewQueueItem] {
        &self.resolved_fallback
    }

    /// Bounded project targets without inspector selection.
    #[must_use]
    pub fn picker_targets(&self) -> &[ReviewTargetChoice] {
        &self.picker_targets
    }

    /// Latest review read error, if any.
    #[must_use]
    pub fn read_error(&self) -> Option<&str> {
        self.read_error.as_deref()
    }

    /// Whether the resolved fallback disclosure is open.
    #[must_use]
    pub fn show_resolved(&self) -> bool {
        self.show_resolved
    }

    /// Opens or closes the resolved fallback disclosure.
    pub fn set_show_resolved(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.show_resolved != on {
            self.show_resolved = on;
            cx.notify();
        }
    }

    /// The inline discussion currently open for a missing, unknown or nonselectable target.
    #[must_use]
    pub fn inline_thread(&self) -> Option<&Entity<ReviewThreadBody>> {
        self.inline.as_ref()
    }

    /// Navigates to a live selectable target or opens the discussion inline.
    pub fn activate_item(
        &mut self,
        item: &ReviewQueueItem,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(sel) = item.navigate {
            self.inline = None;
            if let Some(wb) = self.workbench.upgrade() {
                wb.update(cx, |w, cx| w.open_target(sel, window, cx));
            }
            cx.notify();
            return;
        }
        let catalog = Rc::clone(&self.catalog);
        let wb = self.workbench.clone();
        self.inline = Some(
            cx.new(|cx| ReviewThreadBody::for_thread(item.thread_id.clone(), catalog, wb, cx)),
        );
        cx.notify();
    }

    /// Opens an inline discussion for a fallback target from the picker.
    pub fn open_picker_target(&mut self, target: ReviewTarget, cx: &mut Context<Self>) {
        let catalog = Rc::clone(&self.catalog);
        let wb = self.workbench.clone();
        self.inline = Some(cx.new(|cx| ReviewThreadBody::new(target, catalog, wb, cx)));
        cx.notify();
    }

    /// The search field of the target list, made when the tab is first drawn.
    fn target_search(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<InputState> {
        if let Some(input) = &self.target_search {
            return input.clone();
        }
        let hint = self.catalog.tr("review-find-target");
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(hint));
        cx.subscribe(&input, |_, _, _: &InputEvent, cx| cx.notify())
            .detach();
        self.target_search = Some(input.clone());
        input
    }

    /// The targets whose ID or name contains `query`, at most
    /// [`SHOWN_TARGETS`], and how many more there are.
    #[must_use]
    pub fn matching_targets(&self, query: &str) -> (Vec<&ReviewTargetChoice>, usize) {
        let query = query.trim().to_lowercase();
        let mut found = self
            .picker_targets
            .iter()
            .filter(|c| c.label.to_lowercase().contains(&query));
        let shown: Vec<_> = found.by_ref().take(SHOWN_TARGETS).collect();
        (shown, found.count())
    }

    fn tokens(&self, cx: &Context<Self>) -> &Tokens {
        if cx.theme().is_dark() {
            &self.dark
        } else {
            &self.light
        }
    }
}

impl Render for ReviewsTab {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let target_search = self.target_search(window, cx);
        let t = self.tokens(cx).clone();
        let (line, ink, muted) = (color(&t.line), color(&t.ink), color(&t.ink_muted));
        let tr = |key| self.catalog.tr(key);
        let row = |id: SharedString, item: ReviewQueueItem| {
            let label = item.label.clone();
            let summary = format!("{}: {}", item.author, item.text);
            v_flex()
                .id(id)
                .cursor_pointer()
                .gap_1()
                .p_2()
                .border_b_1()
                .border_color(line)
                .pressable()
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.activate_item(&item, window, cx);
                }))
                .child(div().font_semibold().child(said(label)))
                .child(div().text_xs().text_color(muted).child(said(summary)))
        };

        let open_rows = self
            .open_items
            .iter()
            .enumerate()
            .map(|(i, item)| row(format!("review-open-{i}").into(), item.clone()));
        let resolved_rows = self
            .resolved_fallback
            .iter()
            .enumerate()
            .map(|(i, item)| row(format!("review-resolved-{i}").into(), item.clone()));
        let query = target_search.read(cx).value();
        let (matches, more) = self.matching_targets(&query);
        let more = (more > 0).then(|| {
            let count = more.to_string();
            div().text_xs().text_color(muted).child(said(
                self.catalog
                    .tr_with("review-more-targets", &[("count", &count)]),
            ))
        });
        let picker_rows = matches.into_iter().enumerate().map(|(i, choice)| {
            let target = choice.target;
            div()
                .id(format!("review-picker-{i}"))
                .cursor_pointer()
                .px_2()
                .py_1()
                .rounded_sm()
                .truncate()
                .hover(|d| d.bg(color(&t.accent_wash)))
                .child(said(choice.label.clone()))
                .pressable()
                .on_click(cx.listener(move |this, _, _, cx| this.open_picker_target(target, cx)))
        });

        let queue = v_flex()
            .id("reviews-queue")
            .w(px(380.))
            .flex_shrink_0()
            .overflow_y_scroll()
            .gap_2()
            .p_3()
            .border_r_1()
            .border_color(line)
            .child(
                h_flex()
                    .justify_between()
                    .child(section_heading(tr("review-open"), muted))
                    .child(
                        Button::new("reviews-refresh")
                            .xsmall()
                            .label(tr("review-refresh"))
                            .on_click(cx.listener(|this, _, _, cx| this.refresh(cx))),
                    ),
            )
            .children(self.read_error.as_ref().map(|err| {
                div()
                    .text_color(color(&t.error))
                    .child(said(format!("{}: {err}", tr("review-read-error"))))
            }))
            .when(
                self.read_error.is_none() && self.open_items.is_empty(),
                |d| d.child(div().text_color(muted).child(said(tr("review-empty")))),
            )
            .children(open_rows)
            .when(!self.resolved_fallback.is_empty(), |d| {
                let label = format!(
                    "{} ({})",
                    tr("review-resolved-fallback"),
                    self.resolved_fallback.len()
                );
                d.child(
                    Button::new("reviews-resolved-toggle")
                        .xsmall()
                        .label(label)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.set_show_resolved(!this.show_resolved, cx);
                        })),
                )
                .when(self.show_resolved, |d| d.children(resolved_rows))
            })
            .child(section_heading(tr("review-new-target"), muted))
            .child(Input::new(&target_search).small())
            .child(v_flex().children(picker_rows))
            .children(more);

        let detail = v_flex()
            .id("reviews-detail")
            .flex_1()
            .overflow_y_scroll()
            .p_3()
            .children(self.inline.clone());

        let crumbs = [self.project_name.clone(), self.title.clone()];
        v_flex()
            .id("reviews-tab")
            .holds_keyboard(&self.focus_handle)
            .size_full()
            .text_sm()
            .text_color(ink)
            .bg(color(&t.surface))
            .child(breadcrumb_bar(&crumbs, None, &t))
            .child(columns().child(queue).child(detail))
    }
}
