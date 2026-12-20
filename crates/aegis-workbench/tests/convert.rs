//! Converting an old standalone project folder into a new sibling
//! workspace folder (job 164, slice 164c; job 227, slice 227a): same
//! project, the old folder byte-identical after every conversion,
//! interruption and refusal, the caps, reuse of an earlier copy, and the
//! refusals.

use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use aegis_client::commands::Edit;
use aegis_client::folder::{WorkspaceFolder, is_workspace};
use aegis_model::{Methodology, OpCodec, Project};
use aegis_server::store::{ProjectMeta, StoredOp};
use aegis_server::{FolderStore, ProjectId, ProjectStore};
use aegis_workbench::convert::{
    Conversion, ConvertBy, ConvertError, ConvertLimits, ConvertStop, convert_legacy, convert_with,
    is_legacy,
};
use aegis_workbench::sample::workbench_sample;

/// The version author and name the tests convert with.
fn by() -> ConvertBy<'static> {
    ConvertBy {
        actor: "tester",
        now_ms: 1_700_000_000_000,
        version_name: "Converted",
    }
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("aegis-convert-{name}-{}", std::process::id()));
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

fn saved(project: &Project) -> Vec<u8> {
    let mut out = Vec::new();
    project.save(&mut out).expect("save");
    out
}

/// Writes an old folder in `dir` holding the workbench sample plus one
/// rename after the snapshot, and returns the project it should hold.
fn old_folder(dir: &Path, m: &Arc<Methodology>, version: &str) -> Project {
    old_folder_keyed(dir, m, m.key(), version)
}

