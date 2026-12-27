//! Column-spec-driven GPUI table tab state and UI-14 presentation.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::{rc::Rc, sync::Arc};

use aegis_client::explorer::Owner;
use aegis_client::find::Find;
use aegis_client::grid::GridSelection;
use aegis_client::i18n::Catalog;
use aegis_client::pages::vocabulary_for_lang;
use aegis_client::review::target_for_selection;
use aegis_client::table::{Cell, LinkChip, TableRow, table_rows_for_owner, table_source_json};
use aegis_client::table_filter::{ColumnFilter, TableFilters};
use aegis_client::view::{ColumnKind, ColumnSpec, Selection, SuggestionRow, TableId};
use aegis_client::workspace::Workspace;
use aegis_model::SuggestionId;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, AppContext as _, ClickEvent, Context, Div, Entity, EntityId, FocusHandle,
    Hsla, InteractiveElement as _, IntoElement, ListState, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, ParentElement as _, Render, Role, SharedString, Stateful,
    StatefulInteractiveElement as _, Styled as _, Subscription, WeakEntity, Window, div, list, px,
};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::tooltip::Tooltip;
use gpui_component::{
    ActiveTheme as _, Icon, IconName, Sizable as _, StyledExt as _, h_flex, v_flex,
};

use super::color;
use super::find_bar::{FindBar, FindEvent};
use super::panels::dock_panel;
use super::review_state::OpenTargets;
use super::status_bar::TableTelemetry;
use super::table_edit::ActiveEditor;
use super::widgets::{
    HoldsKeyboard as _, Pressable as _, ROW_HEIGHT, breadcrumb_bar, fit_rows, pill_box, reveal_row,
    rows_in_view, said, speaking, tone_pill_colors,
};
use super::workbench::Workbench;
use crate::theme::{Tokens, dark, light};

