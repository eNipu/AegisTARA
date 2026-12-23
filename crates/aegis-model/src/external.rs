//! References to items kept in other tools (TRC-01): a Jira issue, a Polarion
//! or JAMA item, a `ReqIF` object, or a plain web address.
//!
//! Like descriptions, they live in one ordered map on the
//! [`Project`](crate::Project), so a project without them is saved exactly as
//! before. An element that has references cannot be removed until they are
//! cleared in the same batch.

use std::sync::Arc;

use crate::error::ModelError;
use crate::provenance::Provenance;

/// Most references of one element.
pub const MAX_EXTERNAL_REFS: usize = 16;

/// Most references in one project (R3).
pub const MAX_EXTERNAL_REFS_TOTAL: usize = 10_000;

/// Longest item key, in chars.
pub const MAX_EXTERNAL_KEY_CHARS: usize = 128;

/// Longest title, in chars.
pub const MAX_EXTERNAL_TITLE_CHARS: usize = 256;

/// Longest web address, in bytes.
pub const MAX_EXTERNAL_URL_BYTES: usize = 2_048;

/// The kind of tool an item lives in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum ExternalSystem {
    /// A Jira issue.
    Jira,
    /// A Polarion work item.
    Polarion,
    /// A JAMA item.
    Jama,
    /// An object of a `ReqIF` file.
    ReqIf,
    /// Any web address.
    Url,
    /// A finding in the report of a security test, by its identifier there.
    Finding,
}

impl ExternalSystem {
    /// Every system.
    pub const ALL: &'static [Self] = &[
        Self::Jira,
        Self::Polarion,
        Self::Jama,
        Self::ReqIf,
        Self::Url,
        Self::Finding,
    ];

    /// The saved name.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Jira => "jira",
            Self::Polarion => "polarion",
            Self::Jama => "jama",
            Self::ReqIf => "reqif",
            Self::Url => "url",
            Self::Finding => "finding",
        }
    }

    /// The system saved as `key`.
    #[must_use]
    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|s| s.key() == key)
    }
}

/// One item in another tool.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExternalRef {
    /// Where the item lives.
    pub system: ExternalSystem,
    /// Its identifier there, for example `SEC-42`. Not empty; each element
    /// names a system and key once.
    pub key: Arc<str>,
    /// Its title there; may be empty.
    pub title: Arc<str>,
    /// An `http` or `https` address, or empty.
    pub url: Arc<str>,
    /// When the title was last read from the tool, in milliseconds since the
    /// Unix epoch; `None` for a reference typed by hand.
    pub synced_ms: Option<u64>,
}

/// A stored list with the provenance of the change that wrote it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Referenced {
    pub(crate) refs: Arc<[ExternalRef]>,
    pub(crate) provenance: Provenance,
}

/// Checks one element's list. A web address must be `http` or `https` with no
/// spaces or control characters: reports and screens turn it into a link.
/// Time O(refs² + text), refs at most [`MAX_EXTERNAL_REFS`].
pub(crate) fn check_refs(refs: &[ExternalRef]) -> Result<(), ModelError> {
    if refs.len() > MAX_EXTERNAL_REFS {
        return Err(ModelError::TooManyExternalRefs {
            max: MAX_EXTERNAL_REFS,
        });
    }
    let line =
        |text: &str, max: usize| !text.chars().any(char::is_control) && text.chars().count() <= max;
    for (i, r) in refs.iter().enumerate() {
        let url_ok = r.url.is_empty()
            || (r.url.len() <= MAX_EXTERNAL_URL_BYTES
                && r.url.bytes().all(|b| b.is_ascii_graphic())
                && ["https://", "http://"]
                    .iter()
                    .any(|scheme| r.url.len() > scheme.len() && r.url.starts_with(scheme)));
        if r.key.trim().is_empty()
            || !line(&r.key, MAX_EXTERNAL_KEY_CHARS)
            || !line(&r.title, MAX_EXTERNAL_TITLE_CHARS)
            || !url_ok
            || refs[..i]
                .iter()
                .any(|o| o.system == r.system && o.key == r.key)
        {
            return Err(ModelError::InvalidExternalRef { position: i });
        }
    }
    Ok(())
}
