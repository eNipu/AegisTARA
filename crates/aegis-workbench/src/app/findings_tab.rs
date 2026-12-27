//! The import of security test findings (ADR 0080): each finding of the
//! tester's file with what it does to the project, and what it is about.
//! The rules live in `aegis_client::findings`; this view draws the
//! [`FindingsScreen`] and forwards the user's choices.

use std::io::Read as _;
use std::path::Path;
use std::rc::Rc;

use aegis_client::findings::{
    Change, FindingStatus, FindingsScreen, MAX_FINDINGS_BYTES, choices, read_findings, target_label,
};
use aegis_client::i18n::Catalog;
use aegis_client::phrase::Explain as _;
use aegis_model::{LinkTarget, Project};
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, AppContext as _, Context, Entity, FocusHandle, InteractiveElement as _,
    IntoElement, ParentElement as _, PathPromptOptions, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, WeakEntity, Window, div, px,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::checkbox::Checkbox;
use gpui_component::dock::panel_handle;
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::notification::Notification;
use gpui_component::{ActiveTheme as _, Disableable as _, Sizable as _, h_flex, v_flex};

use super::color;
use super::panels::dock_panel;
use super::widgets::{
    HoldsKeyboard as _, Pressable as _, breadcrumb_bar, pill_box, said, styled_chip, toast,
    tone_pill_colors,
};
use super::workbench::{Workbench, now_ms, remove};
use crate::theme::{Tokens, dark, light};

/// The most targets offered below a finding; typing narrows them.
const MAX_CHOICES: usize = 40;

/// The import screen for a tester's file.
pub struct FindingsTab {
    focus_handle: FocusHandle,
    title: SharedString,
    project_name: SharedString,
    screen: FindingsScreen,
    /// The finding whose details and choices are open.
    open: Option<usize>,
    filter: Entity<InputState>,
    catalog: Rc<Catalog>,
    workbench: WeakEntity<Workbench>,
    light: Tokens,
    dark: Tokens,
    _filtered: Subscription,
}

dock_panel!(FindingsTab, "FindingsTab");

