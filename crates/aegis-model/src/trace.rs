//! Trace links for relations the engine does not use (TRC-02).
//!
//! A link says one element traces to another, for example `derived-from`. When
//! it is made or confirmed it records when its source last changed. A link
//! whose source has changed since is **suspect**; that is derived from the
//! record and never stored.
//!
//! Like descriptions, links live in one ordered map on the
//! [`Project`](crate::Project), so a project without them is saved as before.
//! Neither end of a link can be removed until the link is.

use std::sync::Arc;

use crate::provenance::Provenance;

/// Most trace links in one project (R3).
pub const MAX_TRACE_LINKS: usize = 10_000;

/// Who last changed an element and its description, and when. An element
/// without either record has the default.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SourceStamp {
    /// The element's own last change.
    pub element: Provenance,
    /// Its description's last change.
    pub description: Provenance,
}

/// What a trace link says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TraceLink {
    /// The relation, a key such as `derived-from`.
    pub kind: Arc<str>,
    /// The source as it was when the link was made or confirmed.
    pub confirmed: SourceStamp,
}
