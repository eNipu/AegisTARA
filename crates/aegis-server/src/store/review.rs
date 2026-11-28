//! Review notes (REV-01, REV-02): remarks on a project's elements, kept apart
//! from the op log so that they never change a number or a baseline.
//!
//! The record is append-only. A note starts a thread or replies to one;
//! resolving and reopening a thread are further entries, so its state is the
//! last of those. Each entry's hash covers the one before it, so a changed,
//! removed or inserted row shows (but not the loss of the newest rows; export
//! the head hash for that, as for the op log).

use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::StoreFault;
use super::audit::Hash;
use crate::ids::ProjectId;

/// Most entries of one project (R3).
pub const MAX_REVIEW_ENTRIES: usize = 5_000;
/// Most text bytes of one project's entries together (R3); a listing stays
/// below the message size limit.
pub const MAX_REVIEW_TOTAL_BYTES: usize = 1024 * 1024;
/// Longest note, in chars.
pub const MAX_REVIEW_TEXT_CHARS: usize = 4_000;
/// Longest element target, in bytes.
pub const MAX_REVIEW_TARGET_BYTES: usize = 128;
/// Longest author, in bytes.
pub const MAX_REVIEW_AUTHOR_BYTES: usize = 512;

const GENESIS_DOMAIN: &[u8] = b"aegis-review-genesis-v1\0";
const LINK_DOMAIN: &[u8] = b"aegis-review-link-v1\0";

/// What an entry does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReviewKind {
    /// A note: the first of a thread, or a reply.
    Note,
    /// The thread is dealt with.
    Resolve,
    /// The thread is open again.
    Reopen,
}

impl ReviewKind {
    /// The stored name.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Note => "note",
            Self::Resolve => "resolve",
            Self::Reopen => "reopen",
        }
    }

    /// The kind stored as `key`.
    #[must_use]
    pub fn from_key(key: &str) -> Option<Self> {
        [Self::Note, Self::Resolve, Self::Reopen]
            .into_iter()
            .find(|k| k.key() == key)
    }
}

/// An entry to be added.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewDraft {
    /// The project.
    pub project: ProjectId,
    /// This entry. A new thread has `id == thread`.
    pub id: Uuid,
    /// The thread's first note.
    pub thread: Uuid,
    /// What it does.
    pub kind: ReviewKind,
    /// The element, such as `threat:<uuid>`; needed for a new thread, and
    /// taken from the thread otherwise.
    pub target: String,
    /// The project's sequence number it was written against.
    pub op_seq: u64,
    /// Who wrote it.
    pub author: String,
    /// Milliseconds since the Unix epoch.
    pub created_ms: u64,
    /// The note; empty for [`ReviewKind::Resolve`] and
    /// [`ReviewKind::Reopen`].
    pub text: String,
}

/// A stored entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewEntry {
    /// Its place in the project's record, from 1.
    pub ordinal: u64,
    /// What was added.
    pub entry: ReviewDraft,
    /// The chain hash up to and including this entry.
    pub hash: Hash,
}

/// The hash before a project's first entry.
#[must_use]
pub fn review_genesis(project: ProjectId) -> Hash {
    let mut h = Sha256::new();
    h.update(GENESIS_DOMAIN);
    h.update(project.as_uuid().as_bytes());
    h.finalize().into()
}

/// The hash of `entry` at `ordinal`, chained after `prev`.
#[must_use]
pub fn review_link(prev: &Hash, ordinal: u64, entry: &ReviewDraft) -> Hash {
    let mut h = Sha256::new();
    h.update(LINK_DOMAIN);
    h.update(prev);
    h.update(ordinal.to_be_bytes());
    h.update(entry.id.as_bytes());
    h.update(entry.thread.as_bytes());
    h.update(entry.op_seq.to_be_bytes());
    h.update(entry.created_ms.to_be_bytes());
    for field in [
        entry.kind.key(),
        entry.target.as_str(),
        entry.author.as_str(),
        entry.text.as_str(),
    ] {
        h.update((field.len() as u64).to_be_bytes());
        h.update(field.as_bytes());
    }
    h.finalize().into()
}

/// The ordinal of the first entry that does not continue the chain; `None`
/// when the record is intact. `entries` are in stored order. Time O(bytes).
#[must_use]
pub fn first_broken(project: ProjectId, entries: &[ReviewEntry]) -> Option<u64> {
    let mut prev = review_genesis(project);
    for (expected, stored) in (1_u64..).zip(entries) {
        if stored.ordinal != expected
            || stored.entry.project != project
            || stored.hash != review_link(&prev, expected, &stored.entry)
        {
            return Some(expected);
        }
        prev = stored.hash;
    }
    None
}

fn invalid(why: &str) -> StoreFault {
    StoreFault::Invalid(why.to_owned())
}

/// Checks `draft` against the project's record `entries` and chains it on.
/// Every store appends through this, holding whatever keeps `entries` current.
///
/// Time O(entries), at most [`MAX_REVIEW_ENTRIES`].
///
/// # Errors
///
/// [`StoreFault::Invalid`] for a bad field or an unknown thread,
/// [`StoreFault::Exists`] for a taken ID, [`StoreFault::QuotaExceeded`] when
/// the record is full.
pub fn seal(entries: &[ReviewEntry], mut draft: ReviewDraft) -> Result<ReviewEntry, StoreFault> {
    if draft.author.trim().is_empty() || draft.author.len() > MAX_REVIEW_AUTHOR_BYTES {
        return Err(invalid("the author is missing or too long"));
    }
    if entries.iter().any(|e| e.entry.id == draft.id) {
        return Err(StoreFault::Exists);
    }
    let is_note = draft.kind == ReviewKind::Note;
    if is_note {
        let text = &draft.text;
        if text.trim().is_empty()
            || text.chars().count() > MAX_REVIEW_TEXT_CHARS
            || text
                .chars()
                .any(|c| c.is_control() && c != '\n' && c != '\t')
        {
            return Err(invalid("the note is empty, too long or not plain text"));
        }
    } else if !draft.text.is_empty() {
        return Err(invalid("resolving and reopening carry no text"));
    }
    if is_note && draft.thread == draft.id {
        let target = &draft.target;
        if target.is_empty()
            || target.len() > MAX_REVIEW_TARGET_BYTES
            || !target.bytes().all(|b| b.is_ascii_graphic())
        {
            return Err(invalid("a new thread needs an element"));
        }
    } else {
        let root = entries
            .iter()
            .find(|e| e.entry.id == draft.thread && e.entry.thread == draft.thread)
            .ok_or_else(|| invalid("there is no such thread"))?;
        draft.target.clone_from(&root.entry.target);
    }
    let used: usize = entries.iter().map(|e| e.entry.text.len()).sum();
    if entries.len() >= MAX_REVIEW_ENTRIES || used + draft.text.len() > MAX_REVIEW_TOTAL_BYTES {
        return Err(StoreFault::QuotaExceeded(
            "the project's review notes are full".to_owned(),
        ));
    }
    let ordinal = entries.len() as u64 + 1;
    let prev = entries
        .last()
        .map_or_else(|| review_genesis(draft.project), |e| e.hash);
    let hash = review_link(&prev, ordinal, &draft);
    Ok(ReviewEntry {
        ordinal,
        entry: draft,
        hash,
    })
}
