//! A server project in the workbench: the workspace is a read-only copy of
//! the session's `ProjectView::current`, and every edit, undo, redo and
//! edit-lock change is sent to the session as a `Command`. Nothing is
//! applied to the workspace here; it only changes when the session's
//! project does.

use std::time::Duration;

use aegis_client::commands::{Command, Edit};
use aegis_client::hosted::HostedStatus;
use aegis_client::session::Session;
use aegis_client::state::{Severity, ViewModel};
use aegis_client::workspace::Workspace;
use gpui::{Context, Window};

use super::workbench::{Workbench, now_ms};

/// How long an edit waits for the session to show it was handled.
pub(super) const HOSTED_ECHO: Duration = Duration::from_millis(250);

/// The session behind a server project and what was last shown of it.
pub(super) struct HostedLink {
    pub(super) session: Session,
    /// The server's name as the window shows it.
    pub(super) server: String,
    /// The `current_rev` the workspace was copied at.
    pub(super) rev: u64,
    /// The newest notice id already looked at.
    pub(super) seen_notice: u64,
    pub(super) status: HostedStatus,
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
        let ws = Workspace::from_replica(&p.current);
        self.replace_workspace(ws, name.to_owned(), None, window, cx);
        let status = HostedStatus::of(p);
        self.read_only = status.read_only_reason(&server, &self.catalog);
        self.hosted = Some(HostedLink {
            session,
            server,
            rev: p.current_rev,
            seen_notice: newest_notice_id(&vm),
            status,
        });
        self.refresh_bottom(cx);
        cx.notify();
    }

    /// Takes the session's newest view: a changed project, the save and
    /// lock state, and a new warning. Returns whether anything changed.
    pub fn pump_hosted(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(link) = &self.hosted else {
            return false;
        };
        let vm = link.session.view();
        let before = (link.rev, link.status.clone(), self.read_only.clone());
        let notice = self.sync_hosted(&vm, cx);
        let after = self
            .hosted
            .as_ref()
            .map(|l| (l.rev, l.status.clone(), self.read_only.clone()));
        notice.is_some() || after.as_ref() != Some(&before)
    }

    /// Brings the workspace, status and read-only reason up to `vm`, and
    /// puts a new warning or error in the status bar. Returns that text.
    fn sync_hosted(&mut self, vm: &ViewModel, cx: &mut Context<Self>) -> Option<String> {
        let p = vm.project.as_ref()?;
        let link = self.hosted.as_mut()?;
        let new_rev = p.current_rev != link.rev;
        link.rev = p.current_rev;
        let status = HostedStatus::of(p);
        let mut changed = status != link.status;
        link.status = status;
        let notice = new_problem(vm, link.seen_notice);
        link.seen_notice = link.seen_notice.max(newest_notice_id(vm));
        let read_only = link.status.read_only_reason(&link.server, &self.catalog);
        changed |= read_only != self.read_only;
        self.read_only = read_only;
        if new_rev {
            self.capture_prev_risks();
            self.workspace = Workspace::from_replica(&p.current);
            // A newer replica (a reload, another editor) keeps the note:
            // only the user's next action replaces it.
            let note = self.note.take();
            self.changed(Ok(()), cx);
            self.note = note;
            changed = true;
        }
        if let Some(text) = &notice {
            self.note = Some(text.clone());
            changed = true;
        }
        if changed {
            self.refresh_bottom(cx);
            cx.notify();
        }
        notice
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
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let ops = edit
            .to_ops(self.workspace.project(), &self.actor, now_ms())
            .map_err(|e| e.to_string())?;
        if ops.is_empty() {
            return Ok(());
        }
        self.hosted_command(Command::Edit(edit.clone()), cx)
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
        let Some(link) = &self.hosted else {
            return Ok(());
        };
        let rev = link.rev;
        let vm = link
            .session
            .send_and_wait(command, HOSTED_ECHO)
            .map_err(|_| self.catalog.tr("workbench-hosted-busy"))?;
        self.note = None;
        let notice = self.sync_hosted(&vm, cx);
        let same_rev = self.hosted.as_ref().is_some_and(|l| l.rev == rev);
        match notice {
            Some(text) if same_rev => Err(text),
            _ => Ok(()),
        }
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
