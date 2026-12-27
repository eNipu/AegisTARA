//! Relation-backed GPUI inspector dock panel with explain-why and trace-spine navigation (WBX-06, UI-15).

use std::collections::HashSet;
use std::rc::Rc;

use aegis_client::base::{
    BaseField, BaseInfo, BaseMark, base_info, missing_tree_parts, resettable_tree_steps,
};
use aegis_client::commands::Edit;
use aegis_client::i18n::Catalog;
use aegis_client::inspector::inspector_view;
pub use aegis_client::inspector::{
    CauseTarget, InspectorExplain, InspectorField, InspectorRelationRow, InspectorView,
};
use aegis_client::picker::MultiLinkPicker;
use aegis_client::properties::{self, Property, TextField, Value};
use aegis_client::relations::{self, ElementKind, RelationKey};
use aegis_client::review::target_for_selection;
use aegis_client::view::{RiskView, Selection};
use aegis_client::what_if::{WhatIf, if_condition_off};
use aegis_client::workspace::Workspace;
use aegis_model::{ElementId, NodeId, TreeId};
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, AppContext as _, Context, Div, Element as _, Entity, EntityId, FocusHandle,
    InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _, Render, SharedString,
    Stateful, StatefulInteractiveElement as _, Styled as _, Subscription, WeakEntity, Window, div,
    px,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::switch::Switch;
use gpui_component::tooltip::Tooltip;
use gpui_component::{
    ActiveTheme as _, Disableable as _, IconName, Sizable as _, StyledExt as _, h_flex, v_flex,
};

use super::panels::dock_panel;
use super::picker_view::MultiLinkPickerView;
use super::review_thread::ReviewThreadBody;
use super::widgets::{
    HoldsKeyboard as _, Pressable as _, Segment, chip_box, pill_box, said, section_heading,
    segment, segments, tone_pill_colors,
};
use super::workbench::Workbench;
use crate::theme::{Tokens, dark, light};

/// A tooltip with the full text of a chip that may be cut off.
fn tip(text: &str) -> impl Fn(&mut Window, &mut gpui::App) -> gpui::AnyView + 'static {
    let text = SharedString::from(text.to_owned());
    move |window, cx| Tooltip::new(text.clone()).build(window, cx)
}

/// Relation-backed inspector dock panel driven by [`inspector_view`] (WBX-06, UI-15).
pub struct InspectorPanel {
    focus_handle: FocusHandle,
    title: SharedString,
    catalog: Rc<Catalog>,
    workbench: WeakEntity<Workbench>,
    selection: Option<Selection>,
    view: Option<InspectorView>,
    base: Option<BaseInfo>,
    if_off: Option<WhatIf>,
    review: Option<Entity<ReviewThreadBody>>,
    active_picker: Option<(RelationKey, Entity<MultiLinkPickerView>)>,
    /// Open inline text draft: property key, its field, input, subscription.
    text_draft: Option<(String, TextField, Entity<InputState>, Subscription)>,
    light: Tokens,
    dark: Tokens,
}

dock_panel!(InspectorPanel, "InspectorPanel", dock);

