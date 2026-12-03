//! Old baselines become versions in the converted folder's history (job
//! 227, slice 227b): each readable old baseline is a version carrying a
//! baseline of the same name, oldest first, the current state is saved as
//! the newest version, and a baseline that recorded no methodology content
//! is listed but refused as a project.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use aegis_client::commands::Edit;
use aegis_client::folder::WorkspaceFolder;
use aegis_client::pages::risk_rows;
use aegis_client::versions::{HISTORY_DIR, VersionError, VersionIdentity, VersionStore};
use aegis_client::workspace::Workspace;
use aegis_model::{Methodology, OpCodec, Project};
use aegis_server::store::{BaselineMeta, ProjectMeta, StoredOp};
use aegis_server::{FolderStore, ProjectId, ProjectStore};
use aegis_workbench::convert::{
    Conversion, ConvertBy, ConvertError, ConvertLimits, ConvertStop, convert_legacy, convert_with,
};
use aegis_workbench::sample::workbench_sample;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "aegis-convert-versions-{name}-{}",
        std::process::id()
    ));
    cleanup(&dir);
    dir
}

/// `<dir> (converted)` for `n == 1`, else `<dir> (converted n)`.
fn converted(dir: &Path, n: u32) -> PathBuf {
    let name = dir.file_name().expect("name").to_string_lossy();
    let label = match n {
        1 => format!("{name} (converted)"),
        _ => format!("{name} (converted {n})"),
    };
    dir.with_file_name(label)
}

fn staging(dir: &Path, n: u32) -> PathBuf {
    let dest = converted(dir, n);
    let name = dest.file_name().expect("name").to_string_lossy();
    dir.with_file_name(format!(".{name}.aegis-converting"))
}

fn cleanup(dir: &Path) {
    let _ = fs::remove_dir_all(dir);
    for n in 1..=3 {
        let _ = fs::remove_dir_all(converted(dir, n));
        let _ = fs::remove_dir_all(staging(dir, n));
    }
}

fn methodology() -> Arc<Methodology> {
    Arc::new(Methodology::iso21434_r155().expect("builtin"))
}

/// The version author and name the tests convert with.
fn by() -> ConvertBy<'static> {
    ConvertBy {
        actor: "tester",
        now_ms: 1_700_000_000_000,
        version_name: "Converted",
    }
}

fn saved(project: &Project) -> Vec<u8> {
    let mut out = Vec::new();
    project.save(&mut out).expect("save");
    out
}

/// Writes an old folder in `dir` holding the workbench sample plus one
/// rename after the snapshot, and returns the project it should hold.
fn old_folder(dir: &Path, m: &Arc<Methodology>, version: &str) -> Project {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime");
    runtime.block_on(async {
        let store = FolderStore::open(dir).expect("store");
        let meta = ProjectMeta {
            id: ProjectId::new_v7(),
            name: "Old".into(),
            methodology_key: m.key().into(),
            methodology_version: version.into(),
            created_ms: 1,
        };
        let mut expected = workbench_sample().project().clone();
        store
            .create(&meta, &saved(&expected))
            .await
            .expect("create");
        let (_, asset, _) = expected.assets().next().expect("asset");
        let edit = Edit::RenameAsset {
            asset,
            name: "Renamed ECU".into(),
        };
        let codec = OpCodec::new(Arc::clone(m));
        let mut stored = Vec::new();
        for (i, op) in edit
            .to_ops(&expected, "old", 2)
            .expect("ops")
            .into_iter()
            .enumerate()
        {
            stored.push(StoredOp {
                seq: i as u64 + 1,
                actor: "old".into(),
                timestamp_ms: 2,
                op: codec.encode(&op).expect("encode"),
            });
            expected.apply(op).expect("applies");
        }
        store.append(meta.id, &stored).await.expect("append");
        drop(store);
        expected
    })
}

/// The workbench sample with its first asset renamed to `name`.
fn renamed_sample(name: &str) -> Project {
    let mut out = workbench_sample().project().clone();
    let (_, asset, _) = out.assets().next().expect("asset");
    let edit = Edit::RenameAsset {
        asset,
        name: name.into(),
    };
    for op in edit.to_ops(&out, "test", 1).expect("ops") {
        out.apply(op).expect("applies");
    }
    out
}

/// Appends one baseline to the old folder's project through the old store.
/// `identity` `None` records the pre-224 empty fields.
async fn add_baseline(
    store: &FolderStore,
    project: ProjectId,
    name: &str,
    snapshot: &[u8],
    created_ms: u64,
    identity: Option<&VersionIdentity>,
) {
    let (
        engine_version,
        engine_semantics,
        methodology_key,
        methodology_version,
        methodology_digest,
    ) = match identity {
        Some(i) => (
            i.engine_version.clone(),
            i.engine_semantics,
            i.methodology_key.clone(),
            i.methodology_version.clone(),
            i.methodology_digest.clone(),
        ),
        None => (
            String::new(),
            0,
            String::new(),
            String::new(),
            String::new(),
        ),
    };
    let meta = BaselineMeta {
        id: ProjectId::new_v7().as_uuid(),
        project,
        name: name.to_owned(),
        seq: 1,
        created_by: "old".to_owned(),
        created_ms,
        snapshot_bytes: snapshot.len() as u64,
        engine_version,
        engine_semantics,
        methodology_key,
        methodology_version,
        methodology_digest,
    };
    store
        .create_baseline(&meta, snapshot)
        .await
        .expect("baseline");
}

