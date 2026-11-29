//! Traceability matrix tab (`239`, TRC-04): one row per threat scenario with
//! what it traces to, and how much of each link is covered. The rows come from
//! `aegis_client::traceability`; this view only draws them.

use aegis_canvas::{Item, Paint, Point};
use aegis_client::i18n::Catalog;
use aegis_client::report::ScreenGraph;
use aegis_client::traceability::{TraceRow, Traceability};
use aegis_client::view::Selection;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Bounds, Context, FocusHandle, InteractiveElement as _, IntoElement, KeyDownEvent,
    ParentElement as _, PathBuilder, Pixels, Render, SharedString, StatefulInteractiveElement as _,
    Styled as _, WeakEntity, Window, canvas, div, point, px,
};
use gpui_component::{ActiveTheme as _, StyledExt as _, h_flex, v_flex};
use std::rc::Rc;

use super::color;
use super::panels::dock_panel;
use super::widgets::{breadcrumb_bar, styled_chip};
use super::workbench::Workbench;
use crate::theme::{Tokens, dark, light};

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

/// The matrix with its coverage numbers.
pub struct TraceTab {
    focus_handle: FocusHandle,
    title: SharedString,
    project_name: SharedString,
    matrix: Traceability,
    selected: Option<usize>,
    graph: ScreenGraph,
    graph_mode: bool,
    /// The graph box whose chain is lit: its column and element.
    lit: Option<(usize, Selection)>,
    catalog: Rc<Catalog>,
    workbench: WeakEntity<Workbench>,
    light: Tokens,
    dark: Tokens,
}

dock_panel!(TraceTab, "TraceTab");

