//! Excel import tab (job 231, INT-02): the opened workbook's sheets, the
//! column each TARA field reads, and a live dry-run preview of what the
//! import would add. The rules live in `aegis_client::excel_import`; this
//! view only draws the [`ImportScreen`] and forwards the user's choices.

use std::rc::Rc;

use aegis_client::commands::Command as SessionCommand;
use aegis_client::excel_import::{ExcelField, ImportScreen, read_file};
use aegis_client::i18n::Catalog;
use aegis_client::phrase::Explain as _;
use aegis_model::{ElementNamesDef, Project};
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AppContext as _, Context, Entity, FocusHandle, InteractiveElement as _, IntoElement,
    ParentElement as _, PathPromptOptions, Render, SharedString, StatefulInteractiveElement as _,
    Styled as _, WeakEntity, Window, div, px,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::dock::panel_handle;
use gpui_component::notification::Notification;
use gpui_component::{ActiveTheme as _, Disableable as _, Sizable as _, h_flex, v_flex};

use super::color;
use super::panels::dock_panel;
use super::widgets::{
    HoldsKeyboard as _, Pressable as _, breadcrumb_bar, columns, said, section_heading,
    styled_chip, toast,
};
use super::workbench::{Workbench, now_ms, remove};
use crate::local;
use crate::theme::{Tokens, dark, light};

/// The most rows that cannot be imported listed in the preview.
const MAX_UNMAPPED_SHOWN: usize = 100;

/// The Excel import screen: sheet and column choices with a live preview.
pub struct ExcelImportTab {
    focus_handle: FocusHandle,
    title: SharedString,
    project_name: SharedString,
    screen: ImportScreen,
    expanded: Option<ExcelField>,
    catalog: Rc<Catalog>,
    names: ElementNamesDef,
    workbench: WeakEntity<Workbench>,
    light: Tokens,
    dark: Tokens,
}

dock_panel!(ExcelImportTab, "ExcelImportTab");

/// The text shown for column `col`: its heading, or `#n` when the heading
/// is blank or missing.
fn heading_text(headers: &[String], col: usize) -> String {
    match headers.get(col) {
        Some(h) if !h.trim().is_empty() => h.clone(),
        _ => format!("#{}", col + 1),
    }
}

impl ExcelImportTab {
    /// Builds the tab over `screen`.
    pub fn new(
        title: SharedString,
        project_name: SharedString,
        screen: ImportScreen,
        catalog: Rc<Catalog>,
        names: ElementNamesDef,
        workbench: WeakEntity<Workbench>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            title,
            project_name,
            screen,
            expanded: None,
            catalog,
            names,
            workbench,
            light: light(),
            dark: dark(),
        }
    }

    /// The import screen state shown.
    #[must_use]
    pub fn screen(&self) -> &ImportScreen {
        &self.screen
    }

    /// The field whose column list is open, if any.
    #[must_use]
    pub fn expanded(&self) -> Option<ExcelField> {
        self.expanded
    }

    /// Opens the column list of `field`, or closes it when it is open.
    pub fn toggle_field(&mut self, field: ExcelField, cx: &mut Context<Self>) {
        self.expanded = if self.expanded == Some(field) {
            None
        } else {
            Some(field)
        };
        cx.notify();
    }

    /// Switches to the sheet `name` and refreshes the preview.
    pub fn choose_sheet(&mut self, name: &str, cx: &mut Context<Self>) {
        if let Some(wb) = self.workbench.upgrade() {
            let wb = wb.read(cx);
            self.screen
                .choose_sheet(name, wb.workspace.project(), &wb.actor, now_ms());
        }
        self.expanded = None;
        cx.notify();
    }

    /// Maps `field` to column `col` (`None` unmaps it) and refreshes the
    /// preview.
    pub fn set_column(&mut self, field: ExcelField, col: Option<usize>, cx: &mut Context<Self>) {
        if let Some(wb) = self.workbench.upgrade() {
            let wb = wb.read(cx);
            self.screen
                .set_column(field, col, wb.workspace.project(), &wb.actor, now_ms());
        }
        self.expanded = None;
        cx.notify();
    }

    /// Shows a newly opened workbook.
    pub(super) fn set_screen(
        &mut self,
        screen: ImportScreen,
        project_name: SharedString,
        cx: &mut Context<Self>,
    ) {
        self.screen = screen;
        self.project_name = project_name;
        self.expanded = None;
        cx.notify();
    }

    /// Recomputes the preview against `project`; called by the workbench
    /// inside its own update, so it does not read the workbench.
    pub(super) fn refresh(
        &mut self,
        project: &Project,
        actor: &str,
        now_ms: u64,
        cx: &mut Context<Self>,
    ) {
        self.screen.refresh(project, actor, now_ms);
        cx.notify();
    }

    /// Closes the tab once the current event is handled.
    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let wb = self.workbench.clone();
        window.defer(cx, move |window, cx| {
            if let Some(wb) = wb.upgrade() {
                wb.update(cx, |w, cx| w.close_excel_import(window, cx));
            }
        });
    }

    /// Applies the import once the current event is handled: the workbench
    /// refreshes and closes this tab, which it cannot do during its update.
    fn apply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let wb = self.workbench.clone();
        window.defer(cx, move |window, cx| {
            if let Some(wb) = wb.upgrade() {
                wb.update(cx, |w, cx| w.apply_excel_import(window, cx));
            }
        });
    }

    fn tokens(&self, cx: &Context<Self>) -> &Tokens {
        if cx.theme().is_dark() {
            &self.dark
        } else {
            &self.light
        }
    }
}

