//! Directed trace links in the Traceability tab (TRC-02).

use std::rc::Rc;

use aegis_client::{commands::Edit, i18n::Catalog, traceability::trace_target_label};
use aegis_model::{ElementRef, MAX_TRACE_LINKS, Project, TraceLink, Vocabulary};
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, StatefulInteractiveElement as _, Styled as _, Subscription,
    WeakEntity, Window, div, px,
};
use gpui_component::button::Button;
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::{Disableable as _, Sizable as _, h_flex, v_flex};

use super::widgets::said;
use super::{trace_targets::find_targets, workbench::Workbench};

struct Draft {
    from: ElementRef,
    to: Option<ElementRef>,
    original: Option<TraceLink>,
    kind: Entity<InputState>,
    search: Option<Entity<InputState>>,
    _subscriptions: Vec<Subscription>,
}

pub(super) struct TraceLinksEditor {
    catalog: Rc<Catalog>,
    workbench: WeakEntity<Workbench>,
    search: Entity<InputState>,
    source: Option<ElementRef>,
    draft: Option<Draft>,
    _subscriptions: Vec<Subscription>,
}

impl TraceLinksEditor {
    pub(super) fn new(
        catalog: Rc<Catalog>,
        workbench: WeakEntity<Workbench>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search =
            cx.new(|cx| InputState::new(window, cx).placeholder(catalog.tr("picker-placeholder")));
        let mut subscriptions = vec![cx.subscribe(&search, Self::search_changed)];
        if let Some(wb) = workbench.upgrade() {
            subscriptions.push(cx.observe(&wb, |_, _, cx| cx.notify()));
        }
        Self {
            catalog,
            workbench,
            search,
            source: None,
            draft: None,
            _subscriptions: subscriptions,
        }
    }

    fn search_changed(
        &mut self,
        _: Entity<InputState>,
        event: &InputEvent,
        cx: &mut Context<Self>,
    ) {
        if matches!(event, InputEvent::Change) {
            cx.notify();
        }
    }