impl TraceTab {
    /// Builds the tab showing `matrix`.
    pub fn new(
        title: SharedString,
        project_name: SharedString,
        matrix: Traceability,
        graph: ScreenGraph,
        catalog: Rc<Catalog>,
        workbench: WeakEntity<Workbench>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            title,
            project_name,
            matrix,
            selected: None,
            graph,
            graph_mode: false,
            lit: None,
            catalog,
            workbench,
            light: light(),
            dark: dark(),
        }
    }

    /// Replaces the matrix and the graph after the project changed.
    pub fn set_matrix(
        &mut self,
        project_name: SharedString,
        matrix: Traceability,
        graph: ScreenGraph,
        cx: &mut Context<Self>,
    ) {
        self.graph = graph;
        if self.lit_box().is_none() {
            self.lit = None;
        }
        self.project_name = project_name;
        self.selected = self.selected.filter(|&r| r < matrix.rows.len());
        self.matrix = matrix;
        cx.notify();
    }

    /// The matrix shown.
    #[must_use]
    pub fn matrix(&self) -> &Traceability {
        &self.matrix
    }

    /// The highlighted row.
    #[must_use]
    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    /// The graph drawn in graph mode.
    #[must_use]
    pub fn graph(&self) -> &ScreenGraph {
        &self.graph
    }

    /// Whether the graph is shown instead of the matrix.
    #[must_use]
    pub fn graph_mode(&self) -> bool {
        self.graph_mode
    }

    /// Switches between the matrix and the graph.
    pub fn set_graph_mode(&mut self, on: bool, cx: &mut Context<Self>) {
        self.graph_mode = on;
        cx.notify();
    }

    /// The number of the box whose chain is lit.
    #[must_use]
    pub fn lit_box(&self) -> Option<u32> {
        let (column, element) = self.lit?;
        let at = self
            .graph
            .boxes
            .iter()
            .position(|(c, e, _)| (*c, *e) == (column, element))?;
        u32::try_from(at).ok()
    }

    /// Lights the chain through box `at`; the lit box again puts it out.
    pub fn light_box(&mut self, at: u32, cx: &mut Context<Self>) {
        let clicked = self.graph.boxes.get(at as usize).map(|(c, e, _)| (*c, *e));
        self.lit = if self.lit == clicked { None } else { clicked };
        cx.notify();
    }

    /// Opens the element of box `at` in its table.
    pub fn open_box(&mut self, at: u32, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((_, target, _)) = self.graph.boxes.get(at as usize) {
            self.open(*target, window, cx);
        }
    }

    /// Per column, how many boxes are on the lit chain and how many there are.
    #[must_use]
    pub fn column_counts(&self) -> Vec<(usize, usize)> {
        let on = self.lit_box().map(|at| self.graph.graph.chain(at));
        let mut counts = vec![(0, 0); self.graph.titles.len()];
        for (i, (column, _, _)) in self.graph.boxes.iter().enumerate() {
            if let Some(count) = counts.get_mut(*column) {
                count.1 += 1;
                if on.as_ref().is_none_or(|on| on.get(i) == Some(&true)) {
                    count.0 += 1;
                }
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

    /// Opens the threat of row `row` in its table.
    pub fn open_row(&mut self, row: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(target) = self.matrix.rows.get(row).map(|r| r.target) else {
            return;
        };
        self.selected = Some(row);
        cx.notify();
        self.open(target, window, cx);
    }

    /// The graph: curves painted under one positioned div per box.
    fn render_graph(&self, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let list = self.graph.graph.render(self.lit_box());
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
            let (_, _, label) = self.graph.boxes.get(i as usize)?;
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
                    .child(label.clone())
                    .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, window, cx| {
                        if ev.click_count() == 2 {
                            this.open_box(i, window, cx);
                        } else {
                            this.light_box(i, cx);
                        }
                    })),
            )
        });
        let size = self.graph.graph.size();
        // A column's box width and gap, as the layout measures them.
        let config = aegis_canvas::GraphConfig::default();
        let titles = self
            .graph
            .titles
            .iter()
            .zip(self.column_counts())
            .enumerate()
            .map(|(c, (title, (on, all)))| {
                let count = if self.lit.is_some() {
                    format!("{title} {on}/{all}")
                } else {
                    format!("{title} {all}")
                };
                div()
                    .absolute()
                    .left(px(c as f32 * (config.box_w + config.gap_x)))
                    .top_0()
                    .w(px(config.box_w))
                    .overflow_hidden()
                    .text_xs()
                    .font_semibold()
                    .child(count)
            });
        div()
            .id("trace-graph")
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
        if self.graph_mode {
            self.on_graph_key(ev.keystroke.key.as_str(), window, cx);
            return;
        }
        let last = self.matrix.rows.len().checked_sub(1);
        match ev.keystroke.key.as_str() {
            "down" => self.selected = last.map(|l| self.selected.map_or(0, |r| (r + 1).min(l))),
            "up" => self.selected = last.map(|_| self.selected.map_or(0, |r| r.saturating_sub(1))),
            "enter" => {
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
        let Some(last) = self.graph.boxes.len().checked_sub(1) else {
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
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = if cx.theme().is_dark() {
            &self.dark
        } else {
            &self.light
        }
        .clone();
        let coverage = self.matrix.coverage.iter().map(|c| {
            styled_chip(color(&t.surface), color(&t.line)).child(format!(
                "{}: {}/{}",
                self.catalog.tr(c.label),
                c.covered,
                c.total
            ))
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
                    cell.flex_grow(1.0).child(text)
                }))
        };
        let header = line(HEADERS.map(|key| self.catalog.tr(key)))
            .font_semibold()
            .text_color(color(&t.ink_muted))
            .border_b_1()
            .border_color(color(&t.line_strong));
        let rows = self.matrix.rows.iter().enumerate().map(|(i, row)| {
            line(cells(row).map(str::to_owned))
                .id(("trace-row", i))
                .cursor_pointer()
                .border_b_1()
                .border_color(color(&t.line))
                .when(self.selected == Some(i), |d| d.bg(color(&t.accent_wash)))
                .on_click(cx.listener(move |this, _, window, cx| this.open_row(i, window, cx)))
        });
        let mode_chip = |id: &'static str, key: &str, on: bool| {
            let base = if on {
                styled_chip(color(&t.accent_wash), color(&t.accent))
            } else {
                styled_chip(color(&t.surface), color(&t.line))
            };
            base.id(id).cursor_pointer().child(self.catalog.tr(key))
        };
        let modes = h_flex()
            .gap_1()
            .px_3()
            .pt_2()
            .child(
                mode_chip(
                    "trace-mode-matrix",
                    "workbench-trace-matrix",
                    !self.graph_mode,
                )
                .on_click(cx.listener(|this, _, _, cx| this.set_graph_mode(false, cx))),
            )
            .child(
                mode_chip("trace-mode-graph", "workbench-trace-graph", self.graph_mode)
                    .on_click(cx.listener(|this, _, _, cx| this.set_graph_mode(true, cx))),
            );
        let body = if self.graph_mode {
            vec![self.render_graph(&t, cx)]
        } else {
            vec![
                header.into_any_element(),
                div()
                    .id("trace-rows")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .children(rows)
                    .into_any_element(),
            ]
        };
        let crumbs = [self.project_name.clone(), self.title.clone()];
        v_flex()
            .id("trace-tab")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key))
            .size_full()
            .bg(color(&t.sidebar))
            .text_color(color(&t.ink))
            .child(breadcrumb_bar(&crumbs, None, &t))
            .child(modes)
            .child(
                h_flex()
                    .flex_wrap()
                    .gap_1()
                    .px_3()
                    .py_2()
                    .children(coverage),
            )
            .children(body)
    }
}
