//! Every supported old folder representation converts (job 227, slice
//! 227c): the old folder is byte-identical after, the converted project, its
//! saved bytes and its risk rows are equal, the newest version carries the
//! methodology's identity, the recorded inventory counts match what the
//! fixture wrote, and the archive inside the new folder is an intact old
//! store a server can still import.

use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use aegis_client::commands::Edit;
use aegis_client::folder::WorkspaceFolder;
use aegis_client::pages::risk_rows;
use aegis_client::versions::{VersionIdentity, VersionStore};
use aegis_client::workspace::Workspace;
use aegis_model::{Methodology, OpCodec, Project};
use aegis_server::store::{
    BaselineMeta, FigureMeta, ProjectMembership, ProjectMeta, ReviewDraft, ReviewKind, StoredOp,
};
use aegis_server::{FolderStore, ProjectId, ProjectStore};
use aegis_workbench::convert::{Archived, ConvertBy, convert_legacy};
use aegis_workbench::sample::workbench_sample;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "aegis-convert-fixtures-{name}-{}",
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

/// Creates the old folder in `dir`: the workbench sample, plus one rename op
/// when `with_ops`. Returns the expected project, the project id and the
/// last committed sequence number.
fn create_old(dir: &Path, m: &Arc<Methodology>, with_ops: bool) -> (Project, ProjectId, u64) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime");
    runtime.block_on(async {
        let store = FolderStore::open(dir).expect("store");
        let id = ProjectId::new_v7();
        let meta = ProjectMeta {
            id,
            name: "Old".into(),
            methodology_key: m.key().into(),
            methodology_version: m.version().into(),
            created_ms: 1,
        };
        let mut expected = workbench_sample().project().clone();
        store
            .create(&meta, &saved(&expected))
            .await
            .expect("create");
        let mut last = 0;
        if with_ops {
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
                last = i as u64 + 1;
            }
            store.append(id, &stored).await.expect("append");
        }
        drop(store);
        (expected, id, last)
    })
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

/// Removes the baseline identity fields from every baseline in `dir`'s
/// `manifest.json` (the pre-224 representation), after the store is closed.
fn strip_baseline_identity(dir: &Path) {
    let path = dir.join("manifest.json");
    let mut v: serde_json::Value =
        serde_json::from_slice(&fs::read(&path).expect("read manifest")).expect("manifest json");
    let baselines = v
        .pointer_mut("/project/baselines")
        .and_then(|b| b.as_array_mut())
        .expect("baselines");
    for b in baselines.iter_mut() {
        let obj = b.as_object_mut().expect("baseline object");
        for key in [
            "engine_version",
            "engine_semantics",
            "methodology_key",
            "methodology_version",
            "methodology_digest",
        ] {
            obj.remove(key);
        }
    }
    fs::write(&path, serde_json::to_vec(&v).expect("serialize")).expect("write manifest");
}

/// Removes the `figures`, `memberships` and `review` keys of `project` from
/// `dir`'s `manifest.json` (the representation before those features), after
/// the store is closed.
fn strip_project_extras(dir: &Path) {
    let path = dir.join("manifest.json");
    let mut v: serde_json::Value =
        serde_json::from_slice(&fs::read(&path).expect("read manifest")).expect("manifest json");
    let project = v
        .pointer_mut("/project")
        .and_then(|p| p.as_object_mut())
        .expect("project");
    for key in ["figures", "memberships", "review"] {
        project.remove(key);
    }
    fs::write(&path, serde_json::to_vec(&v).expect("serialize")).expect("write manifest");
}

/// What one old folder representation holds and what converting it must
/// record.
struct Fixture {
    /// The project the old folder holds.
    expected: Project,
    /// The old folder's project id.
    project_id: ProjectId,
    /// The baseline names the archive lists, in order.
    baselines: Vec<String>,
    /// The inventory the conversion must record.
    archived: Archived,
    /// `Conversion::baselines_kept`.
    kept: usize,
    /// `Conversion::not_imported`.
    not_imported: Vec<String>,
}

/// `snapshot_only`: create, nothing else.
fn snapshot_only(dir: &Path, m: &Arc<Methodology>) -> Fixture {
    let (expected, project_id, changes) = create_old(dir, m, false);
    Fixture {
        expected,
        project_id,
        baselines: Vec::new(),
        archived: Archived {
            changes,
            ..Archived::default()
        },
        kept: 0,
        not_imported: Vec::new(),
    }
}

/// `later_ops`: create plus the rename op.
fn later_ops(dir: &Path, m: &Arc<Methodology>) -> Fixture {
    let (expected, project_id, changes) = create_old(dir, m, true);
    Fixture {
        expected,
        project_id,
        baselines: Vec::new(),
        archived: Archived {
            changes,
            ..Archived::default()
        },
        kept: 0,
        not_imported: Vec::new(),
    }
}