impl Render for ExcelImportTab {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.tokens(cx).clone();
        let (line, ink, muted) = (color(&t.line), color(&t.ink), color(&t.ink_muted));
        let (wash, accent) = (color(&t.accent_wash), color(&t.accent));
        let chip = |id: SharedString, label: &str, on: bool| {
            let base = if on {
                styled_chip(wash, accent)
            } else {
                styled_chip(color(&t.surface), line)
            };
            base.id(id)
                .cursor_pointer()
                .text_color(if on { ink } else { muted })
                .child(said(label.to_owned()))
        };
        let tr = |id: &str| self.catalog.tr(id);
        let not_mapped = tr("excel-import-not-mapped");
        let screen = &self.screen;
        let (mapping, headers) = (screen.mapping(), screen.headers());

        let active = screen.active_sheet();
        let sheets: Vec<_> = screen
            .sheet_names()
            .into_iter()
            .enumerate()
            .map(|(ix, name)| {
                let owned = name.to_owned();
                chip(
                    format!("excel-sheet-{ix}").into(),
                    name,
                    active == Some(name),
                )
                .pressable()
                .on_click(cx.listener(move |this, _, _, cx| this.choose_sheet(&owned, cx)))
            })
            .collect();

        let fields: Vec<_> = ExcelField::ALL
            .iter()
            .enumerate()
            .map(|(ix, &field)| {
                let col = field.column(mapping);
                let shown = col.map_or_else(|| not_mapped.clone(), |c| heading_text(headers, c));
                let row = h_flex()
                    .id(SharedString::from(format!("excel-field-{ix}")))
                    .cursor_pointer()
                    .gap_2()
                    .py_1()
                    .border_b_1()
                    .border_color(line)
                    .child(
                        div()
                            .flex_1()
                            .child(said(field.label(&self.names, &self.catalog))),
                    )
                    .child(div().text_color(muted).child(said(shown)))
                    .pressable()
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle_field(field, cx)));
                let picker = (self.expanded == Some(field)).then(|| {
                    let none = chip("excel-column-none".into(), &not_mapped, col.is_none())
                        .pressable()
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.set_column(field, None, cx)),
                        );
                    let columns = (0..headers.len()).map(|c| {
                        chip(
                            format!("excel-column-{c}").into(),
                            &heading_text(headers, c),
                            col == Some(c),
                        )
                        .pressable()
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.set_column(field, Some(c), cx)),
                        )
                    });
                    h_flex()
                        .flex_wrap()
                        .gap_1()
                        .py_1()
                        .child(none)
                        .children(columns)
                });
                v_flex().child(row).children(picker)
            })
            .collect();

        let form = v_flex()
            .id("excel-import-form")
            .w(px(360.))
            .flex_shrink_0()
            .overflow_y_scroll()
            .gap_2()
            .p_3()
            .border_r_1()
            .border_color(line)
            .child(section_heading(tr("excel-import-file"), muted))
            .child(div().child(said(screen.file_name().to_owned())))
            .child(section_heading(tr("excel-import-sheet"), muted))
            .child(h_flex().flex_wrap().gap_1().children(sheets))
            .child(section_heading(tr("excel-import-columns"), muted))
            .child(v_flex().children(fields));

        let mut preview = v_flex()
            .id("excel-import-preview")
            .flex_1()
            .overflow_y_scroll()
            .gap_2()
            .p_3()
            .child(section_heading(tr("excel-import-preview"), muted));
        match screen.preview() {
            Err(err) => {
                let text = self.catalog.tr_with(
                    "excel-import-preview-failed",
                    &[("error", &err.text_in(&self.catalog))],
                );
                preview = preview.child(div().child(said(text)));
            }
            Ok(p) => {
                let counts =
                    screen
                        .counts(&self.names, &self.catalog)
                        .into_iter()
                        .map(|(label, n)| {
                            h_flex()
                                .gap_2()
                                .py_1()
                                .border_b_1()
                                .border_color(line)
                                .child(div().flex_1().child(said(label)))
                                .child(div().text_color(muted).child(said(n.to_string())))
                        });
                let rows = p.unmapped_rows.iter().take(MAX_UNMAPPED_SHOWN).map(|r| {
                    let n = r.row_number.to_string();
                    h_flex()
                        .gap_2()
                        .py_0p5()
                        .child(div().flex_shrink_0().child(said(
                            self.catalog.tr_with("excel-import-row", &[("row", &n)]),
                        )))
                        .child(
                            div()
                                .flex_1()
                                .text_color(muted)
                                .child(said(r.reason.text_in(&self.catalog))),
                        )
                });
                let hidden = p.unmapped_rows.len().saturating_sub(MAX_UNMAPPED_SHOWN);
                preview = preview
                    .children(counts)
                    .child(section_heading(tr("excel-import-unmapped"), muted))
                    .children(rows)
                    .when(hidden > 0, |d| {
                        let count = hidden.to_string();
                        d.child(
                            div().text_color(muted).child(said(
                                self.catalog
                                    .tr_with("excel-import-more-rows", &[("count", &count)]),
                            )),
                        )
                    });
            }
        }

        let count = screen.ops().len().to_string();
        let bar = h_flex()
            .justify_end()
            .gap_2()
            .p_2()
            .border_t_1()
            .border_color(line)
            .child(
                div()
                    .debug_selector(|| "excel-import-apply".to_owned())
                    .child(
                        Button::new("excel-import-apply")
                            .xsmall()
                            .primary()
                            .label(
                                self.catalog
                                    .tr_with("excel-import-apply", &[("count", &count)]),
                            )
                            .disabled(!screen.can_apply())
                            .on_click(cx.listener(|this, _, window, cx| this.apply(window, cx))),
                    ),
            )
            .child(
                div()
                    .debug_selector(|| "excel-import-close".to_owned())
                    .child(
                        Button::new("excel-import-close")
                            .xsmall()
                            .label(tr("excel-import-close"))
                            .on_click(cx.listener(|this, _, window, cx| this.close(window, cx))),
                    ),
            );

        let crumbs = [self.project_name.clone(), self.title.clone()];
        v_flex()
            .id("excel-import-tab")
            .holds_keyboard(&self.focus_handle)
            .size_full()
            .text_sm()
            .text_color(ink)
            .bg(color(&t.surface))
            .child(breadcrumb_bar(&crumbs, None, &t))
            .child(columns().child(form).child(preview))
            .child(bar)
    }
}

