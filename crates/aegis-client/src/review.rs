//! Review notes (REV-01) as the screens and reports read them: the server's
//! append-only record grouped into threads.

use aegis_model::{ElementRef, ReviewTarget};
use aegis_proto as pb;

use crate::{phrase::Phrase, table::selection_element_ref, view::Selection};

/// Maps an inspector selection to its stable review identity.
#[must_use]
pub fn target_for_selection(selection: Selection) -> ReviewTarget {
    match selection {
        Selection::TreeNode(tree, node) => ReviewTarget::TreeNode(tree, node),
        Selection::Party(id) => ReviewTarget::Party(id),
        Selection::Condition(id) => ReviewTarget::Condition(id),
        ordinary => match selection_element_ref(ordinary) {
            Some(element) => ReviewTarget::Element(element),
            None => unreachable!("ordinary selection has an element reference"),
        },
    }
}

/// Maps a selectable review target back to its inspector selection.
#[must_use]
pub fn selection_for_target(target: ReviewTarget) -> Option<Selection> {
    use ElementRef as E;
    use ReviewTarget as T;
    Some(match target {
        T::TreeNode(tree, node) => Selection::TreeNode(tree, node),
        T::Party(id) | T::Element(E::Party(id)) => Selection::Party(id),
        T::Condition(id) | T::Element(E::Condition(id)) => Selection::Condition(id),
        T::Element(E::Component(id)) => Selection::Component(id),
        T::Element(E::Interface(id)) => Selection::Interface(id),
        T::Element(E::DataFlow(id)) => Selection::DataFlow(id),
        T::Element(E::TrustBoundary(id)) => Selection::TrustBoundary(id),
        T::Element(E::Asset(id)) => Selection::Asset(id),
        T::Element(E::Damage(id)) => Selection::Damage(id),
        T::Element(E::Threat(id)) => Selection::Threat(id),
        T::Element(E::Tree(id)) => Selection::Tree(id),
        T::Element(E::SharedStep(id)) => Selection::SharedStep(id),
        T::Element(E::Control(id)) => Selection::Control(id),
        T::Element(E::Goal(id)) => Selection::Goal(id),
        T::Element(E::Claim(id)) => Selection::Claim(id),
        T::Element(E::Assumption(id)) => Selection::Assumption(id),
        T::Element(E::Project | E::ItemDescription | E::ItemScope | E::Element(_)) => return None,
    })
}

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
    /// Returns an error when the record failed its integrity check.
    pub fn checked(answer: pb::ListReviewEntriesResponse) -> Result<Self, Phrase> {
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
        match self.target_last_changed.get(&target.to_string()) {
            Some(&last) if last > note.op_seq => ReviewChange::Changed,
            _ => ReviewChange::Unchanged,
        }
    }
}

impl ReviewAction {
    pub(crate) fn request(self, project_id: String, op_seq: u64) -> pb::AddReviewEntryRequest {
        use pb::ReviewKind as K;
        let (kind, target, thread_id, text) = match self {
            Self::Start { target, text } => (K::Note, target.to_string(), String::new(), text),
            Self::Reply { thread_id, text } => (K::Note, String::new(), thread_id, text),
            Self::Resolve { thread_id } => (K::Resolve, String::new(), thread_id, String::new()),
            Self::Reopen { thread_id } => (K::Reopen, String::new(), thread_id, String::new()),
        };
        pb::AddReviewEntryRequest {
            project_id,
            op_seq,
            kind: kind as i32,
            target,
            thread_id,
            text,
        }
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
) -> Result<Vec<ReviewThread>, Phrase> {
    if answer.intact {
        Ok(threads(&answer.entries))
    } else {
        Err("the review notes failed their integrity check; ask an administrator to verify the audit trail".into())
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
