//! Versions tab (job 203, D40): the saved versions of a project folder,
//! newest first, with a name field, Save version and Mark baseline. The
//! rows and their rules live in `aegis_client::timeline` and the history in
//! `aegis_client::versions`; this view only draws them. Compare and Restore
//! (203d) work on the selected version. On a server project (203e) it shows
//! the server's baselines and confirmed changes instead, and offers neither
//! Save version nor Restore.

use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use aegis_client::commands::Command as SessionCommand;
use aegis_client::i18n::Catalog;
use aegis_client::pages::{Comparison, comparison_words};
use aegis_client::phrase::Explain as _;
use aegis_client::systems::SystemView;
use aegis_client::time::format_ms_lang;
use aegis_client::timeline::{TimelineRow, change_rows, local_rows, pending_note, server_rows};
use aegis_client::versions::{HISTORY_DIR, VersionError, VersionIdentity, VersionStore};
use aegis_client::view::Page;
use aegis_client::workspace::Workspace;
use aegis_model::{ModelError, Project};
use gpui::prelude::FluentBuilder as _;
use gpui::{
    App, AppContext as _, Context, Entity, FocusHandle, InteractiveElement as _, IntoElement,
    ParentElement as _, PromptButton, PromptLevel, Render, SharedString,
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
use super::workbench::{Workbench, now_ms, remove};
use crate::theme::{Tokens, dark, light};

/// The Versions tab: the folder's versions, a name field and the buttons
/// that save a version or mark the selected one as a baseline.
pub struct VersionsTab {
    focus_handle: FocusHandle,
    title: SharedString,
    project_name: SharedString,
    rows: Vec<TimelineRow>,
    /// The changes the server confirmed (server project only).
    changes: Vec<TimelineRow>,
    /// Whether the rows come from the server.
    hosted: bool,
    selected: Option<String>,
    name: Entity<InputState>,
    banner: Option<String>,
    locked: bool,
    /// The compared version: id, name and its project.
    base: Option<(String, String, Arc<Project>)>,
    comparison: Option<Comparison>,
    catalog: Rc<Catalog>,
    workbench: WeakEntity<Workbench>,
    light: Tokens,
    dark: Tokens,
}

dock_panel!(VersionsTab, "VersionsTab");

impl VersionsTab {
    /// Builds an empty tab; the workbench fills it from the folder.
    pub fn new(
        title: SharedString,
        project_name: SharedString,
        catalog: Rc<Catalog>,
        workbench: WeakEntity<Workbench>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let placeholder = catalog.tr("versions-name");
        let name = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        Self {
            focus_handle: cx.focus_handle(),
            title,
            project_name,
            rows: Vec::new(),
            changes: Vec::new(),
            hosted: false,
            selected: None,
            name,
            banner: None,
            locked: false,
            base: None,
            comparison: None,
            catalog,
            workbench,
            light: light(),
            dark: dark(),
        }
    }

    /// The versions shown, newest first.
    #[must_use]
    pub fn rows(&self) -> &[TimelineRow] {
        &self.rows
    }

    /// The changes the server confirmed, on a server project.
    #[must_use]
    pub fn changes(&self) -> &[TimelineRow] {
        &self.changes
    }

    /// Whether the tab shows a server project.
    #[must_use]
    pub fn hosted(&self) -> bool {
        self.hosted
    }

    /// The selected version's row, if any.
    #[must_use]
    pub fn selected(&self) -> Option<&TimelineRow> {
        let id = self.selected.as_deref()?;
        self.rows.iter().find(|r| r.id == id)
    }

    /// The message above the name field, if any.
    #[must_use]
    pub fn banner(&self) -> Option<&str> {
        self.banner.as_deref()
    }

    /// Whether Save version and Mark baseline are disabled.
    #[must_use]
    pub fn locked(&self) -> bool {
        self.locked
    }

    /// What changed since the compared version, if one is compared.
    #[must_use]
    pub fn comparison(&self) -> Option<&Comparison> {
        self.comparison.as_ref()
    }

    /// The id of the compared version, if any.
    #[must_use]
    pub fn compared_id(&self) -> Option<&str> {
        self.base.as_ref().map(|(id, _, _)| id.as_str())
    }

    /// The compared version: id, name and project (the project shared).
    pub(super) fn base(&self) -> Option<(String, String, Arc<Project>)> {
        self.base.clone()
    }

    /// Compares with `base`, showing `comparison`; `None`s stop comparing.
    pub(super) fn set_comparison(
        &mut self,
        base: Option<(String, String, Arc<Project>)>,
        comparison: Option<Comparison>,
        cx: &mut Context<Self>,
    ) {
        self.base = base;
        self.comparison = comparison;
        cx.notify();
    }

    /// Shows `comparison`; returns whether it changed.
    pub(super) fn update_comparison(
        &mut self,
        comparison: Option<Comparison>,
        cx: &mut Context<Self>,
    ) -> bool {
        if comparison == self.comparison {
            return false;
        }
        self.comparison = comparison;
        cx.notify();
        true
    }

    /// The name field's text.
    #[must_use]
    pub fn name_text(&self, cx: &App) -> String {
        self.name.read(cx).value().to_string()
    }

    /// Selects the version `id`; does nothing when no row has that id.
    pub fn select(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.rows.iter().any(|r| r.id == id) {
            self.selected = Some(id.to_owned());
            cx.notify();
        }
    }

    /// Sets the name field's text.
    pub fn set_name(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let text = text.to_owned();
        self.name.update(cx, |i, cx| i.set_value(text, window, cx));
    }

    /// Shows `rows`, `banner` and `locked`; returns whether anything changed.
    pub(super) fn set_state(
        &mut self,
        rows: Vec<TimelineRow>,
        banner: Option<String>,
        locked: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        if rows == self.rows && banner == self.banner && locked == self.locked {
            return false;
        }
        self.rows = rows;
        self.banner = banner;
        self.locked = locked;
        if self.selected().is_none() {
            self.selected = None;
        }
        cx.notify();
        true
    }

    /// Shows a server project's baselines `rows`, confirmed `changes`,
    /// `banner` and the session's `comparison`; returns whether anything
    /// changed.
    pub(super) fn set_hosted_state(
        &mut self,
        rows: Vec<TimelineRow>,
        changes: Vec<TimelineRow>,
        banner: Option<String>,
        comparison: Option<Comparison>,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.hosted
            && !self.locked
            && self.base.is_none()
            && rows == self.rows
            && changes == self.changes
            && banner == self.banner
            && comparison == self.comparison
        {
            return false;
        }
        self.hosted = true;
        self.locked = false;
        self.base = None;
        self.rows = rows;
        self.changes = changes;
        self.banner = banner;
        self.comparison = comparison;
        if self.selected().is_none() {
            self.selected = None;
        }
        cx.notify();
        true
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

impl Render for VersionsTab {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.tokens(cx).clone();
        let (line, ink, muted) = (color(&t.line), color(&t.ink), color(&t.ink_muted));
        let (wash, accent) = (color(&t.accent_wash), color(&t.accent));
        let tr = |id: &str| self.catalog.tr(id);

        let mut list = v_flex()
            .id("versions-list")
            .flex_1()
            .min_w_0()
            .overflow_y_scroll()
            .p_3();
        if self.rows.is_empty() {
            list = list.child(div().text_color(muted).child(said(tr("versions-empty"))));
        } else {
            let selected = self.selected.as_deref();
            let rows = self.rows.iter().enumerate().map(|(ix, r)| {
                let on = selected == Some(r.id.as_str());
                let id = r.id.clone();
                let chips = r
                    .baselines
                    .iter()
                    .map(|b| styled_chip(wash, accent).child(said(b.clone())));
                let extra = [&r.note, &r.why_not]
                    .into_iter()
                    .flatten()
                    .map(|s| div().text_color(muted).child(said(s.clone())));
                v_flex()
                    .id(SharedString::from(format!("version-row-{ix}")))
                    .cursor_pointer()
                    .gap_1()
                    .px_2()
                    .py_1()
                    .border_b_1()
                    .border_color(line)
                    .when(on, |d| d.bg(wash))
                    .child(div().child(said(r.name.clone())))
                    .child(
                        div()
                            .text_color(muted)
                            .child(said(format!("{} · {}", r.when, r.who))),
                    )
                    .child(div().text_color(muted).child(said(r.status.clone())))
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted)
                            .child(said(r.identity.clone())),
                    )
                    .when(!r.baselines.is_empty(), |d| {
                        d.child(h_flex().flex_wrap().gap_1().children(chips))
                    })
                    .children(extra)
                    .pressable()
                    .aria_toggled(on.into())
                    .on_click(cx.listener(move |this, _, _, cx| this.select(&id, cx)))
            });
            list = list.children(rows);
        }

        let form = v_flex()
            .id("versions-form")
            .w(px(320.))
            .flex_shrink_0()
            .overflow_y_scroll()
            .gap_2()
            .p_3()
            .border_l_1()
            .border_color(line)
            .children(
                self.banner
                    .as_ref()
                    .map(|b| div().text_color(muted).child(said(b.clone()))),
            )
            .child(section_heading(tr("versions-name"), muted))
            .child(Input::new(&self.name))
            .children(
                self.selected()
                    .and_then(|r| r.why_not.clone())
                    .map(|w| div().text_color(muted).child(said(w))),
            )
            .when(self.hosted, |d| {
                d.child(
                    div()
                        .text_color(muted)
                        .child(said(tr("versions-server-no-restore"))),
                )
            });

        let changes = self.hosted.then(|| {
            let rows = self.changes.iter().enumerate().map(|(ix, r)| {
                v_flex()
                    .id(SharedString::from(format!("change-row-{ix}")))
                    .gap_1()
                    .px_2()
                    .py_1()
                    .border_b_1()
                    .border_color(line)
                    .child(div().child(said(r.name.clone())))
                    .child(
                        div()
                            .text_color(muted)
                            .child(said(format!("{} · {}", r.when, r.who))),
                    )
                    .child(div().text_color(muted).child(said(r.status.clone())))
            });
            v_flex()
                .id("versions-changes")
                .max_h(px(240.))
                .flex_shrink_0()
                .overflow_y_scroll()
                .gap_1()
                .p_3()
                .border_t_1()
                .border_color(line)
                .child(section_heading(tr("versions-server-changes"), muted))
                .children(rows)
        });

        let compared = self.comparison.as_ref().map(|c| {
            let name = self
                .base
                .as_ref()
                .map_or(c.baseline.as_str(), |(_, n, _)| n.as_str());
            let heading = self
                .catalog
                .tr_with("versions-compared-with", &[("name", name)]);
            let lines = c.lines.iter().map(|l| {
                h_flex()
                    .gap_2()
                    .child(styled_chip(wash, accent).child(said(l.kind.clone())))
                    .child(div().min_w_0().child(said(l.text.clone())))
            });
            v_flex()
                .id("versions-comparison")
                .max_h(px(280.))
                .flex_shrink_0()
                .overflow_y_scroll()
                .gap_1()
                .p_3()
                .border_t_1()
                .border_color(line)
                .child(
                    h_flex()
                        .justify_between()
                        .child(section_heading(heading, muted))
                        .child(
                            div()
                                .debug_selector(|| "versions-stop-compare".to_owned())
                                .child(
                                    Button::new("versions-stop-compare")
                                        .xsmall()
                                        .label(tr("versions-stop-compare"))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.defer_workbench(window, cx, |w, _, cx| {
                                                w.stop_comparing(cx);
                                            });
                                        })),
                                ),
                        ),
                )
                .child(div().text_color(muted).child(said(c.summary.clone())))
                .children(lines)
        });

        let none = self.locked || (!self.hosted && self.selected().is_none());
        let hosted = self.hosted;
        let row = self.selected();
        let no_compare = !row.is_some_and(|r| r.can_compare);
        let no_restore = self.locked || !row.is_some_and(|r| r.can_restore);
        let picked = row.map(|r| r.id.clone()).unwrap_or_default();
        let wrap =
            |id: &'static str, b: Button| div().debug_selector(move || id.to_owned()).child(b);
        let bar = h_flex()
            .justify_end()
            .gap_2()
            .p_2()
            .border_t_1()
            .border_color(line)
            .when(!hosted, |d| {
                d.child(wrap(
                    "versions-save",
                    Button::new("versions-save")
                        .xsmall()
                        .primary()
                        .label(tr("versions-save"))
                        .disabled(self.locked)
                        .on_click(cx.listener(|this, _, window, cx| {
                            let name = this.name_text(cx);
                            this.defer_workbench(window, cx, move |w, _, cx| {
                                w.save_version(&name, cx);
                            });
                        })),
                ))
            })
            .child(wrap(
                "versions-baseline",
                Button::new("versions-baseline")
                    .xsmall()
                    .label(tr("versions-baseline"))
                    .disabled(none)
                    .on_click(cx.listener(|this, _, window, cx| {
                        let name = this.name_text(cx);
                        this.defer_workbench(window, cx, move |w, _, cx| {
                            w.mark_baseline(&name, cx);
                        });
                    })),
            ))
            .child(wrap(
                "versions-compare",
                Button::new("versions-compare")
                    .xsmall()
                    .label(tr("versions-compare"))
                    .disabled(no_compare)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let id = picked.clone();
                        this.defer_workbench(window, cx, move |w, _, cx| {
                            w.compare_version(&id, cx);
                        });
                    })),
            ))
            .when(!hosted, |d| {
                d.child(wrap(
                    "versions-restore",
                    Button::new("versions-restore")
                        .xsmall()
                        .label(tr("versions-restore"))
                        .disabled(no_restore)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.defer_workbench(window, cx, Workbench::ask_restore_version);
                        })),
                ))
            });

        let crumbs = [self.project_name.clone(), self.title.clone()];
        v_flex()
            .id("versions-tab")
            .holds_keyboard(&self.focus_handle)
            .size_full()
            .text_sm()
            .text_color(ink)
            .bg(color(&t.surface))
            .child(breadcrumb_bar(&crumbs, None, &t))
            .child(
                columns()
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .child(list)
                            .children(changes)
                            .children(compared),
                    )
                    .child(form),
            )
            .child(bar)
    }
}