fn build_rows_and_headings(
    ws: &Workspace,
    table: TableId,
    owner: Owner,
    visible_cols: &[&'static ColumnSpec],
    catalog: &Catalog,
) -> (Vec<TableRow>, Vec<String>, Vec<String>) {
    let vocab = vocabulary_for_lang(ws.project().methodology(), catalog.language().code());
    let rows = table_rows_for_owner(ws, table, owner, &vocab, catalog);
    let heading = |col: &ColumnSpec| col.heading(&vocab.element_names, catalog);
    let all_headings = table.columns().iter().map(heading).collect();
    let headings = visible_cols.iter().copied().map(heading).collect();
    (rows, all_headings, headings)
}

pub(super) fn cell_box(width: u16, border: Hsla) -> Div {
    div()
        .w(px(f32::from(width)))
        .flex_shrink_0()
        .px_2()
        .border_r_1()
        .border_color(border)
        .overflow_hidden()
}

pub(super) fn with_tip(el: Stateful<Div>, tip: &str) -> Stateful<Div> {
    if tip.is_empty() {
        return el;
    }
    let tip = SharedString::from(tip.to_owned());
    el.tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
}

pub(super) fn excluded_stripe(excluded: bool, tokens: &Tokens) -> Div {
    let slot = div().relative().w(px(4.)).flex_shrink_0();
    if !excluded {
        return slot;
    }
    let bar = color(&tokens.line_strong);
    let stripes = v_flex()
        .absolute()
        .inset_0()
        .overflow_hidden()
        .bg(color(&tokens.raised))
        .children((0..16).map(move |i| {
            div()
                .w_full()
                .h(px(3.))
                .flex_shrink_0()
                .when(i % 2 == 0, |d| d.bg(bar))
        }));
    slot.child(stripes)
}

/// How much of the free space at the right of a table `col` takes.
///
/// Names get most of it, so they are cut off last. A column the user has
/// sized keeps that width.
fn grow_weight(col: &ColumnSpec, sized: bool) -> f32 {
    match col.kind {
        _ if sized => 0.,
        ColumnKind::Name | ColumnKind::EditableText => 4.,
        _ if col.width >= 160 => 1.,
        _ => 0.,
    }
}

/// Minimum and maximum draggable column width in logical pixels.
pub(super) const MIN_COL_WIDTH: u16 = 48;
pub(super) const MAX_COL_WIDTH: u16 = 640;

/// In-progress mouse drag resizing a single column header.
#[derive(Clone, Copy, Debug)]
pub(super) struct ColResize {
    pub(super) key: &'static str,
    pub(super) start_x: f32,
    pub(super) start_width: u16,
    pub(super) live_width: u16,
}

/// Center dock tab rendering one [`TableId`] table driven by [`ColumnSpec`].
pub struct TableTab {
    pub(super) focus_handle: FocusHandle,
    pub(super) title: SharedString,
    pub(super) table: TableId,
    pub(super) owner: Owner,
    pub(super) catalog: Rc<Catalog>,
    pub(super) workbench: WeakEntity<Workbench>,
    pub(super) rows: Vec<TableRow>,
    pub(super) visible_cols: Vec<&'static ColumnSpec>,
    pub(super) all_headings: Vec<String>,
    pub(super) headings: Vec<String>,
    pub(super) filters: TableFilters,
    pub(super) notes_only: bool,
    open_targets: OpenTargets,
    _review_sub: Option<Subscription>,
    pub(super) suggestion_branch: Option<SuggestionId>,
    pub(super) suggestion_rows: Vec<SuggestionRow>,
    pub(super) filtered_indices: Vec<usize>,
    /// Which of them are in view.
    list: ListState,
    pub(super) selection: Option<GridSelection>,
    pub(super) editor: Option<ActiveEditor>,
    pub(super) chooser_open: bool,
    /// The column the chooser's keys act on, as an index into its list.
    pub(super) chooser_cursor: usize,
    /// The user's column widths, by key.
    pub(super) widths: BTreeMap<&'static str, u16>,
    /// Active mouse drag resizing a column, if any.
    pub(super) col_resize: Option<ColResize>,
    /// The drawn width of each column, which is larger than
    /// [`TableTab::width_of`] while it takes free space.
    pub(super) drawn_widths: Rc<RefCell<BTreeMap<&'static str, f32>>>,
    pub(super) find: Option<(Entity<FindBar>, Subscription)>,
    /// What [`Self::find`] looks for, kept here because rows are matched
    /// where no other entity can be read.
    pub(super) finding: Option<Find>,
    pub(super) filter_col: Option<&'static str>,
    pub(super) filter_input: Entity<InputState>,
    pub(super) syncing_filter: bool,
    _filter_sub: Subscription,
    pub(super) developer_source_enabled: bool,
    pub(super) compact_density: bool,
    pub(super) source_mode: bool,
    pub(super) source_text: SharedString,
    pub(super) breadcrumb: Vec<SharedString>,
    pub(super) system_slot: Option<u8>,
    pub(super) light: Tokens,
    pub(super) dark: Tokens,
}

dock_panel!(TableTab, "TableTab");

impl TableTab {
    /// Creates a new table tab for `(table, owner)` with the given visible columns.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        title: SharedString,
        table: TableId,
        owner: Owner,
        ws: &Workspace,
        visible_cols: Vec<&'static ColumnSpec>,
        developer_source_enabled: bool,
        catalog: Rc<Catalog>,
        workbench: WeakEntity<Workbench>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (rows, all_headings, headings) =
            build_rows_and_headings(ws, table, owner, &visible_cols, &catalog);
        let filters = TableFilters::default();
        let filtered_indices = filters.matching_rows(&rows, table.columns());
        let placeholder = SharedString::from(catalog.tr("grid-filters"));
        let filter_input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        let _filter_sub = cx.subscribe(&filter_input, |this, input, ev: &InputEvent, cx| {
            if let InputEvent::Change = ev
                && !this.syncing_filter
                && let Some(col_key) = this.filter_col
            {
                let val = input.read(cx).value().to_string();
                let cur = this.filters.column(col_key).map_or("", ColumnFilter::query);
                if val != cur {
                    this.set_column_filter_query(col_key, val, cx);
                }
            }
        });
        let review_sub = workbench.upgrade().map(|wb| {
            cx.observe(&wb, |tab, wb, cx| {
                let targets = wb.read(cx).open_review_targets().clone();
                tab.set_open_review_targets(targets, cx);
            })
        });
        Self {
            focus_handle: cx.focus_handle().tab_stop(true),
            title,
            table,
            owner,
            catalog,
            workbench,
            rows,
            visible_cols,
            all_headings,
            headings,
            filters,
            notes_only: false,
            open_targets: OpenTargets::default(),
            _review_sub: review_sub,
            suggestion_branch: None,
            suggestion_rows: Vec::new(),
            filtered_indices,
            list: rows_in_view(),
            selection: None,
            editor: None,
            chooser_open: false,
            chooser_cursor: 0,
            widths: BTreeMap::new(),
            drawn_widths: Rc::default(),
            col_resize: None,
            find: None,
            finding: None,
            filter_col: None,
            filter_input,
            syncing_filter: false,
            _filter_sub,
            developer_source_enabled,
            compact_density: false,
            source_mode: false,
            source_text: SharedString::default(),
            breadcrumb: Vec::new(),
            system_slot: None,
            light: light(),
            dark: dark(),
        }
    }

    /// Updates the v3 per-tab breadcrumb segments and optional system colour slot.
    pub fn set_breadcrumb(&mut self, segments: Vec<SharedString>, system_slot: Option<u8>) {
        self.breadcrumb = segments;
        self.system_slot = system_slot;
    }

    /// Breadcrumb segments shown above the table toolbar.
    #[must_use]
    pub fn breadcrumb(&self) -> &[SharedString] {
        &self.breadcrumb
    }

    /// Current row selection and filter counts for the workbench status bar.
    #[must_use]
    pub fn telemetry(&self) -> TableTelemetry {
        let selected_rows = self.selection.map_or(0, |s| s.row_range().count());
        TableTelemetry {
            selected_rows,
            shown_rows: self.filtered_indices.len(),
            total_rows: self.rows.len(),
            filtered: self.filters.is_active() || self.finding.is_some(),
        }
    }

    pub(super) fn apply_refresh(
        &mut self,
        title: SharedString,
        ws: &Workspace,
        visible_cols: Vec<&'static ColumnSpec>,
        developer_source_enabled: bool,
    ) {
        self.title = title;
        self.visible_cols = visible_cols;
        self.developer_source_enabled = developer_source_enabled;
        if !developer_source_enabled {
            self.source_mode = false;
        }
        if let Some(fcol) = self.filter_col
            && !self.visible_cols.iter().any(|c| c.key == fcol)
        {
            self.filter_col = None;
        }
        let built = build_rows_and_headings(
            ws,
            self.table,
            self.owner,
            &self.visible_cols,
            &self.catalog,
        );
        let selected = self.selected_targets();
        (self.rows, self.all_headings, self.headings) = built;
        self.match_filters(selected);
        self.rebuild_suggestions(ws);
        if developer_source_enabled && self.source_mode {
            self.source_text = SharedString::from(table_source_json(ws.project(), self.table));
        }
    }

    /// Rebuilds rows, headings, and filter matches from `ws`, clamping any active selection.
    pub fn refresh(
        &mut self,
        title: SharedString,
        ws: &Workspace,
        visible_cols: Vec<&'static ColumnSpec>,
        developer_source_enabled: bool,
        skip: Option<EntityId>,
        cx: &mut Context<Self>,
    ) {
        self.apply_refresh(title, ws, visible_cols, developer_source_enabled);
        self.sync_editor_on_refresh(Some(ws.project()), skip, cx);
        cx.notify();
    }

    pub(super) fn set_open_review_targets(&mut self, targets: OpenTargets, cx: &mut Context<Self>) {
        if !Arc::ptr_eq(&self.open_targets, &targets) {
            self.open_targets = targets;
            if self.notes_only {
                self.recompute_filtered(cx);
            }
        }
    }

    /// Restricts the grid to rows with unresolved review threads.
    pub fn set_notes_only(&mut self, on: bool, cx: &mut Context<Self>) {
        self.notes_only = on;
        self.recompute_filtered(cx);
    }

    pub(super) fn selected_targets(&self) -> [Option<Selection>; 2] {
        self.selection.map_or([None; 2], |sel| {
            [sel.anchor_row, sel.active_row]
                .map(|i| self.displayed_row(i).and_then(|row| row.target))
        })
    }

    pub(super) fn match_filters(&mut self, selected: [Option<Selection>; 2]) {
        self.filtered_indices = self.filters.matching_rows(&self.rows, self.table.columns());
        if self.notes_only {
            self.filtered_indices.retain(|&i| {
                self.rows[i]
                    .target
                    .is_some_and(|target| self.open_targets.contains(&target_for_selection(target)))
            });
        }
        if let Some(find) = &self.finding {
            self.filtered_indices.retain(|&i| {
                let cells = &self.rows[i].cells;
                let texts = cells.iter().map(|c| c.text.as_str());
                let chips = cells.iter().flat_map(|c| &c.chips);
                let texts: Vec<&str> = texts.chain(chips.map(|c| c.label.as_str())).collect();
                find.hit(&texts)
            });
        }
        let [anchor, active] = selected.map(|target| {
            let target = target?;
            self.filtered_indices
                .iter()
                .position(|&i| self.rows[i].target == Some(target))
        });
        if let Some(sel) = &mut self.selection {
            sel.anchor_row = anchor.unwrap_or(sel.anchor_row);
            sel.active_row = active.unwrap_or(sel.active_row);
        }
        self.clamp_selection();
    }

    /// Opens the search line, or gives it the keyboard when it is open.
    pub fn open_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((bar, _)) = &self.find {
            let bar = bar.clone();
            bar.update(cx, |bar, cx| bar.focus(window, cx));
            return;
        }
        let catalog = Rc::clone(&self.catalog);
        let bar = cx.new(|cx| FindBar::new(catalog, window, cx));
        let sub = cx.subscribe_in(&bar, window, |this, bar, ev: &FindEvent, window, cx| {
            match ev {
                FindEvent::Changed => this.finding = bar.read(cx).find().cloned(),
                FindEvent::Next => {
                    window.focus(&this.focus_handle, cx);
                    if this.selection.is_none() && !this.filtered_indices.is_empty() {
                        this.set_selection(Some(GridSelection::single(0, 0)), cx);
                    }
                }
                FindEvent::Close => {
                    this.find = None;
                    this.finding = None;
                    window.focus(&this.focus_handle, cx);
                }
            }
            this.recompute_filtered(cx);
            let hits = (this.filtered_indices.len(), this.rows.len());
            bar.update(cx, |bar, cx| bar.set_hits(hits.0, hits.1, cx));
        });
        self.find = Some((bar, sub));
        cx.notify();
    }

    /// The open search line, if any.
    #[must_use]
    pub fn find_bar(&self) -> Option<&Entity<FindBar>> {
        self.find.as_ref().map(|(bar, _)| bar)
    }

    /// Whether the user types in the search line now.
    pub(super) fn find_has_keys(&self, window: &Window, cx: &App) -> bool {
        self.find_bar()
            .is_some_and(|bar| bar.read(cx).has_keys(window, cx))
    }

    pub(super) fn clamp_selection(&mut self) {
        let (rows, cols) = (self.filtered_indices.len(), self.visible_cols.len());
        if rows == 0 || cols == 0 {
            self.selection = None;
        } else if let Some(sel) = &mut self.selection {
            sel.clamp(rows, cols);
        }
    }

    /// The table rendered by this tab.
    #[must_use]
    pub fn table(&self) -> TableId {
        self.table
    }

    /// The explorer owner scope of this tab.
    #[must_use]
    pub fn owner(&self) -> Owner {
        self.owner
    }

    /// The width of `col`: live drag width if currently resizing, otherwise the
    /// user's choice or the spec's default.
    #[must_use]
    pub fn width_of(&self, col: &ColumnSpec) -> u16 {
        if let Some(r) = self.col_resize
            && r.key == col.key
        {
            return r.live_width;
        }
        self.widths.get(col.key).copied().unwrap_or(col.width)
    }

    /// A cell of `col` that also takes its share of the free space.
    fn column_box(&self, col: &ColumnSpec, border: Hsla) -> Div {
        let sized =
            self.widths.contains_key(col.key) || self.col_resize.is_some_and(|r| r.key == col.key);
        let mut cell = cell_box(self.width_of(col), border);
        cell.style().flex_grow = Some(grow_weight(col, sized));
        cell
    }

    /// The currently visible column specifications, in the user's order.
    #[must_use]
    pub fn visible_columns(&self) -> &[&'static ColumnSpec] {
        &self.visible_cols
    }

    /// Number of rows currently visible after applying [`Self::filters`].
    #[must_use]
    pub fn visible_row_count(&self) -> usize {
        self.filtered_indices.len()
    }

    /// The row displayed at visible row index `vis_row`, if in bounds.
    #[must_use]
    pub fn displayed_row(&self, vis_row: usize) -> Option<&TableRow> {
        self.filtered_indices
            .get(vis_row)
            .and_then(|&i| self.rows.get(i))
    }

    /// Active per-column filters for this table tab.
    #[must_use]
    pub fn filters(&self) -> &TableFilters {
        &self.filters
    }

    /// Current rectangular cell selection, if any.
    #[must_use]
    pub fn selection(&self) -> Option<GridSelection> {
        self.selection
    }

    /// Sets the rectangular cell selection, clamping to current visible bounds.
    pub fn set_selection(&mut self, sel: Option<GridSelection>, cx: &mut Context<Self>) {
        self.selection = sel;
        self.clamp_selection();
        self.reveal_active();
        cx.notify();
    }

    /// Scrolls to the active row.
    pub(super) fn reveal_active(&self) {
        if let Some(sel) = self.selection {
            fit_rows(&self.list, self.filtered_indices.len());
            // Links may take a second line.
            reveal_row(&self.list, sel.active_row, ROW_HEIGHT * 1.75);
        }
    }

    /// Selects the row of `target`, if it is among the visible ones.
    pub(super) fn select_target(&mut self, target: Selection, cx: &mut Context<Self>) {
        let row = (0..self.visible_row_count())
            .find(|&r| self.displayed_row(r).and_then(|row| row.target) == Some(target));
        if let Some(row) = row {
            self.set_selection(Some(GridSelection::single(row, 0)), cx);
        }
    }

    /// The shared column-filter text input entity.
    #[must_use]
    pub fn filter_input(&self) -> &Entity<InputState> {
        &self.filter_input
    }

    /// Whether the `"Grid"` key context is active for this tab.
    #[must_use]
    pub fn grid_keys_active(&self) -> bool {
        !self.is_editing() && !self.source_mode && self.filter_col.is_none()
    }

    fn select_cell(
        &mut self,
        vis_row: usize,
        vis_col: usize,
        extend: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if extend && let Some(sel) = &mut self.selection {
            sel.extend_to(vis_row, vis_col);
        } else {
            self.selection = Some(GridSelection::single(vis_row, vis_col));
        }
        self.clamp_selection();
        window.focus(&self.focus_handle, cx);
        self.sync_workbench_selection(cx);
        cx.notify();
    }

    fn open_link_chip(&mut self, target: Selection, window: &mut Window, cx: &mut Context<Self>) {
        let my_id = cx.entity_id();
        if let Some(wb) = self.workbench.upgrade() {
            wb.update(cx, |w, cx| {
                w.open_target_skipping(target, Some(my_id), window, cx);
            });
        }
    }

    fn render_link_chip(
        &self,
        id: SharedString,
        chip: &LinkChip,
        excluded: bool,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let target = chip.target;
        let text = if chip.visual_id.is_empty() {
            chip.label.clone()
        } else {
            chip.visual_id.clone()
        };
        let fg = color(if excluded {
            &tokens.ink_muted
        } else {
            &tokens.accent
        });
        let el = pill_box(color(&tokens.raised), fg)
            .id(id)
            .border_1()
            .border_color(color(&tokens.line))
            .cursor_pointer()
            .role(Role::Button)
            .aria_label(format!("{} {}", chip.visual_id, chip.label))
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.open_link_chip(target, window, cx);
            }))
            .child(text);
        with_tip(el, &chip.label)
    }

    fn render_cell_content(
        &self,
        pos: (usize, usize),
        col: &'static ColumnSpec,
        cell: Option<&Cell>,
        excluded: bool,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if matches!(col.kind, ColumnKind::Links(_))
            && let Some(c) = cell.filter(|c| !c.chips.is_empty())
        {
            let (vis_row, vis_col) = pos;
            let chips = c.chips.iter().enumerate().map(|(ix, chip)| {
                let id = SharedString::from(format!("table-chip-{vis_row}-{vis_col}-{ix}"));
                self.render_link_chip(id, chip, excluded, tokens, cx)
            });
            return h_flex()
                .flex_wrap()
                .gap_1()
                .min_w_0()
                .children(chips)
                .into_any_element();
        }
        if let Some(c) = cell
            && let Some(tone) = c.tone
            && !c.text.is_empty()
        {
            let (bg, fg) = tone_pill_colors(tone, cx.theme().is_dark(), tokens);
            return pill_box(bg, fg)
                .font_semibold()
                .truncate()
                .child(c.text.clone())
                .into_any_element();
        }
        let text = cell.map_or("", |c| c.text.as_str()).to_owned();
        div()
            .min_w_0()
            .flex_1()
            .truncate()
            .child(text)
            .into_any_element()
    }

    /// What a screen reader says for a cell: its column and its text.
    fn cell_words(&self, vis_col: usize, cell: Option<&Cell>, excluded: bool) -> String {
        let mut out = self.headings.get(vis_col).map_or("", |h| h).to_owned();
        let chips = cell.into_iter().flat_map(|c| &c.chips);
        let mut texts: Vec<&str> = chips.map(|c| c.visual_id.as_str()).collect();
        texts.retain(|id| !id.is_empty());
        if texts.is_empty() {
            texts.extend(cell.map(|c| c.text.as_str()).filter(|t| !t.is_empty()));
        }
        let badge = excluded.then(|| self.catalog.tr("grid-excluded-badge"));
        texts.extend(badge.as_deref());
        if !texts.is_empty() {
            out.push_str(": ");
            out.push_str(&texts.join(", "));
        }
        out
    }

    pub(super) fn render_cell(
        &self,
        vis_row: usize,
        vis_col: usize,
        col: &'static ColumnSpec,
        row: &TableRow,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let cell = self
            .table
            .columns()
            .iter()
            .position(|c| c.key == col.key)
            .and_then(|ix| row.cells.get(ix));
        let sel = self.selection;
        let in_sel = sel.is_some_and(|s| s.contains(vis_row, vis_col));
        let active = sel.is_some_and(|s| s.active_row == vis_row && s.active_col == vis_col);
        let computed = col.kind == ColumnKind::Computed;
        let (line, accent, wash, raised, muted) = (
            color(&tokens.line),
            color(&tokens.accent),
            color(&tokens.accent_wash),
            color(&tokens.raised),
            color(&tokens.ink_muted),
        );
        let content =
            self.render_cell_content((vis_row, vis_col), col, cell, row.excluded, tokens, cx);
        let badge_col = self
            .visible_cols
            .iter()
            .position(|c| c.kind == ColumnKind::Name)
            .unwrap_or(0);
        let body: AnyElement = if row.excluded && vis_col == badge_col {
            let badge = pill_box(raised, muted)
                .id(("table-excluded-badge", vis_row))
                .flex_shrink_0()
                .border_1()
                .border_color(color(&tokens.line_strong))
                .child(self.catalog.tr("grid-excluded-badge"));
            let badge = with_tip(badge, row.excluded_reason.as_deref().unwrap_or(""));
            h_flex()
                .gap_1p5()
                .min_w_0()
                .flex_1()
                .child(content)
                .child(badge)
                .into_any_element()
        } else {
            content
        };
        let body = match &self.editor {
            Some(ActiveEditor::Text {
                row: er,
                col: ec,
                input,
                ..
            }) if *er == vis_row && *ec == vis_col => div()
                .flex_1()
                .min_w_0()
                .child(Input::new(input).small())
                .into_any_element(),
            _ => body,
        };
        let stride = self.visible_cols.len().max(1);
        self.column_box(col, line)
            .id(("table-cell", vis_row * stride + vis_col))
            .role(Role::GridCell)
            .when(speaking(), |d| {
                d.aria_label(self.cell_words(vis_col, cell, row.excluded && vis_col == badge_col))
            })
            .aria_column_index(vis_col + 1)
            .aria_selected(in_sel)
            .when(active, |d| d.aria_active_descendant())
            .when(self.compact_density, |d| d.py_0p5())
            .when(!self.compact_density, |d| d.py_1())
            .flex()
            .items_center()
            .min_w_0()
            .cursor_pointer()
            .when(in_sel, |d| d.bg(wash))
            .when(!in_sel && computed, |d| d.bg(raised))
            .when(computed || row.excluded, |d| d.text_color(muted))
            .when(active, |d| d.border_1().border_color(accent))
            .on_click(cx.listener(move |this, ev: &ClickEvent, window, cx| {
                if let Some(ed) = &this.editor {
                    if ed.pos() == (vis_row, vis_col) {
                        return;
                    }
                    this.cancel_edit(window, cx);
                }
                this.select_cell(vis_row, vis_col, ev.modifiers().shift, window, cx);
                if ev.click_count() >= 2 {
                    this.start_edit(window, cx);
                }
            }))
            .child(body)
    }

    fn render_row(
        &self,
        vis_row: usize,
        row: &TableRow,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let (line, wash, muted) = (
            color(&tokens.line),
            color(&tokens.accent_wash),
            color(&tokens.ink_muted),
        );
        let cells = self
            .visible_cols
            .iter()
            .enumerate()
            .map(|(vis_col, &col)| self.render_cell(vis_row, vis_col, col, row, tokens, cx));
        let row_sel = self
            .selection
            .is_some_and(|s| s.row_range().contains(&vis_row));
        h_flex()
            .id(("table-row", vis_row))
            .debug_selector(|| format!("table-row-{vis_row}"))
            .role(Role::Row)
            .aria_row_index(vis_row + 1)
            .min_w_full()
            .flex_shrink_0()
            .items_stretch()
            .border_b_1()
            .border_color(line)
            .when(row_sel, |d| d.bg(wash.opacity(0.4)))
            .when(row.excluded, |d| d.text_color(muted))
            .child(excluded_stripe(row.excluded, tokens))
            .children(cells)
    }

    fn render_header(&self, tokens: &Tokens, cx: &mut Context<Self>) -> Stateful<Div> {
        let (line, muted, accent) = (
            color(&tokens.line),
            color(&tokens.ink_muted),
            color(&tokens.accent),
        );
        let computed_tip = self.catalog.tr("grid-computed-tip");
        let cells = self
            .visible_cols
            .iter()
            .zip(&self.headings)
            .enumerate()
            .map(|(vis_col, (col, heading))| {
                let key = col.key;
                let active = self.filters.column(key).is_some() || self.filter_col == Some(key);
                let resizing = self.col_resize.is_some_and(|r| r.key == key);
                let default_width = col.width;
                let drawn = Rc::clone(&self.drawn_widths);
                let record = Rc::clone(&drawn);
                let measure = gpui::canvas(
                    move |bounds, _, _| {
                        record
                            .borrow_mut()
                            .insert(key, f32::from(bounds.size.width));
                    },
                    |_, (), _, _| {},
                )
                .absolute()
                .inset_0();
                let spec_width = self.width_of(col);
                let handle = div()
                    .id(("table-col-resize", vis_col))
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .right_0()
                    .w(px(6.))
                    .cursor_col_resize()
                    .when(resizing, |d| d.bg(accent.opacity(0.6)))
                    .when(!resizing, |d| d.hover(move |s| s.bg(accent.opacity(0.35))))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            if ev.click_count >= 2 {
                                this.col_resize = None;
                                this.set_column_width(key, default_width, cx);
                            } else {
                                let width = drawn.borrow().get(key).map_or(spec_width, |w| {
                                    w.round()
                                        .clamp(f32::from(MIN_COL_WIDTH), f32::from(MAX_COL_WIDTH))
                                        as u16
                                });
                                this.col_resize = Some(ColResize {
                                    key,
                                    start_x: f32::from(ev.position.x),
                                    start_width: width,
                                    live_width: width,
                                });
                                cx.notify();
                            }
                        }),
                    );
                self.column_box(col, line)
                    .id(("table-hdr", vis_col))
                    .role(Role::ColumnHeader)
                    .aria_label(heading.clone())
                    .relative()
                    .child(measure)
                    .when(self.compact_density, |d| d.py_0p5())
                    .when(!self.compact_density, |d| d.py_1p5())
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(div().flex_1().min_w_0().truncate().child(heading.clone()))
                    .when(col.kind == ColumnKind::Computed, |d| {
                        let mark = div()
                            .id(("table-hdr-computed", vis_col))
                            .flex_shrink_0()
                            .child(Icon::new(IconName::Asterisk).xsmall());
                        d.child(with_tip(mark, &computed_tip))
                    })
                    .child(
                        div()
                            .id(("table-hdr-filter", vis_col))
                            .aria_label(format!("{}: {heading}", self.catalog.tr("grid-filters")))
                            .flex_shrink_0()
                            .p_0p5()
                            .rounded_sm()
                            .cursor_pointer()
                            .when(active, |d| d.text_color(accent))
                            .pressable()
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.open_filter_for(key, window, cx);
                            }))
                            .child(Icon::new(IconName::Search).xsmall()),
                    )
                    .child(handle)
            });
        h_flex()
            .id("table-header")
            .role(Role::Row)
            .min_w_full()
            .flex_shrink_0()
            .items_stretch()
            .bg(color(&tokens.raised))
            .border_b_1()
            .border_color(line)
            .text_xs()
            .font_semibold()
            .text_color(muted)
            .child(div().w(px(4.)).flex_shrink_0())
            .children(cells)
    }
}

