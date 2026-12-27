//! Editing the item definition where it is drawn (job 195): add a component,
//! connect two boxes with a data flow, draw a trust boundary, switch
//! membership, rename and remove. Each edit is one undo step.

use aegis_client::commands::Edit;
use aegis_client::explorer::Owner;
use aegis_model::{
    ComponentId, ComponentIdx, ComponentPosition, DataFlowId, ElementRef, Project, TrustBoundaryId,
};
use gpui::prelude::FluentBuilder as _;
use gpui::{
    App, Context, Div, InteractiveElement as _, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::{Disableable as _, Sizable as _, h_flex};

use super::color;
use super::item_tab::ItemTab;
use super::widgets::{Pressable as _, said, section_heading, styled_chip};
use crate::theme::Tokens;

impl ItemTab {
    /// The picked component, while its box is drawn.
    fn picked_id(&self) -> Option<ComponentId> {
        self.picked().map(|b| b.id)
    }

    /// Whether this tab or its workbench is read-only.
    pub(super) fn is_read_only(&self, cx: &App) -> bool {
        self.read_only
            || self
                .workbench
                .upgrade()
                .is_some_and(|wb| wb.read(cx).read_only().is_some())
    }

    /// Applies `edit` and reads the tab again; `false` when read-only or
    /// refused.
    fn run_item_edit(&mut self, edit: Edit, cx: &mut Context<Self>) -> bool {
        !self.is_read_only(cx) && self.run_entry_edit(edit, cx)
    }

    /// Calls `f` with the project and the picked component; empty with
    /// nothing picked.
    fn with_picked<R>(&self, cx: &App, f: impl FnOnce(&Project, ComponentIdx) -> Vec<R>) -> Vec<R> {
        let (Some(id), Some(wb)) = (self.picked_id(), self.workbench.upgrade()) else {
            return Vec::new();
        };
        let project = wb.read(cx).workspace().project();
        project
            .component_idx(&id)
            .map(|c| f(project, c))
            .unwrap_or_default()
    }

    /// Adds a component into the tab's system (none on the other tabs),
    /// picks it and opens its rename.
    pub fn add_component(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let id = ComponentId::new_v7();
        let system = match self.owner {
            Owner::System(s) => Some(s),
            Owner::Project | Owner::Unassigned => None,
        };
        let edit = Edit::AddSystemComponent {
            id,
            name: self.catalog.tr("item-new-component"),
            system,
        };
        if !self.run_item_edit(edit, cx) {
            return false;
        }
        let at = self
            .diagram()
            .and_then(|d| d.boxes.iter().position(|b| b.id == id));
        if let Some(n) = at {
            self.pick_box(n, cx);
        }
        self.begin_rename(ElementRef::Component(id), window, cx);
        true
    }

    /// Starts a data flow from the picked box; the next box chosen ends it.
    pub fn begin_connect(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(id) = self.picked_id().filter(|_| !self.read_only) else {
            return false;
        };
        self.connecting = Some(id);
        cx.notify();
        true
    }

    /// The source of the data flow being drawn.
    #[must_use]
    pub fn connecting(&self) -> Option<ComponentId> {
        self.connecting
    }

    /// Stops drawing a data flow.
    pub fn cancel_connect(&mut self, cx: &mut Context<Self>) {
        if self.connecting.take().is_some() {
            cx.notify();
        }
    }

    /// Draws a data flow from the connecting source to box `n`; the source
    /// box itself is refused and connecting goes on.
    pub fn connect_to(&mut self, n: usize, cx: &mut Context<Self>) -> bool {
        let Some(from) = self.connecting else {
            return false;
        };
        let Some(to) = self.diagram().and_then(|d| d.boxes.get(n)).map(|b| b.id) else {
            return false;
        };
        if to == from {
            return false;
        }
        self.connecting = None;
        let edit = Edit::AddDataFlow {
            id: DataFlowId::new_v7(),
            name: self.catalog.tr("item-new-flow"),
            from,
            to,
            interface: None,
        };
        let ok = self.run_item_edit(edit, cx);
        cx.notify();
        ok
    }

    /// Draws a new trust boundary around the picked box.
    pub fn add_boundary(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(c) = self.picked_id() else {
            return false;
        };
        let edit = Edit::AddTrustBoundaryAround {
            id: TrustBoundaryId::new_v7(),
            name: self.catalog.tr("item-new-boundary"),
            components: vec![c],
        };
        self.run_item_edit(edit, cx)
    }

    /// The trust boundaries with a member drawn on this tab or no member at
    /// all, with whether the picked component is a member; project order.
    #[must_use]
    pub fn boundary_rows(&self, cx: &App) -> Vec<(TrustBoundaryId, String, bool)> {
        let drawn: Vec<ComponentId> = self
            .diagram()
            .map(|d| d.boxes.iter().map(|b| b.id).collect())
            .unwrap_or_default();
        self.with_picked(cx, |p, c| {
            let on_tab =
                |m: &ComponentIdx| p.component_id(*m).is_some_and(|id| drawn.contains(&id));
            p.trust_boundaries()
                .filter(|(_, _, b)| b.components().is_empty() || b.components().iter().any(on_tab))
                .map(|(_, id, b)| (id, b.name().to_owned(), b.contains(c)))
                .collect()
        })
    }

    /// Puts the picked component into `boundary` or takes it out.
    pub fn set_member(
        &mut self,
        boundary: TrustBoundaryId,
        member: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(component) = self.picked_id() else {
            return false;
        };
        let edit = Edit::SetTrustBoundaryMember {
            boundary,
            component,
            member,
        };
        self.run_item_edit(edit, cx)
    }

    /// The data flows from or to the picked component, as
    /// `"<visual id> <from> → <to>"`, in project order.
    #[must_use]
    pub fn flow_rows(&self, cx: &App) -> Vec<(DataFlowId, String)> {
        self.with_picked(cx, |p, c| {
            let name = |x: ComponentIdx| p.component(x).map_or("", |k| k.name());
            p.data_flows()
                .filter(|(_, _, f)| f.from() == c || f.to() == c)
                .map(|(idx, id, f)| {
                    let vid = p.data_flow_visual_id(idx).unwrap_or_default();
                    (id, format!("{vid} {} → {}", name(f.from()), name(f.to())))
                })
                .collect()
        })
    }

    /// Removes a data flow.
    pub fn remove_flow(&mut self, flow: DataFlowId, cx: &mut Context<Self>) -> bool {
        self.run_item_edit(Edit::RemoveDataFlow { data_flow: flow }, cx)
    }

    /// Removes the picked component; then nothing is picked.
    pub fn remove_picked(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(component) = self.picked_id() else {
            return false;
        };
        if !self.run_item_edit(Edit::RemoveComponent { component }, cx) {
            return false;
        }
        self.picked = None;
        self.connecting = None;
        cx.notify();
        true
    }

    /// Saves a component's schematic position in one undoable edit.
    pub(super) fn set_component_position(
        &mut self,
        component: ComponentId,
        position: ComponentPosition,
        cx: &mut Context<Self>,
    ) -> bool {
        self.run_item_edit(
            Edit::SetComponentPosition {
                component,
                position: Some(position),
            },
            cx,
        )
    }

    /// Clears saved positions for the components drawn in this schematic.
    pub(super) fn reset_component_positions(&mut self, cx: &mut Context<Self>) -> bool {
        let components: Vec<ComponentId> = self
            .diagram()
            .into_iter()
            .flat_map(|d| d.boxes.iter())
            .filter(|b| b.position.is_some())
            .map(|b| b.id)
            .collect();
        if components.is_empty() {
            return false;
        }
        self.run_item_edit(Edit::ResetComponentPositions { components }, cx)
    }

    /// The toolbar of the Schematic page, with the connect hint.
    pub(super) fn schematic_tools(&self, t: &Tokens, cx: &mut Context<Self>) -> Div {
        let read_only = self.is_read_only(cx);
        let picked = self.picked_id().is_some() && !read_only;
        let has_positions = self
            .diagram()
            .is_some_and(|d| d.boxes.iter().any(|b| b.position.is_some()));
        let tool = |id: &'static str, on: bool| {
            let b = Button::new(id).small().label(self.catalog.tr(id));
            let b = if id == "item-tool-connect" && self.connecting.is_some() {
                b.primary()
            } else {
                b.ghost()
            };
            b.disabled(!on)
        };
        h_flex()
            .gap_1()
            .px_3()
            .py_1()
            .child(
                tool("item-tool-component", !self.read_only).on_click(cx.listener(
                    |this, _, window, cx| {
                        this.add_component(window, cx);
                    },
                )),
            )
            .child(
                tool("item-tool-connect", picked).on_click(cx.listener(|this, _, _, cx| {
                    if this.connecting.is_some() {
                        this.cancel_connect(cx);
                    } else {
                        this.begin_connect(cx);
                    }
                })),
            )
            .child(
                tool("item-tool-boundary", picked).on_click(cx.listener(|this, _, _, cx| {
                    this.add_boundary(cx);
                })),
            )
            .child(
                tool("item-tool-rename", picked).on_click(cx.listener(|this, _, window, cx| {
                    if let Some(id) = this.picked_id() {
                        this.begin_rename(ElementRef::Component(id), window, cx);
                    }
                })),
            )
            .child(
                tool("item-tool-delete", picked).on_click(cx.listener(|this, _, _, cx| {
                    this.remove_picked(cx);
                })),
            )
            .child(
                div()
                    .debug_selector(|| "item-tool-auto-layout".to_owned())
                    .child(
                        tool("item-tool-auto-layout", !read_only && has_positions).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.reset_component_positions(cx);
                            }),
                        ),
                    ),
            )
            .when(self.connecting.is_some(), |d| {
                d.child(
                    div()
                        .id("item-connect-hint")
                        .text_xs()
                        .text_color(color(&t.ink_muted))
                        .child(said(self.catalog.tr("item-connect-hint"))),
                )
            })
    }

    /// The data flows and trust boundaries of the picked box, in its panel.
    pub(super) fn edit_panel(&self, t: &Tokens, cx: &mut Context<Self>) -> Div {
        let (ink, muted, line) = (color(&t.ink), color(&t.ink_muted), color(&t.line));
        let (wash, accent, surface) = (color(&t.accent_wash), color(&t.accent), color(&t.surface));
        let (flows, boundaries) = (self.flow_rows(cx), self.boundary_rows(cx));
        let flows = flows.into_iter().enumerate().map(|(n, (id, label))| {
            h_flex()
                .gap_2()
                .py_1()
                .text_xs()
                .border_b_1()
                .border_color(line)
                .child(div().flex_1().child(said(label)))
                .child(
                    Button::new(SharedString::from(format!("item-flow-remove-{n}")))
                        .ghost()
                        .xsmall()
                        .label(self.catalog.tr("item-entry-remove"))
                        .disabled(self.read_only)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.remove_flow(id, cx);
                        })),
                )
        });
        let chips = boundaries
            .into_iter()
            .enumerate()
            .map(|(n, (id, name, on))| {
                let base = if on {
                    styled_chip(wash, accent)
                } else {
                    styled_chip(surface, line)
                };
                base.id(SharedString::from(format!("item-boundary-{n}")))
                    .cursor_pointer()
                    .text_color(if on { ink } else { muted })
                    .child(said(name))
                    .pressable()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.set_member(id, !on, cx);
                    }))
            });
        div()
            .flex()
            .flex_col()
            .gap_2()
            .pt_3()
            .child(
                div()
                    .id("item-panel-flows")
                    .child(section_heading(self.catalog.tr("item-panel-flows"), muted))
                    .children(flows),
            )
            .child(
                div()
                    .id("item-panel-boundaries")
                    .child(section_heading(
                        self.catalog.tr("item-panel-boundaries"),
                        muted,
                    ))
                    .child(h_flex().flex_wrap().gap_1().children(chips)),
            )
    }
}