impl Workbench {
    /// The Versions tab, when it is open.
    #[must_use]
    pub fn versions_tab(&self) -> Option<&Entity<VersionsTab>> {
        self.versions.as_ref()
    }

    /// Opens the Versions tab (reusing it when it is open) and fills it.
    pub fn show_versions(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(link) = &self.hosted {
            // No wait: the rows follow once the session has the answers.
            let _ = link.session.send(SessionCommand::ShowPage(Page::Versions));
            let _ = link.session.send(SessionCommand::LoadHistory);
        }
        let entity = match &self.versions {
            Some(e) => e.clone(),
            None => {
                let title = self.catalog.tr("cmd-show-versions").into();
                let name = SharedString::from(self.name.clone());
                let catalog = Rc::clone(&self.catalog);
                let wb = cx.weak_entity();
                let e = cx.new(|cx| VersionsTab::new(title, name, catalog, wb, window, cx));
                self.versions = Some(e.clone());
                e
            }
        };
        self.refresh_versions(cx);
        self.show_tab(panel_handle(entity), window, cx);
    }

    /// Shows the folder's versions in the open tab, or on a server project
    /// the session's baselines, confirmed changes and comparison; returns
    /// whether the tab changed. Looking never writes to the folder: without
    /// a history the store is not opened. O(versions + baselines), or
    /// O(baselines + history) on a server project; only while the tab is
    /// open.
    pub(super) fn refresh_versions(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(tab) = self.versions.clone() else {
            return false;
        };
        if let Some(link) = &self.hosted {
            let vm = link.session.view();
            let (rows, changes, comparison) = match vm.project.as_ref() {
                Some(p) => (
                    server_rows(&p.baselines, &self.methodology, &self.catalog),
                    change_rows(&p.history, &self.catalog),
                    p.comparison.clone(),
                ),
                None => (Vec::new(), Vec::new(), None),
            };
            let banner = pending_note(link.status.pending, &self.catalog);
            let changed = tab.update(cx, |t, cx| {
                t.set_hosted_state(rows, changes, banner, comparison, cx)
            });
            if changed {
                self.refresh_trace_comparison(cx);
            }
            return changed;
        }
        let mut banner = None;
        let rows = match self.folder() {
            None => {
                banner = Some(self.catalog.tr("versions-need-folder"));
                Vec::new()
            }
            Some(root) if !root.join(HISTORY_DIR).exists() => Vec::new(),
            Some(root) => match VersionStore::open(root).and_then(|s| s.list()) {
                Ok(list) => local_rows(&list, &self.methodology, &self.catalog),
                Err(e) => {
                    banner = Some(e.text_in(&self.catalog));
                    Vec::new()
                }
            },
        };
        let banner = banner.or_else(|| self.read_only.clone());
        let locked = self.read_only.is_some() || self.folder.is_none();
        tab.update(cx, |t, cx| t.set_state(rows, banner, locked, cx))
    }