impl Render for TableTab {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = if cx.theme().is_dark() {
            &self.dark
        } else {
            &self.light
        };
        let muted = color(&t.ink_muted);
        let grid_keys = self.grid_keys_active() && !self.find_has_keys(window, cx);
        let sys_color = self
            .system_slot
            .and_then(|s| t.systems.get(usize::from(s).saturating_sub(1)))
            .map(|hex| color(hex));
        let crumb =
            (!self.breadcrumb.is_empty()).then(|| breadcrumb_bar(&self.breadcrumb, sys_color, t));
        if self.is_source_mode() {
            return v_flex()
                .id("table-tab")
                .holds_keyboard(&self.focus_handle)
                .capture_key_down(cx.listener(|t, ev, w, cx| t.handle_key_event(ev, true, w, cx)))
                .on_key_down(cx.listener(|t, ev, w, cx| t.handle_key_event(ev, false, w, cx)))
                .size_full()
                .bg(color(&t.surface))
                .text_color(color(&t.ink))
                .text_sm()
                .children(crumb)
                .child(self.render_toolbar(cx))
                .children(self.render_chooser(cx))
                .children(self.render_filter_panel(cx))
                .child(self.render_source(cx));
        }

        let header = self.render_header(t, cx);

        let body: AnyElement = if self.filtered_indices.is_empty() {
            div()
                .p_4()
                .text_color(muted)
                .child(said(self.catalog.tr("grid-no-matches")))
                .into_any_element()
        } else {
            fit_rows(&self.list, self.filtered_indices.len());
            let row = cx.processor(|this, r: usize, _, cx| {
                let t = if cx.theme().is_dark() {
                    &this.dark
                } else {
                    &this.light
                };
                this.displayed_row(r).map_or_else(
                    || div().into_any_element(),
                    |row| this.render_row(r, row, t, cx).into_any_element(),
                )
            });
            list(self.list.clone(), row)
                .w_full()
                .flex_1()
                .into_any_element()
        };

