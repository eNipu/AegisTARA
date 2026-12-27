//! Figures tab (job 230, ARC-01): the pictures of a server project's report,
//! what each is attached to, and a caption field with target chips for the
//! selected one. The rules (rows, target labels, which elements a figure may
//! be attached to) live in `aegis_client::figures`; this view only draws them
//! and follows the server while it is open.

use std::rc::Rc;

use aegis_client::commands::Command as SessionCommand;
use aegis_client::figures::{
    FigureRow, PROJECT_TARGET, caption_from_file_name, check_figure, element_choice, figure_rows,
    read_figure,
};
use aegis_client::i18n::Catalog;
use aegis_client::view::Selection;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    App, AppContext as _, Context, Entity, FocusHandle, InteractiveElement as _, IntoElement,
    ParentElement as _, PathPromptOptions, PromptButton, PromptLevel, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, WeakEntity, Window, div, px,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::dock::panel_handle;
use gpui_component::input::{Input, InputState};
use gpui_component::{ActiveTheme as _, Disableable as _, Sizable as _, h_flex, v_flex};

use super::color;
use super::panels::dock_panel;
use super::widgets::{
    HoldsKeyboard as _, Pressable as _, breadcrumb_bar, columns, said, section_heading, styled_chip,
};
use super::workbench::{Workbench, remove};
use crate::theme::{Tokens, dark, light};

/// The Figures tab: the project's figures, the selected one's caption and
/// the element it is attached to.
pub struct FiguresTab {
    focus_handle: FocusHandle,
    title: SharedString,
    project_name: SharedString,
    rows: Vec<FigureRow>,
    selected: Option<String>,
    caption: Entity<InputState>,
    target: String,
    element: Option<(String, String)>,
    read_only: Option<String>,
    catalog: Rc<Catalog>,
    workbench: WeakEntity<Workbench>,
    light: Tokens,
    dark: Tokens,
}

dock_panel!(FiguresTab, "FiguresTab");

impl FiguresTab {
    /// Builds an empty tab; the workbench fills it from the server.
    pub fn new(
        title: SharedString,
        project_name: SharedString,
        catalog: Rc<Catalog>,
        workbench: WeakEntity<Workbench>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let placeholder = catalog.tr("figures-caption");
        let caption = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        Self {
            focus_handle: cx.focus_handle(),
            title,
            project_name,
            rows: Vec::new(),
            selected: None,
            caption,
            target: PROJECT_TARGET.to_owned(),
            element: None,
            read_only: None,
            catalog,
            workbench,
            light: light(),
            dark: dark(),
        }
    }

    /// The figures shown, in the server's order.
    #[must_use]
    pub fn rows(&self) -> &[FigureRow] {
        &self.rows
    }

    /// The selected figure's row, if any.
    #[must_use]
    pub fn selected(&self) -> Option<&FigureRow> {
        let id = self.selected.as_deref()?;
        self.rows.iter().find(|r| r.figure_id == id)
    }

    /// The chosen wire target.
    #[must_use]
    pub fn target(&self) -> &str {
        &self.target
    }

    /// The element selected in the explorer that a figure may be attached
    /// to: its wire target and label.
    #[must_use]
    pub fn element(&self) -> Option<&(String, String)> {
        self.element.as_ref()
    }

    /// Why the project cannot be changed; `None` when it can.
    #[must_use]
    pub fn read_only(&self) -> Option<&str> {
        self.read_only.as_deref()
    }

    /// The caption field's text.
    #[must_use]
    pub fn caption_text(&self, cx: &App) -> String {
        self.caption.read(cx).value().to_string()
    }

    /// Selects the figure `figure_id` and fills the caption and target from
    /// it; does nothing when no row has that id.
    pub fn select(&mut self, figure_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self.rows.iter().find(|r| r.figure_id == figure_id) else {
            return;
        };
        let (caption, target) = (row.caption.clone(), row.target.clone());
        self.selected = Some(figure_id.to_owned());
        self.target = target;
        self.set_caption(&caption, window, cx);
        cx.notify();
    }

    /// Sets the caption field's text.
    pub fn set_caption(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let text = text.to_owned();
        self.caption
            .update(cx, |i, cx| i.set_value(text, window, cx));
    }

    /// Chooses the wire target the figure is attached to.
    pub fn choose_target(&mut self, target: &str, cx: &mut Context<Self>) {
        target.clone_into(&mut self.target);
        cx.notify();
    }

    /// Shows `rows` and `read_only`; returns whether anything changed.
    pub(super) fn set_state(
        &mut self,
        rows: Vec<FigureRow>,
        read_only: Option<String>,
        cx: &mut Context<Self>,
    ) -> bool {
        if rows == self.rows && read_only == self.read_only {
            return false;
        }
        self.rows = rows;
        self.read_only = read_only;
        if self.selected().is_none() {
            self.selected = None;
        }
        self.keep_target_offered();
        cx.notify();
        true
    }

