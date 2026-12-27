use std::rc::Rc;

use aegis_client::commands::{Edit, VerificationField};
use aegis_client::findings::result_label;
use aegis_client::i18n::Catalog;
use aegis_client::{pages::selection_visual_id, table::selection_label, view::Selection};
use aegis_model::{
    AttrValue, Element, ElementId, ElementKind, ElementRef, LinkTarget, Project, TargetKind,
    Vocabulary,
};
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, FocusHandle, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, StatefulInteractiveElement as _, Styled as _,
    Subscription, WeakEntity, Window, div,
};
use gpui_component::button::Button;
use gpui_component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_component::{Selectable as _, Sizable as _, h_flex, v_flex};

use super::Workbench;
use crate::app::widgets::said;

const LISTS: [(ElementKind, &str, &str); 2] = [
    (
        ElementKind::Requirement,
        "requirements",
        "trace-add-requirement",
    ),
    (
        ElementKind::Verification,
        "verifications",
        "trace-add-verification",
    ),
];

/// What a verification is about.
const VERIFICATION_GROUPS: [(TargetKind, &str, &str); 3] = [
    (
        TargetKind::Requirement,
        "trace-target-requirements",
        "requirements",
    ),
    (
        TargetKind::Threat,
        "trace-target-threats",
        "workbench-trace-threats",
    ),
    (
        TargetKind::Control,
        "trace-target-controls",
        "workbench-trace-controls",
    ),
];

const REQUIREMENT_GROUPS: [(TargetKind, &str, &str); 3] = [
    (
        TargetKind::Goal,
        "trace-target-goals",
        "workbench-trace-goals",
    ),
    (
        TargetKind::Control,
        "trace-target-controls",
        "workbench-trace-controls",
    ),
    (
        TargetKind::Component,
        "trace-target-components",
        "trace-link-components",
    ),
];

fn target_label(project: &Project, target: LinkTarget) -> Option<String> {
    let selection = match target {
        LinkTarget::Goal(id) => Selection::Goal(id),
        LinkTarget::Control(id) => Selection::Control(id),
        LinkTarget::Component(id) => Selection::Component(id),
        LinkTarget::Threat(id) => Selection::Threat(id),
        LinkTarget::Requirement(id) => {
            let record = project.element(id)?;
            return Some(format!(
                "{} · {}",
                project.element_visual_id(id)?,
                record.name()
            ));
        }
        _ => return None,
    };
    Some(format!(
        "{} · {}",
        selection_visual_id(project, selection),
        selection_label(project, selection)
    ))
}

fn candidates(project: &Project, group: TargetKind) -> Vec<LinkTarget> {
    match group {
        TargetKind::Goal => project
            .cybersecurity_goals()
            .map(|(_, id, _)| LinkTarget::Goal(id))
            .collect(),
        TargetKind::Control => project
            .security_controls()
            .map(|(_, id, _)| LinkTarget::Control(id))
            .collect(),
        TargetKind::Threat => project
            .threat_scenarios()
            .map(|(_, id, _)| LinkTarget::Threat(id))
            .collect(),
        TargetKind::Component => project
            .components()
            .map(|(_, id, _)| LinkTarget::Component(id))
            .collect(),
        TargetKind::Requirement => project
            .elements(ElementKind::Requirement)
            .map(|(id, _)| LinkTarget::Requirement(id))
            .collect(),
        _ => Vec::new(),
    }
}

#[derive(Clone, Copy)]
enum Field {
    Add(ElementKind),
    Rename,
    Description,
    Verification(VerificationField),
}

enum DraftInput {
    Line(Entity<InputState>),
    Multiline(Entity<TextareaState>),
}

fn attribute<'a>(element: &'a Element, key: &str) -> &'a str {
    match element.attribute(key) {
        Some(AttrValue::Text(v) | AttrValue::Choice(v) | AttrValue::Level(v)) => v,
        _ => "",
    }
}

fn verification(field: VerificationField) -> (&'static str, Vocabulary, &'static str) {
    match field {
        VerificationField::Method => (
            "method",
            Vocabulary::VerificationMethod,
            "trace-verification-method",
        ),
        VerificationField::Result => (
            "result",
            Vocabulary::VerificationResult,
            "trace-verification-result",
        ),
    }
}