    fn start_draft(
        &mut self,
        from: ElementRef,
        to: Option<ElementRef>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(wb) = self.workbench.upgrade() else {
            return;
        };
        let workbench = wb.read(cx);
        let project = workbench.workspace().project();
        if self.source != Some(from)
            || self.draft.is_some()
            || workbench.read_only().is_some()
            || !self.live(project, from)
        {
            return;
        }
        let original = to.and_then(|to| project.trace_link(from, to).cloned());
        if to.is_some() && original.is_none() {
            return;
        }
        let key = original
            .as_ref()
            .map_or_else(String::new, |link| link.kind.to_string());
        let kind = cx.new(|cx| InputState::new(window, cx).default_value(key));
        let search = to.is_none().then(|| {
            cx.new(|cx| {
                InputState::new(window, cx).placeholder(self.catalog.tr("picker-placeholder"))
            })
        });
        let mut subscriptions = vec![cx.subscribe(&kind, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.apply(cx);
            }
        })];
        if let Some(search) = &search {
            subscriptions.push(cx.subscribe(search, Self::search_changed));
        }
        self.draft = Some(Draft {
            from,
            to,
            original,
            kind,
            search,
            _subscriptions: subscriptions,
        });
        cx.notify();
    }

    fn live(&self, project: &Project, target: ElementRef) -> bool {
        trace_target_label(project, target, &self.catalog).is_some()
    }

    fn apply(&mut self, cx: &mut Context<Self>) {
        let (Some(draft), Some(wb)) = (&self.draft, self.workbench.upgrade()) else {
            return;
        };
        let workbench = wb.read(cx);
        if workbench.read_only().is_some() {
            wb.update(cx, |w, cx| w.refuse_read_only(cx));
            return;
        }
        let project = workbench.workspace().project();
        let edit = match draft.to {
            None => Err("trace-links-pick-target"),
            Some(to)
                if to == draft.from
                    || !self.live(project, draft.from)
                    || !self.live(project, to) =>
            {
                Err("trace-links-invalid-endpoints")
            }
            Some(to) if project.trace_link(draft.from, to) != draft.original.as_ref() => {
                Err(if draft.original.is_none() {
                    "trace-links-duplicate"
                } else {
                    "trace-links-changed"
                })
            }
            Some(to) => Ok(Edit::SetTraceLink {
                from: draft.from,
                to,
                kind: Some(draft.kind.read(cx).value().to_string()),
            }),
        };
        let applied = wb.update(cx, |w, cx| match edit {
            Ok(edit) => w.apply_edit(&edit, cx),
            Err(message) => {
                w.set_note(Some(self.catalog.tr(message)), cx);
                false
            }
        });
        if applied {
            self.draft = None;
            cx.notify();
        }
    }

    fn update_row(
        &mut self,
        from: ElementRef,
        to: ElementRef,
        confirm: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(wb) = self.workbench.upgrade() else {
            return;
        };
        let project = wb.read(cx).workspace().project();
        if self.draft.is_some() || !self.live(project, from) || !self.live(project, to) {
            return;
        }
        if let Some(link) = project.trace_link(from, to) {
            let edit = Edit::SetTraceLink {
                from,
                to,
                kind: confirm.then(|| link.kind.to_string()),
            };
            wb.update(cx, |w, cx| w.apply_edit(&edit, cx));
        }
    }

    fn button(&self, id: &'static str, label: &str, disabled: bool) -> Button {
        Button::new(id)
            .debug_selector(move || id.into())
            .xsmall()
            .label(self.catalog.tr(label))
            .disabled(disabled)
    }

    fn targets(
        &self,
        project: &Project,
        search: &Entity<InputState>,
        exclude: Option<ElementRef>,
        disabled: bool,
        cx: &Context<Self>,
    ) -> AnyElement {
        let matches = find_targets(project, &self.catalog, &search.read(cx).value(), exclude);
        div()
            .id("trace-links-matches")
            .max_h(px(125.0))
            .overflow_y_scroll()
            .when(matches.is_empty(), |d| {
                d.child(said(self.catalog.tr("picker-empty")))
            })
            .children(matches.into_iter().map(|(target, label)| {
                let role = if exclude.is_some() {
                    "target"
                } else {
                    "source"
                };
                let id = format!("trace-links-{role}-{target:?}");
                Button::new(id.clone())
                    .debug_selector(move || id)
                    .w_full()
                    .xsmall()
                    .label(label)
                    .disabled(disabled)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if exclude.is_some() {
                            if let Some(draft) = &mut this.draft {
                                draft.to = Some(target);
                            }
                        } else if this.source != Some(target) {
                            this.source = Some(target);
                            this.draft = None;
                        }
                        cx.notify();
                    }))
            }))
            .into_any_element()
    }

    fn relation(&self, project: &Project, key: &str) -> String {
        project
            .methodology()
            .vocabulary_label(
                Vocabulary::TraceRelation,
                key,
                self.catalog.language().code(),
            )
            .unwrap_or(key)
            .to_owned()
    }

    fn render_draft(
        &self,
        draft: &Draft,
        project: &Project,
        read_only: bool,
        cx: &Context<Self>,
    ) -> AnyElement {
        let choices = project
            .methodology()
            .vocabulary(Vocabulary::TraceRelation)
            .iter()
            .map(|def| {
                let key = def.key.to_string();
                let label = self.relation(project, &key);
                let selector = format!("trace-links-choice-{label}");
                Button::new(format!("trace-links-choice-{key}"))
                    .debug_selector(move || selector)
                    .xsmall()
                    .label(label)
                    .disabled(read_only)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if let Some(draft) = &this.draft {
                            draft
                                .kind
                                .update(cx, |input, cx| input.set_value(key.clone(), window, cx));
                        }
                    }))
            });
        v_flex()
            .id("trace-links-draft")
            .gap_1()
            .child(said(self.catalog.tr("trace-target")))
            .child(said(
                draft
                    .to
                    .and_then(|to| trace_target_label(project, to, &self.catalog))
                    .unwrap_or_else(|| self.catalog.tr("trace-links-pick-target")),
            ))
            .children(draft.search.as_ref().map(|search| {
                v_flex()
                    .id("trace-links-target-picker")
                    .gap_1()
                    .child(control(
                        "trace-links-target-search",
                        Input::new(search).small().disabled(read_only),
                    ))
                    .child(self.targets(project, search, Some(draft.from), read_only, cx))
            }))
            .child(said(self.catalog.tr("trace-links-relation-key")))
            .child(h_flex().flex_wrap().gap_1().children(choices))
            .child(control(
                "trace-links-kind",
                Input::new(&draft.kind).small().disabled(read_only),
            ))
            .child(
                h_flex()
                    .gap_1()
                    .child(
                        self.button("trace-links-apply", "grid-apply", read_only)
                            .on_click(cx.listener(|this, _, _, cx| this.apply(cx))),
                    )
                    .child(
                        self.button("trace-links-cancel", "workbench-leave-cancel", false)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.draft = None;
                                cx.notify();
                            })),
                    ),
            )
            .into_any_element()
    }
}