    /// Saves the folder (open cell drafts included), then records it as a
    /// new version named `name` (a dated name when blank). Returns whether a
    /// version was saved; the status bar says why not.
    pub fn save_version(&mut self, name: &str, cx: &mut Context<Self>) -> bool {
        if self.hosted.is_some() {
            self.set_note(Some(self.catalog.tr("versions-server-keeps")), cx);
            return false;
        }
        if self.refuse_read_only(cx) {
            return false;
        }
        let Some(root) = self.folder().map(Path::to_path_buf) else {
            self.set_note(Some(self.catalog.tr("versions-need-folder")), cx);
            return false;
        };
        if let Err(e) = self.save(cx) {
            self.set_note(Some(e), cx);
            return false;
        }
        let now = now_ms();
        let name = match name.trim() {
            "" => self.catalog.tr_with(
                "versions-default-name",
                &[("when", &format_ms_lang(now, self.catalog.language()))],
            ),
            n => n.to_owned(),
        };
        let project = self.workspace.project();
        let identity = VersionIdentity::of(project.methodology());
        let result = VersionStore::open(&root).and_then(|store| {
            let files = project.to_workspace_files()?;
            store.save(&files, &name, &self.actor, now, &identity)
        });
        let (note, saved) = match result {
            Ok(Some(_)) => (
                self.catalog
                    .tr_with("versions-saved", &[("name", name.as_str())]),
                true,
            ),
            Ok(None) => (self.catalog.tr("versions-nothing-new"), false),
            Err(e) => (e.text_in(&self.catalog), false),
        };
        self.refresh_versions(cx);
        self.set_note(Some(note), cx);
        saved
    }