/// The modeless detail editor for requirements and verification records.
pub struct RequirementsEditor {
    catalog: Rc<Catalog>,
    workbench: WeakEntity<Workbench>,
    _subscription: Option<Subscription>,
    focus: FocusHandle,
    selected: Option<(ElementKind, ElementId)>,
    draft: Option<(Field, DraftInput)>,
    target_group: TargetKind,
    target_filter: Option<(Entity<InputState>, Subscription)>,
}

impl RequirementsEditor {
    pub(super) fn new(
        catalog: Rc<Catalog>,
        workbench: WeakEntity<Workbench>,
        cx: &mut Context<Self>,
    ) -> Self {
        // Workbench refreshes TraceTab synchronously during edits. Only the
        // notification updates this child, which can itself submit edits.
        let subscription = workbench.upgrade().map(|wb| {
            cx.observe(&wb, |editor: &mut Self, wb, cx| {
                let wb = wb.read(cx);
                let selected = editor.selected.filter(|&(kind, id)| {
                    wb.workspace()
                        .project()
                        .element(id)
                        .is_some_and(|e| e.kind() == kind)
                });
                if selected != editor.selected {
                    editor.target_filter = None;
                }
                if selected != editor.selected || wb.read_only().is_some() {
                    editor.draft = None;
                }
                editor.selected = selected;
                cx.notify();
            })
        });
        Self {
            catalog,
            workbench,
            _subscription: subscription,
            focus: cx.focus_handle(),
            selected: None,
            draft: None,
            target_group: TargetKind::Goal,
            target_filter: None,
        }
    }