impl FindingsTab {
    fn new(
        screen: FindingsScreen,
        project_name: SharedString,
        catalog: Rc<Catalog>,
        workbench: WeakEntity<Workbench>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let placeholder = SharedString::from(catalog.tr("picker-placeholder"));
        let filter = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        let filtered = cx.subscribe(&filter, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        Self {
            focus_handle: cx.focus_handle(),
            title: catalog.tr("findings-title").into(),
            project_name,
            screen,
            open: None,
            filter,
            catalog,
            workbench,
            light: light(),
            dark: dark(),
            _filtered: filtered,
        }
    }

    /// The state shown.
    #[must_use]
    pub fn screen(&self) -> &FindingsScreen {
        &self.screen
    }

    /// The finding whose details are open.
    #[must_use]
    pub fn opened(&self) -> Option<usize> {
        self.open
    }

    /// Opens the details of finding `ix`, or closes them.
    pub fn toggle(&mut self, ix: usize, cx: &mut Context<Self>) {
        self.open = (self.open != Some(ix)).then_some(ix);
        cx.notify();
    }

    /// Takes finding `ix` into the import, or leaves it out.
    pub fn set_taken(&mut self, ix: usize, taken: bool, cx: &mut Context<Self>) {
        if let Some(wb) = self.workbench.upgrade() {
            let project = wb.read(cx).workspace().project();
            self.screen.set_taken(ix, taken, project);
            cx.notify();
        }
    }

    /// Says whether finding `ix` is about `target`.
    pub fn set_target(&mut self, ix: usize, target: LinkTarget, on: bool, cx: &mut Context<Self>) {
        if let Some(wb) = self.workbench.upgrade() {
            let project = wb.read(cx).workspace().project();
            self.screen.set_target(ix, target, on, project);
            cx.notify();
        }
    }

    /// Runs `f` on the workbench once the current event is handled: it
    /// refreshes or closes this tab, which it cannot do during its update.
    fn on_workbench(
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

    /// What the import does with a finding, in one line.
    fn change_text(&self, change: &Change, now: FindingStatus) -> String {
        let c = &self.catalog;
        match change {
            Change::New => c.tr("findings-new"),
            Change::Known { visual_id } => c.tr_with("findings-known", &[("id", visual_id)]),
            Change::Update {
                visual_id,
                before: Some(before),
                ..
            } if *before != now => c.tr_with(
                "findings-update-from",
                &[
                    ("id", visual_id),
                    ("before", &c.tr(before.label_id())),
                    ("after", &c.tr(now.label_id())),
                ],
            ),
            Change::Update { visual_id, .. } => c.tr_with("findings-update", &[("id", visual_id)]),
        }
    }

    fn row(&self, ix: usize, project: &Project, t: &Tokens, cx: &Context<Self>) -> AnyElement {
        let Some((finding, row)) = self.screen.rows().nth(ix) else {
            return div().into_any_element();
        };
        let (line, ink, muted) = (color(&t.line), color(&t.ink), color(&t.ink_muted));
        let (bg, fg) = tone_pill_colors(finding.status.tone(), cx.theme().is_dark(), t);
        let known = matches!(row.change, Change::Known { .. });
        let other = match &row.change {
            Change::Update {
                visual_id,
                other_title: Some(title),
                ..
            } => Some(self.catalog.tr_with(
                "findings-other-title",
                &[("id", visual_id), ("title", title)],
            )),
            _ => None,
        };
        let about: Vec<String> = row
            .targets
            .iter()
            .filter_map(|target| target_label(project, *target))
            .collect();
        let about = if about.is_empty() {
            self.catalog.tr("findings-about-none")
        } else {
            about.join(", ")
        };
        let head = h_flex()
            .gap_2()
            .items_start()
            .child(
                Checkbox::new(("findings-take", ix))
                    .checked(row.taken)
                    .disabled(known)
                    .tooltip(self.catalog.tr("findings-take"))
                    .on_click(cx.listener(move |this, on: &bool, _, cx| {
                        this.set_taken(ix, *on, cx);
                    })),
            )
            .child(
                v_flex()
                    .id(("findings-row", ix))
                    .debug_selector(move || format!("findings-row-{ix}"))
                    .cursor_pointer()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .child(
                        h_flex()
                            .gap_2()
                            .flex_wrap()
                            .child(
                                pill_box(bg, fg)
                                    .child(said(self.catalog.tr(finding.status.label_id()))),
                            )
                            .child(div().child(said(finding.title.clone())))
                            .when(!finding.severity.is_empty(), |d| {
                                d.child(
                                    div()
                                        .text_color(muted)
                                        .child(said(finding.severity.clone())),
                                )
                            }),
                    )
                    .child(div().text_xs().text_color(muted).child(said(format!(
                        "{} · {}",
                        finding.id,
                        self.change_text(&row.change, finding.status)
                    ))))
                    .children(other.map(|text| {
                        div()
                            .text_xs()
                            .text_color(color(&t.warning))
                            .child(said(text))
                    }))
                    .child(div().text_xs().text_color(ink).child(said(format!(
                        "{}: {about}",
                        self.catalog.tr("findings-about")
                    ))))
                    .pressable()
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle(ix, cx))),
            );
        v_flex()
            .py_2()
            .gap_2()
            .border_b_1()
            .border_color(line)
            .child(head)
            .when(self.open == Some(ix), |d| {
                d.child(self.details(ix, project, t, cx))
            })
            .into_any_element()
    }

