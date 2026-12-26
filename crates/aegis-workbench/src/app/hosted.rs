//! A server project in the workbench: the workspace is a read-only copy of
//! the session's `ProjectView::current`, and every edit, undo, redo and
//! edit-lock change is sent to the session as a `Command`. Nothing is
//! applied to the workspace here; it only changes when the session's
//! project does.

use std::time::{Duration, Instant};

use aegis_client::commands::{Command, Edit};
use aegis_client::hosted::HostedStatus;
use aegis_client::phrase::{Explain as _, Phrase};
use aegis_client::report::{ExportKind, ReportOptions};
use aegis_client::session::Session;
use aegis_client::state::{LeaveView, ProjectView, Severity, ViewModel};
use aegis_client::workspace::Workspace;
use gpui::{Context, EntityId, PromptButton, PromptLevel, Window};
use std::path::PathBuf;

use super::files::Leave;
use super::workbench::{Workbench, now_ms};

/// How long an edit waits for the session to show it was handled.
pub(super) const HOSTED_ECHO: Duration = Duration::from_millis(250);

/// How long leaving waits for the server before it asks.
const LEAVE_TIMEOUT: Duration = Duration::from_secs(10);

/// The session behind a server project and what was last shown of it.
pub(super) struct HostedLink {
    pub(super) session: Session,
    pub(super) project_id: String,
    pub(super) confirmed_seq: u64,
    /// The server's name as the window shows it.
    pub(super) server: String,
    /// The `current_rev` the workspace was copied at.
    pub(super) rev: u64,
    /// The newest notice id already looked at.
    pub(super) seen_notice: u64,
    /// The newest export already reported.
    pub(super) exported: Option<String>,
    pub(super) status: HostedStatus,
    /// A close under way: what to do once the server confirmed the
    /// pending edits, and since when it waits (or since the last answer).
    pub(super) leaving: Option<(Leave, Instant)>,
    /// How long leaving waits before it asks.
    pub(super) leave_timeout: Duration,
}

/// The newest notice id in `vm`, or 0.
fn newest_notice_id(vm: &ViewModel) -> u64 {
    vm.notices.iter().map(|n| n.id).max().unwrap_or(0)
}

/// The text of the newest warning or error newer than `seen`.
fn new_problem(vm: &ViewModel, seen: u64) -> Option<String> {
    vm.notices
        .iter()
        .filter(|n| n.id > seen && matches!(n.severity, Severity::Warning | Severity::Error))
        .max_by_key(|n| n.id)
        .map(|n| n.text.clone())
}

fn mirror_suggestions(ws: &mut Workspace, p: &ProjectView) -> Result<bool, Phrase> {
    if ws.suggestions() == p.suggestion_branch.as_ref() {
        return Ok(false);
    }
    if let Err(error) = ws.set_suggestions(p.suggestion_branch.clone()) {
        ws.clear_suggestions();
        return Err(error.phrase());
    }
    Ok(true)
}

impl Workbench {
    /// Shows the project open in `session`, named `name`, from the server
    /// `server`, with no undo history and no open tabs but the overview.
    /// Does nothing when the session has no open project.
    pub fn show_hosted(
        &mut self,
        session: Session,
        name: &str,
        server: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let vm = session.view();
        let Some(p) = vm.project.as_ref() else {
            return;
        };
        self.hosted = None;
        let mut ws = Workspace::from_replica(&p.current);
        let mirror_error = mirror_suggestions(&mut ws, p).err();
        self.replace_workspace(ws, name.to_owned(), None, window, cx);
        if let Some(error) = mirror_error {
            self.note = Some(error.text_in(&self.catalog));
        }
        let status = HostedStatus::of(p);
        self.read_only = status.read_only_reason(&server, &self.catalog);
        self.hosted = Some(HostedLink {
            session,
            project_id: p.entry.id.clone(),
            confirmed_seq: p.confirmed_seq,
            server,
            rev: p.current_rev,
            seen_notice: newest_notice_id(&vm),
            exported: None,
            status,
            leaving: None,
            leave_timeout: LEAVE_TIMEOUT,
        });
        self.hosted_reviews.mirror(p);
        self.refresh_summary(cx);
        self.refresh_bottom(cx);
        cx.notify();
    }

