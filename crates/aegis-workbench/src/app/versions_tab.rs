//! Versions tab (job 203, D40): the saved versions of a project folder,
//! newest first, with a name field, Save version and Mark baseline. The
//! rows and their rules live in `aegis_client::timeline` and the history in
//! `aegis_client::versions`; this view only draws them.

use std::path::Path;
use std::rc::Rc;

use aegis_client::i18n::Catalog;
use aegis_client::time::format_ms;
use aegis_client::timeline::{TimelineRow, local_rows};
use aegis_client::versions::{HISTORY_DIR, VersionIdentity, VersionStore};
use gpui::prelude::FluentBuilder as _;
use gpui::{
    App, AppContext as _, Context, Entity, FocusHandle, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, SharedString, StatefulInteractiveElement as _, Styled as _,
    WeakEntity, Window, div, px,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::dock::panel_handle;
use gpui_component::input::{Input, InputState};
use gpui_component::{ActiveTheme as _, Disableable as _, Sizable as _, h_flex, v_flex};

use super::color;
use super::panels::dock_panel;
use super::widgets::{breadcrumb_bar, section_heading, styled_chip};
use super::workbench::{Workbench, now_ms, remove};
use crate::theme::{Tokens, dark, light};

/// The Versions tab: the folder's versions, a name field and the buttons
/// that save a version or mark the selected one as a baseline.
pub struct VersionsTab {
    focus_handle: FocusHandle,
    title: SharedString,
    project_name: SharedString,
    rows: Vec<TimelineRow>,
    selected: Option<String>,
    name: Entity<InputState>,
    banner: Option<String>,
    locked: bool,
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
            selected: None,
            name,
            banner: None,
            locked: false,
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
            list = list.child(div().text_color(muted).child(tr("versions-empty")));
        } else {
            let selected = self.selected.as_deref();
            let rows = self.rows.iter().enumerate().map(|(ix, r)| {
                let on = selected == Some(r.id.as_str());
                let id = r.id.clone();
                let chips = r
                    .baselines
                    .iter()
                    .map(|b| styled_chip(wash, accent).child(b.clone()));
                let extra = [&r.note, &r.why_not]
                    .into_iter()
                    .flatten()
                    .map(|s| div().text_color(muted).child(s.clone()));
                v_flex()
                    .id(SharedString::from(format!("version-row-{ix}")))
                    .cursor_pointer()
                    .gap_1()
                    .px_2()
                    .py_1()
                    .border_b_1()
                    .border_color(line)
                    .when(on, |d| d.bg(wash))
                    .child(div().child(r.name.clone()))
                    .child(
                        div()
                            .text_color(muted)
                            .child(format!("{} · {}", r.when, r.who)),
                    )
                    .child(div().text_color(muted).child(r.status.clone()))
                    .child(div().text_xs().text_color(muted).child(r.identity.clone()))
                    .when(!r.baselines.is_empty(), |d| {
                        d.child(h_flex().flex_wrap().gap_1().children(chips))
                    })
                    .children(extra)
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
                    .map(|b| div().text_color(muted).child(b.clone())),
            )
            .child(section_heading(tr("versions-name"), muted))
            .child(Input::new(&self.name));

        let none = self.locked || self.selected().is_none();
        let wrap =
            |id: &'static str, b: Button| div().debug_selector(move || id.to_owned()).child(b);
        let bar = h_flex()
            .justify_end()
            .gap_2()
            .p_2()
            .border_t_1()
            .border_color(line)
            .child(wrap(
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
            ));

        let crumbs = [self.project_name.clone(), self.title.clone()];
        v_flex()
            .id("versions-tab")
            .size_full()
            .text_sm()
            .text_color(ink)
            .bg(color(&t.surface))
            .child(breadcrumb_bar(&crumbs, None, &t))
            .child(h_flex().flex_1().min_h_0().child(list).child(form))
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

    /// Shows the folder's versions in the open tab; returns whether the tab
    /// changed. Looking never writes to the folder: without a history the
    /// store is not opened. O(versions + baselines).
    pub(super) fn refresh_versions(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(tab) = self.versions.clone() else {
            return false;
        };
        if self.hosted.is_some() {
            return false;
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
                    banner = Some(e.to_string());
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
            "" => self
                .catalog
                .tr_with("versions-default-name", &[("when", &format_ms(now))]),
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
            Err(e) => (e.to_string(), false),
        };
        self.refresh_versions(cx);
        self.set_note(Some(note), cx);
        saved
    }

    /// Labels the selected version as the baseline `name`. Returns whether
    /// it did; the status bar says why not.
    pub fn mark_baseline(&mut self, name: &str, cx: &mut Context<Self>) -> bool {
        if self.hosted.is_some() || self.refuse_read_only(cx) {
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
            Err(e) => (e.to_string(), false),
        };
        self.refresh_versions(cx);
        self.set_note(Some(note), cx);
        marked
    }

    /// Closes the Versions tab, if it is open.
    pub(super) fn close_versions(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(e) = self.versions.take() {
            remove(&self.area, &e, window, cx);
        }
    }
}
