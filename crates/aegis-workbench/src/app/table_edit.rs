//! Keyboard navigation, inline cell editors, and multi-cell commits for [`TableTab`].

use aegis_client::commands::Edit;
use aegis_client::explorer::{ExplorerKey, Folder};
use aegis_client::grid::{self, CellEditorKind, CellInput, GridError, GridSelection};
use aegis_client::pages::vocabulary_for_lang;
use aegis_client::phrase::Explain as _;
use aegis_client::picker::MultiLinkPicker;
use aegis_client::table::TableRow;
use aegis_client::view::{Selection, TableId};
use aegis_model::Project;
use gpui::{
    AnyElement, App, AppContext as _, ClipboardItem, Context, Entity, EntityId,
    InteractiveElement as _, IntoElement, KeyDownEvent, MouseButton, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, Subscription, Window, div, px,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::input::{InputEvent, InputState};
use gpui_component::{ActiveTheme as _, IconName, Sizable as _, StyledExt as _, h_flex, v_flex};

use super::picker_view::MultiLinkPickerView;
use super::table_tab::TableTab;
use super::workbench::Workbench;

fn folder_for(table: TableId) -> Folder {
    match table {
        TableId::Assets => Folder::Assets,
        TableId::Damage => Folder::Damage,
        TableId::Threats => Folder::Threats,
        TableId::MisuseCases => Folder::MisuseCases,
        TableId::Risks => Folder::Risks,
        TableId::Controls => Folder::Controls,
        TableId::Goals => Folder::Goals,
        TableId::Claims => Folder::Claims,
        TableId::Problems => Folder::Problems,
        TableId::SharedSteps => Folder::SharedSteps,
        TableId::Fragments => Folder::Fragments,
    }
}

/// Active inline editor or popover inside a [`TableTab`].
pub(super) enum ActiveEditor {
    Text {
        row: usize,
        col: usize,
        initial: String,
        input: Entity<InputState>,
        _sub: Subscription,
    },
    SingleChoice {
        row: usize,
        col: usize,
        options: Vec<String>,
        selected: Option<usize>,
        allow_clear: bool,
    },
    MultiChoice {
        row: usize,
        col: usize,
        options: Vec<(String, bool)>,
    },
    ImpactRatings {
        row: usize,
        col: usize,
        categories: Vec<(String, Vec<String>, Option<usize>)>,
    },
    LinkPicker {
        row: usize,
        col: usize,
        view: Entity<MultiLinkPickerView>,
    },
}

impl ActiveEditor {
    pub(super) fn pos(&self) -> (usize, usize) {
        match self {
            Self::Text { row, col, .. }
            | Self::SingleChoice { row, col, .. }
            | Self::MultiChoice { row, col, .. }
            | Self::ImpactRatings { row, col, .. }
            | Self::LinkPicker { row, col, .. } => (*row, *col),
        }
    }
}

impl TableTab {
    pub(super) fn sync_workbench_selection(&self, cx: &mut Context<Self>) {
        let target = self
            .selection
            .and_then(|s| self.displayed_row(s.active_row))
            .and_then(|r| r.target);
        if let Some(wb) = self.workbench.upgrade() {
            let id = cx.entity_id();
            wb.update(cx, |w, cx| w.select_element_skipping(target, Some(id), cx));
        }
    }

    pub(super) fn sync_editor_on_refresh(
        &mut self,
        project: Option<&Project>,
        skip: Option<EntityId>,
        cx: &mut Context<Self>,
    ) {
        if let Some(ActiveEditor::LinkPicker { view, .. }) = &self.editor {
            if Some(view.entity_id()) != skip
                && let Some(p) = project
            {
                let view = view.clone();
                view.update(cx, |v, cx| v.refresh(p, cx));
            }
        } else if let Some(ed) = &self.editor {
            let (r, c) = ed.pos();
            if r >= self.filtered_indices.len() || c >= self.visible_cols.len() {
                self.editor = None;
            }
        }
    }

    /// Refreshes this tab from `wb` after `apply_edit_skipping` (never double-leasing `self`).
    pub(super) fn self_refresh(&mut self, wb: &Entity<Workbench>, cx: &mut Context<Self>) {
        let project = {
            let w = wb.read(cx);
            let key = ExplorerKey::Folder(self.owner, folder_for(self.table));
            self.apply_refresh(
                w.table_title(key, self.table),
                w.workspace(),
                w.visible_columns_for(self.table),
                w.developer_source_view(),
            );
            self.active_link_picker()
                .map(|_| w.workspace().project().clone())
        };
        self.sync_editor_on_refresh(project.as_ref(), None, cx);
        cx.notify();
    }

    fn edit_workbench(&self, cx: &mut Context<Self>) -> Option<Entity<Workbench>> {
        if self.source_mode {
            return None;
        }
        let wb = self.workbench.upgrade()?;
        if wb.read(cx).read_only().is_some() {
            wb.update(cx, |w, cx| _ = w.refuse_read_only(cx));
            return None;
        }
        Some(wb)
    }

    fn prepare_cell(
        &self,
        p: &Project,
    ) -> Option<(usize, usize, CellEditorKind, Option<MultiLinkPicker>)> {
        let sel = self.selection?;
        let (row, col) = (sel.active_row, sel.active_col);
        let target = self.displayed_row(row)?.target?;
        let spec = *self.visible_cols.get(col)?;
        let vocab = vocabulary_for_lang(p.methodology(), self.catalog.language().code());
        let kind = grid::cell_editor(p, self.table, Some(target), spec, &vocab, &self.catalog);
        let picker = match &kind {
            CellEditorKind::ReadOnly => return None,
            CellEditorKind::LinkPicker { relation } => {
                Some(MultiLinkPicker::open(p, *relation, target))
            }
            _ => None,
        };
        Some((row, col, kind, picker))
    }

    fn open_editor_kind(
        &mut self,
        (row, col, kind, picker): (usize, usize, CellEditorKind, Option<MultiLinkPicker>),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        use ActiveEditor as E;
        use CellEditorKind as K;
        let editor = match kind {
            K::ReadOnly => return false,
            K::Text { current } => {
                let initial = current.clone();
                let input = cx.new(|cx| InputState::new(window, cx).default_value(current));
                input.update(cx, |s, cx| s.focus(window, cx));
                let _sub =
                    cx.subscribe_in(&input, window, |this, _, ev: &InputEvent, w, cx| match ev {
                        InputEvent::PressEnter { .. } => {
                            this.commit_text_edit(w, cx);
                        }
                        InputEvent::Change => {
                            this.notify_workbench_dirty(cx);
                        }
                        _ => {}
                    });
                E::Text {
                    row,
                    col,
                    initial,
                    input,
                    _sub,
                }
            }
            K::SingleChoice {
                options,
                selected,
                allow_clear,
            } => E::SingleChoice {
                row,
                col,
                options,
                selected,
                allow_clear,
            },
            K::MultiChoice { options } => E::MultiChoice { row, col, options },
            K::ImpactRatings { categories } => E::ImpactRatings {
                row,
                col,
                categories,
            },
            K::LinkPicker { .. } => {
                let Some(picker) = picker else {
                    return false;
                };
                let (cat, wb, me) = (
                    self.catalog.clone(),
                    self.workbench.clone(),
                    cx.weak_entity(),
                );
                let view = cx.new(|cx| {
                    let mut v = MultiLinkPickerView::from_picker(picker, cat, wb, window, cx);
                    v.set_on_close(move |w, cx| {
                        let _ = me.update(cx, |this, cx| this.cancel_edit(w, cx));
                    });
                    v
                });
                E::LinkPicker { row, col, view }
            }
        };
        self.editor = Some(editor);
        if !matches!(
            self.editor,
            Some(ActiveEditor::Text { .. } | ActiveEditor::LinkPicker { .. })
        ) {
            window.focus(&self.focus_handle, cx);
        }
        cx.notify();
        true
    }

    /// Opens an inline editor using `project` directly without borrowing `Workbench`.
    pub(super) fn start_edit_with_project(
        &mut self,
        project: &Project,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        !self.source_mode
            && self
                .prepare_cell(project)
                .is_some_and(|p| self.open_editor_kind(p, window, cx))
    }

    pub(super) fn can_run_grid_command(&self) -> bool {
        !self.is_editing() && !self.source_mode && self.filter_col.is_none()
    }

    fn shown_rows(&self) -> Vec<TableRow> {
        self.filtered_indices
            .iter()
            .filter_map(|&i| self.rows.get(i).cloned())
            .collect()
    }

    pub(super) fn prepare_add_row(
        &self,
        project: &Project,
    ) -> Result<(Edit, Selection), GridError> {
        if !self.can_run_grid_command() || self.table == TableId::Problems {
            return Err(GridError::NotEditable);
        }
        let n = project.methodology().element_names();
        let fragment_noun = self.catalog.tr("fragment");
        let misuse_case_noun = self.catalog.tr("misuse-case");
        let shared_step_noun = self.catalog.tr("shared-step");
        let singular: &str = match self.table {
            TableId::Assets => &n.asset.singular,
            TableId::Damage => &n.damage_scenario.singular,
            TableId::Threats | TableId::Risks => &n.threat_scenario.singular,
            TableId::Controls => &n.security_control.singular,
            TableId::Goals => &n.cybersecurity_goal.singular,
            TableId::Claims => &n.cybersecurity_claim.singular,
            TableId::SharedSteps => &shared_step_noun,
            TableId::Fragments => &fragment_noun,
            TableId::MisuseCases => &misuse_case_noun,
            TableId::Problems => return Err(GridError::NotEditable),
        };
        let name = self.catalog.tr_with("grid-new-row", &[("kind", singular)]);
        grid::add_row_edit(project, self.table, self.owner, name)
    }

    pub(super) fn prepare_delete_selected(&self) -> Option<Edit> {
        if !self.can_run_grid_command() || self.table == TableId::Problems || self.source_mode {
            return None;
        }
        let targets: Vec<_> = self
            .selection?
            .row_range()
            .filter_map(|r| self.displayed_row(r)?.target)
            .collect();
        grid::delete_rows_edit(&targets)
    }

    pub(super) fn prepare_fill_down(&self, project: &Project) -> Result<Edit, GridError> {
        if !self.can_run_grid_command() || self.table == TableId::Problems {
            return Err(GridError::NotEditable);
        }
        let Some(sel) = self.selection else {
            return Err(GridError::NothingToFill);
        };
        grid::fill_down(
            project,
            self.table,
            &self.shown_rows(),
            &self.visible_cols,
            sel,
        )
    }

    pub(super) fn prepare_paste_tsv(
        &self,
        project: &Project,
        tsv: &str,
    ) -> Result<Edit, GridError> {
        if !self.can_run_grid_command() || self.table == TableId::Problems {
            return Err(GridError::NotEditable);
        }
        let (start_row, start_col) = self
            .selection
            .map_or((0, 0), |s| (*s.row_range().start(), *s.col_range().start()));
        let vocab = vocabulary_for_lang(project.methodology(), self.catalog.language().code());
        grid::paste_tsv(
            project,
            self.table,
            self.owner,
            &self.shown_rows(),
            &self.visible_cols,
            start_row,
            start_col,
            tsv,
            &vocab,
            &self.catalog,
        )
    }

    pub(super) fn focus_added_row_with(
        &mut self,
        added: Selection,
        project: &Project,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let vis_row = self
            .filtered_indices
            .iter()
            .position(|&idx| self.rows.get(idx).and_then(|r| r.target) == Some(added));
        let vis_col = self.visible_cols.iter().position(|col| col.key == "name");
        if let (Some(vis_row), Some(vis_col)) = (vis_row, vis_col) {
            self.selection = Some(GridSelection::single(vis_row, vis_col));
            self.start_edit_with_project(project, window, cx);
        }
    }

    fn apply_grid_edit(
        &mut self,
        res: Result<Edit, GridError>,
        wb: &Entity<Workbench>,
        cx: &mut Context<Self>,
    ) -> bool {
        let edit = match res {
            Ok(edit) => edit,
            Err(err) => {
                wb.update(cx, |w, cx| w.set_note(Some(err.text_in(&w.catalog)), cx));
                return false;
            }
        };
        let id = cx.entity_id();
        if !wb.update(cx, |w, cx| w.apply_edit_skipping(&edit, Some(id), cx)) {
            return false;
        }
        self.self_refresh(wb, cx);
        true
    }

    /// Appends a new row to this table and opens inline editing on its `"name"` cell.
    pub fn add_row(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.can_run_grid_command() {
            return false;
        }
        let Some(wb) = self.edit_workbench(cx) else {
            return false;
        };
        let res = self.prepare_add_row(wb.read(cx).workspace().project());
        let (edit, added) = match res {
            Ok(pair) => pair,
            Err(err) => {
                wb.update(cx, |w, cx| w.set_note(Some(err.text_in(&w.catalog)), cx));
                return false;
            }
        };
        if !self.apply_grid_edit(Ok(edit), &wb, cx) {
            return false;
        }
        let project = wb.read(cx).workspace().project().clone();
        self.focus_added_row_with(added, &project, window, cx);
        true
    }

    /// Deletes all selected rows in a single undo step (refused on `Problems`).
    pub fn delete_selected(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.can_run_grid_command() || self.table == TableId::Problems {
            return false;
        }
        let (Some(wb), Some(edit)) = (self.edit_workbench(cx), self.prepare_delete_selected())
        else {
            return false;
        };
        self.apply_grid_edit(Ok(edit), &wb, cx)
    }

    /// Fills editable values from the top selected row into lower selected rows.
    pub fn fill_down(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.can_run_grid_command() {
            return false;
        }
        let Some(wb) = self.edit_workbench(cx) else {
            return false;
        };
        let res = self.prepare_fill_down(wb.read(cx).workspace().project());
        self.apply_grid_edit(res, &wb, cx)
    }

    /// Formats the selected cells as TSV and writes them to the clipboard.
    pub fn copy_selection(&self, cx: &mut App) -> Option<String> {
        if !self.can_run_grid_command() {
            return None;
        }
        let sel = self.selection?;
        let all_cols = self.table.columns();
        let col_indices: Vec<usize> = self
            .visible_cols
            .iter()
            .filter_map(|vc| all_cols.iter().position(|c| c.key == vc.key))
            .collect();
        let tsv = grid::format_tsv(&self.shown_rows(), &col_indices, sel);
        cx.write_to_clipboard(ClipboardItem::new_string(tsv.clone()));
        Some(tsv)
    }

    /// Parses `tsv` and applies it at the selection anchor in a single undo step.
    pub fn paste_tsv_text(&mut self, tsv: &str, cx: &mut Context<Self>) -> bool {
        if !self.can_run_grid_command() {
            return false;
        }
        let Some(wb) = self.edit_workbench(cx) else {
            return false;
        };
        let res = self.prepare_paste_tsv(wb.read(cx).workspace().project(), tsv);
        self.apply_grid_edit(res, &wb, cx)
    }

    /// Reads TSV text from the system clipboard and pastes it into this table.
    pub fn paste_clipboard(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.can_run_grid_command() {
            return false;
        }
        let Some(tsv) = cx.read_from_clipboard().and_then(|item| item.text()) else {
            return false;
        };
        self.paste_tsv_text(&tsv, cx)
    }

    /// Opens the inline editor for the active cell, refusing in read-only mode.
    pub fn start_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.edit_workbench(cx).is_some_and(|wb| {
            let p = self.prepare_cell(wb.read(cx).workspace().project());
            p.is_some_and(|p| self.open_editor_kind(p, window, cx))
        })
    }

    /// Closes any active inline editor without committing and restores focus.
    pub fn cancel_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editor = None;
        self.notify_workbench_dirty(cx);
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    /// Whether this tab has an uncommitted cell-editor draft whose text
    /// differs from the cell's committed value.
    #[must_use]
    pub fn has_pending_edit(&self, cx: &App) -> bool {
        match &self.editor {
            Some(ActiveEditor::Text { initial, input, .. }) => {
                input.read(cx).value().as_ref() != initial.as_str()
            }
            _ => false,
        }
    }

    /// Replaces the text in the active [`ActiveEditor::Text`] without
    /// committing (simulates typing without pressing Enter).
    pub fn set_editor_text(
        &mut self,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(ActiveEditor::Text { input, .. }) = &self.editor else {
            return false;
        };
        let owned = text.to_owned();
        input.update(cx, |s, cx| s.set_value(owned, window, cx));
        self.notify_workbench_dirty(cx);
        true
    }

    /// Extracts `(table, targets, col_spec, input)` for an uncommitted text
    /// draft so [`Workbench`] can validate and commit it without re-entrancy.
    pub(super) fn pending_edit_input(
        &self,
        cx: &App,
    ) -> Option<(
        TableId,
        Vec<Selection>,
        &'static aegis_client::view::ColumnSpec,
        CellInput,
    )> {
        let ActiveEditor::Text {
            col,
            initial,
            input,
            ..
        } = self.editor.as_ref()?
        else {
            return None;
        };
        let val = input.read(cx).value().to_string();
        if val == *initial {
            return None;
        }
        let sel = self.selection?;
        let spec = *self.visible_cols.get(*col)?;
        let targets: Vec<_> = sel
            .row_range()
            .filter_map(|r| self.displayed_row(r)?.target)
            .collect();
        if targets.is_empty() {
            return None;
        }
        Some((self.table, targets, spec, CellInput::Text(val)))
    }

    /// Clears the active editor after [`Workbench`] commits its draft.
    pub(super) fn clear_editor(&mut self, cx: &mut Context<Self>) {
        self.editor = None;
        cx.notify();
    }

    fn notify_workbench_dirty(&self, cx: &mut Context<Self>) {
        let dirty = self.has_pending_edit(cx);
        if let Some(wb) = self.workbench.upgrade() {
            let id = cx.entity_id();
            wb.update(cx, |w, cx| w.set_tab_editor_dirty(id, dirty, cx));
        }
    }

    /// Whether an inline cell editor or popover is currently active.
    #[must_use]
    pub fn is_editing(&self) -> bool {
        self.editor.is_some()
    }

    /// Active inline multi-link picker view, when editing a `Links` cell.
    #[must_use]
    pub fn active_link_picker(&self) -> Option<&Entity<MultiLinkPickerView>> {
        match &self.editor {
            Some(ActiveEditor::LinkPicker { view, .. }) => Some(view),
            _ => None,
        }
    }

    /// Commits `input` across every selected row in the active (or editor) column.
    ///
    /// Preserves `self.editor` on error so the user can fix input.
    pub fn commit_input(
        &mut self,
        input: CellInput,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let (Some(wb), Some(sel)) = (self.edit_workbench(cx), self.selection) else {
            return false;
        };
        let col_ix = self.editor.as_ref().map_or(sel.active_col, |e| e.pos().1);
        let Some(&col) = self.visible_cols.get(col_ix) else {
            return false;
        };
        let targets: Vec<_> = sel
            .row_range()
            .filter_map(|r| self.displayed_row(r)?.target)
            .collect();
        let res = {
            let p = wb.read(cx).workspace().project();
            grid::edit_cells(p, self.table, &targets, col, &input)
        };
        let edit = match res {
            Ok(edit) => edit,
            Err(err) => {
                wb.update(cx, |w, cx| w.set_note(Some(err.text_in(&w.catalog)), cx));
                return false;
            }
        };
        let id = cx.entity_id();
        if !wb.update(cx, |w, cx| w.apply_edit_skipping(&edit, Some(id), cx)) {
            return false;
        }
        self.editor = None;
        self.notify_workbench_dirty(cx);
        self.self_refresh(&wb, cx);
        window.focus(&self.focus_handle, cx);
        true
    }

    /// Reads the active [`ActiveEditor::Text`] input and commits it via [`Self::commit_input`].
    pub fn commit_text_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(ActiveEditor::Text { input, .. }) = &self.editor else {
            return false;
        };
        let val = input.read(cx).value().to_string();
        self.commit_input(CellInput::Text(val), window, cx)
    }

    /// Handles logical grid keys (`"escape"`, arrows, `"tab"`, `"enter"`, `"f2"`).
    pub fn handle_grid_key(
        &mut self,
        key: &str,
        shift: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if key == "escape" {
            if self.col_resize.take().is_some() {
                cx.notify();
                return true;
            }
            if self.is_editing() {
                self.cancel_edit(window, cx);
                return true;
            }
            if self.filter_col.take().is_some() {
                window.focus(&self.focus_handle, cx);
                cx.notify();
                return true;
            }
            if self.chooser_open {
                self.toggle_chooser(cx);
                return true;
            }
            if self.source_mode {
                self.source_mode = false;
                cx.notify();
                return true;
            }
            if self.selection.take().is_some() {
                self.sync_workbench_selection(cx);
                cx.notify();
                return true;
            }
            return false;
        }
        if self.is_editing() || self.source_mode || self.filter_col.is_some() {
            return false;
        }
        match key {
            "up" | "down" | "left" | "right" | "tab" => {
                let (rows, cols) = (self.filtered_indices.len(), self.visible_cols.len());
                if rows == 0 || cols == 0 {
                    return false;
                }
                if let Some(sel) = &mut self.selection {
                    let (dr, dc, ext) = match key {
                        "up" => (-1, 0, shift),
                        "down" => (1, 0, shift),
                        "left" => (0, -1, shift),
                        "right" => (0, 1, shift),
                        _ => (0, if shift { -1 } else { 1 }, false),
                    };
                    sel.move_by(dr, dc, rows, cols, ext);
                } else {
                    self.selection = Some(GridSelection::single(0, 0));
                }
                self.sync_workbench_selection(cx);
                cx.notify();
                true
            }
            "enter" | "f2" => self.start_edit(window, cx),
            _ => false,
        }
    }

    pub(super) fn handle_key_event(
        &mut self,
        ev: &KeyDownEvent,
        capture: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let m = ev.keystroke.modifiers;
        if m.control || m.alt || m.platform || m.function {
            return;
        }
        let key = ev.keystroke.key.as_str();
        // Only while the table itself has the keys: not while the user types
        // in a cell or in a filter.
        if capture && self.focus_handle.is_focused(w) && self.handle_chooser_key(key, m.shift, cx) {
            cx.stop_propagation();
            return;
        }
        let handled = if capture {
            key == "escape"
                && (self.col_resize.is_some()
                    || (self.editor.is_some()
                        && !matches!(self.editor, Some(ActiveEditor::LinkPicker { .. })))
                    || self.filter_col.is_some()
                    || self.source_mode)
                && self.handle_grid_key("escape", false, w, cx)
        } else {
            self.handle_grid_key(key, m.shift, w, cx)
        };
        if handled {
            cx.stop_propagation();
        }
    }

    pub(super) fn render_editor_overlay(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (col, body) = match self.editor.as_ref()? {
            ActiveEditor::Text { .. } => return None,
            ActiveEditor::SingleChoice {
                col,
                options,
                selected,
                allow_clear,
                ..
            } => (
                *col,
                self.render_single_choice(options, *selected, *allow_clear, cx),
            ),
            ActiveEditor::MultiChoice { col, options, .. } => {
                (*col, self.render_multi_choice(options, cx))
            }
            ActiveEditor::ImpactRatings {
                col, categories, ..
            } => (*col, self.render_impact_ratings(categories, cx)),
            ActiveEditor::LinkPicker { col, view, .. } => (*col, view.clone().into_any_element()),
        };
        let th = cx.theme();
        let heading = self.headings.get(col).cloned().unwrap_or_default();
        let close = Button::new("table-editor-close")
            .ghost()
            .xsmall()
            .icon(IconName::Close)
            .on_click(cx.listener(|this, _, w, cx| this.cancel_edit(w, cx)));
        Some(
            super::widgets::fade_in(
                "table-editor-overlay-in",
                v_flex()
                    .id("table-editor-overlay")
                    .absolute()
                    .top(px(44.))
                    .right(px(12.))
                    .w(px(360.))
                    .bg(th.background)
                    .border_1()
                    .border_color(th.border)
                    .rounded_md()
                    .shadow_lg()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        h_flex()
                            .justify_between()
                            .px_2()
                            .py_1()
                            .bg(th.title_bar)
                            .border_b_1()
                            .border_color(th.border)
                            .child(div().text_xs().font_semibold().child(heading))
                            .child(close),
                    )
                    .child(
                        div()
                            .id("table-editor-body")
                            .p_2()
                            .max_h(px(420.))
                            .overflow_y_scroll()
                            .child(body),
                    ),
            )
            .into_any_element(),
        )
    }
}
