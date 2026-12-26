//! The rows of the Versions timeline (job 203, D40): local versions saved on
//! this computer, server baselines and accepted server changes, each with
//! where it comes from, what made it and whether it may be compared or
//! restored. No toolkit: the GPUI tab only draws these rows.

use aegis_model::Methodology;

use crate::i18n::Catalog;
use crate::state::{BaselineRow, HistoryRow};
use crate::time::format_ms_lang;
use crate::versions::{VersionIdentity, VersionInfo};

/// Characters of a digest shown: `sha256:` and 12 hex.
const SHORT_DIGEST_CHARS: usize = 19;

/// Where a timeline row comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowSource {
    /// A version saved in this computer's workspace folder.
    Local,
    /// A baseline or change the server confirmed.
    Server,
}

/// One row of the Versions timeline, ready to draw.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimelineRow {
    /// The version id, baseline id or change number.
    pub id: String,
    /// Where it comes from.
    pub source: RowSource,
    /// The version or baseline name, or the kind of change.
    pub name: String,
    /// When it was made, as text.
    pub when: String,
    /// Who made it.
    pub who: String,
    /// Names of the baselines that mark it.
    pub baselines: Vec<String>,
    /// Where it comes from, in plain words.
    pub status: String,
    /// Which methodology and engine made it, in plain words; empty for a
    /// server change.
    pub identity: String,
    /// A note that does not block it, such as another calculation engine.
    pub note: Option<String>,
    /// Whether it may be compared with the open project.
    pub can_compare: bool,
    /// Whether it may be restored.
    pub can_restore: bool,
    /// Why it may not be compared or restored, when it may not.
    pub why_not: Option<String>,
}

/// The first 19 characters of a digest (`sha256:` and 12 hex). O(1).
#[must_use]
pub fn short_digest(digest: &str) -> String {
    digest.chars().take(SHORT_DIGEST_CHARS).collect()
}

/// The identity a server baseline records; `None` when it records no
/// methodology digest. O(1) plus copies.
#[must_use]
pub fn baseline_identity(row: &BaselineRow) -> Option<VersionIdentity> {
    if row.methodology_digest.is_empty() {
        return None;
    }
    Some(VersionIdentity {
        methodology_key: row.methodology_key.clone(),
        methodology_version: row.methodology_version.clone(),
        methodology_digest: row.methodology_digest.clone(),
        engine_version: row.engine_version.clone(),
        engine_semantics: row.engine_semantics,
    })
}

/// Which methodology and engine made a version, in plain words. O(1).
#[must_use]
pub fn identity_text(identity: Option<&VersionIdentity>, catalog: &Catalog) -> String {
    let Some(identity) = identity else {
        return catalog.tr("versions-identity-missing");
    };
    let digest = short_digest(&identity.methodology_digest);
    let semantics = identity.engine_semantics.to_string();
    catalog.tr_with(
        "versions-identity",
        &[
            ("methodology", &identity.methodology_key),
            ("version", &identity.methodology_version),
            ("digest", &digest),
            ("engine", &identity.engine_version),
            ("semantics", &semantics),
        ],
    )
}

/// Why a version may not be compared or restored with `methodology`:
/// it records no identity, or other methodology content. O(1).
#[must_use]
pub fn identity_problem(
    identity: Option<&VersionIdentity>,
    methodology: &Methodology,
    catalog: &Catalog,
) -> Option<String> {
    let Some(identity) = identity else {
        return Some(catalog.tr("versions-identity-missing"));
    };
    if identity.same_methodology(methodology) {
        return None;
    }
    let digest = short_digest(&identity.methodology_digest);
    Some(catalog.tr_with("versions-other-methodology", &[("digest", &digest)]))
}

/// A note when the version was made with another calculation engine. O(1).
#[must_use]
pub fn engine_note(identity: Option<&VersionIdentity>, catalog: &Catalog) -> Option<String> {
    let identity = identity?;
    if identity.engine_semantics == aegis_model::ENGINE_SEMANTICS_VERSION {
        return None;
    }
    let then = identity.engine_semantics.to_string();
    let now = aegis_model::ENGINE_SEMANTICS_VERSION.to_string();
    Some(catalog.tr_with("versions-other-engine", &[("then", &then), ("now", &now)]))
}

/// Rows for the versions saved on this computer, in the order given
/// (newest first). O(rows).
#[must_use]
pub fn local_rows(
    versions: &[VersionInfo],
    methodology: &Methodology,
    catalog: &Catalog,
) -> Vec<TimelineRow> {
    let status = catalog.tr("versions-saved-here");
    versions
        .iter()
        .map(|v| {
            let identity = v.identity.as_ref();
            let why_not = identity_problem(identity, methodology, catalog);
            TimelineRow {
                id: v.id.clone(),
                source: RowSource::Local,
                name: v.name.clone(),
                when: format_ms_lang(v.saved_ms, catalog.language()),
                who: v.author.clone(),
                baselines: v.baselines.clone(),
                status: status.clone(),
                identity: identity_text(identity, catalog),
                note: engine_note(identity, catalog),
                can_compare: why_not.is_none(),
                can_restore: why_not.is_none(),
                why_not,
            }
        })
        .collect()
}

/// Rows for the server's baselines, newest first (the session keeps them
/// oldest first). A server baseline is never restored here. O(rows).
#[must_use]
pub fn server_rows(
    baselines: &[BaselineRow],
    methodology: &Methodology,
    catalog: &Catalog,
) -> Vec<TimelineRow> {
    baselines
        .iter()
        .rev()
        .map(|b| {
            let identity = baseline_identity(b);
            let why_not = identity_problem(identity.as_ref(), methodology, catalog);
            let seq = b.seq.to_string();
            TimelineRow {
                id: b.id.clone(),
                source: RowSource::Server,
                name: b.name.clone(),
                when: b.created.clone(),
                who: b.created_by.clone(),
                baselines: vec![b.name.clone()],
                status: catalog.tr_with("versions-confirmed", &[("seq", &seq)]),
                identity: identity_text(identity.as_ref(), catalog),
                note: engine_note(identity.as_ref(), catalog),
                can_compare: why_not.is_none(),
                can_restore: false,
                why_not,
            }
        })
        .collect()
}

/// Rows for the server's accepted changes, in the order given. They are
/// neither compared nor restored. O(rows).
#[must_use]
pub fn change_rows(history: &[HistoryRow], catalog: &Catalog) -> Vec<TimelineRow> {
    history
        .iter()
        .map(|h| {
            let seq = h.seq.to_string();
            TimelineRow {
                id: seq.clone(),
                source: RowSource::Server,
                name: h.kind.clone(),
                when: h.when.clone(),
                who: h.actor.clone(),
                baselines: Vec::new(),
                status: catalog.tr_with("versions-server-change", &[("seq", &seq)]),
                identity: String::new(),
                note: None,
                can_compare: false,
                can_restore: false,
                why_not: None,
            }
        })
        .collect()
}

/// A note while changes still wait for the server; `None` when none do.
/// O(1).
#[must_use]
pub fn pending_note(pending: usize, catalog: &Catalog) -> Option<String> {
    if pending == 0 {
        return None;
    }
    let count = pending.to_string();
    Some(catalog.tr_with("versions-pending", &[("count", &count)]))
}