impl Workbench {
    /// The Excel import tab, when it is open.
    #[must_use]
    pub fn excel_import_tab(&self) -> Option<&Entity<ExcelImportTab>> {
        self.excel_import.as_ref()
    }

    /// Opens the workbook `bytes` named `file_name` in the Excel import tab
    /// (reusing the tab when it is open) and shows it. Returns `false`, with
    /// the reason in the status bar, when the bytes are not a workbook.
    pub fn open_excel_import(
        &mut self,
        file_name: &str,
        bytes: Vec<u8>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let opened = ImportScreen::open(
            file_name,
            bytes,
            self.workspace.project(),
            &self.actor,
            now_ms(),
        );
        let screen = match opened {
            Ok(s) => s,
            Err(err) => {
                self.note = Some(self.catalog.tr_with(
                    "excel-import-read-failed",
                    &[("file", file_name), ("error", &err.text_in(&self.catalog))],
                ));
                cx.notify();
                return false;
            }
        };
        let name = SharedString::from(self.name.clone());
        let entity = match &self.excel_import {
            Some(e) => {
                e.update(cx, |t, cx| t.set_screen(screen, name, cx));
                e.clone()
            }
            None => {
                let title = self.catalog.tr("excel-import-title").into();
                let catalog = Rc::clone(&self.catalog);
                let names = self.names.clone();
                let wb = cx.weak_entity();
                let e =
                    cx.new(|cx| ExcelImportTab::new(title, name, screen, catalog, names, wb, cx));
                self.excel_import = Some(e.clone());
                e
            }
        };
        self.show_tab(panel_handle(entity), window, cx);
        true
    }