    /// The tester's words and the choice of what the finding is about.
    fn details(&self, ix: usize, project: &Project, t: &Tokens, cx: &Context<Self>) -> AnyElement {
        let Some((finding, row)) = self.screen.rows().nth(ix) else {
            return div().into_any_element();
        };
        let (line, ink, muted) = (color(&t.line), color(&t.ink), color(&t.ink_muted));
        let (wash, accent, surface) = (color(&t.accent_wash), color(&t.accent), color(&t.surface));
        let texts = [
            ("findings-place", &finding.place),
            ("findings-weakness", &finding.weakness),
            ("findings-evidence", &finding.evidence),
            ("description", &finding.details),
            ("findings-advice", &finding.advice),
        ];
        let texts = texts
            .into_iter()
            .filter(|(_, text)| !text.is_empty())
            .map(|(id, text)| {
                h_flex()
                    .items_start()
                    .gap_2()
                    .child(
                        div()
                            .w(px(110.))
                            .flex_shrink_0()
                            .text_color(muted)
                            .child(said(self.catalog.tr(id))),
                    )
                    .child(div().flex_1().min_w_0().child(said(text.clone())))
            });
        let query = self.filter.read(cx).value().trim().to_lowercase();
        let offered: Vec<_> = choices(project)
            .into_iter()
            .filter(|target| !row.targets.contains(target))
            .filter_map(|target| Some((target, target_label(project, target)?)))
            .filter(|(_, label)| query.is_empty() || label.to_lowercase().contains(&query))
            .take(MAX_CHOICES)
            .collect();
        let chosen = row
            .targets
            .iter()
            .filter_map(|target| Some((*target, target_label(project, *target)?)));
        let chips = chosen
            .map(|c| (c, true))
            .chain(offered.into_iter().map(|c| (c, false)))
            .enumerate()
            .map(|(n, ((target, label), on))| {
                let chip = if on {
                    styled_chip(wash, accent)
                } else {
                    styled_chip(surface, line)
                };
                chip.id(("findings-target", n))
                    .debug_selector(move || format!("findings-target-{n}"))
                    .cursor_pointer()
                    .text_color(if on { ink } else { muted })
                    .child(said(label))
                    .pressable()
                    .aria_toggled(on.into())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.set_target(ix, target, !on, cx);
                    }))
            });
        v_flex()
            .pl_6()
            .gap_2()
            .children(texts)
            .child(
                div()
                    .text_color(muted)
                    .child(said(self.catalog.tr("findings-about"))),
            )
            .child(
                div()
                    .max_w(px(320.))
                    .child(Input::new(&self.filter).small()),
            )
            .child(h_flex().flex_wrap().gap_1().children(chips))
            .into_any_element()
    }

    /// The label of the import button.
    fn apply_label(&self) -> String {
        let (now, all) = (self.screen.count_now(), self.screen.count());
        let (count, total) = (now.to_string(), all.to_string());
        if now < all {
            let args = [("count", count.as_str()), ("all", total.as_str())];
            return self.catalog.tr_with("findings-apply-some", &args);
        }
        self.catalog.tr_with("findings-apply", &[("count", &count)])
    }
}

impl Render for FindingsTab {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.tokens(cx).clone();
        let (line, ink, muted) = (color(&t.line), color(&t.ink), color(&t.ink_muted));
        let file = self.screen.file();
        let mut notes = vec![self.catalog.tr("findings-intro")];
        if file.left_out > 0 {
            let n = file.left_out.to_string();
            notes.push(self.catalog.tr_with("findings-left-out", &[("n", &n)]));
        }
        if !self.screen.missing().is_empty() {
            let ids = self.screen.missing().join(", ");
            notes.push(self.catalog.tr_with("findings-missing", &[("ids", &ids)]));
        }
        let head = v_flex()
            .p_3()
            .gap_1()
            .border_b_1()
            .border_color(line)
            .child(said(file.name.clone()))
            .child(div().text_xs().text_color(muted).child(said(format!(
                "{}: {}",
                self.catalog.tr("findings-fingerprint"),
                file.sha256
            ))))
            .children(
                notes
                    .into_iter()
                    .map(|text| div().text_xs().text_color(muted).child(said(text))),
            );
        let rows: Vec<AnyElement> = match self.workbench.upgrade() {
            Some(wb) => {
                let project = wb.read(cx).workspace().project();
                (0..self.screen.rows().len())
                    .map(|ix| self.row(ix, project, &t, cx))
                    .collect()
            }
            None => Vec::new(),
        };
        let unlinked = self.screen.unlinked();
        let bar = h_flex()
            .justify_end()
            .gap_2()
            .p_2()
            .border_t_1()
            .border_color(line)
            .when(unlinked > 0, |d| {
                let n = unlinked.to_string();
                let text = self.catalog.tr_with("findings-unlinked", &[("n", &n)]);
                d.child(div().text_xs().text_color(muted).child(said(text)))
            })
            .child(
                Button::new("findings-apply")
                    .debug_selector(|| "findings-apply".into())
                    .xsmall()
                    .primary()
                    .label(self.apply_label())
                    .disabled(self.screen.count() == 0)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.on_workbench(window, cx, |w, window, cx| {
                            w.apply_findings(window, cx);
                        });
                    })),
            )
            .child(
                Button::new("findings-close")
                    .debug_selector(|| "findings-close".into())
                    .xsmall()
                    .label(self.catalog.tr("excel-import-close"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.on_workbench(window, cx, |w, window, cx| {
                            w.close_findings(window, cx);
                        });
                    })),
            );
        let crumbs = [self.project_name.clone(), self.title.clone()];
        v_flex()
            .id("findings-tab")
            .holds_keyboard(&self.focus_handle)
            .size_full()
            .text_sm()
            .text_color(ink)
            .bg(color(&t.surface))
            .child(breadcrumb_bar(&crumbs, None, &t))
            .child(head)
            .child(
                v_flex()
                    .id("findings-rows")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px_3()
                    .children(rows),
            )
            .child(bar)
    }
}

