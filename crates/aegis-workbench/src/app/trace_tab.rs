//! Traceability matrix tab (`239`, TRC-04): one row per threat scenario with
//! what it traces to, and how much of each link is covered. The rows come from
//! `aegis_client::traceability`; this view only draws them.

use aegis_client::i18n::Catalog;
use aegis_client::traceability::{TraceRow, Traceability};
use gpui::prelude::FluentBuilder as _;
use gpui::{
    Context, FocusHandle, InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _,
    Render, SharedString, StatefulInteractiveElement as _, Styled as _, WeakEntity, Window, div,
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
            catalog,
            workbench,
            light: light(),
            dark: dark(),
        }
    }

    /// Replaces the matrix after the project changed.
    pub fn set_matrix(
        &mut self,
        project_name: SharedString,
        matrix: Traceability,
        cx: &mut Context<Self>,
    ) {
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

    /// Opens the threat of row `row` in its table.
    pub fn open_row(&mut self, row: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(target) = self.matrix.rows.get(row).map(|r| r.target) else {
            return;
        };
        self.selected = Some(row);
        cx.notify();
        let wb = self.workbench.clone();
        // The workbench may refresh this tab while it opens the threat.
        window.defer(cx, move |window, cx| {
            let _ = wb.update(cx, |w, cx| w.open_target(target, window, cx));
        });
    }

    fn on_key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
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
        let crumbs = [self.project_name.clone(), self.title.clone()];
        v_flex()
            .id("trace-tab")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key))
            .size_full()
            .bg(color(&t.sidebar))
            .text_color(color(&t.ink))
            .child(breadcrumb_bar(&crumbs, None, &t))
            .child(
                h_flex()
                    .flex_wrap()
                    .gap_1()
                    .px_3()
                    .py_2()
                    .children(coverage),
            )
            .child(header)
            .child(
                div()
                    .id("trace-rows")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .children(rows),
            )
    }
}