/// What the tests need: the project the old folder holds, and the in-memory
/// B1 project the first baseline's snapshot was saved from.
struct Fixture {
    expected: Project,
    b1: Project,
}

/// An old folder with four baselines: B1 "Delivery 1" with the full
/// identity, B2 "Delivery 1" again with empty identity fields, B3 a name
/// that needs cleaning with another digest, B4 "Broken" with bytes that are
/// no snapshot.
fn old_folder_with_baselines(dir: &Path, m: &Arc<Methodology>) -> Fixture {
    let expected = old_folder(dir, m, m.version());
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime");
    let b1 = runtime.block_on(async {
        let store = FolderStore::open(dir).expect("store");
        let project = store.list(1).await.expect("list").remove(0).id;
        let full = VersionIdentity::of(m);
        let b1 = renamed_sample("B1");
        add_baseline(&store, project, "Delivery 1", &saved(&b1), 10, Some(&full)).await;
        let b2 = renamed_sample("B2");
        add_baseline(&store, project, "Delivery 1", &saved(&b2), 20, None).await;
        let b3 = renamed_sample("B3");
        let mut other = full.clone();
        other.methodology_digest = format!("sha256:{}", "0".repeat(64));
        let long_name = format!("Line\nbreak{}", "x".repeat(300));
        add_baseline(&store, project, &long_name, &saved(&b3), 30, Some(&other)).await;
        add_baseline(
            &store,
            project,
            "Broken",
            b"not a snapshot",
            40,
            Some(&full),
        )
        .await;
        drop(store);
        b1
    });
    Fixture { expected, b1 }
}

/// An old folder whose two baselines hold the same snapshot under different
/// names.
fn old_folder_same_snapshot(dir: &Path, m: &Arc<Methodology>) -> Project {
    let expected = old_folder(dir, m, m.version());
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime");
    runtime.block_on(async {
        let store = FolderStore::open(dir).expect("store");
        let project = store.list(1).await.expect("list").remove(0).id;
        let snap = renamed_sample("Same");
        let bytes = saved(&snap);
        let full = VersionIdentity::of(m);
        add_baseline(&store, project, "First", &bytes, 10, Some(&full)).await;
        add_baseline(&store, project, "Second", &bytes, 20, Some(&full)).await;
        drop(store);
    });
    expected
}

fn refused(result: Result<Conversion, ConvertError>) -> ConvertError {
    match result {
        Ok(_) => panic!("must be refused"),
        Err(e) => e,
    }
}

/// The cleaned name of the B3 baseline: "Line\nbreak" + 300 × "x" becomes
/// "Line break" + 190 × "x", 200 characters.
fn b3_name() -> String {
    format!("Line break{}", "x".repeat(190))
}

#[test]
fn old_baselines_become_versions_oldest_first() {
    let dir = scratch("versions");
    let m = methodology();
    let fx = old_folder_with_baselines(&dir, &m);
    let c = convert_legacy(&dir, Arc::clone(&m), &by()).expect("converts");
    assert!(!c.reopened);
    assert_eq!(c.baselines_kept, 3);
    assert_eq!(c.not_imported, ["Broken"]);
    let dest = c.destination.clone();
    drop(c);
    let store = VersionStore::open(&dest).expect("history");
    let list = store.list().expect("list");
    assert_eq!(list.len(), 4);
    let b3 = b3_name();
    assert_eq!(b3.chars().count(), 200);
    assert_eq!(list[0].name, "Converted");
    assert_eq!(list[0].identity, Some(VersionIdentity::of(&m)));
    assert!(list[0].baselines.is_empty());
    assert_eq!(list[1].name, b3);
    assert_eq!(list[1].baselines, [b3.as_str()]);
    assert_eq!(list[2].name, "Delivery 1 (2)");
    assert_eq!(list[2].baselines, ["Delivery 1 (2)"]);
    assert_eq!(list[3].name, "Delivery 1");
    assert_eq!(list[3].baselines, ["Delivery 1"]);
    drop(store);
    cleanup(&dir);
    drop(fx);
}