    fn workbench<'a>(&self, cx: &'a App) -> Option<&'a Workbench> {
        self.workbench.upgrade().map(|wb| wb.read(cx))
    }

    fn project<'a>(&self, cx: &'a App) -> Option<&'a Project> {
        Some(self.workbench(cx)?.workspace().project())
    }

    fn writable(&self, cx: &App) -> bool {
        self.workbench(cx).is_some_and(|w| w.read_only().is_none())
    }

    /// Selects a record and discards any draft for another record.
    pub fn select(
        &mut self,
        kind: ElementKind,
        id: ElementId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.selected != Some((kind, id)) {
            self.selected = Some((kind, id));
            self.target_filter = None;
            self.cancel_draft(window, cx);
        }
    }

    fn begin(&mut self, field: Field, window: &mut Window, cx: &mut Context<Self>) {
        if !self.writable(cx) {
            return;
        }
        let initial = if matches!(field, Field::Add(_)) {
            self.selected = None;
            self.target_filter = None;
            String::new()
        } else {
            let Some((_, id)) = self.selected else { return };
            let Some(project) = self.project(cx) else {
                return;
            };
            let Some(element) = project.element(id) else {
                return;
            };
            match field {
                Field::Rename => element.name(),
                Field::Description => project
                    .description(ElementRef::Element(id))
                    .unwrap_or_default(),
                Field::Verification(field) => attribute(element, verification(field).0),
                Field::Add(_) => "",
            }
            .to_owned()
        };
        let input = if matches!(field, Field::Description) {
            let state = cx.new(|cx| TextareaState::new(window, cx).auto_grow(4, 12));
            state.update(cx, |s, cx| {
                s.set_value(initial, window, cx);
                s.focus(window, cx);
            });
            DraftInput::Multiline(state)
        } else {
            let state = cx.new(|cx| InputState::new(window, cx).default_value(initial));
            state.update(cx, |s, cx| s.focus(window, cx));
            DraftInput::Line(state)
        };
        self.draft = Some((field, input));
        cx.notify();
    }

    /// Replaces the open draft's input value.
    pub fn set_draft_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        match &self.draft {
            Some((_, DraftInput::Line(s))) => {
                s.update(cx, |s, cx| s.set_value(text.to_owned(), window, cx))
            }
            Some((_, DraftInput::Multiline(s))) => {
                s.update(cx, |s, cx| s.set_value(text.to_owned(), window, cx))
            }
            None => (),
        }
    }

    /// Discards the current draft and returns focus to the editor.
    pub fn cancel_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.draft = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Submits the current draft, retaining its input if the edit is refused.
    pub fn apply_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some((field, input)) = &self.draft else {
            return false;
        };
        let text = match input {
            DraftInput::Line(s) => s.read(cx).value(),
            DraftInput::Multiline(s) => s.read(cx).value(),
        }
        .to_string();
        let (edit, selected) = if let Field::Add(kind) = *field {
            let id = ElementId::new_v7();
            (
                Edit::AddRequirementRecord {
                    kind,
                    id,
                    name: text,
                },
                (kind, id),
            )
        } else {
            let Some((kind, id)) = self.selected else {
                return false;
            };
            let edit = match *field {
                Field::Rename => Edit::RenameRequirementRecord {
                    kind,
                    id,
                    name: text,
                },
                Field::Description => Edit::SetDescription {
                    target: ElementRef::Element(id),
                    text,
                },
                Field::Verification(field) => Edit::SetVerificationField {
                    id,
                    field,
                    value: text,
                },
                Field::Add(_) => return false,
            };
            (edit, (kind, id))
        };
        if !self.submit(edit, cx) {
            return false;
        }
        self.selected = Some(selected);
        self.cancel_draft(window, cx);
        true
    }

    fn submit(&self, edit: Edit, cx: &mut Context<Self>) -> bool {
        self.workbench
            .upgrade()
            .is_some_and(|wb| wb.update(cx, |w, cx| w.apply_edit(&edit, cx)))
    }

    /// Adds or removes one saved target through the Workbench edit path.
    pub fn set_link(
        &mut self,
        kind: ElementKind,
        id: ElementId,
        target: LinkTarget,
        linked: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        self.submit(
            Edit::SetRequirementRecordLink {
                kind,
                id,
                target,
                linked,
            },
            cx,
        )
    }

    fn link_row(
        &self,
        source: (ElementKind, ElementId),
        target: LinkTarget,
        title: String,
        linked: bool,
        writable: bool,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let (kind, id) = source;
        let selector = format!("trace-target-{target:?}");
        h_flex()
            .gap_2()
            .justify_between()
            .child(said(title))
            .when(writable, |row| {
                let action = if linked {
                    "trace-unlink-target"
                } else {
                    "md-link"
                };
                row.child(
                    Button::new(selector.clone())
                        .debug_selector(|| format!("{selector}-toggle"))
                        .small()
                        .label(self.catalog.tr(action))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.set_link(kind, id, target, !linked, cx);
                        })),
                )
            })
            .id(selector.clone())
            .debug_selector(|| selector)
    }

    fn render_links(
        &self,
        source: (ElementKind, ElementId),
        project: &Project,
        links: &[LinkTarget],
        writable: bool,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let groups = if source.0 == ElementKind::Requirement {
            REQUIREMENT_GROUPS
        } else {
            VERIFICATION_GROUPS
        };
        // The other list may not have the group chosen last.
        let group = groups
            .iter()
            .map(|(group, ..)| *group)
            .find(|group| *group == self.target_group)
            .unwrap_or(groups[0].0);
        let mut panel = v_flex()
            .gap_1()
            .child(said(self.catalog.tr("section-trace-links")));
        let mut rows = v_flex()
            .gap_1()
            .children(links.iter().copied().filter_map(|target| {
                let title = target_label(project, target)?;
                Some(self.link_row(source, target, title, true, writable, cx))
            }));
        if writable && let Some((filter, _)) = &self.target_filter {
            panel = panel.child(h_flex().gap_1().flex_wrap().children(groups.map(
                |(choice, id, label)| {
                    self.action(id, label)
                        .selected(choice == group)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.target_group = choice;
                            cx.notify();
                        }))
                },
            )));
            panel = panel.child(
                div()
                    .id("trace-target-filter")
                    .debug_selector(|| "trace-target-filter".into())
                    .child(Input::new(filter).small()),
            );
            let query = filter.read(cx).value().trim().to_lowercase();
            let mut available = candidates(project, group)
                .into_iter()
                .filter(|target| links.binary_search(target).is_err())
                .filter_map(|target| {
                    let title = target_label(project, target)?;
                    (query.is_empty() || title.to_lowercase().contains(&query))
                        .then_some((title, target))
                })
                .collect::<Vec<_>>();
            available.sort_unstable();
            rows = rows
                .when(available.is_empty(), |rows| {
                    rows.child(said(self.catalog.tr("picker-empty")))
                })
                .children(available.into_iter().map(|(title, target)| {
                    self.link_row(source, target, title, false, writable, cx)
                }));
        } else if links.is_empty() {
            rows = rows.child(said(self.catalog.tr("workbench-list-empty")));
        }
        panel.child(
            rows.id(format!("trace-targets-{source:?}-{group:?}"))
                .max_h(gpui::px(200.0))
                .overflow_y_scroll(),
        )
    }

    /// The stored keys and localized labels offered for a verification field.
    pub fn verification_choices(
        &self,
        field: VerificationField,
        cx: &App,
    ) -> Vec<(String, String)> {
        let Some(project) = self.project(cx) else {
            return Vec::new();
        };
        let methodology = project.methodology();
        let vocabulary = verification(field).1;
        let lang = self.catalog.language().code();
        methodology
            .vocabulary(vocabulary)
            .iter()
            .map(|entry| {
                let key = entry.key.as_ref();
                let label = methodology
                    .vocabulary_label(vocabulary, key, lang)
                    .unwrap_or(key);
                (key.to_owned(), label.to_owned())
            })
            .collect()
    }

    fn action(&self, id: &'static str, label: &str) -> Button {
        Button::new(id)
            .debug_selector(|| id.into())
            .small()
            .label(self.catalog.tr(label))
    }

    fn edit_button(
        &self,
        id: &'static str,
        label: &str,
        field: Field,
        cx: &Context<Self>,
    ) -> Button {
        self.action(id, label)
            .on_click(cx.listener(move |this, _, window, cx| this.begin(field, window, cx)))
    }

    fn render_detail(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let mut detail = v_flex().flex_1().min_w_0().gap_2();
        let mut links = None;
        let writable = self.writable(cx);
        if writable && self.selected.is_some() && self.target_filter.is_none() {
            let placeholder = gpui::SharedString::from(self.catalog.tr("picker-placeholder"));
            let filter = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
            let subscription = cx.subscribe(&filter, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            });
            self.target_filter = Some((filter, subscription));
        }
        if let Some((kind, id)) = self.selected
            && let Some(project) = self.project(cx)
            && let Some(record) = project.element(id)
        {
            detail = detail.child(said(format!(
                "{} · {}",
                project.element_visual_id(id).unwrap_or_default(),
                record.name()
            )));
            if writable {
                detail = detail.child(
                    h_flex()
                        .gap_1()
                        .child(self.edit_button(
                            "trace-rename",
                            "item-tool-rename",
                            Field::Rename,
                            cx,
                        ))
                        .child(self.action("trace-remove", "item-entry-remove").on_click(
                            cx.listener(move |this, _, window, cx| {
                                if this.submit(Edit::RemoveRequirementRecord { kind, id }, cx) {
                                    this.selected = None;
                                    this.cancel_draft(window, cx);
                                }
                            }),
                        )),
                );
            }
            let text = project
                .description(ElementRef::Element(id))
                .unwrap_or_default()
                .to_owned();
            detail = detail
                .child(said(self.catalog.tr("description")))
                .child(said(text));
            let describe = self.edit_button(
                "trace-description",
                "trace-edit-description",
                Field::Description,
                cx,
            );
            if kind == ElementKind::Requirement {
                let allocated = attribute(record, "allocated-item") == "yes";
                if writable {
                    detail = detail.child(
                        h_flex().gap_1().child(describe).child(
                            self.action("trace-allocate", "trace-allocated-to-item")
                                .selected(allocated)
                                .toggled(allocated)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.submit(
                                        Edit::SetRequirementItemAllocation {
                                            id,
                                            allocated: !allocated,
                                        },
                                        cx,
                                    );
                                })),
                        ),
                    );
                } else if allocated {
                    detail = detail.child(
                        h_flex()
                            .gap_1()
                            .child(said(self.catalog.tr("allocated-to")))
                            .child(said(self.catalog.tr("allocated-item"))),
                    );
                }
            } else {
                if writable {
                    detail = detail.child(h_flex().child(describe));
                }
                for field in [VerificationField::Method, VerificationField::Result] {
                    let (key, vocabulary, label) = verification(field);
                    let raw = attribute(record, key);
                    let current = if matches!(field, VerificationField::Result) {
                        result_label(project, raw, &self.catalog)
                    } else {
                        project
                            .methodology()
                            .vocabulary_label(vocabulary, raw, self.catalog.language().code())
                            .unwrap_or(raw)
                            .to_owned()
                    };
                    detail = detail.child(
                        h_flex()
                            .gap_2()
                            .child(said(self.catalog.tr(label)))
                            .child(said(current)),
                    );
                    if !writable {
                        continue;
                    }
                    let choices = self.verification_choices(field, cx);
                    if choices.is_empty() {
                        detail = detail.child(self.edit_button(
                            key,
                            "trace-edit-field",
                            Field::Verification(field),
                            cx,
                        ));
                    } else {
                        let choices =
                            std::iter::once((String::new(), self.catalog.tr("grid-clear")))
                                .chain(choices);
                        detail = detail.child(h_flex().gap_1().flex_wrap().children(
                            choices.enumerate().map(|(index, (value, label))| {
                                let selector = format!("trace-{key}-{index}");
                                let selected = value == raw;
                                Button::new((key, index))
                                    .debug_selector(|| selector)
                                    .small()
                                    .label(label)
                                    .selected(selected)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if !selected {
                                            this.submit(
                                                Edit::SetVerificationField {
                                                    id,
                                                    field,
                                                    value: value.clone(),
                                                },
                                                cx,
                                            );
                                        }
                                    }))
                            }),
                        ));
                    }
                }
            }
            links = Some(self.render_links((kind, id), project, record.links(), writable, cx));
        }
        if writable && let Some((field, input)) = &self.draft {
            let label = match *field {
                Field::Add(ElementKind::Requirement) => "trace-add-requirement",
                Field::Add(_) => "trace-add-verification",
                Field::Rename => "item-tool-rename",
                Field::Description => "description",
                Field::Verification(field) => verification(field).2,
            };
            let input = match input {
                DraftInput::Line(input) => Input::new(input).small().into_any_element(),
                DraftInput::Multiline(input) => Textarea::new(input).into_any_element(),
            };
            detail =
                detail
                    .child(said(self.catalog.tr(label)))
                    .child(input)
                    .child(
                        h_flex()
                            .gap_1()
                            .child(
                                self.action("trace-apply", "grid-apply")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.apply_draft(window, cx);
                                    })),
                            )
                            .child(
                                self.action("trace-cancel", "workbench-leave-cancel")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.cancel_draft(window, cx)
                                    })),
                            ),
                    );
        }
        detail
            .children(links)
            .id("trace-requirements-detail")
            .debug_selector(|| "trace-requirements-detail".into())
            .overflow_y_scroll()
            .into_any_element()
    }
}