/// `baselines_with_identity`: two baselines, each with the full identity.
fn baselines_with_identity(dir: &Path, m: &Arc<Methodology>) -> Fixture {
    let (expected, project_id, changes) = create_old(dir, m, true);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime");
    runtime.block_on(async {
        let store = FolderStore::open(dir).expect("store");
        let full = VersionIdentity::of(m);
        add_baseline(
            &store,
            project_id,
            "First",
            &saved(&renamed_sample("B1")),
            10,
            Some(&full),
        )
        .await;
        add_baseline(
            &store,
            project_id,
            "Second",
            &saved(&renamed_sample("B2")),
            20,
            Some(&full),
        )
        .await;
        drop(store);
    });
    Fixture {
        expected,
        project_id,
        baselines: vec!["First".to_owned(), "Second".to_owned()],
        archived: Archived {
            changes,
            ..Archived::default()
        },
        kept: 2,
        not_imported: Vec::new(),
    }
}

/// `baselines_without_identity_fields`: two baselines whose manifest entries
/// omit the five identity fields.
fn baselines_without_identity_fields(dir: &Path, m: &Arc<Methodology>) -> Fixture {
    let fx = baselines_with_identity(dir, m);
    strip_baseline_identity(dir);
    fx
}

/// `manifest_before_figures_and_members`: the manifest without the
/// `figures`, `memberships` and `review` keys of `project`.
fn manifest_before_figures_and_members(dir: &Path, m: &Arc<Methodology>) -> Fixture {
    let (expected, project_id, changes) = create_old(dir, m, true);
    strip_project_extras(dir);
    Fixture {
        expected,
        project_id,
        baselines: Vec::new(),
        archived: Archived {
            changes,
            ..Archived::default()
        },
        kept: 0,
        not_imported: Vec::new(),
    }
}

/// `figures_reviews_members`: two figures, one review note and its reply,
/// one access entry.
fn figures_reviews_members(dir: &Path, m: &Arc<Methodology>) -> Fixture {
    let (expected, project_id, changes) = create_old(dir, m, false);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime");
    runtime.block_on(async {
        let store = FolderStore::open(dir).expect("store");
        for caption in ["Figure one", "Figure two"] {
            let data = b"figure bytes".to_vec();
            let meta = FigureMeta {
                id: ProjectId::new_v7().as_uuid(),
                project: project_id,
                caption: caption.into(),
                target: String::new(),
                media_type: "image/png".into(),
                width: 4,
                height: 4,
                byte_len: data.len() as u64,
                sha256: [0; 32],
                created_by: "old".into(),
                created_ms: 10,
            };
            store
                .put_figure(&meta, &data, 10, 1 << 20)
                .await
                .expect("figure");
        }
        let thread = ProjectId::new_v7().as_uuid();
        store
            .append_review(ReviewDraft {
                project: project_id,
                id: thread,
                thread,
                kind: ReviewKind::Note,
                target: "asset:00000000-0000-0000-0000-000000000000".into(),
                op_seq: 0,
                author: "old".into(),
                created_ms: 20,
                text: "Looks wrong".into(),
            })
            .await
            .expect("note");
        store
            .append_review(ReviewDraft {
                project: project_id,
                id: ProjectId::new_v7().as_uuid(),
                thread,
                kind: ReviewKind::Note,
                target: String::new(),
                op_seq: 0,
                author: "old".into(),
                created_ms: 30,
                text: "Agreed".into(),
            })
            .await
            .expect("reply");
        store
            .set_membership(&ProjectMembership {
                project: project_id,
                member: "user:alice".into(),
                role: "viewer".into(),
            })
            .await
            .expect("membership");
        drop(store);
    });
    Fixture {
        expected,
        project_id,
        baselines: Vec::new(),
        archived: Archived {
            changes,
            figures: 2,
            reviews: 2,
            memberships: 1,
            left_behind: 0,
        },
        kept: 0,
        not_imported: Vec::new(),
    }
}

/// `interrupted_tail`: later ops, an uncommitted tail in `ops.jsonl`, a
/// stray snapshot file and a top-level `notes.txt`.
fn interrupted_tail(dir: &Path, m: &Arc<Methodology>) -> Fixture {
    let (expected, project_id, changes) = create_old(dir, m, true);
    fs::OpenOptions::new()
        .append(true)
        .open(dir.join("ops.jsonl"))
        .expect("ops")
        .write_all(b"{\"garbage\"\n")
        .expect("append");
    fs::write(dir.join("snapshots/stray.aegis"), b"stray").expect("stray");
    fs::write(dir.join("notes.txt"), b"notes").expect("notes");
    Fixture {
        expected,
        project_id,
        baselines: Vec::new(),
        archived: Archived {
            changes,
            left_behind: 1,
            ..Archived::default()
        },
        kept: 0,
        not_imported: Vec::new(),
    }
}