    /// Labels the selected version as the baseline `name`; on a server
    /// project asks the server to make a baseline of what it confirmed (the
    /// session reports the answer as a notice). Returns whether it did (or
    /// asked); the status bar says why not.
    pub fn mark_baseline(&mut self, name: &str, cx: &mut Context<Self>) -> bool {
        if self.hosted.is_some() {
            if self.hosted_leaving() {
                return false;
            }
            let name = name.trim();
            if name.is_empty() {
                self.set_note(Some(self.catalog.tr("versions-name-needed")), cx);
                return false;
            }
            let command = SessionCommand::CreateBaseline(name.to_owned());
            return self
                .hosted
                .as_ref()
                .is_some_and(|l| l.session.send(command).is_ok());
        }
        if self.refuse_read_only(cx) {
            return false;
        }
        let Some(root) = self.folder().map(Path::to_path_buf) else {
            self.set_note(Some(self.catalog.tr("versions-need-folder")), cx);
            return false;
        };
        let selected = self.versions.as_ref().and_then(|t| {
            let tab = t.read(cx);
            tab.selected().map(|r| r.id.clone())
        });
        let Some(id) = selected else {
            self.set_note(Some(self.catalog.tr("versions-pick")), cx);
            return false;
        };
        let name = name.trim();
        if name.is_empty() {
            self.set_note(Some(self.catalog.tr("versions-name-needed")), cx);
            return false;
        }
        let result = VersionStore::open(&root)
            .and_then(|store| store.mark_baseline(&id, name, &self.actor, now_ms()));
        let (note, marked) = match result {
            Ok(()) => (
                self.catalog
                    .tr_with("versions-baseline-saved", &[("name", name)]),
                true,
            ),
            Err(e) => (e.text_in(&self.catalog), false),
        };
        self.refresh_versions(cx);
        self.set_note(Some(note), cx);
        marked
    }