#[test]
fn baseline_versions_restore_or_refuse_as_recorded() {
    let dir = scratch("projects");
    let m = methodology();
    let fx = old_folder_with_baselines(&dir, &m);
    let c = convert_legacy(&dir, Arc::clone(&m), &by()).expect("converts");
    let dest = c.destination.clone();
    drop(c);
    let store = VersionStore::open(&dest).expect("history");
    let list = store.list().expect("list");
    let b1 = store
        .project(&list[3].id, Arc::clone(&m))
        .expect("B1 restores");
    assert_eq!(
        risk_rows(&Workspace::new(b1, 0)),
        risk_rows(&Workspace::new(fx.b1.clone(), 0))
    );
    assert!(matches!(
        store.project(&list[2].id, Arc::clone(&m)),
        Err(VersionError::NoIdentity { .. })
    ));
    assert!(matches!(
        store.project(&list[1].id, Arc::clone(&m)),
        Err(VersionError::OtherMethodology { .. })
    ));
    drop(store);
    cleanup(&dir);
}

#[test]
fn equal_snapshots_share_one_version_with_both_names() {
    let dir = scratch("same-snapshot");
    let m = methodology();
    let expected = old_folder_same_snapshot(&dir, &m);
    let c = convert_legacy(&dir, Arc::clone(&m), &by()).expect("converts");
    assert_eq!(c.baselines_kept, 2);
    assert!(c.not_imported.is_empty());
    assert!(c.project == expected);
    let dest = c.destination.clone();
    drop(c);
    let store = VersionStore::open(&dest).expect("history");
    let list = store.list().expect("list");
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].name, "Converted");
    assert_eq!(list[1].name, "First");
    assert_eq!(list[1].baselines, ["First", "Second"]);
    drop(store);
    cleanup(&dir);
}

#[test]
fn a_stop_before_the_rename_retries_to_the_same_versions() {
    let dir = scratch("stop-retry");
    let m = methodology();
    old_folder_with_baselines(&dir, &m);
    let e = refused(convert_with(
        &dir,
        Arc::clone(&m),
        &by(),
        &ConvertLimits::default(),
        Some(ConvertStop::BeforeRename),
    ));
    assert!(matches!(e, ConvertError::Stopped), "{e}");
    let c = convert_legacy(&dir, Arc::clone(&m), &by()).expect("retry");
    assert_eq!(c.baselines_kept, 3);
    assert_eq!(c.not_imported, ["Broken"]);
    let dest = c.destination.clone();
    drop(c);
    let store = VersionStore::open(&dest).expect("history");
    let list = store.list().expect("list");
    let b3 = b3_name();
    let names: Vec<&str> = list.iter().map(|v| v.name.as_str()).collect();
    assert_eq!(
        names,
        ["Converted", b3.as_str(), "Delivery 1 (2)", "Delivery 1"]
    );
    let baselines: Vec<Vec<String>> = list.iter().map(|v| v.baselines.clone()).collect();
    assert_eq!(
        baselines,
        [
            Vec::new(),
            vec![b3.clone()],
            vec!["Delivery 1 (2)".to_owned()],
            vec!["Delivery 1".to_owned()]
        ]
    );
    drop(store);
    cleanup(&dir);
}

#[test]
fn a_name_cut_at_a_space_does_not_block_its_trimmed_twin() {
    let dir = scratch("cut-space");
    let m = methodology();
    old_folder(&dir, &m, m.version());
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime");
    let trimmed = "a".repeat(199);
    runtime.block_on(async {
        let store = FolderStore::open(&dir).expect("store");
        let project = store.list(1).await.expect("list").remove(0).id;
        let full = VersionIdentity::of(&m);
        // The 200-character cut of this name ends at a space.
        let long = format!("{trimmed} x{}", "b".repeat(10));
        let first = renamed_sample("C1");
        add_baseline(&store, project, &long, &saved(&first), 10, Some(&full)).await;
        let second = renamed_sample("C2");
        add_baseline(&store, project, &trimmed, &saved(&second), 20, Some(&full)).await;
        drop(store);
    });
    let c = convert_legacy(&dir, Arc::clone(&m), &by()).expect("converts");
    assert_eq!(c.baselines_kept, 2);
    assert!(c.not_imported.is_empty());
    let dest = c.destination.clone();
    drop(c);
    let store = VersionStore::open(&dest).expect("history");
    let list = store.list().expect("list");
    assert_eq!(list.len(), 3);
    let suffix_name = format!("{} (2)", "a".repeat(196));
    assert_eq!(list[1].name, suffix_name);
    assert_eq!(list[1].baselines, [suffix_name.as_str()]);
    assert_eq!(list[2].name, trimmed);
    assert_eq!(list[2].baselines, [trimmed.as_str()]);
    drop(store);
    cleanup(&dir);
}

#[test]
fn the_converted_folder_opens_with_its_history_inside() {
    let dir = scratch("opens");
    let m = methodology();
    let fx = old_folder_with_baselines(&dir, &m);
    let c = convert_legacy(&dir, Arc::clone(&m), &by()).expect("converts");
    let dest = c.destination.clone();
    assert!(dest.join(HISTORY_DIR).is_dir());
    drop(c);
    let (folder, project) = WorkspaceFolder::open(&dest, Arc::clone(&m)).expect("opens");
    assert_eq!(project, fx.expected);
    drop(folder);
    cleanup(&dir);
}
