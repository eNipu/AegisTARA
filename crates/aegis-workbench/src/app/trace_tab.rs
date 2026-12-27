//! Traceability matrix tab (`239`, TRC-04): one row per threat scenario with
//! what it traces to, and how much of each link is covered. The rows come from
//! `aegis_client::traceability`; this view only draws them.

use aegis_canvas::{Item, Paint, Point};
use aegis_client::i18n::Catalog;
use aegis_client::pages::{Choice, Comparison, DiffKind};
use aegis_client::report::ScreenGraph;
use aegis_client::systems::SystemView;
use aegis_client::traceability::{TraceRow, Traceability};
use aegis_client::view::Selection;
use aegis_model::ElementId;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, AppContext as _, Bounds, Context, Entity, FocusHandle, InteractiveElement as _,
    IntoElement, KeyDownEvent, ParentElement as _, PathBuilder, Pixels, Render, ScrollHandle,
    SharedString, StatefulInteractiveElement as _, Styled as _, WeakEntity, Window, canvas, div,
    point, px,
};
use gpui_component::button::Button;
use gpui_component::{
    ActiveTheme as _, Disableable as _, Selectable as _, Sizable as _, StyledExt as _, h_flex,
    v_flex,
};
use std::{collections::HashMap, rc::Rc};

use super::color;
use super::external_refs_editor::ExternalRefsEditor;
use super::panels::dock_panel;
use super::trace_links_editor::TraceLinksEditor;
use super::widgets::{HoldsKeyboard as _, Pressable as _, breadcrumb_bar, said, styled_chip};
use super::workbench::Workbench;
use crate::theme::{Tokens, dark, light};

#[path = "requirements_editor.rs"]
mod requirements_editor;
use requirements_editor::RequirementsEditor;

#[cfg(test)]
#[path = "../../tests/support/trace_graph_frame.rs"]
mod trace_graph_frame;

/// Column header message IDs, in the order of [`cells`].
const HEADERS: [&str; 7] = [
    "workbench-trace-threat",
    "workbench-trace-damages",
    "workbench-trace-tree",
    "workbench-trace-goals",
    "workbench-trace-requirements",
    "workbench-trace-claim",
    "workbench-trace-controls",
];

fn cells(row: &TraceRow) -> [&str; 7] {
    [
        &row.threat,
        &row.damages,
        &row.tree,
        &row.goals,
        &row.requirements,
        &row.claim,
        &row.controls,
    ]
}

/// The matrix, the graph and their system filter for the current project.
pub(super) struct TraceView {
    pub(super) matrix: Traceability,
    pub(super) graph: ScreenGraph,
    pub(super) view: SystemView,
    pub(super) choices: Vec<Choice<ElementId>>,
    pub(super) totals: Vec<usize>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TraceMode {
    Matrix,
    Graph,
    Requirements,
    ExternalRefs,
    TraceLinks,
}

/// The matrix with its coverage numbers.
pub struct TraceTab {
    focus_handle: FocusHandle,
    title: SharedString,
    project_name: SharedString,
    selected: Option<usize>,
    view: TraceView,
    requirements_editor: Entity<RequirementsEditor>,
    mode: TraceMode,
    external_refs: Option<Entity<ExternalRefsEditor>>,
    trace_links: Option<Entity<TraceLinksEditor>>,
    graph_scroll: ScrollHandle,
    /// The graph box whose chain is lit: its column and element.
    lit: Option<(usize, Selection)>,
    baseline: Option<String>,
    marks: HashMap<(usize, Selection), &'static str>,
    catalog: Rc<Catalog>,
    workbench: WeakEntity<Workbench>,
    light: Tokens,
    dark: Tokens,
}

dock_panel!(TraceTab, "TraceTab");

impl TraceTab {
    /// Builds the tab showing `view`.
    pub(super) fn new(
        title: SharedString,
        project_name: SharedString,
        view: TraceView,
        catalog: Rc<Catalog>,
        workbench: WeakEntity<Workbench>,
        cx: &mut Context<Self>,
    ) -> Self {
        let requirements_editor =
            cx.new(|cx| RequirementsEditor::new(catalog.clone(), workbench.clone(), cx));
        Self {
            focus_handle: cx.focus_handle(),
            title,
            project_name,
            selected: None,
            view,
            requirements_editor,
            mode: TraceMode::Matrix,
            external_refs: None,
            trace_links: None,
            graph_scroll: ScrollHandle::new(),
            lit: None,
            baseline: None,
            marks: HashMap::new(),
            catalog,
            workbench,
            light: light(),
            dark: dark(),
        }
    }