    /// Compares version `id` with the current state in the open tab.
    /// Returns whether it did; the status bar says why not. Allowed in a
    /// read-only project; never writes. O(files + bytes + change).
    pub fn compare_version(&mut self, id: &str, cx: &mut Context<Self>) -> bool {
        if self.hosted.is_some() {
            return self.compare_server_baseline(id, cx);
        }
        let Some(root) = self.history_root() else {
            self.set_note(Some(self.catalog.tr("versions-need-folder")), cx);
            return false;
        };
        let read = VersionStore::open(&root).and_then(|store| {
            let name = version_name(&store, id)?;
            Ok((name, store.project(id, Arc::clone(&self.methodology))?))
        });
        let compared = read
            .map_err(|e| e.text_in(&self.catalog))
            .and_then(|(name, base)| {
                let base = self.relabelled(base);
                self.compared(&base, &name)
                    .map(|c| (name, base, c))
                    .map_err(|e| e.text_in(&self.catalog))
            });
        let (name, base, c) = match compared {
            Ok(x) => x,
            Err(e) => {
                self.set_note(Some(e), cx);
                return false;
            }
        };
        if let Some(tab) = self.versions.clone() {
            let base = Some((id.to_owned(), name, Arc::new(base)));
            tab.update(cx, |t, cx| t.set_comparison(base, Some(c), cx));
            self.refresh_trace_comparison(cx);
        }
        true
    }