    /// Takes the session's newest view: a changed project, the save and
    /// lock state, and a new warning. While leaving, finishes once the
    /// session closed the project, or asks when the drain failed or takes
    /// too long. Not leaving, goes back to the start screen when the session
    /// no longer has the project open (it was deleted, or the login ended),
    /// and follows a rename (window title, Overview). Returns whether
    /// anything changed.
    pub fn pump_hosted(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(link) = &self.hosted else {
            return false;
        };
        let vm = link.session.view();
        if let Some((then, since)) = link.leaving.clone() {
            let Some(p) = vm.project.as_ref() else {
                self.hosted_closed(then, window, cx);
                return true;
            };
            if !self.asking {
                match &p.leaving {
                    LeaveView::Failed { reason } => {
                        let reason = reason.clone();
                        self.ask_hosted(then, Some(reason), window, cx);
                    }
                    LeaveView::Waiting { .. } if since.elapsed() >= link.leave_timeout => {
                        self.ask_hosted(then, None, window, cx);
                    }
                    _ => {}
                }
            }
        }
        let Some(link) = &self.hosted else {
            return true;
        };
        if link.leaving.is_none() && vm.project.is_none() {
            self.hosted_closed(Leave::Start, window, cx);
            return true;
        }
        let (changed, notice) = self.sync_hosted(&vm, None, cx);
        let figures = self.refresh_figures(cx);
        let versions = self.refresh_versions(cx);
        let mut renamed = false;
        if let Some(p) = vm.project.as_ref()
            && p.entry.name != self.name
        {
            self.name = p.entry.name.clone();
            self.renamed(window, cx);
            renamed = true;
        }
        let company = self.sync_company_drawers(cx);
        renamed || figures || versions || company || notice.is_some() || changed
    }

    /// Sets how long leaving a server project waits for the server to
    /// confirm the pending edits before it asks.
    pub fn set_hosted_leave_timeout(&mut self, timeout: Duration) {
        if let Some(link) = self.hosted.as_mut() {
            link.leave_timeout = timeout;
        }
    }

    /// Whether a close of the server project is under way.
    pub(super) fn hosted_leaving(&self) -> bool {
        self.hosted.as_ref().is_some_and(|l| l.leaving.is_some())
    }

    /// Leaves the server project, then does `then`: asks the session to
    /// close it once the pending edits are saved. A project folder cannot
    /// be opened from here.
    pub(super) fn leave_hosted(
        &mut self,
        then: Leave,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Leave::Open(_) = then {
            self.set_note(Some(self.catalog.tr("workbench-hosted-no-folder")), cx);
            return;
        }
        if self.commit_active_editors(cx).is_err() {
            return;
        }
        let Some(link) = self.hosted.as_mut() else {
            return;
        };
        let Ok(vm) = link
            .session
            .send_and_wait(Command::CloseProject, HOSTED_ECHO)
        else {
            self.set_note(Some(self.catalog.tr("workbench-hosted-busy")), cx);
            return;
        };
        link.leaving = Some((then.clone(), Instant::now()));
        let Some(p) = vm.project.as_ref() else {
            self.hosted_closed(then, window, cx);
            return;
        };
        let count = HostedStatus::of(p).pending.to_string();
        let note = self
            .catalog
            .tr_with("workbench-hosted-closing", &[("count", count.as_str())]);
        self.set_note(Some(note), cx);
    }

    /// The session closed the project: leaves server mode and does `then`.
    fn hosted_closed(&mut self, then: Leave, window: &mut Window, cx: &mut Context<Self>) {
        self.hosted = None;
        self.read_only = None;
        self.finish(then, false, window, cx);
    }