    /// Updates the baseline overlay independently of the graph layout.
    pub(super) fn set_comparison(
        &mut self,
        comparison: Option<&Comparison>,
        cx: &mut Context<Self>,
    ) {
        let baseline = comparison.map(|c| c.baseline.as_str());
        let mut marks = HashMap::new();
        for line in comparison.into_iter().flat_map(|c| &c.lines) {
            let Some(target) = line.target else {
                continue;
            };
            if line.change == DiffKind::Risk {
                if matches!(target, Selection::Threat(_)) {
                    marks.entry((2, target)).or_insert("trace-baseline-risk");
                }
                continue;
            }
            let mark = match line.change {
                DiffKind::Added => "trace-baseline-added",
                DiffKind::Changed => "trace-baseline-changed",
                _ => continue,
            };
            let column = match target {
                Selection::Damage(_) => 0,
                Selection::Threat(_) => 1,
                Selection::Goal(_) | Selection::Claim(_) => 3,
                Selection::Control(_) => 4,
                _ => continue,
            };
            marks.insert((column, target), mark);
            if column == 1 && line.change == DiffKind::Added {
                marks.insert((2, target), mark);
            }
        }
        if self.baseline_name() != baseline || self.marks != marks {
            self.baseline = baseline.map(str::to_owned);
            self.marks = marks;
            cx.notify();
        }
    }

    /// The baseline shown in the graph banner, if a comparison is active.
    #[must_use]
    pub fn baseline_name(&self) -> Option<&str> {
        self.baseline.as_deref()
    }

    /// The Fluent label key for a marked box in the current graph.
    #[must_use]
    pub fn baseline_mark(&self, column: usize, target: Selection) -> Option<&'static str> {
        let mark = self.marks.get(&(column, target)).copied()?;
        self.graph()
            .boxes
            .iter()
            .any(|(c, t, _)| (*c, *t) == (column, target))
            .then_some(mark)
    }

    /// Replaces the matrix and the graph after the project changed.
    pub(super) fn set_view(
        &mut self,
        project_name: SharedString,
        view: TraceView,
        cx: &mut Context<Self>,
    ) {
        self.replace_view(view);
        self.project_name = project_name;
        cx.notify();
    }

    /// The matrix shown.
    #[must_use]
    pub fn matrix(&self) -> &Traceability {
        &self.view.matrix
    }

    /// The highlighted row.
    #[must_use]
    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    /// The graph drawn in graph mode.
    #[must_use]
    pub fn graph(&self) -> &ScreenGraph {
        &self.view.graph
    }

    /// The current system filter.
    #[must_use]
    pub fn system_view(&self) -> &SystemView {
        &self.view.view
    }

    /// Changes the system filter for this tab.
    pub fn set_system_view(&mut self, view: SystemView, cx: &mut Context<Self>) {
        if view == *self.system_view() {
            return;
        }
        if let Some(wb) = self.workbench.upgrade() {
            let view = wb.read(cx).trace_view(&view);
            self.replace_view(view);
            cx.notify();
        }
    }

    fn replace_view(&mut self, view: TraceView) {
        let row = self.selected.and_then(|r| self.view.matrix.rows.get(r));
        let threat = row.map(|r| r.target);
        self.view = view;
        let mut rows = self.view.matrix.rows.iter();
        self.selected = threat.and_then(|t| rows.position(|r| r.target == t));
        if self.lit_box().is_none() {
            self.lit = None;
        }
    }

    /// Whether the graph is shown instead of the matrix.
    #[must_use]
    pub fn graph_mode(&self) -> bool {
        self.mode == TraceMode::Graph
    }

    /// Switches between the matrix and the graph.
    pub fn set_graph_mode(&mut self, on: bool, cx: &mut Context<Self>) {
        self.mode = if on {
            TraceMode::Graph
        } else {
            TraceMode::Matrix
        };
        cx.notify();
    }