impl InspectorPanel {
    /// Creates an empty inspector dock panel.
    pub fn new(
        title: SharedString,
        catalog: Rc<Catalog>,
        workbench: WeakEntity<Workbench>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            title,
            catalog,
            workbench,
            selection: None,
            view: None,
            base: None,
            if_off: None,
            review: None,
            active_picker: None,
            text_draft: None,
            light: light(),
            dark: dark(),
        }
    }

    fn apply_built(
        &mut self,
        sel: Option<Selection>,
        built: Option<InspectorView>,
        cx: &mut Context<Self>,
    ) -> bool {
        let (Some(sel), Some(view)) = (sel, built) else {
            self.selection = None;
            self.view = None;
            self.base = None;
            self.active_picker = None;
            self.review = None;
            cx.notify();
            return false;
        };
        self.view = Some(view);
        let same = self.selection == Some(sel);
        if !same {
            self.selection = Some(sel);
            self.review = Some(cx.new(|cx| {
                ReviewThreadBody::new(
                    target_for_selection(sel),
                    Rc::clone(&self.catalog),
                    self.workbench.clone(),
                    cx,
                )
            }));
            self.active_picker = None;
            self.text_draft = None;
        }
        cx.notify();
        same
    }

    /// Updates the displayed element and inspector view from `ws`, clearing
    /// stale/deleted selections and refreshing an open picker unless `skip` matches it.
    pub fn set_selection(
        &mut self,
        sel: Option<Selection>,
        ws: &Workspace,
        skip: Option<EntityId>,
        cx: &mut Context<Self>,
    ) {
        let built = sel.and_then(|s| inspector_view(ws, s, &self.catalog));
        self.base = sel.and_then(|s| base_info(ws.project(), s));
        self.if_off = match sel {
            Some(Selection::Condition(id)) => if_condition_off(ws, id),
            _ => None,
        };
        if self.apply_built(sel, built, cx)
            && let Some((_, picker)) = &self.active_picker
            && Some(picker.entity_id()) != skip
        {
            picker.update(cx, |p, cx| p.refresh(ws.project(), cx));
        }
    }

    /// What switching the selected condition off would change, when it is on.
    #[must_use]
    pub fn if_switched_off(&self) -> Option<&WhatIf> {
        self.if_off.as_ref()
    }

    /// Switches the selected condition off, as one undoable edit.
    pub fn switch_off(&mut self, cx: &mut Context<Self>) {
        let (Some(Selection::Condition(condition)), Some(wb)) =
            (self.selection, self.workbench.upgrade())
        else {
            return;
        };
        let me = cx.entity_id();
        let edit = aegis_client::commands::Edit::SetConditionPresent {
            condition,
            present: false,
        };
        let applied = wb.update(cx, |w, cx| w.apply_edit_skipping(&edit, Some(me), cx));
        if !applied {
            return;
        }
        let sel = self.selection;
        let (built, off) = wb.read_with(cx, |w, _| {
            let ws = w.workspace();
            (
                sel.and_then(|s| inspector_view(ws, s, &self.catalog)),
                if_condition_off(ws, condition),
            )
        });
        self.if_off = off;
        self.apply_built(sel, built, cx);
    }

    /// How the selected part differs from its template base, if it has one.
    #[must_use]
    pub fn base(&self) -> Option<&BaseInfo> {
        self.base.as_ref()
    }

    /// Sets the field of override `row` back to its base value, as one
    /// undoable edit; `false` when there is no such row or it was refused.
    pub fn reset_to_base(&mut self, row: usize, cx: &mut Context<Self>) -> bool {
        let (Some(o), Some(wb)) = (
            self.base.as_ref().and_then(|b| b.overrides.get(row)),
            self.workbench.upgrade(),
        ) else {
            return false;
        };
        let edit = aegis_client::commands::Edit::ResetToBase {
            link: o.link,
            field: o.field,
        };
        let me = cx.entity_id();
        if !wb.update(cx, |w, cx| w.apply_edit_skipping(&edit, Some(me), cx)) {
            return false;
        }
        let sel = self.selection;
        let (built, base) = wb.read_with(cx, |w, _| {
            let ws = w.workspace();
            (
                sel.and_then(|s| inspector_view(ws, s, &self.catalog)),
                sel.and_then(|s| base_info(ws.project(), s)),
            )
        });
        self.base = base;
        self.apply_built(sel, built, cx);
        true
    }

    /// Opens the inline [`MultiLinkPickerView`] for `key`, refusing in read-only mode.
    pub fn open_picker(&mut self, key: RelationKey, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(from), Some(wb)) = (self.selection, self.workbench.upgrade()) else {
            return;
        };
        if !relations::relation(key)
            .is_some_and(|r| r.link.is_some() && Some(r.from) == ElementKind::kind_of(from))
        {
            return;
        }
        if wb.read(cx).read_only().is_some() {
            wb.update(cx, |w, cx| {
                w.refuse_read_only(cx);
            });
            return;
        }
        let picker = MultiLinkPicker::open(wb.read(cx).workspace().project(), key, from);
        let cat = Rc::clone(&self.catalog);
        let wb_weak = self.workbench.clone();
        let me = cx.weak_entity();
        let view = cx.new(|cx| {
            let mut v = MultiLinkPickerView::from_picker(picker, cat, wb_weak, window, cx);
            v.set_on_close(move |_, cx| {
                let _ = me.update(cx, |this, cx| this.close_picker(cx));
            });
            v
        });
        self.active_picker = Some((key, view));
        cx.notify();
    }

    /// Closes the inline multi-link picker if one is open.
    pub fn close_picker(&mut self, cx: &mut Context<Self>) {
        if self.active_picker.take().is_some() {
            cx.notify();
        }
    }

    /// Opens the inline text editor for the property `key` with `field`,
    /// refusing in read-only mode. Enter applies and Escape cancels, as the
    /// buttons do.
    pub fn begin_text_edit(
        &mut self,
        key: &str,
        field: TextField,
        initial: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(wb) = self.workbench.upgrade()
            && wb.read(cx).read_only().is_some()
        {
            wb.update(cx, |w, cx| {
                w.refuse_read_only(cx);
            });
            return;
        }
        self.text_draft = None;
        let input = cx.new(|cx| InputState::new(window, cx).default_value(initial.to_owned()));
        input.update(cx, |s, cx| {
            s.focus(window, cx);
            s.select_all(window, cx);
        });
        let sub = cx.subscribe_in(&input, window, |this, _, ev: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { .. } = ev {
                this.apply_text_edit(cx);
                // The field is gone; without a new focus no shortcut works.
                window.focus(&this.focus_handle, cx);
            }
        });
        self.text_draft = Some((key.to_owned(), field, input, sub));
        cx.notify();
    }

    /// Applies the open text draft through [`properties::text_edit`] as one
    /// undoable edit; discards the draft when the field no longer resolves.
    pub fn apply_text_edit(&mut self, cx: &mut Context<Self>) {
        let Some((_, field, input, _)) = self.text_draft.take() else {
            return;
        };
        let text = input.read(cx).value().to_string();
        let Some(wb) = self.workbench.upgrade() else {
            cx.notify();
            return;
        };
        let me = cx.entity_id();
        let sel = self.selection;
        let edit = wb.read_with(cx, |w, _| {
            let project = w.workspace().project();
            sel.and_then(|s| properties::text_edit(project, s, field, &text))
        });
        if let Some(edit) = edit {
            wb.update(cx, |w, cx| {
                w.apply_edit_skipping(&edit, Some(me), cx);
            });
        }
        cx.notify();
    }

    /// Discards the open text draft without mutating the workspace.
    pub fn cancel_text_edit(&mut self, cx: &mut Context<Self>) {
        if self.text_draft.take().is_some() {
            cx.notify();
        }
    }

    /// Applies `edit` as one undoable edit, then opens `then` when it applied.
    pub fn run_property_edit(
        &mut self,
        edit: Edit,
        then: Option<Selection>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(wb) = self.workbench.upgrade() else {
            return;
        };
        let me = cx.entity_id();
        let ok = wb.update(cx, |w, cx| w.apply_edit_skipping(&edit, Some(me), cx));
        if ok && let Some(target) = then {
            wb.update(cx, |w, cx| {
                w.open_target_skipping(target, Some(me), window, cx);
            });
        }
    }

    /// The currently inspected element, if any.
    #[must_use]
    pub fn selection(&self) -> Option<Selection> {
        self.selection
    }

    /// Discussion for the selected element.
    pub fn review_thread(&self) -> Option<&Entity<ReviewThreadBody>> {
        self.review.as_ref()
    }

    /// The currently open inline multi-link picker view, if any.
    #[must_use]
    pub fn active_picker(&self) -> Option<&Entity<MultiLinkPickerView>> {
        self.active_picker.as_ref().map(|(_, picker)| picker)
    }

    /// The complete toolkit-independent inspector view model for [`Self::selection`].
    #[must_use]
    pub fn view(&self) -> Option<&InspectorView> {
        self.view.as_ref()
    }

    /// The forward relation rows currently displayed for [`Self::selection`].
    #[must_use]
    pub fn relation_rows(&self) -> &[InspectorRelationRow] {
        self.view.as_ref().map_or(&[], |v| v.relations.as_slice())
    }

    /// The reverse trace-spine neighbour rows currently displayed for [`Self::selection`].
    #[must_use]
    pub fn reverse_relation_rows(&self) -> &[InspectorRelationRow] {
        self.view
            .as_ref()
            .map_or(&[], |v| v.reverse_relations.as_slice())
    }

    /// The explain-why derivation trace and cause targets for [`Self::selection`].
    #[must_use]
    pub fn explain(&self) -> Option<&InspectorExplain> {
        self.view.as_ref().and_then(|v| v.explain.as_ref())
    }

    /// The primary deciding or excluding cause target for [`Self::selection`].
    #[must_use]
    pub fn primary_cause(&self) -> Option<Selection> {
        self.view.as_ref().and_then(|v| v.primary_cause)
    }

    /// Jumps to the primary deciding or excluding cause of [`Self::selection`].
    pub fn go_to_cause(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Selection> {
        let target = self.primary_cause()?;
        self.open_chip(target, window, cx);
        Some(target)
    }

    /// Navigates the workbench and inspector to `target` without double-leasing.
    pub fn navigate_to(&mut self, target: Selection, window: &mut Window, cx: &mut Context<Self>) {
        self.open_chip(target, window, cx);
    }

    /// Creates a bypass fragment tree for the currently inspected control from
    /// the workbench's latest live tree or node selection.
    pub fn create_bypass_from_selection(&mut self, cx: &mut Context<Self>) -> bool {
        let (Some(Selection::Control(control)), Some(wb)) =
            (self.selection, self.workbench.upgrade())
        else {
            return false;
        };
        let my_id = cx.entity_id();
        let ok = wb.update(cx, |w, cx| {
            w.create_bypass_from_selection_skipping(control, Some(my_id), cx)
        });
        let built = inspector_view(
            wb.read(cx).workspace(),
            Selection::Control(control),
            &self.catalog,
        );
        self.apply_built(Some(Selection::Control(control)), built, cx);
        ok
    }

    fn open_chip(&mut self, target: Selection, window: &mut Window, cx: &mut Context<Self>) {
        let Some(wb) = self.workbench.upgrade() else {
            return;
        };
        let my_id = cx.entity_id();
        wb.update(cx, |w, cx| {
            w.open_target_skipping(target, Some(my_id), window, cx);
        });
        let built = inspector_view(wb.read(cx).workspace(), target, &self.catalog);
        self.apply_built(Some(target), built, cx);
    }

    fn render_cause_chip(
        &self,
        prefix: &str,
        ix: usize,
        cause: &CauseTarget,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let target = cause.target;
        let (muted, fg) = (cx.theme().muted_foreground, cx.theme().foreground);
        chip_box(cx.theme())
            .id(SharedString::from(format!("{prefix}-{ix}")))
            .text_color(fg)
            .cursor_pointer()
            .when(!cause.role.is_empty(), |d| {
                d.child(
                    div()
                        .flex_shrink_0()
                        .text_color(muted)
                        .child(said(format!("{}:", cause.role))),
                )
            })
            .when(!cause.visual_id.is_empty(), |d| {
                d.child(
                    div()
                        .flex_shrink_0()
                        .text_color(muted)
                        .child(said(cause.visual_id.clone())),
                )
            })
            .child(div().min_w_0().truncate().child(said(cause.label.clone())))
            .max_w_full()
            .tooltip(tip(&cause.label))
            .pressable()
            .on_click(cx.listener(move |this, _, window, cx| {
                this.open_chip(target, window, cx);
            }))
    }

    fn render_header(&self, view: &InspectorView, cx: &mut Context<Self>) -> Div {
        let (border, muted, fg) = (
            cx.theme().border,
            cx.theme().muted_foreground,
            cx.theme().foreground,
        );
        let badge = view.excluded_reason.as_ref().map(|reason| {
            let tip = SharedString::from(reason.clone());
            chip_box(cx.theme())
                .id("inspector-excluded-badge")
                .text_color(muted)
                .child(said(self.catalog.tr("grid-excluded-badge")))
                .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
        });
        let meta = h_flex()
            .flex_wrap()
            .gap_1p5()
            .text_xs()
            .text_color(muted)
            .when(!view.visual_id.is_empty(), |d| {
                d.child(said(view.visual_id.clone()))
            })
            .when(!view.kind.is_empty(), |d| d.child(said(view.kind.clone())))
            .children(badge);
        let title = div()
            .text_base()
            .font_semibold()
            .text_color(fg)
            .child(said(view.name.clone()));
        let excl_causes: Vec<_> = view
            .exclusion_causes
            .iter()
            .enumerate()
            .map(|(ix, c)| self.render_cause_chip("inspector-excl-cause", ix, c, cx))
            .collect();
        v_flex()
            .gap_1()
            .pb_2()
            .border_b_1()
            .border_color(border)
            .child(meta)
            .child(title)
            .when(!view.systems.is_empty(), |d| {
                let text = format!(
                    "{}: {}",
                    self.catalog.tr("inspector-used-in"),
                    view.systems.join(", ")
                );
                d.child(div().text_xs().text_color(muted).child(said(text)))
            })
            .when(!view.changed.is_empty(), |d| {
                d.child(
                    div()
                        .text_xs()
                        .text_color(muted)
                        .child(said(view.changed.clone())),
                )
            })
            .when(!view.description.is_empty(), |d| {
                d.child(
                    div()
                        .text_xs()
                        .text_color(fg)
                        .child(said(view.description.clone())),
                )
            })
            .when(!excl_causes.is_empty(), |d| {
                d.child(h_flex().flex_wrap().gap_1().children(excl_causes))
            })
    }

    fn render_fields(&self, fields: &[InspectorField], cx: &Context<Self>) -> Stateful<Div> {
        let is_dark = cx.theme().mode.is_dark();
        let tokens = if is_dark { &self.dark } else { &self.light };
        let (muted, fg) = (cx.theme().muted_foreground, cx.theme().foreground);
        let rows = fields.iter().map(|f| {
            let val = match f.tone {
                Some(tone) => {
                    let (bg, pill_fg) = tone_pill_colors(tone, is_dark, tokens);
                    pill_box(bg, pill_fg).child(said(f.value.clone()))
                }
                None => div()
                    .flex_1()
                    .min_w_0()
                    .text_right()
                    .text_xs()
                    .text_color(fg)
                    .child(said(f.value.clone())),
            };
            h_flex()
                .justify_between()
                .items_start()
                .gap_2()
                .child(
                    div()
                        .max_w(px(130.))
                        .flex_shrink_0()
                        .text_xs()
                        .text_color(muted)
                        .child(said(f.label.clone())),
                )
                .child(val)
        });
        v_flex()
            .id("inspector-fields")
            .debug_selector(|| String::from("inspector-fields"))
            .gap_1p5()
            .child(section_heading(self.catalog.tr("inspector-details"), muted))
            .children(rows)
    }

    /// Restores the missing part identified by its base link.
    pub fn readd_base_part(&self, link: ElementId, cx: &mut Context<Self>) {
        if let Some(wb) = self.workbench.upgrade() {
            let edit = Edit::ReaddBasePart {
                pack: wb.read(cx).library().clone(),
                link,
                language: self.catalog.language(),
            };
            self.apply_structural_reset(edit, cx);
        }
    }

    /// Resets a local step in the specified inherited tree.
    pub fn reset_own_tree_step(&self, tree: TreeId, node: NodeId, cx: &mut Context<Self>) {
        self.apply_structural_reset(Edit::ResetOwnTreeStep { tree, node }, cx);
    }

    fn apply_structural_reset(&self, edit: Edit, cx: &mut Context<Self>) {
        let workbench = self.workbench.clone();
        // Release the inspector lease before the workbench refreshes it.
        cx.defer(move |cx| {
            if let Some(wb) = workbench.upgrade() {
                wb.update(cx, |w, cx| w.apply_edit(&edit, cx));
            }
        });
    }

    #[allow(clippy::too_many_lines)]
    fn render_base(
        &self,
        info: &BaseInfo,
        read_only: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let (muted, fg) = (cx.theme().muted_foreground, cx.theme().foreground);
        let c = &self.catalog;
        let template = self.workbench.upgrade().map_or_else(
            || info.template.clone(),
            |wb| wb.read(cx).template_name(&info.template),
        );
        let from = c.tr_with(
            "inspector-base-from",
            &[("template", &template), ("version", &info.version)],
        );
        let state = c.tr(match info.mark {
            BaseMark::Inherited => "inspector-base-inherited",
            BaseMark::Overridden => "inspector-base-overridden",
        });
        let none = c.tr("inspector-base-none");
        let rows: Vec<_> = info
            .overrides
            .iter()
            .enumerate()
            .map(|(i, o)| {
                let label = c.tr(match o.field {
                    BaseField::Name => "base-field-name",
                    BaseField::Gate => "base-field-gate",
                    BaseField::AttackType => "base-field-attack-type",
                    BaseField::Properties => "base-field-properties",
                    BaseField::Kind => "base-field-kind",
                    BaseField::Category => "base-field-category",
                });
                let base = o.base.as_deref().unwrap_or(&none);
                let local = o.local.as_deref().unwrap_or(&none);
                let text = format!("{label}: {base} \u{2192} {local}");
                let button = (!read_only).then(|| {
                    Button::new(SharedString::from(format!("inspector-base-reset-{i}")))
                        .ghost()
                        .xsmall()
                        .label(c.tr("inspector-base-reset"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.reset_to_base(i, cx);
                        }))
                });
                h_flex()
                    .justify_between()
                    .items_center()
                    .gap_2()
                    .child(div().text_xs().text_color(fg).child(said(text)))
                    .children(button)
            })
            .collect();
        let mut missing = HashSet::new();
        let mut steps = Vec::new();
        let tree = match self.selection {
            Some(Selection::Tree(tree)) => Some(tree),
            _ => None,
        };
        if !read_only && let (Some(tree), Some(wb)) = (tree, self.workbench.upgrade()) {
            let w = wb.read(cx);
            let project = w.workspace().project();
            missing.extend(
                missing_tree_parts(project, w.library(), tree)
                    .into_iter()
                    .map(|l| l.id),
            );
            steps = resettable_tree_steps(project, tree);
        }
        let removed: Vec<_> = info
            .removed
            .iter()
            .zip(&info.removed_links)
            .map(|(name, &link)| {
                let line = c.tr_with("inspector-base-removed", &[("name", name)]);
                let button = missing.contains(&link).then(|| {
                    Button::new(SharedString::from(format!("inspector-base-readd-{link}")))
                        .ghost()
                        .xsmall()
                        .label(c.tr("inspector-base-reset"))
                        .on_click(cx.listener(move |this, _, _, cx| this.readd_base_part(link, cx)))
                });
                h_flex()
                    .justify_between()
                    .gap_2()
                    .child(div().text_xs().text_color(muted).child(said(line)))
                    .children(button)
            })
            .collect();
        let own_steps: Vec<_> = tree
            .into_iter()
            .flat_map(|tree| steps.iter().map(move |(node, name)| (tree, *node, name)))
            .map(|(tree, node, name)| {
                let line = c.tr_with("inspector-base-added", &[("name", name)]);
                let button = Button::new(SharedString::from(format!("inspector-base-own-{node}")))
                    .ghost()
                    .xsmall()
                    .label(c.tr("inspector-base-reset"))
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.reset_own_tree_step(tree, node, cx)),
                    );
                h_flex()
                    .justify_between()
                    .gap_2()
                    .child(div().text_xs().text_color(muted).child(said(line)))
                    .child(button)
            })
            .collect();
        let own = (info.own > 0).then(|| {
            let line = c.tr_with("inspector-base-own", &[("count", &info.own.to_string())]);
            div().text_xs().text_color(muted).child(said(line))
        });
        v_flex()
            .id("inspector-base")
            .debug_selector(|| String::from("inspector-base"))
            .gap_1p5()
            .child(section_heading(c.tr("inspector-base-title"), muted))
            .child(div().text_xs().text_color(fg).child(said(from)))
            .child(div().text_xs().text_color(muted).child(said(state)))
            .children(rows)
            .children(removed)
            .children(own)
            .children(own_steps)
    }

    fn render_if_off(
        &self,
        what: &WhatIf,
        read_only: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let (muted, fg) = (cx.theme().muted_foreground, cx.theme().foreground);
        let n = what.changes.len();
        let summary = if n == 0 {
            self.catalog.tr("inspector-if-off-none")
        } else {
            self.catalog
                .tr_with("inspector-if-off-some", &[("n", &n.to_string())])
        };
        let label = |r: &Option<RiskView>| {
            r.as_ref()
                .map_or_else(|| self.catalog.tr("not-rated"), |r| r.label.clone())
        };
        let rows = what.changes.iter().map(|c| {
            div().text_xs().text_color(fg).child(said(format!(
                "{}: {} → {}",
                c.name,
                label(&c.residual.0),
                label(&c.residual.1)
            )))
        });
        let button = Button::new("inspector-switch-off")
            .ghost()
            .xsmall()
            .label(self.catalog.tr("inspector-switch-off"))
            .disabled(read_only)
            .on_click(cx.listener(|this, _, _, cx| this.switch_off(cx)));
        v_flex()
            .id("inspector-if-off")
            .gap_1p5()
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .child(section_heading(self.catalog.tr("inspector-if-off"), muted))
                    .child(button),
            )
            .child(div().text_xs().text_color(fg).child(said(summary)))
            .children(rows)
    }

    fn render_explain(
        &self,
        explain: &InspectorExplain,
        has_primary: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let (muted, fg) = (cx.theme().muted_foreground, cx.theme().foreground);
        let go_btn = has_primary.then(|| {
            Button::new("inspector-go-to-cause")
                .ghost()
                .xsmall()
                .icon(IconName::ExternalLink)
                .label(self.catalog.tr("cmd-go-to-cause"))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.go_to_cause(window, cx);
                }))
        });
        let head = h_flex()
            .justify_between()
            .items_center()
            .gap_1()
            .child(section_heading(
                self.catalog.tr("inspector-explain-why"),
                muted,
            ))
            .children(go_btn);
        let lines = explain
            .lines
            .iter()
            .map(|l| div().text_xs().text_color(fg).child(said(l.clone())));
        let causes: Vec<_> = explain
            .causes
            .iter()
            .enumerate()
            .map(|(ix, c)| self.render_cause_chip("inspector-cause", ix, c, cx))
            .collect();
        v_flex()
            .gap_1p5()
            .child(head)
            .children(lines)
            .when(!causes.is_empty(), |d| {
                d.child(h_flex().flex_wrap().gap_1().children(causes))
            })
    }

    fn render_row(
        &self,
        prefix: &str,
        row_ix: usize,
        row: &InspectorRelationRow,
        read_only: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let key = row.key;
        let active_view = row
            .editable
            .then(|| {
                self.active_picker
                    .as_ref()
                    .filter(|(k, _)| *k == key)
                    .map(|(_, view)| view.clone())
            })
            .flatten();
        let is_active = active_view.is_some();
        let create_btn = (prefix == "inspector" && key == RelationKey::CONTROL_BYPASS).then(|| {
            let can_create = !read_only
                && self
                    .workbench
                    .upgrade()
                    .is_some_and(|wb| wb.read(cx).last_tree_selection().is_some());
            Button::new("inspector-create-bypass-from-selection")
                .ghost()
                .xsmall()
                .label(self.catalog.tr("create-bypass-from-selection"))
                .disabled(!can_create)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.create_bypass_from_selection(cx);
                }))
        });
        let edit_btn = row.editable.then(|| {
            Button::new(("inspector-edit", row_ix))
                .ghost()
                .xsmall()
                .icon(IconName::ExternalLink)
                .tooltip(self.catalog.tr("picker-edit-links"))
                .accessibility_label(format!(
                    "{}: {}",
                    self.catalog.tr("picker-edit-links"),
                    row.label
                ))
                .disabled(read_only)
                .on_click(cx.listener(move |this, _, window, cx| {
                    if is_active {
                        this.close_picker(cx);
                    } else {
                        this.open_picker(key, window, cx);
                    }
                }))
        });
        let (muted, fg) = (cx.theme().muted_foreground, cx.theme().foreground);
        let chips = row.chips.iter().enumerate().map(|(ix, chip)| {
            let target = chip.target;
            let id = SharedString::from(format!("{prefix}-chip-{row_ix}-{ix}"));
            chip_box(cx.theme())
                .id(id)
                .text_color(fg)
                .cursor_pointer()
                .when(!chip.visual_id.is_empty(), |d| {
                    d.child(
                        div()
                            .flex_shrink_0()
                            .text_color(muted)
                            .child(said(chip.visual_id.clone())),
                    )
                })
                .child(div().min_w_0().truncate().child(said(chip.label.clone())))
                .max_w_full()
                .tooltip(tip(&chip.label))
                .pressable()
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.open_chip(target, window, cx);
                }))
        });
        let label = div()
            .flex_1()
            .text_xs()
            .text_color(muted)
            .child(said(row.label.clone()));
        let head = h_flex()
            .justify_between()
            .gap_1()
            .child(label)
            .children(create_btn)
            .children(edit_btn);
        v_flex()
            .gap_1()
            .child(head)
            .child(h_flex().flex_wrap().gap_1().children(chips))
            .children(active_view)
    }

    /// The field of the open text draft with its buttons, when the draft is
    /// for `key`.
    fn text_editor(&self, key: &str, cx: &mut Context<Self>) -> Option<Div> {
        let (_, _, input, _) = self.text_draft.as_ref().filter(|(k, ..)| k == key)?;
        let field = div().debug_selector(|| String::from("inspector-text-field"));
        let editor = h_flex()
            .w_full()
            .gap_1()
            .items_center()
            .child(field.flex_1().min_w_0().child(Input::new(input).small()))
            .child(
                Button::new(SharedString::from(format!("prop-apply-{key}")))
                    .ghost()
                    .xsmall()
                    .label(self.catalog.tr("grid-apply"))
                    .on_click(cx.listener(|this, _, _, cx| this.apply_text_edit(cx))),
            )
            .child(
                Button::new(SharedString::from(format!("prop-cancel-{key}")))
                    .ghost()
                    .xsmall()
                    .label(self.catalog.tr("app-settings-cancel"))
                    .on_click(cx.listener(|this, _, _, cx| this.cancel_text_edit(cx))),
            );
        Some(editor)
    }

    /// The editable values of the selection (242): choices as segments, text
    /// as an inline editor, lists with remove and add.
    fn render_properties(
        &self,
        props: &[Property],
        read_only: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let is_dark = cx.theme().mode.is_dark();
        let tokens = if is_dark { &self.dark } else { &self.light };
        let (muted, fg) = (cx.theme().muted_foreground, cx.theme().foreground);
        let rows = props.iter().map(|p| {
            let label = div()
                .max_w(px(130.))
                .flex_shrink_0()
                .text_xs()
                .text_color(muted)
                .child(said(p.label.clone()));
            let body: AnyElement = match &p.value {
                // A binary choice (yes/no, present/holds) uses the library
                // Switch; `items[0]` is the "on" option by construction in
                // `properties::Builder::switch`.
                Value::Choice(items)
                    if items.len() == 2 && items.iter().all(|i| i.tone.is_none()) =>
                {
                    let key = p.key.clone();
                    let label = p.label.clone();
                    let edit_on = items[0].edit.clone();
                    let edit_off = items[1].edit.clone();
                    let me = cx.weak_entity();
                    let sw = Switch::new(SharedString::from(format!("prop-switch-{key}")))
                        .small()
                        .checked(items[0].on)
                        .accessibility_label(label)
                        .disabled(read_only)
                        .on_change(move |&on, window, cx| {
                            let edit = if on {
                                edit_on.clone()
                            } else {
                                edit_off.clone()
                            };
                            if let Some(this) = me.upgrade() {
                                this.update(cx, |this, cx| {
                                    this.run_property_edit(edit, None, window, cx);
                                });
                            }
                        });
                    h_flex().child(sw).into_any()
                }
                Value::Choice(items) | Value::Toggles(items) => {
                    let key = p.key.clone();
                    let chips = items
                        .iter()
                        .enumerate()
                        .map(|(ix, item)| {
                            let edit = item.edit.clone();
                            let seg = segment(
                                SharedString::from(format!("prop-{key}-{ix}")),
                                item.label.clone(),
                                if item.on {
                                    Segment::Current
                                } else {
                                    Segment::Other
                                },
                                tokens,
                            );
                            let seg = match item.tone {
                                Some(tone) => {
                                    let (bg, pill_fg) = tone_pill_colors(tone, is_dark, tokens);
                                    seg.bg(bg).text_color(pill_fg)
                                }
                                None => seg,
                            };
                            seg.when(!read_only, |d| {
                                d.on_click(cx.listener(move |this, _, window, cx| {
                                    this.run_property_edit(edit.clone(), None, window, cx);
                                }))
                            })
                            .into_any()
                        })
                        .collect::<Vec<_>>();
                    // Long labels wrap in a narrow inspector.
                    segments(tokens)
                        .flex_shrink(1.)
                        .min_w_0()
                        .child(h_flex().min_w_0().flex_wrap().gap_1().children(chips))
                        .into_any()
                }
                Value::Text { text, field, .. } => {
                    let key = p.key.clone();
                    let field = *field;
                    let text = text.clone();
                    if let Some(editor) = self.text_editor(&key, cx) {
                        editor.into_any()
                    } else {
                        let shown = if text.is_empty() {
                            self.catalog.tr("property-unset")
                        } else {
                            text.clone()
                        };
                        h_flex()
                            .gap_1()
                            .items_center()
                            .min_w_0()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_xs()
                                    .text_color(fg)
                                    .child(said(shown)),
                            )
                            .when(!read_only, |d| {
                                d.child(
                                    Button::new(SharedString::from(format!("prop-edit-{key}")))
                                        .ghost()
                                        .xsmall()
                                        .label(self.catalog.tr("inspector-edit"))
                                        .accessibility_label(format!(
                                            "{}: {}",
                                            self.catalog.tr("inspector-edit"),
                                            p.label
                                        ))
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.begin_text_edit(&key, field, &text, window, cx);
                                        })),
                                )
                            })
                            .into_any()
                    }
                }
                Value::List { items, add } => {
                    let key = p.key.clone();
                    let add_field = *add;
                    let rows = items
                        .iter()
                        .enumerate()
                        .map(|(ix, (text, edit))| {
                            let edit = edit.clone();
                            h_flex()
                                .gap_1()
                                .items_center()
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_xs()
                                        .text_color(fg)
                                        .child(said(text.clone())),
                                )
                                .child(
                                    Button::new(SharedString::from(format!("prop-{key}-rm-{ix}")))
                                        .ghost()
                                        .xsmall()
                                        .label(self.catalog.tr("property-remove"))
                                        .disabled(read_only)
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.run_property_edit(edit.clone(), None, window, cx);
                                        })),
                                )
                        })
                        .collect::<Vec<_>>();
                    let add_key = format!("{key}-add");
                    v_flex()
                        .gap_1()
                        .children(rows)
                        .children(self.text_editor(&add_key, cx))
                        .when(!read_only, |d| {
                            d.child(
                                Button::new(SharedString::from(format!("prop-add-{key}")))
                                    .ghost()
                                    .xsmall()
                                    .label(self.catalog.tr("property-add-text"))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.begin_text_edit(&add_key, add_field, "", window, cx);
                                    })),
                            )
                        })
                        .into_any()
                }
            };
            // While it is edited a text has the whole width, under its label.
            let editing = self.text_draft.as_ref().is_some_and(|(key, ..)| {
                *key == p.key || key.strip_suffix("-add") == Some(p.key.as_str())
            });
            div()
                .flex()
                .map(|d| match editing {
                    true => d.flex_col(),
                    false => d.justify_between().items_start(),
                })
                .gap_2()
                .child(label)
                .child(body)
        });
        v_flex()
            .id("inspector-properties")
            .debug_selector(|| String::from("inspector-properties"))
            .gap_1p5()
            .child(section_heading(
                self.catalog.tr("inspector-properties"),
                muted,
            ))
            .children(rows)
    }

    /// The whole-element commands of the selection (242), as buttons. Built at
    /// render time because their edits carry fresh IDs.
    fn render_commands(&self, read_only: bool, cx: &mut Context<Self>) -> Option<Div> {
        let sel = self.selection?;
        let wb = self.workbench.upgrade()?;
        let catalog = Rc::clone(&self.catalog);
        let cmds = wb.read_with(cx, |w, _| {
            properties::commands(w.workspace().project(), sel, &catalog)
        });
        if cmds.is_empty() {
            return None;
        }
        let muted = cx.theme().muted_foreground;
        let buttons = cmds
            .iter()
            .enumerate()
            .map(|(ix, c)| {
                let edit = c.edit.clone();
                let then = c.then;
                Button::new(SharedString::from(format!("inspector-cmd-{ix}-{}", c.key)))
                    .ghost()
                    .xsmall()
                    .label(self.catalog.tr(c.key))
                    .disabled(read_only)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.run_property_edit(edit.clone(), then, window, cx);
                    }))
            })
            .collect::<Vec<_>>();
        Some(
            v_flex()
                .gap_1p5()
                .child(section_heading(self.catalog.tr("inspector-actions"), muted))
                .child(h_flex().flex_wrap().gap_1().children(buttons)),
        )
    }
}