type Tree = Vec<(PathBuf, bool, Vec<u8>)>;

/// Every entry under `dir`, relative, with folder flag and file bytes.
fn tree(dir: &Path) -> Tree {
    fn walk(root: &Path, rel: &Path, out: &mut Tree) {
        for entry in fs::read_dir(root.join(rel)).expect("dir") {
            let entry = entry.expect("entry");
            let rel = rel.join(entry.file_name());
            if fs::symlink_metadata(entry.path()).expect("meta").is_dir() {
                out.push((rel.clone(), true, Vec::new()));
                walk(root, &rel, out);
            } else {
                out.push((rel, false, fs::read(entry.path()).expect("read")));
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, Path::new(""), &mut out);
    out.sort();
    out
}

/// Converts `dir` and checks everything the fixture promises.
fn check(dir: &Path, m: &Arc<Methodology>, fx: &Fixture) {
    let before = tree(dir);
    let c = convert_legacy(dir, Arc::clone(m), &by()).expect("converts");
    assert!(!c.reopened);
    assert_eq!(c.project, fx.expected);
    assert_eq!(saved(&c.project), saved(&fx.expected));
    assert_eq!(
        risk_rows(&Workspace::new(c.project.clone(), 0)),
        risk_rows(&Workspace::new(fx.expected.clone(), 0))
    );
    assert_eq!(c.archived, fx.archived);
    assert_eq!(c.baselines_kept, fx.kept);
    assert_eq!(c.not_imported, fx.not_imported);
    let dest = c.destination.clone();
    drop(c);
    // The old folder is byte-identical after the conversion.
    assert_eq!(tree(dir), before);
    // The converted folder opens again with the same project.
    let (folder, project) = WorkspaceFolder::open(&dest, Arc::clone(m)).expect("opens");
    assert_eq!(project, fx.expected);
    drop(folder);
    // The newest version carries the methodology's identity.
    let versions = VersionStore::open(&dest).expect("history");
    let list = versions.list().expect("list");
    assert_eq!(list[0].identity, Some(VersionIdentity::of(m)));
    drop(versions);
    // The archive inside the new folder is an intact old store.
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime");
    runtime.block_on(async {
        let store = FolderStore::open_existing(dest.join(".aegis-legacy")).expect("archive store");
        let loaded = store
            .load(fx.project_id)
            .await
            .expect("load")
            .expect("project");
        assert_eq!(loaded.meta.id, fx.project_id);
        assert!(
            store
                .verify_chain(fx.project_id)
                .await
                .expect("verify")
                .is_intact()
        );
        let names: Vec<String> = store
            .list_baselines(fx.project_id)
            .await
            .expect("baselines")
            .into_iter()
            .map(|b| b.name)
            .collect();
        assert_eq!(names, fx.baselines);
        drop(store);
    });
}

#[test]
fn snapshot_only_converts() {
    let dir = scratch("snapshot-only");
    let m = methodology();
    let fx = snapshot_only(&dir, &m);
    check(&dir, &m, &fx);
    cleanup(&dir);
}

#[test]
fn later_ops_converts() {
    let dir = scratch("later-ops");
    let m = methodology();
    let fx = later_ops(&dir, &m);
    check(&dir, &m, &fx);
    cleanup(&dir);
}

#[test]
fn baselines_with_identity_convert() {
    let dir = scratch("baselines-identity");
    let m = methodology();
    let fx = baselines_with_identity(&dir, &m);
    check(&dir, &m, &fx);
    cleanup(&dir);
}

#[test]
fn baselines_without_identity_fields_convert() {
    let dir = scratch("baselines-no-identity");
    let m = methodology();
    let fx = baselines_without_identity_fields(&dir, &m);
    check(&dir, &m, &fx);
    cleanup(&dir);
}

#[test]
fn a_manifest_before_figures_and_members_converts() {
    let dir = scratch("manifest-extras");
    let m = methodology();
    let fx = manifest_before_figures_and_members(&dir, &m);
    check(&dir, &m, &fx);
    cleanup(&dir);
}

#[test]
fn figures_reviews_and_members_convert() {
    let dir = scratch("figures-reviews-members");
    let m = methodology();
    let fx = figures_reviews_members(&dir, &m);
    check(&dir, &m, &fx);
    cleanup(&dir);
}

#[test]
fn an_interrupted_tail_converts() {
    let dir = scratch("interrupted-tail");
    let m = methodology();
    let fx = interrupted_tail(&dir, &m);
    check(&dir, &m, &fx);
    // The archive's copy of the log had its uncommitted tail trimmed.
    let ops = fs::read(converted(&dir, 1).join(".aegis-legacy/ops.jsonl")).expect("ops");
    assert!(
        !ops.ends_with(b"{\"garbage\"\n"),
        "the archive's ops.jsonl still ends with the garbage"
    );
    cleanup(&dir);
}