fn control(id: impl Into<String>, child: impl IntoElement) -> gpui::Div {
    let id = id.into();
    div().debug_selector(move || id).child(child)
}

impl Render for TraceLinksEditor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(wb) = self.workbench.upgrade() else {
            return div().into_any_element();
        };
        let workbench = wb.read(cx);
        let project = workbench.workspace().project();
        let read_only = workbench.read_only().is_some();
        let editing = self.draft.is_some();
        let source = self.source.and_then(|from| {
            trace_target_label(project, from, &self.catalog).map(|label| (from, label))
        });
        let catalog = &self.catalog;
        let rows = source
            .iter()
            .flat_map(|(from, _)| {
                let from = *from;
                project
                    .trace_links_from(from)
                    .filter_map(move |(to, link)| {
                        trace_target_label(project, to, catalog)
                            .map(|target| (from, to, link, target))
                    })
            })
            .map(|(from, to, link, target)| {
                let suspect = project.is_suspect(from, to);
                let status = self.catalog.tr(if suspect {
                    "trace-suspect"
                } else {
                    "trace-confirmed"
                });
                let relation = self.relation(project, &link.kind);
                let disabled = read_only || editing;
                h_flex()
                    .id(format!("trace-links-row-{from:?}-{to:?}"))
                    .flex_wrap()
                    .gap_2()
                    .child(control(format!("trace-links-value-{relation}"), relation))
                    .child(said(format!(
                        "{}: {target}",
                        self.catalog.tr("trace-target")
                    )))
                    .child(control(format!("trace-links-status-{status}"), status))
                    .child(
                        self.button("trace-links-edit", "cmd-begin-edit", disabled)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.start_draft(from, Some(to), window, cx)
                            })),
                    )
                    .when(suspect, |row| {
                        row.child(
                            self.button("trace-links-confirm", "trace-links-confirm", disabled)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.update_row(from, to, true, cx)
                                })),
                        )
                    })
                    .child(
                        self.button("trace-links-remove", "item-entry-remove", disabled)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.update_row(from, to, false, cx)
                            })),
                    )
            });
        h_flex()
            .id("trace-links-editor")
            .items_start()
            .flex_1()
            .min_h_0()
            .gap_3()
            .p_3()
            .child(
                v_flex()
                    .w(px(250.0))
                    .gap_1()
                    .child(said(self.catalog.tr("trace-source")))
                    .child(control(
                        "trace-links-source-search",
                        Input::new(&self.search).small(),
                    ))
                    .child(self.targets(project, &self.search, None, false, cx)),
            )
            .child(
                v_flex()
                    .id("trace-links-details")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .overflow_y_scroll()
                    .gap_2()
                    .child(said(source.as_ref().map_or_else(
                        || self.catalog.tr("trace-links-pick-source"),
                        |(_, label)| label.clone(),
                    )))
                    .child(
                        h_flex().child(
                            self.button(
                                "trace-links-add",
                                "trace-links-add",
                                read_only
                                    || editing
                                    || source.is_none()
                                    || project.trace_links().len() >= MAX_TRACE_LINKS,
                            )
                            .on_click(cx.listener(
                                |this, _, window, cx| {
                                    if let Some(from) = this.source {
                                        this.start_draft(from, None, window, cx);
                                    }
                                },
                            )),
                        ),
                    )
                    .children(
                        self.draft
                            .as_ref()
                            .map(|d| self.render_draft(d, project, read_only, cx)),
                    )
                    .children(rows),
            )
            .into_any_element()
    }
}
