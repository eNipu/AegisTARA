//! Review notes (REV-01) as the screens and reports read them: the server's
//! append-only record grouped into threads.

use aegis_model::{ElementRef, ReviewTarget};
use aegis_proto as pb;

/// A checked hosted review record and its accepted change coverage.
#[derive(Clone, Debug)]
pub struct ReviewSnapshot {
    pub threads: Vec<ReviewThread>,
    pub change_through_seq: Option<u64>,
    pub target_last_changed: std::collections::HashMap<String, u64>,
    pub can_add: bool,
}

impl ReviewSnapshot {
    /// Groups the answer after checking the server's integrity verdict.
    ///
    /// # Errors
    /// The server reported a broken review record.
    pub fn checked(answer: pb::ListReviewEntriesResponse) -> Result<Self, String> {
        Ok(Self {
            threads: checked_threads(&answer)?,
            change_through_seq: answer.change_through_seq,
            target_last_changed: answer.target_last_changed,
            can_add: answer.can_add,
        })
    }

    /// Compares the target at the displayed accepted sequence.
    #[must_use]
    pub fn change_at(&self, note: &pb::ReviewEntry, seq: u64) -> ReviewChange {
        if self.change_through_seq != Some(seq) || note.op_seq > seq {
            return ReviewChange::Unknown;
        }
        let Ok(target) = note.target.parse::<ReviewTarget>() else {
            return ReviewChange::Unknown;
        };
        if self
            .target_last_changed
            .get(&target.to_string())
            .is_some_and(|&latest| latest > note.op_seq)
        {
            ReviewChange::Changed
        } else {
            ReviewChange::Unchanged
        }
    }
}

impl ReviewAction {
    pub(crate) fn request(self, project_id: String, op_seq: u64) -> pb::AddReviewEntryRequest {
        let mut request = pb::AddReviewEntryRequest {
            project_id,
            op_seq,
            ..Default::default()
        };
        request.kind = pb::ReviewKind::Note as i32;
        match self {
            Self::Start { target, text } => {
                request.target = target.to_string();
                request.text = text;
            }
            Self::Reply { thread_id, text } => {
                request.thread_id = thread_id;
                request.text = text;
            }
            Self::Resolve { thread_id } => {
                request.thread_id = thread_id;
                request.kind = pb::ReviewKind::Resolve as i32;
            }
            Self::Reopen { thread_id } => {
                request.thread_id = thread_id;
                request.kind = pb::ReviewKind::Reopen as i32;
            }
        }
        request
    }
}

/// How the target's current content compares to the note's capture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReviewChange {
    Unchanged,
    Changed,
    Unknown,
}

/// An action to append to the standalone review record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReviewAction {
    Start { target: ReviewTarget, text: String },
    Reply { thread_id: String, text: String },
    Resolve { thread_id: String },
    Reopen { thread_id: String },
}

/// One thread: a note, its replies, and where it stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewThread {
    /// The element it is about; `None` for a target this build cannot read.
    pub element: Option<ElementRef>,
    /// Not resolved, or reopened since.
    pub open: bool,
    /// The note that started it, then the replies, in order.
    pub notes: Vec<pb::ReviewEntry>,
}

/// The threads of a project's record as the server answered it.
///
/// # Errors
///
/// A message when the server found the record's hash chain broken: its notes
/// must not be passed on as written.
pub fn checked_threads(
    answer: &pb::ListReviewEntriesResponse,
) -> Result<Vec<ReviewThread>, String> {
    if answer.intact {
        Ok(threads(&answer.entries))
    } else {
        Err("the review notes failed their integrity check; ask an administrator to verify the audit trail".to_owned())
    }
}

/// The threads of a record in the order they were started. An entry of a
/// thread the record does not start is left out, as is one of a kind this
/// build does not know. Time O(n log n).
#[must_use]
pub fn threads(record: &[pb::ReviewEntry]) -> Vec<ReviewThread> {
    let mut out: Vec<ReviewThread> = Vec::new();
    let mut at = std::collections::HashMap::<&str, usize>::new();
    for entry in record {
        let thread = at.get(entry.thread_id.as_str()).copied();
        match (entry.kind(), thread) {
            (pb::ReviewKind::Note, None) if entry.entry_id == entry.thread_id => {
                at.insert(&entry.thread_id, out.len());
                out.push(ReviewThread {
                    element: crate::view::target_to_element_ref(&entry.target),
                    open: true,
                    notes: vec![entry.clone()],
                });
            }
            (pb::ReviewKind::Note, Some(i)) => out[i].notes.push(entry.clone()),
            (pb::ReviewKind::Resolve, Some(i)) => out[i].open = false,
            (pb::ReviewKind::Reopen, Some(i)) => out[i].open = true,
            _ => {}
        }
    }
    out
}
