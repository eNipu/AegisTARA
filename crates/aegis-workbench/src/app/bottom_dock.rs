//! Interactive Bottom Dock panel: `Problems` (lint findings with filter and
//! click/keyboard navigation) and `Changes` (saved/pending workspace state,
//! active editor draft indicator, undo/redo) — job `191-bottom-dock`.

use std::rc::Rc;

use aegis_client::i18n::Catalog;
use aegis_client::pages::{ProblemRow, problems_in};
use aegis_client::view::Selection;
use aegis_client::workspace::Workspace;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Context, Div, FocusHandle, InteractiveElement as _, IntoElement, KeyDownEvent,
    ListState, MouseButton, ParentElement as _, Render, SharedString, Stateful,
    StatefulInteractiveElement as _, Styled as _, WeakEntity, Window, div, list, px,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::{
    ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _, StyledExt as _, h_flex,
    v_flex,
};

use super::color;
use super::panels::dock_panel;
use super::widgets::{
    HoldsKeyboard as _, Pressable as _, ROW_HEIGHT, fit_rows, hazard_pill, pill_box, reveal_row,
    rows_in_view, said, section_heading,
};
use super::workbench::Workbench;
use crate::theme::{Tokens, dark, light};

/// Which tab is active in the bottom dock.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BottomTab {
    /// Linter findings (`aegis_client::pages::problems`).
    #[default]
    Problems,
    /// Workspace saved / pending / draft / undo state.
    Changes,
}

/// Severity filter for the Problems tab.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ProblemFilter {
    /// Show both errors and warnings.
    #[default]
    All,
    /// Show blocking errors only.
    Errors,
    /// Show warnings only.
    Warnings,
}

/// Snapshot of workspace change/persistence status shown in the Changes tab.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChangesSnapshot {
    /// Project name.
    pub project_name: String,
    /// Folder path string (`None` for the in-memory sample or hosted snapshot).
    pub folder_path: Option<String>,
    /// Current workspace sequence number.
    pub current_seq: u64,
    /// Last saved sequence number.
    pub saved_seq: u64,
    /// Whether an open inline cell editor holds an uncommitted draft.
    pub editor_dirty: bool,
    /// Whether changes are unsaved relative to disk/save point.
    pub unsaved: bool,
    /// Whether undo is available.
    pub can_undo: bool,
    /// Whether redo is available.
    pub can_redo: bool,
    /// Active read-only reason, if any.
    pub read_only: Option<String>,
    /// The server of a hosted project, which saves changes by itself.
    pub server: Option<String>,
}

impl ChangesSnapshot {
    /// The message ID of the state shown beside the heading.
    #[must_use]
    pub fn state_id(&self) -> &'static str {
        if self.read_only.is_some() {
            "read-only"
        } else if self.editor_dirty {
            "dock-state-draft"
        } else if self.server.is_some() && self.unsaved {
            "dock-state-saving"
        } else if self.unsaved {
            "dock-state-unsaved"
        } else if self.server.is_some() {
            "dock-state-server"
        } else if self.folder_path.is_some() {
            "dock-state-saved"
        } else {
            "dock-state-sample"
        }
    }

    /// Where the project lives.
    #[must_use]
    pub fn location(&self, words: &Catalog) -> String {
        self.server
            .clone()
            .or_else(|| self.folder_path.clone())
            .unwrap_or_else(|| words.tr("dock-location-sample"))
    }
}

/// Interactive bottom dock (`Problems` | `Changes`) for [`Workbench`].
pub struct BottomPanel {
    focus_handle: FocusHandle,
    title: SharedString,
    workbench: WeakEntity<Workbench>,
    active_tab: BottomTab,
    filter: ProblemFilter,
    problems: Vec<ProblemRow>,
    selected_problem: Option<usize>,
    /// Which of the visible problems are in view.
    list: ListState,
    changes: ChangesSnapshot,
    catalog: Rc<Catalog>,
    light: Tokens,
    dark: Tokens,
}

