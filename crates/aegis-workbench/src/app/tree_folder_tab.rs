//! Read-only list and table views of an Attack Trees folder.

use std::{rc::Rc, sync::Arc};

use aegis_client::i18n::Catalog;
use aegis_client::review::target_for_selection;
use aegis_client::table::TableRow;
use aegis_client::view::{ColumnKind, ExpandedColumnSpec, Selection};
use gpui::prelude::FluentBuilder as _;
use gpui::{
    Context, Div, FocusHandle, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, WeakEntity, Window,
    div, px,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::{
    ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _, StyledExt as _, h_flex,
    v_flex,
};

use super::color;
use super::panels::dock_panel;
use super::table_tab::{cell_box, excluded_stripe, with_tip};
use super::widgets::{HoldsKeyboard as _, Pressable as _, pill_box, said};
use super::workbench::Workbench;
use super::{review_state::OpenTargets, table_chrome::notes_chip};
use crate::theme::{Tokens, dark, light};

pub(super) struct TreeFolderView {
    pub lines: Vec<SharedString>,
    pub mode: bool,
    pub columns: Vec<ExpandedColumnSpec>,
    pub rows: Vec<TableRow>,
}

/// The Attack Trees folder in one explorer scope.
pub struct TreeFolderTab {
    focus_handle: FocusHandle,
    title: SharedString,
    view: TreeFolderView,
    chooser_open: bool,
    notes_only: bool,
    open_targets: OpenTargets,
    _review_sub: Option<Subscription>,
    catalog: Rc<Catalog>,
    workbench: WeakEntity<Workbench>,
}

dock_panel!(TreeFolderTab, "TreeFolderTab");

impl TreeFolderTab {
    pub(super) fn new(
        title: SharedString,
        view: TreeFolderView,
        catalog: Rc<Catalog>,
        workbench: WeakEntity<Workbench>,
        cx: &mut Context<Self>,
    ) -> Self {
        let review_sub = workbench.upgrade().map(|wb| {
            cx.observe(&wb, |tab, wb, cx| {
                tab.set_open_review_targets(wb.read(cx).open_review_targets().clone(), cx);
            })
        });
        Self {
            focus_handle: cx.focus_handle(),
            title,
            view,
            chooser_open: false,
            notes_only: false,
            open_targets: Default::default(),
            _review_sub: review_sub,
            catalog,
            workbench,
        }
    }

    pub(super) fn set(
        &mut self,
        title: SharedString,
        view: TreeFolderView,
        cx: &mut Context<Self>,
    ) {
        self.title = title;
        self.view = view;
        cx.notify();
    }

    /// Whether the folder is in Table mode.
    #[must_use]
    pub fn table_mode(&self) -> bool {
        self.view.mode
    }

    /// The projected tree rows in Table mode.
    #[must_use]
    pub fn rows(&self) -> &[TableRow] {
        &self.view.rows
    }

    /// Restricts the tree table to rows with unresolved review threads.
    pub fn set_notes_only(&mut self, on: bool, cx: &mut Context<Self>) {
        self.notes_only = on;
        cx.notify();
    }

    pub(super) fn set_open_review_targets(&mut self, targets: OpenTargets, cx: &mut Context<Self>) {
        if !Arc::ptr_eq(&self.open_targets, &targets) {
            self.open_targets = targets;
            if self.notes_only && self.view.mode {
                cx.notify();
            }
        }
    }

    /// Rows displayed in tree table mode.
    pub fn displayed_rows(&self) -> impl Iterator<Item = &TableRow> {
        self.view.rows.iter().filter(|row| {
            !self.notes_only
                || row
                    .target
                    .is_some_and(|target| self.open_targets.contains(&target_for_selection(target)))
        })
    }

    /// The visible column keys, in display order.
    pub fn visible_keys(&self) -> impl Iterator<Item = &str> {
        self.visible_columns().map(|column| column.key.as_str())
    }

    /// Opens a tree or condition using the workbench's usual navigation.
    pub fn open_row_target(&self, target: Selection, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(wb) = self.workbench.upgrade() {
            wb.update(cx, |w, cx| w.open_target(target, window, cx));
        }
    }

    fn visible_columns(&self) -> impl Iterator<Item = &ExpandedColumnSpec> {
        self.view.columns.iter().filter(|column| column.visible)
    }

    fn edit_preferences(
        &self,
        edit: impl FnOnce(&mut Workbench, &mut Context<Workbench>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let wb = self.workbench.clone();
        cx.defer(move |cx| {
            if let Some(wb) = wb.upgrade() {
                wb.update(cx, edit);
            }
        });
    }

    fn toolbar(&self, cx: &mut Context<Self>) -> Div {
        let modes = [
            (false, "tree-table-list-mode"),
            (true, "tree-table-table-mode"),
        ];
        h_flex()
            .flex_shrink_0()
            .gap_1()
            .p_2()
            .children(modes.map(|(enabled, label)| {
                Button::new(label)
                    .small()
                    .label(self.catalog.tr(label))
                    .when(self.view.mode == enabled, |b| b.primary())
                    .on_click(cx.listener(move |tab, _, _, cx| {
                        tab.edit_preferences(move |w, cx| w.set_tree_table_mode(enabled, cx), cx);
                    }))
            }))
            .when(self.view.mode, |bar| {
                bar.child(
                    notes_chip(&self.catalog, self.notes_only).on_click(
                        cx.listener(|tab, _, _, cx| tab.set_notes_only(!tab.notes_only, cx)),
                    ),
                )
                .child(
                    Button::new("tree-table-columns")
                        .small()
                        .label(self.catalog.tr("grid-columns"))
                        .on_click(cx.listener(|tab, _, _, cx| {
                            tab.chooser_open = !tab.chooser_open;
                            cx.notify();
                        })),
                )
            })
    }

    fn chooser(&self, cx: &mut Context<Self>) -> Div {
        h_flex()
            .flex_shrink_0()
            .flex_wrap()
            .gap_1()
            .px_2()
            .pb_2()
            .children(self.view.columns.iter().enumerate().map(|(index, column)| {
                let key = column.key.clone();
                let visible = column.visible;
                let mark = if visible { "✓" } else { "○" };
                Button::new(("tree-table-column", index))
                    .small()
                    .label(format!("{mark} {}", column.tooltip))
                    .disabled(column.kind == ColumnKind::Id)
                    .on_click(cx.listener(move |tab, _, _, cx| {
                        let key = key.clone();
                        tab.edit_preferences(
                            move |w, cx| w.set_tree_table_column_visible(&key, !visible, cx),
                            cx,
                        );
                    }))
            }))
            .child(
                Button::new("tree-table-reset")
                    .small()
                    .label(self.catalog.tr("grid-columns-reset"))
                    .on_click(cx.listener(|tab, _, _, cx| {
                        tab.edit_preferences(Workbench::reset_tree_table_columns, cx);
                    })),
            )
    }

    fn table(&self, tokens: &Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let line = color(&tokens.line);
        let raised = color(&tokens.raised);
        let muted = color(&tokens.ink_muted);
        let accent = color(&tokens.accent);
        let width: f32 = 4.
            + self
                .visible_columns()
                .map(|c| f32::from(c.width))
                .sum::<f32>();
        let header = h_flex()
            .flex_shrink_0()
            .items_stretch()
            .bg(raised)
            .border_b_1()
            .border_color(line)
            .text_xs()
            .font_semibold()
            .text_color(muted)
            .child(div().w(px(4.)).flex_shrink_0())
            .children(self.visible_columns().enumerate().map(|(index, column)| {
                let computed = column.kind == ColumnKind::Computed;
                let tip = if computed {
                    format!(
                        "{} · {}",
                        column.tooltip,
                        self.catalog.tr("grid-computed-tip")
                    )
                } else {
                    column.tooltip.clone()
                };
                let title = div()
                    .min_w_0()
                    .flex_1()
                    .truncate()
                    .child(said(column.heading.clone()));
                let cell = cell_box(column.width, line)
                    .id(("tree-table-header", index))
                    .py_1p5()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(title)
                    .when(computed, |c| {
                        c.child(Icon::new(IconName::Asterisk).xsmall())
                    });
                with_tip(cell, &tip)
            }));

        v_flex()
            .id("tree-table-scroll")
            .flex_1()
            .min_h_0()
            .overflow_scroll()
            .child(
                v_flex()
                    .w(px(width))
                    .min_w_full()
                    .flex_shrink_0()
                    .child(header)
                    .when(self.displayed_rows().next().is_none(), |t| {
                        t.child(
                            div()
                                .p_4()
                                .text_color(muted)
                                .child(said(self.catalog.tr("workbench-list-empty"))),
                        )
                    })
                    .children(self.displayed_rows().enumerate().map(|(row_index, row)| {
                        let link = if row.excluded { muted } else { accent };
                        h_flex()
                            .id(("tree-table-row", row_index))
                            .flex_shrink_0()
                            .items_stretch()
                            .border_b_1()
                            .border_color(line)
                            .when(row.excluded, |el| el.text_color(muted))
                            .child(excluded_stripe(row.excluded, tokens))
                            .children(self.visible_columns().zip(&row.cells).enumerate().map(
                                |(index, (column, cell))| {
                                    let computed = column.kind == ColumnKind::Computed;
                                    let mut el = cell_box(column.width, line)
                                        .id(("tree-table-cell", index))
                                        .py_1()
                                        .when(computed, |el| el.bg(raised).text_color(muted));
                                    if matches!(column.key.as_str(), "id" | "name")
                                        && let Some(target) = row.target
                                    {
                                        el = el
                                            .text_color(link)
                                            .cursor_pointer()
                                            .pressable()
                                            .on_click(cx.listener(move |tab, _, window, cx| {
                                                tab.open_row_target(target, window, cx);
                                            }));
                                    }
                                    if column.kind == ColumnKind::Id {
                                        el = with_tip(
                                            el,
                                            row.excluded_reason.as_deref().unwrap_or(""),
                                        );
                                    }
                                    if cell.chips.is_empty() {
                                        return el.child(said(cell.text.clone()));
                                    }
                                    let chips = cell.chips.iter().enumerate().map(|(i, chip)| {
                                        let target = chip.target;
                                        let text = if chip.visual_id.is_empty() {
                                            &chip.label
                                        } else {
                                            &chip.visual_id
                                        };
                                        let pill = pill_box(raised, link)
                                            .id(("tree-table-condition", i))
                                            .border_1()
                                            .border_color(line)
                                            .cursor_pointer()
                                            .child(said(text.clone()))
                                            .pressable()
                                            .on_click(cx.listener(move |tab, _, window, cx| {
                                                cx.stop_propagation();
                                                tab.open_row_target(target, window, cx);
                                            }));
                                        with_tip(pill, &chip.label)
                                    });
                                    el.child(h_flex().flex_wrap().gap_1().children(chips))
                                },
                            ))
                    })),
            )
    }
}

impl Render for TreeFolderTab {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = if cx.theme().is_dark() {
            dark()
        } else {
            light()
        };
        let body = if self.view.mode {
            self.table(&tokens, cx).into_any_element()
        } else {
            v_flex()
                .id("tree-folder-list")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p_3()
                .gap_1()
                .text_color(cx.theme().muted_foreground)
                .children(
                    self.view
                        .lines
                        .iter()
                        .map(|line| div().child(said(line.clone()))),
                )
                .into_any_element()
        };
        v_flex()
            .id("tree-folder")
            .holds_keyboard(&self.focus_handle)
            .size_full()
            .bg(color(&tokens.surface))
            .text_color(color(&tokens.ink))
            .text_sm()
            .child(self.toolbar(cx))
            .when(self.view.mode && self.chooser_open, |el| {
                el.child(self.chooser(cx))
            })
            .child(body)
    }
}
