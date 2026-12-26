//! Review records for the saved project currently displayed in the workbench.

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use aegis_client::commands::Command;
use aegis_client::phrase::Explain as _;
use aegis_client::review::{ReviewAction, ReviewChange, ReviewSnapshot, ReviewThread};
use aegis_client::{review_folder::FolderReviews, state::ProjectView};
use aegis_model::ReviewTarget;
use gpui::Context;

pub(super) type OpenTargets = Arc<HashSet<ReviewTarget>>;

pub(super) enum ReviewReportState<'a> {
    Ready(&'a [ReviewThread]),
    Loading,
    Unavailable(&'a str),
}

#[derive(Default)]
struct ThreadIndex {
    by_target: HashMap<ReviewTarget, Vec<usize>>,
    open: OpenTargets,
}

impl ThreadIndex {
    fn rebuild(&mut self, threads: &[ReviewThread]) {
        self.by_target.clear();
        let mut open = HashSet::new();
        for (index, thread) in threads.iter().enumerate() {
            if let Some(target) = thread
                .notes
                .first()
                .and_then(|note| note.target.parse().ok())
            {
                self.by_target.entry(target).or_default().push(index);
                if thread.open {
                    open.insert(target);
                }
            }
        }
        if *self.open != open {
            self.open = Arc::new(open);
        }
    }
}

use super::workbench::{Workbench, now_ms};

type WriteResult = Option<(u64, Result<(), String>)>;

#[derive(Default)]
pub(super) struct HostedReviews {
    revision: (u64, u64),
    snapshot: Option<Result<Arc<ReviewSnapshot>, String>>,
    index: ThreadIndex,
    changes: HashMap<String, ReviewChange>,
    can_append: bool,
    pending: Option<u64>,
    write: WriteResult,
}

impl HostedReviews {
    pub(super) fn mirror(&mut self, view: &ProjectView) -> bool {
        let same = match (&self.snapshot, &view.reviews) {
            (Some(Ok(a)), Some(Ok(b))) => Arc::ptr_eq(a, b),
            (Some(Err(a)), Some(Err(b))) => a == b,
            (None, None) => true,
            _ => false,
        };
        let rev = (view.review_epoch, view.confirmed_seq);
        let refresh = !same || self.revision != rev;
        let done = view.review_write_result.as_ref().map(|(id, _)| *id);
        if self.revision.0 != view.review_epoch || self.pending == done {
            self.pending = None;
        }
        if refresh {
            self.revision = rev;
            self.snapshot.clone_from(&view.reviews);
            if !same {
                let threads = self.snapshot.as_ref().and_then(|s| s.as_ref().ok());
                self.index
                    .rebuild(threads.map_or(&[], |s| s.threads.as_slice()));
            }
            self.changes.clear();
            if let Some(Ok(s)) = &self.snapshot {
                let (seq, notes) = (view.confirmed_seq, s.threads.iter().flat_map(|t| &t.notes));
                self.changes
                    .extend(notes.map(|n| (n.entry_id.clone(), s.change_at(n, seq))));
            }
        }
        let changed = refresh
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
    index: ThreadIndex,
    changes: HashMap<String, ReviewChange>,
    write: WriteResult,
}

impl Workbench {
    pub(super) fn load_local_reviews(&mut self) {
        let rec = self
            .folder
            .as_ref()
            .map(|f| f.load_reviews().map_err(|e| e.text_in(&self.catalog)));
        self.local_reviews.record = rec;
        self.update_local_review_cache();
    }

    pub(super) fn update_local_review_cache(&mut self) {
        let (local, proj) = (&mut self.local_reviews, self.workspace.project());
        (local.threads, local.changes) = match &local.record {
            Some(Ok(r)) => (r.threads(), r.changes(proj).unwrap_or_default()),
            _ => Default::default(),
        };
        local.index.rebuild(&local.threads);
    }

    fn review_index(&self) -> &ThreadIndex {
        self.hosted
            .as_ref()
            .map_or(&self.local_reviews.index, |_| &self.hosted_reviews.index)
    }

    pub(super) fn open_review_targets(&self) -> &OpenTargets {
        &self.review_index().open
    }

    /// Checked threads for a stable target in record order.
    pub fn review_threads_for(
        &self,
        target: ReviewTarget,
    ) -> Result<impl Iterator<Item = &ReviewThread>, &str> {
        let threads = self.review_threads()?;
        Ok(self
            .review_index()
            .by_target
            .get(&target)
            .into_iter()
            .flatten()
            .map(|&i| &threads[i]))
    }

    pub(super) fn review_waiting(&self, id: u64) -> bool {
        self.hosted.is_some() && self.hosted_reviews.pending == Some(id)
    }

    /// The displayed project's grouped review record, or the latest read error.
    pub fn review_threads(&self) -> Result<&[ReviewThread], &str> {
        if self.hosted.is_some() {
            return match &self.hosted_reviews.snapshot {
                Some(Ok(s)) => Ok(&s.threads),
                Some(Err(e)) => Err(e),
                None => Ok(&[]),
            };
        }
        match &self.local_reviews.record {
            Some(Err(e)) => Err(e),
            _ => Ok(&self.local_reviews.threads),
        }
    }

    pub(super) fn review_report_state(&self) -> ReviewReportState<'_> {
        if self.hosted.is_some() {
            return match &self.hosted_reviews.snapshot {
                Some(Ok(s)) => ReviewReportState::Ready(&s.threads),
                Some(Err(e)) => ReviewReportState::Unavailable(e),
                None => ReviewReportState::Loading,
            };
        }
        match &self.local_reviews.record {
            Some(Err(e)) => ReviewReportState::Unavailable(e),
            _ => ReviewReportState::Ready(&self.local_reviews.threads),
        }
    }

    /// The accepted change status for a note ID at the displayed revision.
    pub fn review_change(&self, note: &str) -> ReviewChange {
        if self.has_unsaved_changes() {
            return ReviewChange::Unknown;
        }
        let map = self
            .hosted
            .as_ref()
            .map_or(&self.local_reviews.changes, |_| {
                &self.hosted_reviews.changes
            });
        map.get(note).copied().unwrap_or(ReviewChange::Unknown)
    }

    /// Whether this saved project currently accepts a review submission.
    pub fn can_add_review(&self) -> bool {
        if let Some(link) = &self.hosted {
            return self.hosted_reviews.can_append
                && self.hosted_reviews.pending.is_none()
                && link.leaving.is_none()
                && !self.editor_dirty;
        }
        matches!(self.local_reviews.record, Some(Ok(_)))
            && self.read_only.is_none()
            && self.license.as_ref().is_some_and(|l| l.editing)
            && !self.has_unsaved_changes()
    }

    /// Submits an action and returns its request ID; a local success is already saved.
    ///
    /// # Errors
    /// Returns the reason the action could not be queued or saved.
    pub fn append_review(
        &mut self,
        action: ReviewAction,
        cx: &mut Context<Self>,
    ) -> Result<u64, String> {
        if !self.can_add_review() {
            return Err(self.catalog.tr("review-unavailable"));
        }
        self.review_request_id += 1;
        let id = self.review_request_id;
        if let Some(link) = &self.hosted {
            let cmd = Command::AppendReview {
                request_id: id,
                action,
            };
            link.session
                .send_review_at(cmd, self.hosted_reviews.revision)
                .map_err(|_| self.catalog.tr("review-not-queued"))?;
            self.hosted_reviews.pending = Some(id);
        } else {
            let (Some(f), Some(Ok(r))) = (&self.folder, &mut self.local_reviews.record) else {
                return Err(self.catalog.tr("review-no-record"));
            };
            let proj = self.workspace.project();
            f.append_review(proj, r, action, &self.actor, now_ms(), self.saved_seq)
                .map_err(|e| e.text_in(&self.catalog))?;
            self.local_reviews.write = Some((id, Ok(())));
            self.update_local_review_cache();
            self.refresh_summary(cx);
        }
        cx.notify();
        Ok(id)
    }

    /// The latest append outcome for this request ID, if it is still displayed.
    pub fn review_write_result(&self, id: u64) -> Option<&Result<(), String>> {
        let w = self
            .hosted
            .as_ref()
            .map_or(&self.local_reviews.write, |_| &self.hosted_reviews.write);
        w.as_ref().filter(|(req, _)| *req == id).map(|(_, res)| res)
    }

    /// Reloads the displayed project's review record.
    pub fn refresh_reviews(&mut self, cx: &mut Context<Self>) {
        if let Some(link) = &self.hosted {
            let _ = link
                .session
                .send_review_at(Command::LoadReviews, self.hosted_reviews.revision);
        } else {
            self.load_local_reviews();
            self.refresh_summary(cx);
        }
        cx.notify();
    }
}