    /// Asks the session to compare with the server baseline `id`, a row of
    /// the open tab that may be compared; the session keeps the comparison
    /// current. Returns whether it asked; the status bar says why not.
    fn compare_server_baseline(&mut self, id: &str, cx: &mut Context<Self>) -> bool {
        let row = self
            .versions
            .as_ref()
            .and_then(|t| t.read(cx).rows().iter().find(|r| r.id == id).cloned());
        let why_not = match row {
            Some(r) if r.can_compare => None,
            Some(r) => r.why_not,
            None => Some(VersionError::UnknownVersion { id: id.to_owned() }.text_in(&self.catalog)),
        };
        if why_not.is_some() {
            self.set_note(why_not, cx);
            return false;
        }
        let command = SessionCommand::CompareWith(Some(id.to_owned()));
        self.hosted
            .as_ref()
            .is_some_and(|l| l.session.send(command).is_ok())
    }

    /// Stops comparing in the open tab. On a server project the session
    /// drops its comparison and the next poll clears the tab.
    pub fn stop_comparing(&mut self, cx: &mut Context<Self>) {
        if let Some(link) = &self.hosted {
            let _ = link.session.send(SessionCommand::CompareWith(None));
            return;
        }
        if let Some(tab) = self.versions.clone() {
            tab.update(cx, |t, cx| t.set_comparison(None, None, cx));
            self.refresh_trace_comparison(cx);
        }
    }

    /// What changed since `base`, the version `name`. O(project + change).
    fn compared(&self, base: &Project, name: &str) -> Result<Comparison, ModelError> {
        let current = self.workspace().project();
        comparison_words(base, name, current, &SystemView::all(), &self.catalog)
    }

    /// Recomputes the open comparison after an edit, from the version's
    /// project kept in the tab; the history is not read. O(change).
    pub(super) fn refresh_comparison(&mut self, cx: &mut Context<Self>) {
        if self.hosted.is_some() {
            return;
        }
        let Some(tab) = self.versions.clone() else {
            return;
        };
        let Some((_, name, base)) = tab.read(cx).base() else {
            return;
        };
        let c = self.compared(&base, &name).ok();
        if tab.update(cx, |t, cx| t.update_comparison(c, cx)) {
            self.refresh_trace_comparison(cx);
        }
    }

