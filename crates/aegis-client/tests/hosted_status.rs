//! Workspace revisions and replicas, and the hosted read-only reason and
//! status line (job 225a).

use std::sync::Arc;

use aegis_client::hosted::HostedStatus;
use aegis_client::i18n::{Catalog, Language};
use aegis_client::sample::sample_ops;
use aegis_client::state::{LeaveView, NumbersCheck};
use aegis_client::workspace::{Origin, Workspace, WorkspaceError};
use aegis_model::{AssetId, Methodology, Op, Project, Provenance};

fn methodology() -> Arc<Methodology> {
    Arc::new(Methodology::iso21434_r155().expect("builtin methodology"))
}

fn add_asset(m: &Methodology, id: AssetId) -> Op {
    Op::AddAsset {
        id,
        name: "Gateway".into(),
        properties: m.properties().collect(),
        provenance: Provenance::default(),
    }
}

fn assets(project: &Project) -> Vec<(AssetId, String)> {
    project
        .assets()
        .map(|(_, id, a)| (id, a.name().to_owned()))
        .collect()
}

#[test]
fn every_project_change_takes_a_fresh_revision() {
    let m = methodology();
    let mut ws = Workspace::empty(Arc::clone(&m));
    let mut seen = vec![ws.revision()];
    let mut fresh = |rev: u64, what: &str| {
        assert!(!seen.contains(&rev), "{what} reused revision {rev}");
        seen.push(rev);
    };

    let id = AssetId::new_v7();
    ws.apply(vec![add_asset(&m, id)], Origin::Edit)
        .expect("apply");
    fresh(ws.revision(), "apply");

    // Adding the same ID again is refused: the project and revision stay.
    let before = ws.revision();
    let refused = ws.apply(vec![add_asset(&m, id)], Origin::Edit);
    assert!(
        matches!(refused, Err(WorkspaceError::Model(_))),
        "{refused:?}"
    );
    assert_eq!(ws.revision(), before, "a refused apply keeps the revision");

    ws.undo().expect("undo");
    fresh(ws.revision(), "undo");
    ws.redo().expect("redo");
    fresh(ws.revision(), "redo");

    let rolled = ws.on_rejected();
    assert!(rolled > 0);
    fresh(ws.revision(), "on_rejected");
    let before = ws.revision();
    assert_eq!(ws.on_rejected(), 0);
    assert_eq!(
        ws.revision(),
        before,
        "nothing rolled back, nothing changed"
    );

    ws.reset(Project::new(Arc::clone(&m)), 0);
    fresh(ws.revision(), "reset");

    let other = Workspace::empty(Arc::clone(&m));
    fresh(other.revision(), "a second Workspace::new");
}

#[test]
fn a_replica_round_trips_the_project_and_its_cache() {
    let m = methodology();
    let mut ws = Workspace::empty(Arc::clone(&m));
    let ops = sample_ops(&m, "alice", 1_700_000_000_000).expect("sample ops");
    ws.apply(ops, Origin::Edit).expect("sample");
    ws.apply(vec![add_asset(&m, AssetId::new_v7())], Origin::Edit)
        .expect("asset");

    let replica = ws.replica();
    assert_eq!(replica.revision, ws.revision());
    assert_eq!(replica.confirmed_seq, ws.confirmed_seq());
    let copy = Workspace::from_replica(&replica);

    assert_ne!(copy.revision(), ws.revision(), "a fresh revision");
    assert_eq!(copy.pending_batches(), 0);
    assert!(!copy.can_undo() && !copy.can_redo());
    assert_eq!(assets(copy.project()), assets(ws.project()));
    assert!(assets(copy.project()).len() >= 2);
    assert!(copy.project() == ws.project());

    // The cache, computed a second, independent way from scratch.
    let independent = ws.project().clone().eval_cache();
    assert!(copy.cache() == &independent, "replica cache is current");
    assert!(copy.project().eval_cache() == independent);
}