    /// Shows the element selected in the explorer as a target chip.
    pub(super) fn set_element(
        &mut self,
        element: Option<(String, String)>,
        cx: &mut Context<Self>,
    ) {
        let before = (self.element.clone(), self.target.clone());
        self.element = element;
        self.keep_target_offered();
        if before.0 != self.element || before.1 != self.target {
            cx.notify();
        }
    }

    /// Keeps the chosen target one a chip shows: else the selected row's
    /// own target, or the project when no row is selected.
    fn keep_target_offered(&mut self) {
        let row_target = self.selected().map(|r| r.target.clone());
        let offered = self.target == PROJECT_TARGET
            || row_target.as_deref() == Some(self.target.as_str())
            || self
                .element
                .as_ref()
                .is_some_and(|(w, _)| *w == self.target);
        if !offered {
            self.target = row_target.unwrap_or_else(|| PROJECT_TARGET.to_owned());
        }
    }

    /// Runs `f` on the workbench once the current event is handled, so the
    /// workbench never updates this tab while its listener runs.
    fn defer_workbench(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut Workbench, &mut Window, &mut Context<Workbench>) + 'static,
    ) {
        let wb = self.workbench.clone();
        window.defer(cx, move |window, cx| {
            if let Some(wb) = wb.upgrade() {
                wb.update(cx, |w, cx| f(w, window, cx));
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

impl Render for FiguresTab {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.tokens(cx).clone();
        let (line, ink, muted) = (color(&t.line), color(&t.ink), color(&t.ink_muted));
        let (wash, accent) = (color(&t.accent_wash), color(&t.accent));
        let tr = |id: &str| self.catalog.tr(id);

        let mut list = v_flex()
            .id("figures-list")
            .flex_1()
            .min_w_0()
            .overflow_y_scroll()
            .p_3();
        if self.rows.is_empty() {
            list = list.child(div().text_color(muted).child(said(tr("figures-empty"))));
        } else {
            let selected = self.selected.as_deref();
            let rows = self.rows.iter().enumerate().map(|(ix, r)| {
                let on = selected == Some(r.figure_id.as_str());
                let id = r.figure_id.clone();
                let caption = if r.caption.is_empty() {
                    div()
                        .text_color(muted)
                        .child(said(tr("figures-no-caption")))
                } else {
                    div().child(said(r.caption.clone()))
                };
                let facts = [&r.target_label, &r.format, &r.dimensions, &r.size]
                    .map(|s| div().text_color(muted).child(said(s.clone())));
                h_flex()
                    .id(SharedString::from(format!("figure-row-{ix}")))
                    .cursor_pointer()
                    .gap_3()
                    .px_2()
                    .py_1()
                    .border_b_1()
                    .border_color(line)
                    .when(on, |d| d.bg(wash))
                    .child(caption.flex_1().min_w_0())
                    .children(facts)
                    .pressable()
                    .aria_toggled(on.into())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.select(&id, window, cx);
                    }))
            });
            list = list.children(rows);
        }

        // What is always there to attach a figure to.
        let fixed = [
            (
                "figure-target-project",
                "figures-target-project",
                PROJECT_TARGET,
            ),
            (
                "figure-target-description",
                "item-description",
                "item_description",
            ),
            ("figure-target-scope", "item-scope", "item_scope"),
        ];
        let chip = |id: &'static str, label: String, wire: String| {
            let on = self.target == wire;
            let base = if on {
                styled_chip(wash, accent)
            } else {
                styled_chip(color(&t.surface), line)
            };
            base.id(id)
                .cursor_pointer()
                .text_color(if on { ink } else { muted })
                .child(said(label))
                .pressable()
                .aria_toggled(on.into())
                .on_click(cx.listener(move |this, _, _, cx| this.choose_target(&wire, cx)))
        };
        let element_wire = self.element.as_ref().map(|(w, _)| w.as_str());
        let current = self
            .selected()
            .filter(|r| fixed.iter().all(|(_, _, wire)| r.target != *wire))
            .filter(|r| Some(r.target.as_str()) != element_wire);
        let chips = h_flex()
            .flex_wrap()
            .gap_1()
            .children(fixed.map(|(id, label, wire)| chip(id, tr(label), wire.to_owned())))
            .children(current.map(|r| {
                chip(
                    "figure-target-current",
                    r.target_label.clone(),
                    r.target.clone(),
                )
            }))
            .children(
                self.element
                    .as_ref()
                    .map(|(w, label)| chip("figure-target-element", label.clone(), w.clone())),
            );

        let form = v_flex()
            .id("figures-form")
            .w(px(320.))
            .flex_shrink_0()
            .overflow_y_scroll()
            .gap_2()
            .p_3()
            .border_l_1()
            .border_color(line)
            .children(
                self.read_only
                    .as_ref()
                    .map(|r| div().text_color(muted).child(said(r.clone()))),
            )
            .child(section_heading(tr("figures-caption"), muted))
            .child(Input::new(&self.caption))
            .child(section_heading(tr("figures-target"), muted))
            .child(chips);

        let locked = self.read_only.is_some();
        let none = locked || self.selected().is_none();
        let wrap =
            |id: &'static str, b: Button| div().debug_selector(move || id.to_owned()).child(b);
        let bar = h_flex()
            .justify_end()
            .gap_2()
            .p_2()
            .border_t_1()
            .border_color(line)
            .child(wrap(
                "figures-add",
                Button::new("figures-add")
                    .xsmall()
                    .primary()
                    .label(tr("figures-add"))
                    .disabled(locked)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.defer_workbench(window, cx, Workbench::prompt_add_figure);
                    })),
            ))
            .child(wrap(
                "figures-save",
                Button::new("figures-save")
                    .xsmall()
                    .label(tr("figures-save"))
                    .disabled(none)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.defer_workbench(window, cx, |w, _, cx| {
                            w.save_figure(cx);
                        });
                    })),
            ))
            .child(wrap(
                "figures-delete",
                Button::new("figures-delete")
                    .xsmall()
                    .label(tr("figures-delete"))
                    .disabled(none)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.defer_workbench(window, cx, Workbench::ask_delete_figure);
                    })),
            ));

        let crumbs = [self.project_name.clone(), self.title.clone()];
        v_flex()
            .id("figures-tab")
            .holds_keyboard(&self.focus_handle)
            .size_full()
            .text_sm()
            .text_color(ink)
            .bg(color(&t.surface))
            .child(breadcrumb_bar(&crumbs, None, &t))
            .child(columns().child(list).child(form))
            .child(bar)
    }
}