dock_panel!(BottomPanel, "BottomPanel", dock);

impl BottomPanel {
    /// Creates the bottom dock panel populated from `ws` and `changes`.
    pub fn new(
        title: SharedString,
        ws: &Workspace,
        changes: ChangesSnapshot,
        catalog: Rc<Catalog>,
        workbench: WeakEntity<Workbench>,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut panel = Self {
            focus_handle: cx.focus_handle(),
            title,
            workbench,
            active_tab: BottomTab::Problems,
            filter: ProblemFilter::All,
            problems: Vec::new(),
            selected_problem: None,
            list: rows_in_view(),
            changes,
            catalog,
            light: light(),
            dark: dark(),
        };
        panel.refresh(ws, panel.changes.clone(), cx);
        panel
    }

    /// Recomputes problems from `ws` and updates `changes` state.
    pub fn refresh(&mut self, ws: &Workspace, changes: ChangesSnapshot, cx: &mut Context<Self>) {
        self.problems = problems_in(ws, &self.catalog);
        self.changes = changes;
        self.clamp_selection();
        cx.notify();
    }

    /// Switches the active bottom-dock tab.
    pub fn set_tab(&mut self, tab: BottomTab, cx: &mut Context<Self>) {
        if self.active_tab != tab {
            self.active_tab = tab;
            cx.notify();
        }
    }

    /// The currently active bottom-dock tab.
    #[must_use]
    pub fn active_tab(&self) -> BottomTab {
        self.active_tab
    }

    /// Sets the severity filter for the Problems tab.
    pub fn set_filter(&mut self, filter: ProblemFilter, cx: &mut Context<Self>) {
        if self.filter != filter {
            self.filter = filter;
            self.clamp_selection();
            cx.notify();
        }
    }

    /// The currently active problem severity filter.
    #[must_use]
    pub fn filter(&self) -> ProblemFilter {
        self.filter
    }

    /// All linter problems currently loaded.
    #[must_use]
    pub fn problems(&self) -> &[ProblemRow] {
        &self.problems
    }

    /// Visible problems after applying the active severity filter.
    #[must_use]
    pub fn visible_problems(&self) -> Vec<&ProblemRow> {
        self.problems
            .iter()
            .filter(|p| match self.filter {
                ProblemFilter::All => true,
                ProblemFilter::Errors => p.error,
                ProblemFilter::Warnings => !p.error,
            })
            .collect()
    }

    /// Index of the selected row within [`Self::visible_problems`].
    #[must_use]
    pub fn selected_problem(&self) -> Option<usize> {
        self.selected_problem
    }

    /// Current changes snapshot.
    #[must_use]
    pub fn changes(&self) -> &ChangesSnapshot {
        &self.changes
    }

    /// Navigates the workbench to `target`, if present.
    pub fn open_problem_target(
        &mut self,
        ix: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Selection> {
        let target = self.visible_problems().get(ix).and_then(|p| p.target);
        self.selected_problem = Some(ix);
        cx.notify();
        if let Some(sel) = target {
            let _ = self
                .workbench
                .update(cx, |w, cx| w.open_target(sel, window, cx));
        }
        target
    }

    fn clamp_selection(&mut self) {
        let len = self.visible_problems().len();
        if len == 0 {
            self.selected_problem = None;
        } else if let Some(sel) = self.selected_problem {
            self.selected_problem = Some(sel.min(len - 1));
        }
    }

    fn handle_key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.active_tab != BottomTab::Problems {
            return;
        }
        let len = self.visible_problems().len();
        if len == 0 {
            return;
        }
        match ev.keystroke.key.as_str() {
            "down" => {
                let next = self.selected_problem.map_or(0, |i| (i + 1).min(len - 1));
                self.show_problem(next, cx);
            }
            "up" => {
                let next = self.selected_problem.map_or(0, |i| i.saturating_sub(1));
                self.show_problem(next, cx);
            }
            // On a button in the panel, Enter is for that button.
            "enter" if self.focus_handle.is_focused(window) => {
                let ix = self.selected_problem.unwrap_or(0);
                self.open_problem_target(ix, window, cx);
            }
            _ => {}
        }
    }

