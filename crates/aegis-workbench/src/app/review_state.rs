//! Review records for the saved project currently displayed in the workbench.

use std::{collections::HashMap, sync::Arc};

use aegis_client::commands::Command;
use aegis_client::review::{ReviewAction, ReviewChange, ReviewSnapshot, ReviewThread};
use aegis_client::review_folder::FolderReviews;
use aegis_client::state::ProjectView;
use gpui::Context;

use super::workbench::{Workbench, now_ms};

type WriteResult = Option<(u64, Result<(), String>)>;

#[derive(Default)]
pub(super) struct HostedReviews {
    epoch: u64,
    seq: u64,
    snapshot: Option<Result<Arc<ReviewSnapshot>, String>>,
    changes: HashMap<String, ReviewChange>,
    can_append: bool,
    pending: Option<u64>,
    write: WriteResult,
}

impl HostedReviews {
    pub(super) fn mirror(&mut self, view: &ProjectView) -> bool {
        let same_record = match (&self.snapshot, &view.reviews) {
            (Some(Ok(a)), Some(Ok(b))) => Arc::ptr_eq(a, b),
            (Some(Err(a)), Some(Err(b))) => a == b,
            (None, None) => true,
            _ => false,
        };
        let update_record =
            !same_record || self.epoch != view.review_epoch || self.seq != view.confirmed_seq;
        if self.epoch != view.review_epoch
            || view
                .review_write_result
                .as_ref()
                .is_some_and(|(id, _)| Some(*id) == self.pending)
        {
            self.pending = None;
        }
        if update_record {
            self.epoch = view.review_epoch;
            self.seq = view.confirmed_seq;
            self.snapshot.clone_from(&view.reviews);
            self.changes.clear();
            if let Some(Ok(snapshot)) = &self.snapshot {
                let notes = snapshot.threads.iter().flat_map(|thread| &thread.notes);
                self.changes.extend(
                    notes.map(|note| (note.entry_id.clone(), snapshot.change_at(note, self.seq))),
                );
            }
        }
        let changed = update_record
            || self.can_append != view.can_append_review
            || self.write != view.review_write_result;
        self.can_append = view.can_append_review;
        self.write.clone_from(&view.review_write_result);
        changed
    }
}

#[derive(Default)]
pub(super) struct LocalReviews {
    record: Option<Result<FolderReviews, String>>,
    threads: Vec<ReviewThread>,
    changes: HashMap<String, ReviewChange>,
    write: WriteResult,
}

impl Workbench {
    pub(super) fn load_local_reviews(&mut self) {
        self.local_reviews.record = self
            .folder
            .as_ref()
            .map(|folder| folder.load_reviews().map_err(|error| error.to_string()));
        self.update_local_review_threads();
    }

    fn update_local_review_threads(&mut self) {
        self.local_reviews.threads = match &self.local_reviews.record {
            Some(Ok(record)) => record.threads(),
            _ => Vec::new(),
        };
        self.update_local_review_changes();
    }

    pub(super) fn update_local_review_changes(&mut self) {
        self.local_reviews.changes = match &self.local_reviews.record {
            Some(Ok(record)) if self.workspace.confirmed_seq() == self.saved_seq => {
                record.changes(self.workspace.project()).unwrap_or_default()
            }
            _ => HashMap::new(),
        };
    }

    /// The displayed project's grouped review record, or the latest read error.
    pub fn review_threads(&self) -> Result<&[ReviewThread], &str> {
        if self.hosted.is_some() {
            return match &self.hosted_reviews.snapshot {
                Some(Ok(snapshot)) => Ok(&snapshot.threads),
                Some(Err(error)) => Err(error),
                None => Ok(&[]),
            };
        }
        match &self.local_reviews.record {
            Some(Err(error)) => Err(error),
            _ => Ok(&self.local_reviews.threads),
        }
    }

    /// The accepted change status for a note ID at the displayed revision.
    pub fn review_change(&self, note: &str) -> ReviewChange {
        if self.has_unsaved_changes() {
            return ReviewChange::Unknown;
        }
        let changes = if self.hosted.is_some() {
            &self.hosted_reviews.changes
        } else {
            &self.local_reviews.changes
        };
        changes.get(note).copied().unwrap_or(ReviewChange::Unknown)
    }

    /// Whether this saved project currently accepts a review submission.
    pub fn can_add_review(&self) -> bool {
        if let Some(link) = &self.hosted {
            return self.hosted_reviews.can_append
                && self.hosted_reviews.pending.is_none()
                && link.leaving.is_none()
                && !self.editor_dirty;
        }
        self.folder.is_some()
            && matches!(self.local_reviews.record, Some(Ok(_)))
            && self.read_only.is_none()
            && self.license.as_ref().is_some_and(|license| license.editing)
            && !self.has_unsaved_changes()
    }

    /// Submits an action and returns its request ID; a local success is already saved.
    pub fn append_review(
        &mut self,
        action: ReviewAction,
        cx: &mut Context<Self>,
    ) -> Result<u64, String> {
        if !self.can_add_review() {
            return Err("Review submissions are unavailable for this project.".to_owned());
        }
        self.review_request_id += 1;
        let id = self.review_request_id;
        if let Some(link) = &self.hosted {
            let view = link.session.view();
            let ready = view.project.as_ref().is_some_and(|project| {
                project.entry.id == link.project_id
                    && project.review_epoch == self.hosted_reviews.epoch
            });
            if !ready {
                return Err(
                    "The open project changed. Refresh its reviews and try again.".to_owned(),
                );
            }
            link.session
                .send(Command::AppendReview {
                    request_id: id,
                    action,
                })
                .map_err(|_| "Could not queue the review submission.".to_owned())?;
            self.hosted_reviews.pending = Some(id);
        } else {
            let (Some(folder), Some(Ok(record))) = (&self.folder, &mut self.local_reviews.record)
            else {
                return Err("No checked review record is open.".to_owned());
            };
            folder
                .append_review(
                    self.workspace.project(),
                    record,
                    action,
                    &self.actor,
                    now_ms(),
                    self.saved_seq,
                )
                .map_err(|error| error.to_string())?;
            self.local_reviews.write = Some((id, Ok(())));
            self.update_local_review_threads();
        }
        cx.notify();
        Ok(id)
    }

    /// The latest append outcome for this request ID, if it is still displayed.
    pub fn review_write_result(&self, id: u64) -> Option<&Result<(), String>> {
        let write = if self.hosted.is_some() {
            &self.hosted_reviews.write
        } else {
            &self.local_reviews.write
        };
        write
            .as_ref()
            .filter(|(request_id, _)| *request_id == id)
            .map(|(_, result)| result)
    }

    /// Reloads the displayed project's review record.
    pub fn refresh_reviews(&mut self, cx: &mut Context<Self>) {
        if let Some(link) = &self.hosted {
            let _ = link.session.send(Command::LoadReviews);
        } else {
            self.load_local_reviews();
            cx.notify();
        }
    }

    pub(super) fn note_review_error(&mut self, error: String, cx: &mut Context<Self>) -> String {
        self.set_note(Some(error.clone()), cx);
        error
    }
}