impl Workbench {
    /// The Figures tab, when it is open.
    #[must_use]
    pub fn figures_tab(&self) -> Option<&Entity<FiguresTab>> {
        self.figures.as_ref()
    }

    /// Opens the Figures tab of a server project (reusing it when it is
    /// open) and asks the server for the figures. A local project only gets
    /// a note: figures live on the server.
    pub fn show_figures(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(link) = &self.hosted else {
            self.set_note(Some(self.catalog.tr("figures-local-only")), cx);
            return;
        };
        // No wait: the rows follow once the session has the answer.
        let _ = link.session.send(SessionCommand::LoadFigures);
        let entity = match &self.figures {
            Some(e) => e.clone(),
            None => {
                let title = self.catalog.tr("cmd-show-figures").into();
                let name = SharedString::from(self.name.clone());
                let catalog = Rc::clone(&self.catalog);
                let wb = cx.weak_entity();
                let e = cx.new(|cx| FiguresTab::new(title, name, catalog, wb, window, cx));
                self.figures = Some(e.clone());
                e
            }
        };
        self.refresh_figures(cx);
        let element = element_choice(
            self.inspector().read(cx).selection(),
            self.workspace().project(),
            &self.names,
            &self.catalog,
        );
        entity.update(cx, |t, cx| t.set_element(element, cx));
        self.show_tab(panel_handle(entity), window, cx);
    }

    /// Shows the session's figures in the open tab; returns whether the tab
    /// changed. O(figures) per call (the server keeps at most 64 figures per
    /// project), and only runs while the tab is open.
    pub(super) fn refresh_figures(&mut self, cx: &mut Context<Self>) -> bool {
        let (Some(tab), Some(link)) = (&self.figures, &self.hosted) else {
            return false;
        };
        let vm = link.session.view();
        let rows = vm.project.as_ref().map_or_else(Vec::new, |p| {
            figure_rows(
                &p.figures,
                self.workspace().project(),
                &self.names,
                &self.catalog,
            )
        });
        let read_only = self.read_only.clone();
        tab.update(cx, |t, cx| t.set_state(rows, read_only, cx))
    }

    /// Offers the newly selected element as a target in the open tab. Uses
    /// `sel`, never the inspector, which may be calling this during its own
    /// update.
    pub(super) fn figures_selected(&mut self, sel: Option<Selection>, cx: &mut Context<Self>) {
        if let Some(tab) = &self.figures {
            let element =
                element_choice(sel, self.workspace().project(), &self.names, &self.catalog);
            tab.update(cx, |t, cx| t.set_element(element, cx));
        }
    }