/// Reads at most one byte more than a findings file may have; the reader
/// refuses the rest.
fn read_file(path: &Path) -> std::io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(MAX_FINDINGS_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    Ok(bytes)
}

impl Workbench {
    /// The findings import tab, when it is open.
    #[must_use]
    pub fn findings_tab(&self) -> Option<&Entity<FindingsTab>> {
        self.findings.as_ref()
    }

    /// Opens the tester's file `bytes`, named `file_name`, in the import tab
    /// and shows it. Returns `false`, with the reason in the status bar, when
    /// it holds no findings.
    pub fn open_findings(
        &mut self,
        file_name: &str,
        bytes: &[u8],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let file = match read_findings(file_name, bytes) {
            Ok(file) => file,
            Err(error) => {
                let cause = self.catalog.tr(error.message_id());
                self.findings_not_read(file_name, &cause, cx);
                return false;
            }
        };
        self.close_findings(window, cx);
        let screen = FindingsScreen::new(file, self.workspace().project());
        let name = SharedString::from(self.name.clone());
        let (catalog, wb) = (Rc::clone(&self.catalog), cx.weak_entity());
        let tab = cx.new(|cx| FindingsTab::new(screen, name, catalog, wb, window, cx));
        self.findings = Some(tab.clone());
        self.show_tab(panel_handle(tab), window, cx);
        true
    }

    fn findings_not_read(&mut self, file: &str, error: &str, cx: &mut Context<Self>) {
        let args = [("file", file), ("error", error)];
        let note = self.catalog.tr_with("findings-read-error", &args);
        self.set_note(Some(note), cx);
    }

    /// Imports the findings taken, as one step to undo, locally or through
    /// the server. The tab closes unless findings are left for another
    /// step. Returns whether anything was imported; the status bar says why
    /// not.
    pub fn apply_findings(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.hosted_leaving() || self.refuse_read_only(cx) {
            return false;
        }
        let Some(tab) = self.findings.clone() else {
            return false;
        };
        let (edit, count, more, file) = {
            let screen = tab.read(cx).screen();
            let count = screen.count_now();
            let edit = screen.edit(self.workspace.project(), &self.catalog, now_ms());
            let file = screen.file().name.clone();
            (edit, count, count < screen.count(), file)
        };
        let Some(edit) = edit else {
            self.set_note(Some(self.catalog.tr("findings-nothing")), cx);
            return false;
        };
        if !self.apply_edit(&edit, cx) {
            return false;
        }
        if !more {
            self.close_findings(window, cx);
        }
        let count = count.to_string();
        let args = [("count", count.as_str()), ("file", file.as_str())];
        let note = self.catalog.tr_with("findings-done", &args);
        self.set_note(Some(note.clone()), cx);
        toast(window, Notification::success(note), cx);
        true
    }

    /// Asks for the tester's file and opens it in the import tab. A
    /// read-only project may look; only the import is refused.
    pub(super) fn prompt_findings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let generation = self.workspace_generation;
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(self.catalog.tr("findings-pick").into()),
        });
        let executor = cx.background_executor().clone();
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let name = path.file_name().map_or_else(
                || path.to_string_lossy().into_owned(),
                |n| n.to_string_lossy().into_owned(),
            );
            let read = executor.spawn(async move { read_file(&path) }).await;
            let _ = this.update_in(cx, |w, window, cx| {
                if w.workspace_generation != generation {
                    return;
                }
                match read {
                    Ok(bytes) => {
                        w.open_findings(&name, &bytes, window, cx);
                    }
                    Err(error) => w.findings_not_read(&name, &error.text_in(&w.catalog), cx),
                }
            });
        })
        .detach();
    }

    /// Compares the open file with the project again, after a change.
    pub(super) fn refresh_findings(&self, cx: &mut Context<Self>) {
        if let Some(tab) = &self.findings {
            let project = self.workspace().project();
            tab.update(cx, |t, cx| {
                t.screen.refresh(project);
                cx.notify();
            });
        }
    }

    /// Closes the import tab, if it is open.
    pub(super) fn close_findings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(tab) = self.findings.take() {
            remove(&self.area, &tab, window, cx);
        }
    }
}