    /// Adds the previewed elements as one edit, so one Undo takes them all
    /// back, locally or through the server session, then closes the tab.
    /// Returns `false`, with the reason in the status bar, when the project
    /// is read-only, there is nothing to import or the edit is refused.
    pub fn apply_excel_import(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.hosted_leaving() || self.refuse_read_only(cx) {
            return false;
        }
        let Some(tab) = &self.excel_import else {
            return false;
        };
        let screen = tab.read(cx).screen().clone();
        if !screen.can_apply() {
            self.set_note(Some(self.catalog.tr("excel-import-nothing")), cx);
            return false;
        }
        let count = screen.ops().len();
        let res = if self.hosted.is_some() {
            let preview = SessionCommand::PreviewExcelImport {
                bytes: screen.bytes().to_vec(),
                mapping: Box::new(screen.mapping().clone()),
            };
            let res = self
                .hosted_command(preview, cx)
                .and_then(|()| self.hosted_command(SessionCommand::ApplyExcelImport, cx));
            self.hosted_changed(res.clone(), None, cx);
            res
        } else {
            self.capture_prev_risks();
            let res = local::apply_ops(&mut self.workspace, screen.ops().to_vec())
                .map_err(|e| e.text_in(&self.catalog));
            self.changed(res.clone(), cx);
            res
        };
        if res.is_err() {
            return false;
        }
        self.close_excel_import(window, cx);
        let note = self.catalog.tr_with(
            "excel-import-done",
            &[("count", &count.to_string()), ("file", screen.file_name())],
        );
        self.set_note(Some(note.clone()), cx);
        toast(window, Notification::success(note), cx);
        true
    }

    /// Asks the OS for an Excel workbook and opens it in the import tab.
    /// Preview is allowed in a read-only project; only Import is refused.
    pub(super) fn prompt_excel_import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.hosted_leaving() {
            return;
        }
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(self.catalog.tr("cmd-import-excel").into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(path) = paths.first()
            {
                let name = path.file_name().map_or_else(
                    || path.to_string_lossy().into_owned(),
                    |n| n.to_string_lossy().into_owned(),
                );
                let read = read_file(path);
                let _ = this.update_in(cx, |w, window, cx| match read {
                    Ok(bytes) => {
                        w.open_excel_import(&name, bytes, window, cx);
                    }
                    Err(err) => {
                        let note = w.catalog.tr_with(
                            "excel-import-read-failed",
                            &[("file", &name), ("error", &err.text_in(&w.catalog))],
                        );
                        w.set_note(Some(note), cx);
                    }
                });
            }
        })
        .detach();
    }

    /// Recomputes the import preview after the project changed.
    pub(super) fn refresh_excel_import(&self, cx: &mut Context<Self>) {
        if let Some(tab) = &self.excel_import {
            let (project, actor) = (self.workspace.project(), self.actor.as_str());
            tab.update(cx, |t, cx| t.refresh(project, actor, now_ms(), cx));
        }
    }

    /// Closes the Excel import tab, if it is open.
    pub(super) fn close_excel_import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(e) = self.excel_import.take() {
            remove(&self.area, &e, window, cx);
        }
    }
}