    /// Shows the one dialog: Try again (failed drain) or Keep waiting,
    /// Don't save, Cancel.
    fn ask_hosted(
        &mut self,
        then: Leave,
        error: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(link) = &self.hosted else {
            return;
        };
        self.asking = true;
        let title = self.catalog.tr_with(
            "workbench-hosted-leave-title",
            &[
                ("name", self.name.as_str()),
                ("server", link.server.as_str()),
            ],
        );
        let (detail, first) = match &error {
            Some(e) => (
                self.catalog
                    .tr_with("workbench-hosted-leave-failed", &[("error", e.as_str())]),
                self.catalog.tr("workbench-leave-retry"),
            ),
            None => {
                let count = link.status.pending.to_string();
                (
                    self.catalog.tr_with(
                        "workbench-hosted-leave-waiting",
                        &[("count", count.as_str())],
                    ),
                    self.catalog.tr("workbench-hosted-leave-wait"),
                )
            }
        };
        let answers = [
            PromptButton::ok(first),
            PromptButton::new(self.catalog.tr("workbench-leave-discard")),
            PromptButton::cancel(self.catalog.tr("workbench-leave-cancel")),
        ];
        let rx = window.prompt(PromptLevel::Warning, &title, Some(&detail), &answers, cx);
        let failed = error.is_some();
        cx.spawn_in(window, async move |this, cx| {
            let answer = rx.await.ok();
            let _ = this.update_in(cx, |w, window, cx| {
                w.asking = false;
                match answer {
                    Some(0) if failed => w.leave_hosted(then, window, cx),
                    Some(0) => w.restart_leave(then, None),
                    Some(1) => w.restart_leave(then, Some(Command::DiscardAndClose)),
                    _ => {
                        if let Some(link) = w.hosted.as_mut() {
                            let _ = link.session.send(Command::CancelLeave);
                            link.leaving = None;
                        }
                        w.set_note(None, cx);
                    }
                }
            });
        })
        .detach();
    }

    /// Sends `command`, if any, and keeps leaving with a new timer.
    fn restart_leave(&mut self, then: Leave, command: Option<Command>) {
        if let Some(link) = self.hosted.as_mut() {
            if let Some(c) = command {
                let _ = link.session.send(c);
            }
            link.leaving = Some((then, Instant::now()));
        }
    }

    /// Brings the workspace, status and read-only reason up to `vm`, and
    /// puts a new warning or error in the status bar. Returns whether the view
    /// changed and the text of any new problem.
    fn sync_hosted(
        &mut self,
        vm: &ViewModel,
        skip: Option<EntityId>,
        cx: &mut Context<Self>,
    ) -> (bool, Option<String>) {
        let (Some(p), Some(link)) = (vm.project.as_ref(), self.hosted.as_mut()) else {
            return (false, None);
        };
        if p.entry.id != link.project_id {
            return (false, None);
        }
        link.confirmed_seq = p.confirmed_seq;
        let new_rev = p.current_rev != link.rev;
        link.rev = p.current_rev;
        let status = HostedStatus::of(p);
        let mut changed = self.hosted_reviews.mirror(p) || status != link.status;
        link.status = status;
        let mut notice = new_problem(vm, link.seen_notice);
        link.seen_notice = link.seen_notice.max(newest_notice_id(vm));
        let read_only = link.status.read_only_reason(&link.server, &self.catalog);
        let lock_changed = read_only != self.read_only;
        changed |= lock_changed;
        self.read_only = read_only;
        if new_rev {
            self.capture_prev_risks();
            self.workspace = Workspace::from_replica(&p.current);
        }
        let branch_changed = match mirror_suggestions(&mut self.workspace, p) {
            Ok(changed) => changed,
            Err(error) => {
                let error = error.text_in(&self.catalog);
                notice = Some(match notice {
                    Some(text) => format!("{text}\n{error}"),
                    None => error,
                });
                true
            }
        };
        if new_rev || branch_changed {
            self.relabel();
        }
        if new_rev {
            // A newer replica (a reload, another editor) keeps the note:
            // only the user's next action replaces it.
            let note = self.note.take();
            self.changed_skipping(Ok(()), skip, cx);
            self.note = note;
            changed = true;
        } else if branch_changed || lock_changed {
            self.refresh_trees(skip, cx);
            if branch_changed {
                self.refresh_tables(None, skip, cx);
            }
            if lock_changed {
                self.refresh_glossary_documents_permission(skip, cx);
            }
            changed = true;
        }
        // While leaving, the "Closing" note stays: a delay warning would
        // hide that the window waits, and a failed drain asks anyway.
        let leaving = self.hosted.as_ref().is_some_and(|l| l.leaving.is_some());
        if let Some(text) = notice.as_ref().filter(|_| !leaving) {
            self.note = Some(text.clone());
            changed = true;
        }
        if let Some(link) = self.hosted.as_mut()
            && p.last_export != link.exported
        {
            link.exported.clone_from(&p.last_export);
            if let Some(path) = &p.last_export {
                self.note = Some(self.catalog.tr_with("report-done", &[("file", path)]));
                changed = true;
            }
        }
        if changed {
            if !new_rev {
                self.refresh_summary(cx);
            }
            self.refresh_bottom(cx);
            self.refresh_overview(cx);
            cx.notify();
        }
        (changed, notice)
    }