    fn show_problem(&mut self, ix: usize, cx: &mut Context<Self>) {
        self.selected_problem = Some(ix);
        reveal_row(&self.list, ix, ROW_HEIGHT);
        cx.notify();
    }

    fn render_header(&self, tokens: &Tokens, dark_mode: bool, cx: &mut Context<Self>) -> Div {
        let ink = color(&tokens.ink);
        let muted = color(&tokens.ink_muted);
        let line = color(&tokens.line);
        let accent = color(&tokens.accent);
        let wash = color(&tokens.accent_wash);

        let tr = |id: &str| self.catalog.tr(id);
        let count = |id: &str, n: usize| self.catalog.tr_with(id, &[("n", &n.to_string())]);
        let total = self.problems.len();
        let errors = self.problems.iter().filter(|p| p.error).count();
        let warnings = total.saturating_sub(errors);

        let tab_btn = |id: &'static str, label: String, active: bool, tab: BottomTab| {
            div()
                .id(id)
                .px_2p5()
                .py_1()
                .cursor_pointer()
                .text_xs()
                .when(active, |d| {
                    d.font_semibold()
                        .text_color(ink)
                        .border_b_2()
                        .border_color(accent)
                })
                .when(!active, |d| d.text_color(muted))
                .pressable()
                .aria_toggled(active.into())
                .on_click(cx.listener(move |this, _, _, cx| this.set_tab(tab, cx)))
                .child(said(label))
        };

        let changes_label = if self.changes.unsaved {
            format!("{} •", tr("dock-changes"))
        } else {
            tr("dock-changes")
        };

