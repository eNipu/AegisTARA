//! Review notes (REV-01) as the screens and reports read them: the server's
//! append-only record grouped into threads.

use aegis_model::{ElementRef, ReviewTarget};
use aegis_proto as pb;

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