    /// Sends `edit` to the session after checking it against the shown
    /// project. An edit that changes nothing is not sent.
    ///
    /// # Errors
    ///
    /// Why the edit is refused: by the check, a full queue, or a warning
    /// the session showed without changing the project.
    pub(super) fn hosted_edit(
        &mut self,
        edit: &Edit,
        skip: Option<EntityId>,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let ops = edit
            .to_ops(self.workspace.project(), &self.actor, now_ms())
            .map_err(|e| e.text_in(&self.catalog))?;
        if ops.is_empty() {
            return Ok(());
        }
        self.hosted_command_skipping(Command::Edit(edit.clone()), skip, cx)
    }

    /// Sends `command` (an edit, `Undo`, `Redo`, `BeginEdit`, `EndEdit` or
    /// `Reload`), waits up to [`HOSTED_ECHO`] for the session to handle it
    /// and shows the result. Clears the note first, so a note left after
    /// is the session's.
    ///
    /// # Errors
    ///
    /// A full queue, or a warning the session showed without changing the
    /// project.
    pub(super) fn hosted_command(
        &mut self,
        command: Command,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        self.hosted_command_skipping(command, None, cx)
    }

    fn hosted_command_skipping(
        &mut self,
        command: Command,
        skip: Option<EntityId>,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let Some(link) = self.hosted.as_mut() else {
            return Ok(());
        };
        // A notice already there answered something else (an earlier
        // command, a reconnect), so it is not this command's answer.
        link.seen_notice = link.seen_notice.max(newest_notice_id(&link.session.view()));
        let rev = link.rev;
        let vm = link
            .session
            .send_and_wait(command, HOSTED_ECHO)
            .map_err(|_| self.catalog.tr("workbench-hosted-busy"))?;
        self.note = None;
        let (_, notice) = self.sync_hosted(&vm, skip, cx);
        let same_rev = self.hosted.as_ref().is_some_and(|l| l.rev == rev);
        match notice {
            Some(text) if same_rev => Err(text),
            _ => Ok(()),
        }
    }

    /// Exports a server project through the session, which records the export
    /// in the server's event log (RPT-03), adds the review notes the profile
    /// asks for and writes a private file. The result arrives in the status
    /// bar.
    pub fn export_hosted(
        &mut self,
        kind: ExportKind,
        opts: ReportOptions,
        path: PathBuf,
        cx: &mut Context<Self>,
    ) {
        let Some(link) = &self.hosted else {
            return;
        };
        if let Some(problem) = self.report_export_error(&opts.profile) {
            self.set_note(Some(problem), cx);
            return;
        }
        let command = Command::ExportEvidence {
            kind,
            path,
            profile: Box::new(opts.profile),
            project_id: link.project_id.clone(),
            confirmed_seq: link.confirmed_seq,
        };
        let res = self.hosted_command(command, cx);
        self.hosted_changed(res, None, cx);
    }

    /// Refreshes the views after a hosted command with `res`, keeping a
    /// note the session's answer just put in the status bar.
    pub(super) fn hosted_changed(
        &mut self,
        res: Result<(), String>,
        skip: Option<gpui::EntityId>,
        cx: &mut Context<Self>,
    ) {
        let kept = if res.is_ok() { self.note.take() } else { None };
        self.changed_skipping(res, skip, cx);
        if kept.is_some() {
            self.set_note(kept, cx);
        }
    }

    /// The server project's save and lock state; `None` for a folder or
    /// the sample.
    pub fn hosted_status(&self) -> Option<HostedStatus> {
        self.hosted.as_ref().map(|l| l.status.clone())
    }
}