    /// Brings the project back to version `id`. The version is read (and
    /// its methodology checked) before anything is written; the current
    /// state is then saved and kept as a version first. Clears the undo
    /// history. Returns whether it restored; the status bar says why not.
    pub fn restore_version(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.hosted.is_some() {
            self.set_note(Some(self.catalog.tr("versions-server-no-restore")), cx);
            return false;
        }
        if self.refuse_read_only(cx) {
            return false;
        }
        if self.folder().is_none() {
            self.set_note(Some(self.catalog.tr("versions-need-folder")), cx);
            return false;
        }
        let Some(root) = self.history_root() else {
            let unknown = VersionError::UnknownVersion { id: id.to_owned() };
            self.set_note(Some(unknown.text_in(&self.catalog)), cx);
            return false;
        };
        let read = VersionStore::open(&root).and_then(|store| {
            let name = version_name(&store, id)?;
            let old = store.project(id, Arc::clone(&self.methodology))?;
            Ok((store, name, old))
        });
        let (store, name, old) = match read {
            Ok(x) => x,
            Err(e) => {
                self.set_note(Some(e.text_in(&self.catalog)), cx);
                return false;
            }
        };
        if let Err(e) = self.save(cx) {
            self.set_note(Some(e), cx);
            return false;
        }
        let now = now_ms();
        let identity = VersionIdentity::of(&self.methodology);
        let args = [("name", name.as_str())];
        let before = self.catalog.tr_with("versions-before-restore", &args);
        let kept = self
            .workspace
            .project()
            .to_workspace_files()
            .map_err(VersionError::from)
            .and_then(|files| store.save(&files, &before, &self.actor, now, &identity));
        if let Err(e) = kept {
            self.set_note(Some(e.text_in(&self.catalog)), cx);
            return false;
        }
        let written = match self.folder.as_mut() {
            Some(folder) => folder.save(&old).map_err(|e| e.text_in(&self.catalog)),
            None => Err(self.catalog.tr("versions-need-folder")),
        };
        if let Err(e) = written {
            self.set_note(Some(e), cx);
            return false;
        }
        // The folder now holds the version: show it even if recording the
        // restore below fails, so the screen never differs from the folder.
        let restored = self.catalog.tr_with("versions-restored-name", &args);
        let recorded = old
            .to_workspace_files()
            .map_err(VersionError::from)
            .and_then(|files| store.save(&files, &restored, &self.actor, now, &identity));
        let folder = self.folder.take();
        let project_name = self.name.clone();
        self.replace_workspace(Workspace::new(old, 0), project_name, folder, window, cx);
        let (note, ok) = match recorded {
            Ok(_) => (self.catalog.tr_with("versions-restored", &args), true),
            Err(e) => (e.text_in(&self.catalog), false),
        };
        self.set_note(Some(note), cx);
        self.show_versions(window, cx);
        ok
    }

    /// Asks once before restoring the selected version.
    pub fn ask_restore_version(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self
            .versions
            .as_ref()
            .and_then(|t| t.read(cx).selected().cloned())
        else {
            return;
        };
        if !row.can_restore || self.refuse_read_only(cx) {
            return;
        }
        let title = self
            .catalog
            .tr_with("versions-restore-title", &[("name", row.name.as_str())]);
        let detail = self.catalog.tr("versions-restore-detail");
        let answers = [
            PromptButton::ok(self.catalog.tr("versions-restore-confirm")),
            PromptButton::cancel(self.catalog.tr("versions-restore-cancel")),
        ];
        let rx = window.prompt(PromptLevel::Warning, &title, Some(&detail), &answers, cx);
        let id = row.id;
        cx.spawn_in(window, async move |this, cx| {
            if rx.await.ok() == Some(0) {
                let _ = this.update_in(cx, |w, window, cx| {
                    w.restore_version(&id, window, cx);
                });
            }
        })
        .detach();
    }

    /// The open folder, when it already has a version history.
    fn history_root(&self) -> Option<std::path::PathBuf> {
        self.folder()
            .filter(|root| root.join(HISTORY_DIR).exists())
            .map(Path::to_path_buf)
    }

    /// Closes the Versions tab, if it is open.
    pub(super) fn close_versions(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(link) = &self.hosted {
            let _ = link.session.send(SessionCommand::CompareWith(None));
        }
        if let Some(e) = self.versions.take() {
            self.refresh_trace_comparison(cx);
            remove(&self.area, &e, window, cx);
        }
    }
}

/// The name of version `id`, or [`VersionError::UnknownVersion`].
fn version_name(store: &VersionStore, id: &str) -> Result<String, VersionError> {
    store
        .list()?
        .into_iter()
        .find(|v| v.id == id)
        .map(|v| v.name)
        .ok_or_else(|| VersionError::UnknownVersion { id: id.to_owned() })
}