impl Render for InspectorPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let root = v_flex()
            .id("inspector-panel")
            .holds_keyboard(&self.focus_handle)
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                if this.text_draft.is_some() && ev.keystroke.key == "escape" {
                    this.cancel_text_edit(cx);
                    window.focus(&this.focus_handle, cx);
                }
            }))
            .size_full()
            .overflow_y_scroll()
            .p_3()
            .gap_3()
            .text_sm();
        let Some(view) = self.view.as_ref() else {
            return root
                .text_color(cx.theme().muted_foreground)
                .child(said(self.catalog.tr("workbench-inspector-empty")));
        };
        let read_only = self
            .workbench
            .upgrade()
            .is_some_and(|wb| wb.read(cx).read_only().is_some());
        let header = self.render_header(view, cx);
        let shared_note = view.shared_note.as_ref().map(|note| {
            div()
                .id("inspector-shared-step-note")
                .debug_selector(|| String::from("inspector-shared-step-note"))
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .border_1()
                .border_color(cx.theme().border)
                .rounded_md()
                .px_2()
                .py_1()
                .child(said(note.clone()))
        });
        let fields = (!view.fields.is_empty()).then(|| self.render_fields(&view.fields, cx));
        let props = (!view.properties.is_empty())
            .then(|| self.render_properties(&view.properties, read_only, cx));
        let cmds = self.render_commands(read_only, cx);
        let base = self
            .base
            .as_ref()
            .map(|b| self.render_base(b, read_only, cx));
        let explain = view
            .explain
            .as_ref()
            .map(|ex| self.render_explain(ex, view.primary_cause.is_some(), cx));
        let if_off = self
            .if_off
            .as_ref()
            .map(|w| self.render_if_off(w, read_only, cx));
        let fwd_rows: Vec<_> = view
            .relations
            .iter()
            .enumerate()
            .map(|(ix, row)| self.render_row("inspector", ix, row, read_only, cx))
            .collect();
        let rev_rows: Vec<_> = view
            .reverse_relations
            .iter()
            .enumerate()
            .map(|(ix, row)| self.render_row("inspector-rev", ix, row, read_only, cx))
            .collect();
        let muted = cx.theme().muted_foreground;
        root.child(header)
            .children(shared_note)
            .children(fields)
            .children(props)
            .children(cmds)
            .children(base)
            .children(explain)
            .children(if_off)
            .children(self.review.clone())
            .when(!fwd_rows.is_empty(), |d| {
                let head = section_heading(self.catalog.tr("inspector-relations"), muted);
                d.child(v_flex().gap_2().child(head).children(fwd_rows))
            })
            .when(!rev_rows.is_empty(), |d| {
                let head = section_heading(self.catalog.tr("inspector-used-by"), muted);
                d.child(v_flex().gap_2().child(head).children(rev_rows))
            })
    }
}