        let table_width = px(4.0
            + f32::from(
                self.visible_cols
                    .iter()
                    .fold(0u16, |acc, c| acc.saturating_add(self.width_of(c))),
            ));

        v_flex()
            .id("table-tab")
            .role(Role::Group)
            .aria_label(self.title.clone())
            .relative()
            .when(grid_keys, |d| d.key_context("Grid"))
            .holds_keyboard(&self.focus_handle)
            .capture_key_down(cx.listener(|t, ev, w, cx| t.handle_key_event(ev, true, w, cx)))
            .on_key_down(cx.listener(|t, ev, w, cx| t.handle_key_event(ev, false, w, cx)))
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                if let Some(r) = &mut this.col_resize {
                    let dx = f32::from(ev.position.x) - r.start_x;
                    let raw = (f32::from(r.start_width) + dx).round();
                    let next = raw.clamp(f32::from(MIN_COL_WIDTH), f32::from(MAX_COL_WIDTH)) as u16;
                    if next != r.live_width {
                        r.live_width = next;
                        cx.notify();
                    }
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, _, cx| {
                    if let Some(r) = this.col_resize.take() {
                        this.set_column_width(r.key, r.live_width, cx);
                    }
                }),
            )
            .size_full()
            .bg(color(&t.surface))
            .text_color(color(&t.ink))
            .text_sm()
            .children(crumb)
            .child(self.render_toolbar(cx))
            .children(self.render_chooser(cx))
            .children(self.render_filter_panel(cx))
            .children(self.find_bar().cloned())
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .items_start()
                    .child(
                        v_flex()
                            .id("table-scroll")
                            .role(Role::Grid)
                            .aria_label(self.title.clone())
                            .aria_row_count(self.filtered_indices.len())
                            .aria_column_count(self.visible_cols.len())
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .overflow_x_scroll()
                            .restrict_scroll_to_axis()
                            .child(
                                v_flex()
                                    .min_w_full()
                                    .w(table_width)
                                    .h_full()
                                    .flex_shrink_0()
                                    .child(header)
                                    .child(body),
                            ),
                    )
                    .children(self.suggestion_panel(t, cx)),
            )
            .children(self.render_editor_overlay(cx))
    }
}
