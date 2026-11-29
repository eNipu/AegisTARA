//! What a workbench window shows about a project hosted on a server: why it
//! is read-only, and the save and risk-number status line.
//!
//! [`HostedStatus`] is a small copy of the parts of a
//! [`ProjectView`](crate::state::ProjectView) these texts depend on, so a UI
//! can compare it with the last one and redraw only when it changed.

use crate::i18n::Catalog;
use crate::state::{LeaveView, Mode, NumbersCheck, ProjectView, SyncView};

/// The state behind the read-only reason and the status line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostedStatus {
    /// The user holds the edit lock.
    pub editing: bool,
    /// The project is being reloaded from the server.
    pub reloading: bool,
    /// Edits waiting for the server.
    pub pending: usize,
    /// The last sequence number the server confirmed.
    pub confirmed_seq: u64,
    /// Who holds the edit lock, if anyone.
    pub lock_holder: Option<String>,
    /// The server holds a newer version than the one shown.
    pub newer_version: bool,
    /// Whether the risk numbers were checked against the server's.
    pub numbers: NumbersCheck,
    /// Whether a close or switch is waiting or has failed.
    pub leaving: LeaveView,
    /// Whether undo is possible.
    pub can_undo: bool,
    /// Whether redo is possible.
    pub can_redo: bool,
}

impl HostedStatus {
    /// The status of an open project view. O(1) plus the lock holder's name.
    #[must_use]
    pub fn of(view: &ProjectView) -> Self {
        let (reloading, pending) = match view.sync {
            SyncView::Synced => (false, 0),
            SyncView::Syncing { pending } => (false, pending),
            SyncView::Resyncing => (true, 0),
        };
        HostedStatus {
            editing: view.mode == Mode::Editing,
            reloading,
            pending,
            confirmed_seq: view.confirmed_seq,
            lock_holder: view.lock_holder.clone(),
            newer_version: view.newer_version,
            numbers: view.numbers,
            leaving: view.leaving.clone(),
            can_undo: view.can_undo,
            can_redo: view.can_redo,
        }
    }

    /// Everything the user did is saved on the server.
    #[must_use]
    pub fn saved(&self) -> bool {
        !self.reloading && self.pending == 0
    }

    /// Why the user cannot change the project now, or `None` when they can.
    /// `server` is the server's name as the window shows it.
    #[must_use]
    pub fn read_only_reason(&self, server: &str, catalog: &Catalog) -> Option<String> {
        if self.reloading {
            return Some(catalog.tr_with("workbench-hosted-reloading", &[("server", server)]));
        }
        if self.numbers == NumbersCheck::NotComparable {
            return Some(catalog.tr_with("workbench-hosted-incompatible", &[("server", server)]));
        }
        if self.editing {
            return None;
        }
        Some(match &self.lock_holder {
            Some(holder) => catalog.tr_with(
                "workbench-read-only-server-held",
                &[("server", server), ("holder", holder)],
            ),
            None => catalog.tr_with("workbench-read-only-server", &[("server", server)]),
        })
    }

    /// The status line: the save state, then the risk-number check.
    #[must_use]
    pub fn status_text(&self, server: &str, catalog: &Catalog) -> String {
        let save = if self.reloading {
            catalog.tr("workbench-hosted-status-reloading")
        } else if self.pending > 0 {
            let count = self.pending.to_string();
            catalog.tr_with(
                "workbench-hosted-status-saving",
                &[("server", server), ("count", &count)],
            )
        } else {
            catalog.tr_with("workbench-hosted-status-saved", &[("server", server)])
        };
        let numbers = catalog.tr(match self.numbers {
            NumbersCheck::Checked => "workbench-hosted-numbers-checked",
            NumbersCheck::Checking => "workbench-hosted-numbers-checking",
            NumbersCheck::ServerNumbersShown => "workbench-hosted-numbers-server",
            NumbersCheck::NotComparable => "workbench-hosted-numbers-not-comparable",
        });
        format!("{save} · {numbers}")
    }
}