    /// Whether the external references editor is shown.
    #[must_use]
    pub fn external_refs_mode(&self) -> bool {
        self.mode == TraceMode::ExternalRefs
    }

    /// Switches to the external references editor, initializing it on first use.
    pub fn set_external_refs_mode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.mode = TraceMode::ExternalRefs;
        self.ensure_external_refs_editor(window, cx);
        cx.notify();
    }

    /// The external references editor child, once opened.
    #[must_use]
    pub fn external_refs_editor(&self) -> Option<&Entity<ExternalRefsEditor>> {
        self.external_refs.as_ref()
    }

    fn ensure_external_refs_editor(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> &Entity<ExternalRefsEditor> {
        let catalog = Rc::clone(&self.catalog);
        let wb = self.workbench.clone();
        self.external_refs
            .get_or_insert_with(|| cx.new(|cx| ExternalRefsEditor::new(catalog, wb, window, cx)))
    }

    fn show_trace_links(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.mode = TraceMode::TraceLinks;
        if self.trace_links.is_none() {
            let catalog = Rc::clone(&self.catalog);
            let wb = self.workbench.clone();
            self.trace_links = Some(cx.new(|cx| TraceLinksEditor::new(catalog, wb, window, cx)));
        }
        cx.notify();
    }

    /// The record editor hosted in this tab.
    pub fn requirements_editor(&self) -> &Entity<RequirementsEditor> {
        &self.requirements_editor
    }

    /// Shows the requirements and verification records.
    pub fn show_requirements(&mut self, cx: &mut Context<Self>) {
        self.mode = TraceMode::Requirements;
        cx.notify();
    }

    /// The number of the box whose chain is lit.
    #[must_use]
    pub fn lit_box(&self) -> Option<u32> {
        let (column, element) = self.lit?;
        let at = self
            .graph()
            .boxes
            .iter()
            .position(|(c, e, _)| (*c, *e) == (column, element))?;
        u32::try_from(at).ok()
    }

    /// Lights the chain through box `at`; the lit box again puts it out.
    pub fn light_box(&mut self, at: u32, cx: &mut Context<Self>) {
        let clicked = self
            .graph()
            .boxes
            .get(at as usize)
            .map(|(c, e, _)| (*c, *e));
        self.lit = if self.lit == clicked { None } else { clicked };
        cx.notify();
    }

    /// Opens the element of box `at` in its table.
    pub fn open_box(&mut self, at: u32, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((_, target, _)) = self.graph().boxes.get(at as usize) {
            self.open(*target, window, cx);
        }
    }

    /// Per column, the visible or lit box count and the all-project total.
    #[must_use]
    pub fn column_counts(&self) -> Vec<(usize, usize)> {
        let graph = self.graph();
        let on = self.lit_box().map(|at| graph.graph.chain(at));
        let mut counts: Vec<_> = self.view.totals.iter().map(|&total| (0, total)).collect();
        for (i, (column, _, _)) in graph.boxes.iter().enumerate() {
            if on.as_ref().is_none_or(|on| on.get(i) == Some(&true)) {
                counts[*column].0 += 1;
            }
        }
        counts
    }

    fn open(&mut self, target: Selection, window: &mut Window, cx: &mut Context<Self>) {
        let wb = self.workbench.clone();
        // The workbench may refresh this tab while it opens the element.
        window.defer(cx, move |window, cx| {
            let _ = wb.update(cx, |w, cx| w.open_target(target, window, cx));
        });
    }

    /// Captures the current graph and prompts to save it as a standalone SVG.
    pub fn export_svg(&self, window: &mut Window, cx: &mut Context<Self>) {
        if self.mode != TraceMode::Graph {
            return;
        }
        let graph = &self.graph().graph;
        let svg = aegis_canvas::to_svg(
            &graph.render(self.lit_box()),
            graph.size(),
            &aegis_canvas::SvgOptions::light(),
        );
        let wb = self.workbench.clone();
        let source = cx.entity_id();
        window.defer(cx, move |window, cx| {
            let _ = wb.update(cx, |w, cx| {
                if w.trace_tab().is_some_and(|tab| tab.entity_id() == source) {
                    w.export_trace_svg(svg, window, cx);
                }
            });
        });
    }

    fn export_button(&self, cx: &mut Context<Self>) -> Button {
        let hosted = self
            .workbench
            .upgrade()
            .is_some_and(|w| w.read(cx).hosted_status().is_some());
        let button = Button::new("trace-export-svg")
            .xsmall()
            .label(self.catalog.tr("workbench-trace-export-svg"))
            .disabled(hosted)
            .on_click(cx.listener(|this, _, window, cx| this.export_svg(window, cx)));
        if hosted {
            button.tooltip(self.catalog.tr("workbench-trace-export-hosted"))
        } else {
            button
        }
    }

    /// Opens the threat of row `row` in its table.
    pub fn open_row(&mut self, row: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(target) = self.view.matrix.rows.get(row).map(|r| r.target) else {
            return;
        };
        self.selected = Some(row);
        cx.notify();
        self.open(target, window, cx);
    }

    fn system_picker(&self, cx: &mut Context<Self>) -> AnyElement {
        let view = self.system_view();
        let all = Button::new("trace-systems-all")
            .xsmall()
            .label(self.catalog.tr("report-all-systems"))
            .selected(view.is_all())
            .toggled(view.is_all())
            .on_click(cx.listener(|this, _, _, cx| this.set_system_view(SystemView::all(), cx)));
        let systems = self.view.choices.iter().map(|choice| {
            let id = choice.id;
            let checked = view.contains(id);
            Button::new(format!("trace-system-{id}"))
                .xsmall()
                .label(format!("{} {}", choice.visual_id, choice.name))
                .selected(checked)
                .toggled(checked)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.set_system_view(this.system_view().toggled(id), cx);
                }))
        });
        h_flex()
            .flex_wrap()
            .gap_1()
            .px_3()
            .pt_2()
            .child(
                div()
                    .text_xs()
                    .child(said(self.catalog.tr("workbench-trace-system-filter"))),
            )
            .child(all)
            .children(systems)
            .into_any_element()
    }

    /// The graph: curves painted under one positioned div per box.
    fn render_graph(&self, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let graph = self.graph();
        let list = graph.graph.render(self.lit_box());
        let paint = |p: Paint| match p {
            Paint::Accent => color(&t.accent),
            Paint::AccentWash => color(&t.accent_wash),
            Paint::Panel => color(&t.surface),
            _ => color(&t.line_strong),
        };
        let curves: Vec<_> = list
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Curve {
                    from,
                    c1,
                    c2,
                    to,
                    stroke,
                } => Some(([*from, *c1, *c2, *to], paint(stroke.paint), stroke.width)),
                _ => None,
            })
            .collect();
        let edges = canvas(
            |_, _, _| {},
            move |bounds: Bounds<Pixels>, (), window, _| {
                let at = |p: Point| point(bounds.origin.x + px(p.x), bounds.origin.y + px(p.y));
                for &([from, c1, c2, to], stroke, width) in &curves {
                    let mut path = PathBuilder::stroke(px(width.max(1.0)));
                    path.move_to(at(from));
                    path.cubic_bezier_to(at(to), at(c1), at(c2));
                    if let Ok(path) = path.build() {
                        window.paint_path(path, stroke);
                    }
                }
            },
        )
        .size_full()
        .absolute()
        .top_0()
        .left_0();
        let boxes: Vec<_> = list
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Rect {
                    rect,
                    fill,
                    node: Some(i),
                    ..
                } => Some((*i, *rect, *fill == Some(Paint::AccentWash))),
                _ => None,
            })
            .collect();
        let boxes = boxes.into_iter().filter_map(|(i, rect, lit)| {
            let (column, target, label) = graph.boxes.get(i as usize)?;
            let mark = self.marks.get(&(*column, *target));
            Some(
                div()
                    .id(("trace-box", i as usize))
                    .absolute()
                    .left(px(rect.origin.x))
                    .top(px(rect.origin.y))
                    .w(px(rect.size.w))
                    .h(px(rect.size.h))
                    .overflow_hidden()
                    .px_1()
                    .rounded_sm()
                    .border_1()
                    .border_color(color(if lit { &t.accent } else { &t.line_strong }))
                    .bg(color(if lit { &t.accent_wash } else { &t.surface }))
                    .text_xs()
                    .cursor_pointer()
                    .when_some(mark, |d, key| {
                        d.child(div().truncate().child(said(label.clone())))
                            .child(div().font_semibold().child(said(self.catalog.tr(key))))
                    })
                    .when(mark.is_none(), |d| d.child(said(label.clone())))
                    .pressable()
                    .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, window, cx| {
                        window.focus(&this.focus_handle, cx);
                        if ev.click_count() == 2 {
                            this.open_box(i, window, cx);
                        } else {
                            this.light_box(i, cx);
                        }
                    })),
            )
        });
        let size = graph.graph.size();
        // A column's box width and gap, as the layout measures them.
        let config = aegis_canvas::GraphConfig::default();
        let titles = graph
            .titles
            .iter()
            .zip(self.column_counts())
            .enumerate()
            .map(|(c, (title, (on, all)))| {
                h_flex()
                    .absolute()
                    .left(px(c as f32 * (config.box_w + config.gap_x)))
                    .top_0()
                    .w(px(config.box_w))
                    .overflow_hidden()
                    .text_xs()
                    .font_semibold()
                    .gap_1()
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .truncate()
                            .child(said(title.clone())),
                    )
                    .child(div().flex_shrink_0().child(said(format!("{on}/{all}"))))
            });
        div()
            .id("trace-graph")
            .track_scroll(&self.graph_scroll)
            .flex_1()
            .min_h_0()
            .overflow_scroll()
            .p_3()
            .child(
                div()
                    .relative()
                    .w(px(size.w))
                    .h(px(size.h))
                    .child(edges)
                    .children(titles)
                    .children(boxes),
            )
            .into_any_element()
    }

    fn on_key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(
            self.mode,
            TraceMode::Requirements | TraceMode::ExternalRefs | TraceMode::TraceLinks
        ) {
            return;
        }
        if self.mode == TraceMode::Graph {
            if self.focus_handle.is_focused(window) {
                self.on_graph_key(ev.keystroke.key.as_str(), window, cx);
            }
            return;
        }
        let last = self.view.matrix.rows.len().checked_sub(1);
        match ev.keystroke.key.as_str() {
            "down" => self.selected = last.map(|l| self.selected.map_or(0, |r| (r + 1).min(l))),
            "up" => self.selected = last.map(|_| self.selected.map_or(0, |r| r.saturating_sub(1))),
            // On a button in the page, Enter is for that button.
            "enter" if self.focus_handle.is_focused(window) => {
                if let Some(row) = self.selected {
                    self.open_row(row, window, cx);
                }
            }
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }
}