/// As `old_folder`, with the methodology key written into the manifest.
fn old_folder_keyed(dir: &Path, m: &Arc<Methodology>, key: &str, version: &str) -> Project {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime");
    runtime.block_on(async {
        let store = FolderStore::open(dir).expect("store");
        let meta = ProjectMeta {
            id: ProjectId::new_v7(),
            name: "Old".into(),
            methodology_key: key.into(),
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

/// Renames the first asset of `project` to `name`, returning the edited
/// project.
fn renamed(project: &Project, name: &str) -> (Project, Vec<aegis_model::Op>) {
    let mut out = project.clone();
    let (_, asset, _) = out.assets().next().expect("asset");
    let edit = Edit::RenameAsset {
        asset,
        name: name.into(),
    };
    let ops = edit.to_ops(&out, "test", 3).expect("ops");
    for op in ops.clone() {
        out.apply(op).expect("applies");
    }
    (out, ops)
}

/// Appends a rename to the old folder `dir` through the old store.
fn append_rename(dir: &Path, m: &Arc<Methodology>, project: &Project) -> Project {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime");
    runtime.block_on(async {
        let store = FolderStore::open(dir).expect("store");
        let meta = store.list(1).await.expect("list").remove(0);
        let loaded = store.load(meta.id).await.expect("load").expect("project");
        let next = loaded.ops.last().map_or(1, |o| o.seq + 1);
        let (out, ops) = renamed(project, "Changed in old folder");
        let codec = OpCodec::new(Arc::clone(m));
        let stored: Vec<StoredOp> = ops
            .iter()
            .enumerate()
            .map(|(i, op)| StoredOp {
                seq: next + i as u64,
                actor: "old".into(),
                timestamp_ms: 3,
                op: codec.encode(op).expect("encode"),
            })
            .collect();
        store.append(meta.id, &stored).await.expect("append");
        drop(store);
        out
    })
}

type Tree = Vec<(PathBuf, bool, Vec<u8>)>;

/// Every entry under `dir`, relative, with folder flag and file bytes. A
/// lock file is listed without its bytes: Windows refuses to read a file
/// another handle has locked.
fn tree(dir: &Path) -> Tree {
    fn walk(root: &Path, rel: &Path, out: &mut Tree) {
        for entry in fs::read_dir(root.join(rel)).expect("dir") {
            let entry = entry.expect("entry");
            let rel = rel.join(entry.file_name());
            if fs::symlink_metadata(entry.path()).expect("meta").is_dir() {
                out.push((rel.clone(), true, Vec::new()));
                walk(root, &rel, out);
            } else if entry.file_name() == ".aegis.lock" {
                out.push((rel, false, Vec::new()));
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

/// `tree` without lock files, which opening a folder creates.
fn files_of(dir: &Path) -> Tree {
    tree(dir)
        .into_iter()
        .filter(|(p, _, _)| p.file_name().is_none_or(|n| n != ".aegis.lock"))
        .collect()
}

fn refused(result: Result<Conversion, ConvertError>) -> ConvertError {
    match result {
        Ok(_) => panic!("must be refused"),
        Err(e) => e,
    }
}

fn file_name(path: &Path) -> String {
    path.file_name().expect("name").display().to_string()
}

/// Nothing was written beside the old folder.
fn nothing_left(dir: &Path) {
    assert!(!converted(dir, 1).exists());
    assert!(!staging(dir, 1).exists());
}

#[test]
fn an_old_folder_converts_into_a_new_sibling_folder() {
    let dir = scratch("same");
    let m = methodology();
    let expected = old_folder(&dir, &m, m.version());
    let before = tree(&dir);
    assert!(is_legacy(&dir));

    let c = convert_legacy(&dir, Arc::clone(&m), &by()).expect("converts");
    assert!(c.project == expected);
    assert_eq!(saved(&c.project), saved(&expected));
    assert!(!c.reopened);
    assert!(c.earlier.is_none());
    let dest = converted(&dir, 1);
    assert_eq!(file_name(&c.destination), file_name(&dest));
    drop(c);

    assert_eq!(tree(&dir), before);
    assert!(!is_workspace(&dir));
    assert!(is_workspace(&dest));
    assert!(dest.join(".aegis-legacy/manifest.json").is_file());
    assert!(!dest.join(".aegis-converting").exists());
    assert!(!staging(&dir, 1).exists());
    let (folder, reopened) = WorkspaceFolder::open(&dest, m).expect("opens");
    assert!(reopened == expected);
    drop(folder);
    cleanup(&dir);
}

#[test]
fn an_uncommitted_tail_and_a_stray_file_stay_in_the_old_folder() {
    let dir = scratch("tail");
    let m = methodology();
    let expected = old_folder(&dir, &m, m.version());
    fs::OpenOptions::new()
        .append(true)
        .open(dir.join("ops.jsonl"))
        .expect("ops")
        .write_all(b"{\"garbage\"\n")
        .expect("append");
    fs::write(dir.join("snapshots/stray.aegis"), b"stray").expect("stray");
    let before = tree(&dir);
    let c = convert_legacy(&dir, m, &by()).expect("converts");
    assert!(c.project == expected);
    drop(c);
    assert_eq!(tree(&dir), before);
    cleanup(&dir);
}

#[test]
fn no_lock_file_is_created_in_the_old_folder() {
    let dir = scratch("nolock");
    let m = methodology();
    old_folder(&dir, &m, m.version());
    fs::remove_file(dir.join(".aegis.lock")).expect("lock");
    let before = tree(&dir);
    drop(convert_legacy(&dir, m, &by()).expect("converts"));
    assert!(!dir.join(".aegis.lock").exists());
    assert_eq!(tree(&dir), before);
    cleanup(&dir);
}

#[test]
fn an_old_folder_open_elsewhere_is_refused() {
    let dir = scratch("locked");
    let m = methodology();
    old_folder(&dir, &m, m.version());
    let store = FolderStore::open(&dir).expect("store");
    let before = tree(&dir);
    let e = refused(convert_legacy(&dir, m, &by()));
    assert!(matches!(e, ConvertError::Locked), "{e}");
    assert_eq!(tree(&dir), before);
    nothing_left(&dir);
    drop(store);
    cleanup(&dir);
}

/// Bytes of the files a conversion copies.
fn copied_bytes(dir: &Path) -> u64 {
    let copied = [
        "manifest.json",
        "ops.jsonl",
        "ops.meta",
        "snapshots",
        "figures",
    ];
    tree(dir)
        .into_iter()
        .filter(|(p, is_dir, _)| !is_dir && copied.iter().any(|c| p.starts_with(c)))
        .map(|(_, _, b)| b.len() as u64)
        .sum()
}

#[test]
fn the_limits_refuse_before_anything_is_written() {
    let m = methodology();
    let dir = scratch("limits");
    old_folder(&dir, &m, m.version());
    let ops = fs::metadata(dir.join("ops.jsonl")).expect("ops").len();
    let total = copied_bytes(&dir);
    let before = tree(&dir);
    let base = ConvertLimits::default();
    let cases = [
        ConvertLimits {
            files: 2,
            ..base.clone()
        },
        ConvertLimits {
            file_bytes: ops - 1,
            ..base.clone()
        },
        ConvertLimits {
            total_bytes: total - 1,
            ..base.clone()
        },
    ];
    for (i, limits) in cases.iter().enumerate() {
        let e = refused(convert_with(&dir, Arc::clone(&m), &by(), limits, None));
        let expected = match i {
            0 => matches!(e, ConvertError::TooManyFiles { max: 2 }),
            1 => matches!(e, ConvertError::FileTooLarge { max, .. } if max == ops - 1),
            _ => matches!(e, ConvertError::TooLarge { max } if max == total - 1),
        };
        assert!(expected, "case {i}: {e}");
        assert_eq!(tree(&dir), before);
        nothing_left(&dir);
    }
    // Exactly at the caps converts.
    let exact = ConvertLimits {
        total_bytes: total,
        ..base
    };
    let c = convert_with(&dir, m, &by(), &exact, None).expect("converts at the cap");
    drop(c);
    cleanup(&dir);
}

#[test]
fn folders_inside_snapshots_are_not_copied() {
    let dir = scratch("depth");
    let m = methodology();
    old_folder(&dir, &m, m.version());
    fs::create_dir(dir.join("snapshots/deep")).expect("deep");
    fs::write(dir.join("snapshots/deep/x.aegis"), b"deep").expect("x");
    let before = tree(&dir);
    let c = convert_legacy(&dir, m, &by()).expect("converts");
    assert!(!c.destination.join(".aegis-legacy/snapshots/deep").exists());
    drop(c);
    assert_eq!(tree(&dir), before);
    cleanup(&dir);
}

#[cfg(unix)]
#[test]
fn a_symbolic_link_is_refused() {
    let dir = scratch("symlink");
    let outside = scratch("symlink-outside");
    let m = methodology();
    old_folder(&dir, &m, m.version());
    fs::create_dir_all(&outside).expect("outside");
    fs::write(outside.join("target.aegis"), b"outside").expect("target");
    let link = dir.join("snapshots/link.aegis");
    std::os::unix::fs::symlink(outside.join("target.aegis"), &link).expect("link");
    let before = tree(&dir);
    let outside_before = tree(&outside);
    let e = refused(convert_legacy(&dir, m, &by()));
    assert!(
        matches!(&e, ConvertError::Symlink { path } if path.contains("link.aegis")),
        "{e}"
    );
    assert_eq!(tree(&dir), before);
    assert_eq!(tree(&outside), outside_before);
    nothing_left(&dir);
    cleanup(&dir);
    cleanup(&outside);
}

#[test]
fn an_interrupted_conversion_finishes_on_the_next_open() {
    let m = methodology();
    let stops = [
        ConvertStop::AfterArchive,
        ConvertStop::BeforeRename,
        ConvertStop::AfterRename,
    ];
    for (i, stop) in stops.into_iter().enumerate() {
        let dir = scratch(&format!("stop-{i}"));
        let expected = old_folder(&dir, &m, m.version());
        let before = tree(&dir);
        let limits = ConvertLimits::default();
        let e = refused(convert_with(
            &dir,
            Arc::clone(&m),
            &by(),
            &limits,
            Some(stop),
        ));
        assert!(matches!(e, ConvertError::Stopped), "{stop:?}: {e}");
        assert_eq!(tree(&dir), before, "{stop:?}");
        if stop == ConvertStop::AfterRename {
            assert!(converted(&dir, 1).join(".aegis-converting").exists());
        } else {
            assert!(!converted(&dir, 1).exists(), "{stop:?}");
            assert!(staging(&dir, 1).join(".aegis-converting").exists());
        }
        let c = convert_legacy(&dir, Arc::clone(&m), &by()).expect("retry");
        assert!(!staging(&dir, 1).exists(), "{stop:?}");
        assert!(c.project == expected, "{stop:?}");
        assert_eq!(c.reopened, stop == ConvertStop::AfterRename, "{stop:?}");
        assert_eq!(file_name(&c.destination), file_name(&converted(&dir, 1)));
        assert!(!converted(&dir, 1).join(".aegis-converting").exists());
        assert!(!converted(&dir, 2).exists());
        drop(c);
        assert_eq!(tree(&dir), before, "{stop:?}");
        cleanup(&dir);
    }
}

#[test]
fn a_foreign_staging_folder_is_left_alone() {
    let dir = scratch("foreign-staging");
    let m = methodology();
    old_folder(&dir, &m, m.version());
    let foreign = staging(&dir, 1);
    fs::create_dir_all(&foreign).expect("staging");
    fs::write(foreign.join("notes.txt"), b"mine").expect("notes");
    let before = tree(&dir);
    let e = refused(convert_legacy(&dir, m, &by()));
    assert!(matches!(e, ConvertError::StagingInUse { .. }), "{e}");
    assert_eq!(fs::read(foreign.join("notes.txt")).expect("notes"), b"mine");
    assert!(!converted(&dir, 1).exists());
    assert_eq!(tree(&dir), before);
    cleanup(&dir);
}

#[test]
fn a_failed_read_removes_the_staging_folder() {
    let dir = scratch("rollback");
    let m = methodology();
    old_folder(&dir, &m, m.version());
    let snapshot = fs::read_dir(dir.join("snapshots"))
        .expect("snapshots")
        .next()
        .expect("one snapshot")
        .expect("entry")
        .path();
    fs::write(&snapshot, b"other bytes").expect("overwrite");
    let before = tree(&dir);
    let e = refused(convert_legacy(&dir, m, &by()));
    assert!(matches!(e, ConvertError::Read(_)), "{e}");
    assert_eq!(tree(&dir), before);
    nothing_left(&dir);
    cleanup(&dir);
}

#[test]
fn a_second_open_reuses_the_earlier_copy() {
    let dir = scratch("repeat");
    let m = methodology();
    let expected = old_folder(&dir, &m, m.version());
    drop(convert_legacy(&dir, Arc::clone(&m), &by()).expect("converts"));
    let dest = converted(&dir, 1);
    let written = files_of(&dest);
    let c = convert_legacy(&dir, m, &by()).expect("reopens");
    assert!(c.reopened);
    assert!(c.project == expected);
    assert_eq!(file_name(&c.destination), file_name(&dest));
    drop(c);
    assert_eq!(files_of(&dest), written);
    assert!(!converted(&dir, 2).exists());
    cleanup(&dir);
}

#[test]
fn a_changed_copy_is_reopened_with_its_changes() {
    let dir = scratch("changed-dest");
    let m = methodology();
    let expected = old_folder(&dir, &m, m.version());
    drop(convert_legacy(&dir, Arc::clone(&m), &by()).expect("converts"));
    let dest = converted(&dir, 1);
    let (mut folder, project) = WorkspaceFolder::open(&dest, Arc::clone(&m)).expect("opens");
    let (changed, _) = renamed(&project, "Changed ECU");
    assert!(changed != expected);
    folder.save(&changed).expect("save");
    drop(folder);
    let written = files_of(&dest);
    let c = convert_legacy(&dir, m, &by()).expect("reopens");
    assert!(c.reopened);
    assert!(c.project == changed);
    drop(c);
    assert_eq!(files_of(&dest), written);
    cleanup(&dir);
}

#[test]
fn a_foreign_folder_with_the_name_is_skipped() {
    let dir = scratch("foreign-dest");
    let m = methodology();
    old_folder(&dir, &m, m.version());
    let foreign = converted(&dir, 1);
    fs::create_dir_all(&foreign).expect("foreign");
    fs::write(foreign.join("notes.txt"), b"mine").expect("notes");
    let foreign_before = tree(&foreign);
    let c = convert_legacy(&dir, m, &by()).expect("converts");
    assert_eq!(file_name(&c.destination), file_name(&converted(&dir, 2)));
    assert!(c.earlier.is_none());
    assert!(!c.reopened);
    drop(c);
    assert_eq!(tree(&foreign), foreign_before);
    cleanup(&dir);
}

#[test]
fn a_changed_old_folder_is_converted_again() {
    let dir = scratch("changed-source");
    let m = methodology();
    let expected = old_folder(&dir, &m, m.version());
    drop(convert_legacy(&dir, Arc::clone(&m), &by()).expect("converts"));
    let first = converted(&dir, 1);
    let first_files = tree(&first);
    let changed = append_rename(&dir, &m, &expected);
    let c = convert_legacy(&dir, m, &by()).expect("converts again");
    assert!(!c.reopened);
    assert!(c.project == changed);
    assert_eq!(file_name(&c.destination), file_name(&converted(&dir, 2)));
    let earlier = c.earlier.as_deref().expect("earlier");
    assert_eq!(file_name(earlier), file_name(&first));
    drop(c);
    assert_eq!(tree(&first), first_files);
    cleanup(&dir);
}

#[test]
fn another_methodology_version_is_refused() {
    let dir = scratch("version");
    let m = methodology();
    old_folder(&dir, &m, "0.0-test");
    let e = refused(convert_legacy(&dir, m, &by()));
    assert!(matches!(e, ConvertError::OtherMethodology { .. }), "{e}");
    let message = e.to_string();
    assert!(message.contains("0.0-test"), "{message}");
    assert!(!dir.join("aegis.json").exists());
    nothing_left(&dir);
    cleanup(&dir);
}

#[test]
fn a_long_methodology_key_is_cut_in_the_message() {
    let dir = scratch("longkey");
    let m = methodology();
    let key = "k".repeat(10_000);
    old_folder_keyed(&dir, &m, &key, m.version());
    let message = refused(convert_legacy(&dir, m, &by())).to_string();
    assert!(message.len() < 300, "{} bytes", message.len());
    assert!(message.contains('…'), "{message}");
    assert!(!dir.join("aegis.json").exists());
    nothing_left(&dir);
    cleanup(&dir);
}

#[test]
fn an_empty_folder_is_not_legacy() {
    let dir = scratch("empty");
    fs::create_dir_all(&dir).expect("dir");
    fs::write(dir.join("notes.txt"), b"notes").expect("write");
    assert!(!is_legacy(&dir));
    cleanup(&dir);
}
