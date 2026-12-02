//! Figures tab (job 230, ARC-01): the pictures of a server project's report,
//! what each is attached to, and a caption field with target chips for the
//! selected one. The rules (rows, target labels, which elements a figure may
//! be attached to) live in `aegis_client::figures`; this view only draws them
//! and follows the server while it is open.

use std::rc::Rc;

use aegis_client::commands::Command as SessionCommand;
use aegis_client::figures::{FigureRow, PROJECT_TARGET, element_choice, figure_rows};
use aegis_client::i18n::Catalog;
use aegis_client::view::Selection;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    App, AppContext as _, Context, Entity, FocusHandle, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, SharedString, StatefulInteractiveElement as _, Styled as _,
    WeakEntity, Window, div, px,
};
use gpui_component::dock::panel_handle;
use gpui_component::input::{Input, InputState};
use gpui_component::{ActiveTheme as _, h_flex, v_flex};

use super::color;
use super::panels::dock_panel;
use super::widgets::{breadcrumb_bar, section_heading, styled_chip};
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
    #[expect(
        dead_code,
        reason = "the Add, Save and Delete buttons of slice 230c send through it"
    )]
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
            list = list.child(div().text_color(muted).child(tr("figures-empty")));
        } else {
            let selected = self.selected.as_deref();
            let rows = self.rows.iter().enumerate().map(|(ix, r)| {
                let on = selected == Some(r.figure_id.as_str());
                let id = r.figure_id.clone();
                let caption = if r.caption.is_empty() {
                    div().text_color(muted).child(tr("figures-no-caption"))
                } else {
                    div().child(r.caption.clone())
                };
                let facts = [&r.target_label, &r.format, &r.dimensions, &r.size]
                    .map(|s| div().text_color(muted).child(s.clone()));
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
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.select(&id, window, cx);
                    }))
            });
            list = list.children(rows);
        }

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
                .child(label)
                .on_click(cx.listener(move |this, _, _, cx| this.choose_target(&wire, cx)))
        };
        let element_wire = self.element.as_ref().map(|(w, _)| w.as_str());
        let current = self
            .selected()
            .filter(|r| r.target != PROJECT_TARGET && Some(r.target.as_str()) != element_wire);
        let chips = h_flex()
            .flex_wrap()
            .gap_1()
            .child(chip(
                "figure-target-project",
                tr("figures-target-project"),
                PROJECT_TARGET.to_owned(),
            ))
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
                    .map(|r| div().text_color(muted).child(r.clone())),
            )
            .child(section_heading(tr("figures-caption"), muted))
            .child(Input::new(&self.caption))
            .child(section_heading(tr("figures-target"), muted))
            .child(chips);

        let crumbs = [self.project_name.clone(), self.title.clone()];
        v_flex()
            .id("figures-tab")
            .size_full()
            .text_sm()
            .text_color(ink)
            .bg(color(&t.surface))
            .child(breadcrumb_bar(&crumbs, None, &t))
            .child(h_flex().flex_1().min_h_0().child(list).child(form))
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
            self.workspace.project(),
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
                self.workspace.project(),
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
            let element = element_choice(sel, self.workspace.project(), &self.names, &self.catalog);
            tab.update(cx, |t, cx| t.set_element(element, cx));
        }
    }

    /// Closes the Figures tab, if it is open.
    pub(super) fn close_figures(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(e) = self.figures.take() {
            remove(&self.area, &e, window, cx);
        }
    }
}