impl TraceTab {
    /// Up and down walk the boxes, Enter opens the lit one, Escape puts the
    /// chain out.
    fn on_graph_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(last) = self.graph().boxes.len().checked_sub(1) else {
            return;
        };
        let last = u32::try_from(last).unwrap_or(u32::MAX);
        match (key, self.lit_box()) {
            ("down", None) => self.light_box(0, cx),
            ("down", Some(a)) if a < last => self.light_box(a + 1, cx),
            ("up", Some(a)) if a > 0 => self.light_box(a - 1, cx),
            ("enter", Some(a)) => self.open_box(a, window, cx),
            ("escape", Some(_)) => {
                self.lit = None;
                cx.notify();
            }
            _ => return,
        }
        cx.stop_propagation();
    }
}

impl Render for TraceTab {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = if cx.theme().is_dark() {
            &self.dark
        } else {
            &self.light
        }
        .clone();
        let coverage = self.view.matrix.coverage.iter().map(|c| {
            styled_chip(color(&t.surface), color(&t.line)).child(said(format!(
                "{}: {}/{}",
                self.catalog.tr(c.label),
                c.covered,
                c.total
            )))
        });
        // The threat column is wider than the ID columns.
        let line = |texts: [String; 7]| {
            h_flex()
                .w_full()
                .items_start()
                .gap_2()
                .px_3()
                .py_1()
                .children(texts.into_iter().enumerate().map(|(i, text)| {
                    let cell = div().min_w_0().text_xs();
                    let cell = if i == 0 {
                        cell.flex_basis(gpui::relative(0.28))
                    } else {
                        cell.flex_basis(gpui::relative(0.12))
                    };
                    cell.flex_grow(1.0).child(said(text))
                }))
        };
        let header = line(HEADERS.map(|key| self.catalog.tr(key)))
            .font_semibold()
            .text_color(color(&t.ink_muted))
            .border_b_1()
            .border_color(color(&t.line_strong));
        let rows = self.view.matrix.rows.iter().enumerate().map(|(i, row)| {
            line(cells(row).map(str::to_owned))
                .id(("trace-row", i))
                .cursor_pointer()
                .border_b_1()
                .border_color(color(&t.line))
                .when(self.selected == Some(i), |d| d.bg(color(&t.accent_wash)))
                .pressable()
                .on_click(cx.listener(move |this, _, window, cx| this.open_row(i, window, cx)))
        });
        let mode_chip = |id: &'static str, key: &str, on: bool| {
            let base = if on {
                styled_chip(color(&t.accent_wash), color(&t.accent))
            } else {
                styled_chip(color(&t.surface), color(&t.line))
            };
            base.id(id)
                .debug_selector(|| id.into())
                .cursor_pointer()
                .child(said(self.catalog.tr(key)))
        };
        let graph = self.mode == TraceMode::Graph;
        let modes = h_flex()
            .gap_1()
            .px_3()
            .pt_2()
            .child(
                mode_chip(
                    "trace-mode-matrix",
                    "workbench-trace-matrix",
                    self.mode == TraceMode::Matrix,
                )
                .pressable()
                .on_click(cx.listener(|this, _, _, cx| this.set_graph_mode(false, cx))),
            )
            .child(
                mode_chip("trace-mode-graph", "workbench-trace-graph", graph)
                    .on_click(cx.listener(|this, _, _, cx| this.set_graph_mode(true, cx))),
            )
            .child(
                mode_chip(
                    "trace-mode-requirements",
                    "requirements",
                    self.mode == TraceMode::Requirements,
                )
                .pressable()
                .on_click(cx.listener(|this, _, _, cx| this.show_requirements(cx))),
            )
            .child(
                mode_chip(
                    "trace-mode-external-refs",
                    "section-external-refs",
                    self.mode == TraceMode::ExternalRefs,
                )
                .pressable()
                .on_click(cx.listener(|this, _, window, cx| {
                    this.set_external_refs_mode(window, cx);
                })),
            )
            .child(
                mode_chip(
                    "trace-mode-links",
                    "section-trace-links",
                    self.mode == TraceMode::TraceLinks,
                )
                .debug_selector(|| "trace-mode-links".into())
                .pressable()
                .on_click(cx.listener(|this, _, window, cx| this.show_trace_links(window, cx))),
            );
        let body = match self.mode {
            TraceMode::Requirements => vec![self.requirements_editor.clone().into_any_element()],
            TraceMode::Graph => vec![self.render_graph(&t, cx)],
            TraceMode::ExternalRefs => self
                .external_refs
                .iter()
                .cloned()
                .map(IntoElement::into_any_element)
                .collect(),
            TraceMode::TraceLinks => self
                .trace_links
                .iter()
                .cloned()
                .map(IntoElement::into_any_element)
                .collect(),
            TraceMode::Matrix => vec![
                header.into_any_element(),
                div()
                    .id("trace-rows")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .children(rows)
                    .into_any_element(),
            ],
        };
        let crumbs = [self.project_name.clone(), self.title.clone()];
        v_flex()
            .id("trace-tab")
            .holds_keyboard(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key))
            .size_full()
            .bg(color(&t.sidebar))
            .text_color(color(&t.ink))
            .child(breadcrumb_bar(&crumbs, None, &t))
            // Attached after `rows` is consumed so the closure can borrow `cx` mutably.
            .child(modes.when(graph, |d| d.child(self.export_button(cx))))
            .when(graph || self.mode == TraceMode::Matrix, |d| {
                d.child(self.system_picker(cx))
            })
            .when(graph, |d| {
                d.children(self.baseline_name().map(|name| {
                    div().px_3().pt_2().text_xs().child(said(
                        self.catalog
                            .tr_with("versions-compared-with", &[("name", name)]),
                    ))
                }))
            })
            .when(self.mode == TraceMode::Matrix, |d| {
                d.child(
                    h_flex()
                        .flex_wrap()
                        .gap_1()
                        .px_3()
                        .py_2()
                        .children(coverage),
                )
            })
            .children(body)
    }
}