impl Render for RequirementsEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let writable = self.writable(cx);
        let mut lists = v_flex().w(gpui::relative(0.35)).min_w_0().gap_2();
        for (kind, label, add) in LISTS {
            let mut rows = self
                .project(cx)
                .into_iter()
                .flat_map(|project| {
                    project.elements(kind).map(move |(id, record)| {
                        let visual = project.element_visual_id(id).unwrap_or_default();
                        (id, format!("{visual} · {}", record.name()))
                    })
                })
                .peekable();
            lists =
                lists
                    .child(
                        h_flex()
                            .gap_2()
                            .child(said(self.catalog.tr(label)))
                            .when(writable, |d| {
                                d.child(self.edit_button(add, add, Field::Add(kind), cx))
                            }),
                    )
                    .when(rows.peek().is_none(), |d| {
                        d.child(said(self.catalog.tr("workbench-list-empty")))
                    })
                    .children(rows.map(|(id, title)| {
                        Button::new(id.to_string())
                            .small()
                            .label(title)
                            .selected(self.selected == Some((kind, id)))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.select(kind, id, window, cx)
                            }))
                    }));
        }
        h_flex()
            .id("trace-requirements-editor")
            .debug_selector(|| "trace-requirements-editor".into())
            .track_focus(&self.focus)
            .flex_1()
            .min_h_0()
            .items_start()
            .gap_3()
            .p_3()
            .child(
                lists
                    .id("trace-requirements-lists")
                    .h_full()
                    .overflow_y_scroll(),
            )
            .child(
                div()
                    .flex_1()
                    .h_full()
                    .min_w_0()
                    .child(self.render_detail(window, cx)),
            )
    }
}