        let filter_chip = |id: &'static str, label: String, kind: ProblemFilter| {
            let on = self.filter == kind;
            div()
                .id(id)
                .px_2()
                .py_0p5()
                .rounded_sm()
                .cursor_pointer()
                .text_xs()
                .when(on, |d| d.bg(wash).text_color(ink).font_semibold())
                .when(!on, |d| d.text_color(muted))
                .pressable()
                .aria_toggled(on.into())
                .on_click(cx.listener(move |this, _, _, cx| this.set_filter(kind, cx)))
                .child(said(label))
        };

        h_flex()
            .w_full()
            .items_center()
            .gap_2()
            .px_2()
            .bg(color(&tokens.raised))
            .border_b_1()
            .border_color(line)
            .child(tab_btn(
                "bottom-tab-problems",
                count("dock-problems", total),
                self.active_tab == BottomTab::Problems,
                BottomTab::Problems,
            ))
            .child(tab_btn(
                "bottom-tab-changes",
                changes_label,
                self.active_tab == BottomTab::Changes,
                BottomTab::Changes,
            ))
            .child(div().flex_1())
            .when(self.active_tab == BottomTab::Problems, |d| {
                d.child(filter_chip(
                    "bottom-filter-all",
                    count("dock-filter-all", total),
                    ProblemFilter::All,
                ))
                .child(filter_chip(
                    "bottom-filter-errors",
                    count("dock-filter-errors", errors),
                    ProblemFilter::Errors,
                ))
                .child(filter_chip(
                    "bottom-filter-warnings",
                    count("dock-filter-warnings", warnings),
                    ProblemFilter::Warnings,
                ))
            })
            .when(
                self.active_tab == BottomTab::Changes && self.changes.read_only.is_some(),
                |d| d.child(hazard_pill(tr("read-only"), true, dark_mode)),
            )
    }

    fn render_problems(&self, tokens: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let muted = color(&tokens.ink_muted);
        let visible = self.visible_problems();
        if visible.is_empty() {
            let msg = if self.problems.is_empty() {
                "dock-no-problems"
            } else {
                "dock-no-matching-problems"
            };
            return div()
                .flex_1()
                .p_3()
                .text_xs()
                .text_color(muted)
                .child(said(self.catalog.tr(msg)))
                .into_any_element();
        }

        fit_rows(&self.list, visible.len());
        let row = cx.processor(|this, ix: usize, _, cx| {
            let dark_mode = cx.theme().is_dark();
            let tokens = if dark_mode { &this.dark } else { &this.light };
            this.visible_problems().get(ix).map_or_else(
                || div().into_any_element(),
                |row| {
                    this.render_problem(ix, row, tokens, dark_mode, cx)
                        .into_any_element()
                },
            )
        });
        list(self.list.clone(), row).flex_1().into_any_element()
    }

    fn render_problem(
        &self,
        ix: usize,
        row: &ProblemRow,
        tokens: &Tokens,
        dark_mode: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let ink = color(&tokens.ink);
        let muted = color(&tokens.ink_muted);
        let line = color(&tokens.line);
        let wash = color(&tokens.accent_wash);
        let err_col = color(&tokens.error);
        let warn_col = color(&tokens.warning);
        let selected = self.selected_problem == Some(ix);
        let (badge_bg, badge_fg, kind_text) = match (row.error, dark_mode) {
            (true, false) => (color("#FDE6DC"), color("#8F2D00"), "dock-error"),
            (false, false) => (color("#FEF3D6"), color("#7A4D00"), "dock-warning"),
            (true, true) => (color("#451C0C"), color("#FF9E75"), "dock-error"),
            (false, true) => (color("#3D2B08"), color("#F5C451"), "dock-warning"),
        };
        let icon_name = if row.error {
            IconName::CircleX
        } else {
            IconName::TriangleAlert
        };
        let icon_col = if row.error { err_col } else { warn_col };
        let vid = row.visual_id.clone();
        let text = row.text.clone();
        let has_target = row.target.is_some();

        h_flex()
            .id(("bottom-problem-row", ix))
            .w_full()
            .items_center()
            .gap_2()
            .px_3()
            .py_1()
            .border_b_1()
            .border_color(line)
            .when(selected, |d| d.bg(wash))
            .when(has_target, |d| d.cursor_pointer())
            .pressable()
            .on_click(cx.listener(move |this, _, window, cx| {
                this.open_problem_target(ix, window, cx);
            }))
            .child(
                div()
                    .text_color(icon_col)
                    .child(Icon::new(icon_name).xsmall()),
            )
            .child(pill_box(badge_bg, badge_fg).child(said(self.catalog.tr(kind_text))))
            .when(!vid.is_empty(), |d| {
                d.child(
                    div()
                        .text_xs()
                        .font_semibold()
                        .text_color(muted)
                        .child(said(vid)),
                )
            })
            .child(
                div()
                    .flex_1()
                    .truncate()
                    .text_xs()
                    .text_color(ink)
                    .child(said(text)),
            )
    }

    fn render_changes(&self, tokens: &Tokens, dark_mode: bool) -> Stateful<Div> {
        let ink = color(&tokens.ink);
        let muted = color(&tokens.ink_muted);
        let line = color(&tokens.line);
        let c = &self.changes;

        let (state_bg, state_fg) = match (c.unsaved || c.editor_dirty, dark_mode) {
            (true, false) => (color("#FEF3D6"), color("#7A4D00")),
            (false, false) => (color("#E1F5EE"), color("#005A40")),
            (true, true) => (color("#3D2B08"), color("#F5C451")),
            (false, true) => (color("#0E3329"), color("#72DFBD")),
        };

        let tr = |id: &str| self.catalog.tr(id);
        let sequence = |id: &str| {
            let n = [
                c.current_seq,
                c.saved_seq,
                c.current_seq.saturating_sub(c.saved_seq),
            ]
            .map(|n| n.to_string());
            let args = [("current", &*n[0]), ("saved", &*n[1]), ("pending", &*n[2])];
            self.catalog.tr_with(id, &args)
        };
        let wb_save = self.workbench.clone();
        let wb_undo = self.workbench.clone();
        let wb_redo = self.workbench.clone();

        v_flex()
            .id("bottom-changes-view")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p_3()
            .gap_2()
            .child(
                h_flex()
                    .items_center()
                    .gap_2()
                    .child(section_heading(tr("dock-state"), muted))
                    .child(pill_box(state_bg, state_fg).child(said(tr(c.state_id()))))
                    .child(div().flex_1())
                    .child(
                        Button::new("bottom-undo")
                            .ghost()
                            .xsmall()
                            .label(tr("cmd-undo"))
                            .disabled(!c.can_undo || c.read_only.is_some())
                            .on_click(move |_, window, cx| {
                                let _ = wb_undo.update(cx, |w, cx| w.run("undo", window, cx));
                            }),
                    )
                    .child(
                        Button::new("bottom-redo")
                            .ghost()
                            .xsmall()
                            .label(tr("cmd-redo"))
                            .disabled(!c.can_redo || c.read_only.is_some())
                            .on_click(move |_, window, cx| {
                                let _ = wb_redo.update(cx, |w, cx| w.run("redo", window, cx));
                            }),
                    )
                    .when(c.server.is_none(), |d| {
                        d.child(
                            Button::new("bottom-save")
                                .primary()
                                .xsmall()
                                .label(tr(if c.folder_path.is_some() {
                                    "cmd-save"
                                } else {
                                    "cmd-save-as"
                                }))
                                .disabled(
                                    c.read_only.is_some()
                                        || (!c.unsaved && c.folder_path.is_some()),
                                )
                                .on_click(move |_, window, cx| {
                                    let _ = wb_save.update(cx, |w, cx| w.run("save", window, cx));
                                }),
                        )
                    }),
            )
            .child(
                v_flex()
                    .gap_1()
                    .p_2()
                    .rounded_md()
                    .border_1()
                    .border_color(line)
                    .text_xs()
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                div()
                                    .w(px(110.))
                                    .text_color(muted)
                                    .child(said(tr("dock-project"))),
                            )
                            .child(
                                div()
                                    .font_semibold()
                                    .text_color(ink)
                                    .child(said(c.project_name.clone())),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                div()
                                    .w(px(110.))
                                    .text_color(muted)
                                    .child(said(tr("dock-location"))),
                            )
                            .child(div().text_color(ink).child(said(c.location(&self.catalog)))),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                div()
                                    .w(px(110.))
                                    .text_color(muted)
                                    .child(said(tr("dock-sequence"))),
                            )
                            .child(div().text_color(ink).child(said(if c.server.is_some() {
                                sequence("dock-sequence-server")
                            } else {
                                sequence("dock-sequence-local")
                            }))),
                    )
                    .when_some(c.read_only.as_ref(), |d, reason| {
                        d.child(
                            h_flex()
                                .gap_2()
                                .child(
                                    div()
                                        .w(px(110.))
                                        .text_color(muted)
                                        .child(said(tr("read-only"))),
                                )
                                .child(
                                    div()
                                        .text_color(color(&tokens.error))
                                        .child(said(reason.clone())),
                                ),
                        )
                    }),
            )
    }
}

impl Render for BottomPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let dark_mode = cx.theme().is_dark();
        let tokens = if dark_mode { &self.dark } else { &self.light };
        let body: AnyElement = match self.active_tab {
            BottomTab::Problems => self.render_problems(tokens, cx),
            BottomTab::Changes => self.render_changes(tokens, dark_mode).into_any_element(),
        };
        v_flex()
            .id("bottom-dock-panel")
            .key_context("BottomDock")
            .holds_keyboard(&self.focus_handle)
            .size_full()
            .bg(color(&tokens.surface))
            .text_color(color(&tokens.ink))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| window.focus(&this.focus_handle, cx)),
            )
            .on_key_down(cx.listener(Self::handle_key_down))
            .child(self.render_header(tokens, dark_mode, cx))
            .child(body)
    }
}