fn status() -> HostedStatus {
    HostedStatus {
        editing: false,
        reloading: false,
        pending: 0,
        confirmed_seq: 7,
        lock_holder: None,
        newer_version: false,
        numbers: NumbersCheck::Checked,
        leaving: LeaveView::Staying,
        can_undo: false,
        can_redo: false,
    }
}

const SERVER: &str = "tara.example";

#[test]
fn read_only_reason_follows_its_order() {
    let en = Catalog::load(Language::En);
    let reason = |s: HostedStatus| s.read_only_reason(SERVER, &en);

    // Reloading comes first, even while editing with bad numbers.
    let s = HostedStatus {
        reloading: true,
        editing: true,
        numbers: NumbersCheck::NotComparable,
        ..status()
    };
    assert_eq!(
        reason(s).as_deref(),
        Some("Read-only while the project reloads from tara.example.")
    );
    // Then an engine that cannot be compared, even while editing.
    let s = HostedStatus {
        editing: true,
        numbers: NumbersCheck::NotComparable,
        ..status()
    };
    assert_eq!(
        reason(s).as_deref(),
        Some("Read-only: this app's risk engine does not match tara.example.")
    );
    // Editing: no reason, even if someone else is named as holder.
    let s = HostedStatus {
        editing: true,
        lock_holder: Some("bob".into()),
        ..status()
    };
    assert_eq!(reason(s), None);
    // Someone else edits.
    let s = HostedStatus {
        lock_holder: Some("bob".into()),
        ..status()
    };
    assert_eq!(
        reason(s).as_deref(),
        Some("Read-only: the saved version on tara.example; bob is editing it.")
    );
    // Nobody edits.
    assert_eq!(
        reason(status()).as_deref(),
        Some("Read-only: the saved version on tara.example. Choose Edit to change it.")
    );
}

#[test]
fn status_text_has_a_save_part_and_a_numbers_part() {
    let en = Catalog::load(Language::En);
    let text = |s: HostedStatus| s.status_text(SERVER, &en);

    let s = HostedStatus {
        reloading: true,
        pending: 3,
        numbers: NumbersCheck::Checking,
        ..status()
    };
    assert!(!s.saved());
    assert_eq!(text(s), "Reloading… · Checking risk numbers…");

    let s = HostedStatus {
        pending: 3,
        numbers: NumbersCheck::ServerNumbersShown,
        ..status()
    };
    assert!(!s.saved());
    assert_eq!(
        text(s),
        "tara.example · Saving 3 changes… · Risk numbers differ from the server's"
    );

    assert!(status().saved());
    assert_eq!(
        text(status()),
        "Saved on tara.example · Risk numbers match the server"
    );
    let s = HostedStatus {
        numbers: NumbersCheck::NotComparable,
        ..status()
    };
    assert_eq!(
        text(s),
        "Saved on tara.example · Risk numbers cannot be compared with this server"
    );
}

const NEW_KEYS: [&str; 10] = [
    "workbench-read-only-server",
    "workbench-hosted-reloading",
    "workbench-hosted-incompatible",
    "workbench-hosted-status-reloading",
    "workbench-hosted-status-saving",
    "workbench-hosted-status-saved",
    "workbench-hosted-numbers-checked",
    "workbench-hosted-numbers-checking",
    "workbench-hosted-numbers-server",
    "workbench-hosted-numbers-not-comparable",
];

#[test]
fn every_new_key_is_translated() {
    let en = Catalog::load(Language::En);
    for language in [Language::Ja, Language::Pseudo] {
        let catalog = Catalog::load(language);
        for key in NEW_KEYS {
            let args = [("server", SERVER), ("count", "2")];
            let text = catalog.tr_with(key, &args);
            assert_ne!(text, format!("[{key}]"), "{key} missing in {language:?}");
            assert_ne!(
                text,
                en.tr_with(key, &args),
                "{key} not translated in {language:?}"
            );
            if catalog.tr_with("workbench-hosted-status-saving", &args) == text {
                assert!(text.contains('2'), "{key} uses the count");
            }
        }
    }
}