    /// Uploads the picture `bytes` of the file `file_name` as a new figure
    /// attached to the tab's chosen target (the project when the tab is
    /// closed); returns whether it was sent. A wrong file only gets a note.
    pub fn add_figure(&mut self, file_name: &str, bytes: Vec<u8>, cx: &mut Context<Self>) -> bool {
        if self.hosted.is_none() {
            self.set_note(Some(self.catalog.tr("figures-local-only")), cx);
            return false;
        }
        if self.hosted_leaving() || self.refuse_read_only(cx) {
            return false;
        }
        if let Err(err) = check_figure(&bytes) {
            self.set_note(Some(err.message(file_name, &self.catalog)), cx);
            return false;
        }
        let target = self.figures.as_ref().map_or_else(
            || PROJECT_TARGET.to_owned(),
            |t| t.read(cx).target().to_owned(),
        );
        let command = SessionCommand::PutFigure {
            caption: caption_from_file_name(file_name),
            target,
            data: bytes,
        };
        self.send_figure_command(command, cx)
    }

    /// Sends the selected figure's new caption and target; returns whether
    /// it was sent (`false` when nothing changed).
    pub fn save_figure(&mut self, cx: &mut Context<Self>) -> bool {
        let Some((row, caption, target)) = self.figures.as_ref().and_then(|t| {
            let t = t.read(cx);
            let row = t.selected()?.clone();
            Some((
                row,
                t.caption_text(cx).trim().to_owned(),
                t.target().to_owned(),
            ))
        }) else {
            return false;
        };
        if self.hosted_leaving() || self.refuse_read_only(cx) {
            return false;
        }
        if caption == row.caption && target == row.target {
            return false;
        }
        let figure_id = row.figure_id;
        let command = SessionCommand::UpdateFigure {
            figure_id,
            caption,
            target,
        };
        self.send_figure_command(command, cx)
    }

    /// Deletes the figure `figure_id` on the server; returns whether it was
    /// sent. The server cannot undo it.
    pub fn delete_figure(&mut self, figure_id: &str, cx: &mut Context<Self>) -> bool {
        if self.hosted_leaving() || self.refuse_read_only(cx) {
            return false;
        }
        let command = SessionCommand::DeleteFigure {
            figure_id: figure_id.to_owned(),
        };
        self.send_figure_command(command, cx)
    }

    /// Asks once before deleting the selected figure.
    pub fn ask_delete_figure(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self
            .figures
            .as_ref()
            .and_then(|t| t.read(cx).selected().cloned())
        else {
            return;
        };
        if self.refuse_read_only(cx) {
            return;
        }
        let caption = if row.caption.is_empty() {
            self.catalog.tr("figures-no-caption")
        } else {
            row.caption
        };
        let title = self
            .catalog
            .tr_with("figures-delete-title", &[("caption", &caption)]);
        let detail = self.catalog.tr("figures-delete-detail");
        let answers = [
            PromptButton::ok(self.catalog.tr("figures-delete-confirm")),
            PromptButton::cancel(self.catalog.tr("figures-delete-cancel")),
        ];
        let rx = window.prompt(PromptLevel::Critical, &title, Some(&detail), &answers, cx);
        let id = row.figure_id;
        cx.spawn_in(window, async move |this, cx| {
            if rx.await.ok() == Some(0) {
                let _ = this.update(cx, |w, cx| w.delete_figure(&id, cx));
            }
        })
        .detach();
    }

    /// Asks the OS for a picture and uploads it as a new figure.
    pub(super) fn prompt_add_figure(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.hosted_leaving() || self.refuse_read_only(cx) {
            return;
        }
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(self.catalog.tr("figures-add").into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(path) = paths.first()
            {
                let name = path.file_name().map_or_else(
                    || path.to_string_lossy().into_owned(),
                    |n| n.to_string_lossy().into_owned(),
                );
                let read = read_figure(path);
                let _ = this.update(cx, |w, cx| match read {
                    Ok(bytes) => {
                        w.add_figure(&name, bytes, cx);
                    }
                    Err(err) => {
                        let note = err.message(&name, &w.catalog);
                        w.set_note(Some(note), cx);
                    }
                });
            }
        })
        .detach();
    }

    /// Sends a figure command and puts a refusal in the note.
    fn send_figure_command(&mut self, command: SessionCommand, cx: &mut Context<Self>) -> bool {
        match self.hosted_command(command, cx) {
            Ok(()) => true,
            Err(text) => {
                self.set_note(Some(text), cx);
                false
            }
        }
    }

    /// Closes the Figures tab, if it is open.
    pub(super) fn close_figures(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(e) = self.figures.take() {
            remove(&self.area, &e, window, cx);
        }
    }
}
