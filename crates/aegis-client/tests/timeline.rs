//! The Versions timeline rows (job 203): where each row comes from, what
//! made it, and whether it may be compared or restored.

use std::sync::Arc;

use aegis_client::i18n::{Catalog, Language};
use aegis_client::state::{BaselineRow, HistoryRow};
use aegis_client::timeline::{RowSource, change_rows, local_rows, pending_note, server_rows};
use aegis_client::versions::{VersionIdentity, VersionInfo};
use aegis_model::{ENGINE_SEMANTICS_VERSION, Methodology};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn version(id: &str, identity: Option<VersionIdentity>) -> VersionInfo {
    VersionInfo {
        id: id.into(),
        name: format!("Version {id}"),
        author: "alice".into(),
        saved_ms: 1_700_000_000_000,
        baselines: vec!["B1".into()],
        identity,
    }
}

fn baseline(id: &str, seq: u64, identity: Option<&VersionIdentity>) -> BaselineRow {
    BaselineRow {
        id: id.into(),
        name: format!("Baseline {id}"),
        seq,
        created_by: "bob".into(),
        created: "1 Dec 2026 10:00 UTC".into(),
        engine_version: identity.map_or_else(String::new, |i| i.engine_version.clone()),
        engine_semantics: identity.map_or(0, |i| i.engine_semantics),
        methodology_key: identity.map_or_else(String::new, |i| i.methodology_key.clone()),
        methodology_version: identity.map_or_else(String::new, |i| i.methodology_version.clone()),
        methodology_digest: identity.map_or_else(String::new, |i| i.methodology_digest.clone()),
    }
}

#[test]
fn local_rows_say_saved_here_and_gate_on_identity() -> TestResult {
    let m = Arc::new(Methodology::iso21434_r155()?);
    let catalog = Catalog::load(Language::En);
    let mut other = VersionIdentity::of(&m);
    other.methodology_digest = "sha256:00".into();
    let mut newer_engine = VersionIdentity::of(&m);
    newer_engine.engine_semantics = ENGINE_SEMANTICS_VERSION + 1;
    let versions = [
        version("a", Some(VersionIdentity::of(&m))),
        version("b", Some(other)),
        version("c", None),
        version("d", Some(newer_engine)),
    ];
    let rows = local_rows(&versions, &m, &catalog);
    assert_eq!(rows.len(), 4);
    let ids: Vec<&str> = rows.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids, ["a", "b", "c", "d"]);

    let r = &rows[0];
    assert_eq!(r.source, RowSource::Local);
    assert_eq!(r.status, "Saved on this computer");
    assert!(r.can_compare && r.can_restore);
    assert_eq!(r.why_not, None);
    assert_eq!(r.note, None);
    assert!(r.identity.contains(m.key()), "{}", r.identity);
    assert!(
        r.identity.contains(&m.pack_digest()[..19]),
        "{}",
        r.identity
    );
    assert_eq!(r.baselines, ["B1"]);
    assert_eq!(r.who, "alice");
    assert!(!r.when.is_empty());

    let r = &rows[1];
    assert!(!r.can_compare && !r.can_restore);
    let why = r.why_not.as_deref().unwrap_or_default();
    assert!(why.contains("sha256:00"), "{why}");

    let r = &rows[2];
    assert!(!r.can_compare && !r.can_restore);
    let why = r.why_not.as_deref().unwrap_or_default();
    assert!(why.starts_with("It does not record"), "{why}");

    let r = &rows[3];
    assert!(r.can_compare && r.can_restore);
    assert_eq!(r.why_not, None);
    let note = r.note.as_deref().unwrap_or_default();
    assert!(
        note.contains(&(ENGINE_SEMANTICS_VERSION + 1).to_string())
            && note.contains(&format!("(v{ENGINE_SEMANTICS_VERSION})")),
        "{note}"
    );
    Ok(())
}

#[test]
fn server_rows_say_confirmed_and_never_restore() -> TestResult {
    let m = Arc::new(Methodology::iso21434_r155()?);
    let catalog = Catalog::load(Language::En);
    let same = VersionIdentity::of(&m);
    let baselines = [baseline("old", 3, None), baseline("new", 7, Some(&same))];
    let rows = server_rows(&baselines, &m, &catalog);
    assert_eq!(rows.len(), 2);

    let r = &rows[0];
    assert_eq!(r.id, "new");
    assert_eq!(r.source, RowSource::Server);
    assert_eq!(r.status, "Confirmed by the server at change 7");
    assert!(r.can_compare);
    assert!(!r.can_restore);
    assert_eq!(r.why_not, None);
    assert_eq!(r.baselines, ["Baseline new"]);
    assert_eq!(r.who, "bob");
    assert!(r.identity.contains(m.key()), "{}", r.identity);

    let r = &rows[1];
    assert_eq!(r.id, "old");
    assert_eq!(r.status, "Confirmed by the server at change 3");
    assert!(!r.can_compare);
    assert!(!r.can_restore);
    let why = r.why_not.as_deref().unwrap_or_default();
    assert!(why.starts_with("It does not record"), "{why}");
    Ok(())
}

#[test]
fn change_rows_and_pending_note() {
    let catalog = Catalog::load(Language::En);
    let history = [
        HistoryRow {
            seq: 5,
            actor: "alice".into(),
            when: "1 Dec 2026 10:00 UTC".into(),
            kind: "Edit".into(),
        },
        HistoryRow {
            seq: 4,
            actor: "bob".into(),
            when: "1 Dec 2026 09:00 UTC".into(),
            kind: "Create".into(),
        },
    ];
    let rows = change_rows(&history, &catalog);
    let ids: Vec<&str> = rows.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids, ["5", "4"]);
    let r = &rows[0];
    assert_eq!(r.status, "Confirmed by the server (change 5)");
    assert_eq!(r.source, RowSource::Server);
    assert_eq!(r.name, "Edit");
    assert_eq!(r.who, "alice");
    assert!(r.identity.is_empty() && r.baselines.is_empty());
    assert!(!r.can_compare && !r.can_restore);
    assert_eq!(r.note, None);
    assert_eq!(r.why_not, None);

    assert_eq!(pending_note(0, &catalog), None);
    let note = pending_note(3, &catalog).unwrap_or_default();
    assert!(note.contains('3'), "{note}");
}

#[test]
fn every_new_message_is_translated() {
    let ids = [
        "versions-saved-here",
        "versions-confirmed",
        "versions-server-change",
        "versions-identity",
        "versions-identity-missing",
        "versions-other-methodology",
        "versions-other-engine",
        "versions-pending",
    ];
    for language in [Language::En, Language::Ja, Language::Pseudo] {
        let catalog = Catalog::load(language);
        for id in ids {
            let text = catalog.tr(id);
            assert!(!text.starts_with('['), "{language:?} {id}: {text}");
        }
    }
}
