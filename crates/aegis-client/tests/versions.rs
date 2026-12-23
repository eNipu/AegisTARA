//! The version store over `.aegis-history` (job 203).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use aegis_client::folder::WorkspaceFolder;
use aegis_client::sample::sample_ops;
use aegis_client::versions::{
    HISTORY_DIR, MAX_NAME_CHARS, VersionError, VersionIdentity, VersionStore,
};
use aegis_model::{MAX_WORKSPACE_FILE_BYTES, Methodology, Project};
use gix::objs::tree::EntryKind;

type TestResult = Result<(), Box<dyn std::error::Error>>;

/// A fresh, empty temp folder for one test.
fn temp(test: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("aegis-versions-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp folder");
    dir
}

fn methodology() -> Arc<Methodology> {
    Arc::new(Methodology::iso21434_r155().expect("built-in methodology"))
}

fn sample(m: &Arc<Methodology>) -> Result<Project, Box<dyn std::error::Error>> {
    let mut project = Project::new(Arc::clone(m));
    for op in sample_ops(m, "t", 1).expect("sample ops") {
        project.apply(op)?;
    }
    Ok(project)
}

fn sorted(mut files: Vec<(String, Vec<u8>)>) -> Vec<(String, Vec<u8>)> {
    files.sort_by(|a, b| a.0.cmp(&b.0));
    files
}

/// Commits `entries` (path, kind, bytes) directly with gix, on top of HEAD.
fn raw_commit(dir: &Path, entries: &[(&str, EntryKind, Vec<u8>)], message: &str) -> String {
    let repo = gix::open_opts(dir.join(HISTORY_DIR), gix::open::Options::isolated())
        .expect("open history");
    let mut ed = repo
        .edit_tree(gix::ObjectId::empty_tree(repo.object_hash()))
        .expect("editor");
    for (path, kind, bytes) in entries {
        let blob = repo.write_blob(bytes).expect("blob").detach();
        ed.upsert(*path, *kind, blob).expect("upsert");
    }
    let tree = ed.write().expect("tree").detach();
    let parents: Vec<gix::ObjectId> = if repo.head().expect("head").is_unborn() {
        vec![]
    } else {
        vec![repo.head_id().expect("head id").detach()]
    };
    let sig = gix::actor::SignatureRef {
        name: "tester".into(),
        email: "".into(),
        time: "1000 +0000",
    };
    repo.commit_as(sig, sig, "HEAD", message, tree, parents)
        .expect("commit")
        .to_string()
}

#[test]
fn a_version_reads_back_as_the_saved_project() -> TestResult {
    let dir = temp("readback");
    let m = methodology();
    let project = sample(&m)?;
    let store = VersionStore::open(&dir)?;
    let files = project.to_workspace_files()?;
    let saved = store
        .save(
            &files,
            " First draft ",
            "Ana <a@b>",
            1_234_567,
            &VersionIdentity::of(&m),
        )?
        .expect("a new version");
    let list = store.list()?;
    assert_eq!(list.len(), 1);
    assert_eq!(list[0], saved);
    assert_eq!(list[0].name, "First draft");
    assert_eq!(list[0].author, "Ana  a@b");
    assert_eq!(list[0].saved_ms, 1_234_000);
    assert_eq!(list[0].identity, Some(VersionIdentity::of(&m)));
    assert_eq!(list[0].id.len(), 40);
    let back = sorted(store.files(&saved.id)?);
    let expected = sorted(files.into_iter().map(|f| (f.path, f.bytes)).collect());
    assert_eq!(back, expected);
    assert!(back.iter().any(|(p, _)| p.matches('/').count() == 2));
    assert_eq!(store.project(&saved.id, Arc::clone(&m))?, project);
    std::fs::remove_dir_all(&dir)?;
    Ok(())
}

#[test]
fn the_same_files_make_no_new_version() -> TestResult {
    let dir = temp("same");
    let m = methodology();
    let ops = sample_ops(&m, "t", 1).expect("sample ops");
    let (last, first) = ops.split_last().expect("sample ops");
    let mut project = Project::new(Arc::clone(&m));
    for op in first {
        project.apply(op.clone())?;
    }
    let id = VersionIdentity::of(&m);
    let store = VersionStore::open(&dir)?;
    let files = project.to_workspace_files()?;
    assert!(store.save(&files, "one", "a", 1000, &id)?.is_some());
    assert!(store.save(&files, "again", "a", 2000, &id)?.is_none());
    assert_eq!(store.list()?.len(), 1);
    project.apply(last.clone())?;
    let files = project.to_workspace_files()?;
    assert!(store.save(&files, "two", "a", 3000, &id)?.is_some());
    let names: Vec<String> = store.list()?.into_iter().map(|v| v.name).collect();
    assert_eq!(names, ["two", "one"]);
    std::fs::remove_dir_all(&dir)?;
    Ok(())
}

#[test]
fn baselines_label_a_version_once() -> TestResult {
    let dir = temp("baselines");
    let m = methodology();
    let id = VersionIdentity::of(&m);
    let store = VersionStore::open(&dir)?;
    let ops = sample_ops(&m, "t", 1).expect("sample ops");
    let (last, first) = ops.split_last().expect("sample ops");
    let mut project = Project::new(Arc::clone(&m));
    for op in first {
        project.apply(op.clone())?;
    }
    let one = store
        .save(&project.to_workspace_files()?, "one", "a", 1000, &id)?
        .expect("one");
    project.apply(last.clone())?;
    let two = store
        .save(&project.to_workspace_files()?, "two", "a", 2000, &id)?
        .expect("two");
    store.mark_baseline(&one.id, " Release 1 ", "a", 5000)?;
    let list = store.list()?;
    assert_eq!(list[1].id, one.id);
    assert_eq!(list[1].baselines, ["Release 1"]);
    assert!(list[0].baselines.is_empty());
    assert!(matches!(
        store.mark_baseline(&two.id, "Release 1", "a", 6000),
        Err(VersionError::BaselineExists { .. })
    ));
    store.mark_baseline(&one.id, "Audit", "a", 7000)?;
    assert_eq!(store.list()?[1].baselines, ["Audit", "Release 1"]);
    let unknown = "0123456789abcdef0123456789abcdef01234567";
    for bad in [unknown, "zz"] {
        assert!(matches!(
            store.mark_baseline(bad, "x", "a", 8000),
            Err(VersionError::UnknownVersion { .. })
        ));
    }
    for name in [
        String::new(),
        "a\nb".to_owned(),
        "x".repeat(MAX_NAME_CHARS + 1),
    ] {
        assert!(matches!(
            store.mark_baseline(&two.id, &name, "a", 9000),
            Err(VersionError::BadName)
        ));
    }
    std::fs::remove_dir_all(&dir)?;
    Ok(())
}

#[test]
fn other_or_missing_methodology_is_refused() -> TestResult {
    let dir = temp("identity");
    let m = methodology();
    let project = sample(&m)?;
    let files = project.to_workspace_files()?;
    let store = VersionStore::open(&dir)?;
    let mut other = VersionIdentity::of(&m);
    other.methodology_digest = "sha256:00".to_owned();
    let saved = store
        .save(&files, "other", "a", 1000, &other)?
        .expect("saved");
    assert_eq!(store.list()?[0].identity, Some(other));
    assert!(matches!(
        store.project(&saved.id, Arc::clone(&m)),
        Err(VersionError::OtherMethodology { .. })
    ));
    let entries: Vec<_> = files
        .iter()
        .map(|f| (f.path.as_str(), EntryKind::Blob, f.bytes.clone()))
        .chain([("extra.txt", EntryKind::Blob, b"x".to_vec())])
        .collect();
    let plain = raw_commit(&dir, &entries, "plain");
    let list = store.list()?;
    assert_eq!(list[0].id, plain);
    assert_eq!(list[0].name, "plain");
    assert_eq!(list[0].identity, None);
    assert!(matches!(
        store.project(&plain, m),
        Err(VersionError::NoIdentity { .. })
    ));
    std::fs::remove_dir_all(&dir)?;
    Ok(())
}

#[test]
fn a_version_without_identity_is_listed_but_refused_as_a_project() -> TestResult {
    let dir = temp("no-identity");
    let m = methodology();
    let project = sample(&m)?;
    let store = VersionStore::open(&dir)?;
    let files = project.to_workspace_files()?;
    let saved = store
        .save_with_identity(&files, "No identity", "a", 1000, None)?
        .expect("a new version");
    assert_eq!(saved.identity, None);
    let list = store.list()?;
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].name, "No identity");
    assert_eq!(list[0].identity, None);
    assert!(matches!(
        store.project(&saved.id, Arc::clone(&m)),
        Err(VersionError::NoIdentity { .. })
    ));
    std::fs::remove_dir_all(&dir)?;
    Ok(())
}

#[test]
fn history_limits_hold() -> TestResult {
    let dir = temp("limits");
    let store = VersionStore::open(&dir)?;
    let big = usize::try_from(MAX_WORKSPACE_FILE_BYTES)? + 1;
    let id = raw_commit(
        &dir,
        &[("aegis.json", EntryKind::Blob, vec![b' '; big])],
        "big",
    );
    assert!(matches!(
        store.files(&id),
        Err(VersionError::TooLarge { .. })
    ));
    let id = raw_commit(
        &dir,
        &[("link.json", EntryKind::Link, b"/etc".to_vec())],
        "link",
    );
    match store.files(&id) {
        Err(VersionError::NotProjectFile { path, .. }) => assert_eq!(path, "link.json"),
        other => panic!("expected NotProjectFile, got {other:?}"),
    }
    let id = raw_commit(
        &dir,
        &[("a/b/c/d/e/f/g/h/x.json", EntryKind::Blob, b"{}".to_vec())],
        "deep",
    );
    assert!(matches!(
        store.files(&id),
        Err(VersionError::TooLarge { .. })
    ));
    let id = raw_commit(
        &dir,
        &[("a/b/c/d/e/f/x.json", EntryKind::Blob, b"{}".to_vec())],
        "six deep",
    );
    assert_eq!(store.files(&id)?.len(), 1);
    // One empty subtree reused 100 times per level, 4 levels: 10^8 folders
    // to visit and no file. The entry cap must stop it (no hang).
    let repo = gix::open_opts(dir.join(HISTORY_DIR), gix::open::Options::isolated())?;
    let mut tree = gix::ObjectId::empty_tree(repo.object_hash());
    for _ in 0..4 {
        let entries = (0..100)
            .map(|i| gix::objs::tree::Entry {
                mode: EntryKind::Tree.into(),
                filename: format!("d{i:03}").into(),
                oid: tree,
            })
            .collect();
        tree = repo.write_object(gix::objs::Tree { entries })?.detach();
    }
    let sig = gix::actor::SignatureRef {
        name: "tester".into(),
        email: "".into(),
        time: "1000 +0000",
    };
    let head = repo.head_id()?.detach();
    let id = repo
        .commit_as(sig, sig, "HEAD", "fan", tree, vec![head])?
        .to_string();
    match store.files(&id) {
        Err(VersionError::TooLarge { what, .. }) => {
            assert!(what.to_string().contains("files and folders"), "{what}")
        }
        other => panic!("expected TooLarge, got {other:?}"),
    }
    assert_eq!(store.list()?.len(), 5);
    std::fs::remove_dir_all(&dir)?;
    Ok(())
}

#[test]
fn history_survives_reopen_and_the_folder_still_opens() -> TestResult {
    let dir = temp("reopen");
    let m = methodology();
    let project = sample(&m)?;
    drop(WorkspaceFolder::create(&dir, &project)?);
    let listed = {
        let store = VersionStore::open(&dir)?;
        let files = project.to_workspace_files()?;
        store.save(&files, "saved", "a", 1000, &VersionIdentity::of(&m))?;
        store.list()?
    };
    let store = VersionStore::open(&dir)?;
    assert_eq!(store.list()?, listed);
    assert_eq!(listed.len(), 1);
    let (_folder, back) = WorkspaceFolder::open(&dir, Arc::clone(&m))?;
    assert_eq!(back, project);
    drop(_folder);
    std::fs::remove_dir_all(&dir)?;
    Ok(())
}

#[cfg(unix)]
#[test]
fn a_linked_history_is_refused() -> TestResult {
    let dir = temp("linked");
    let elsewhere = dir.join("elsewhere");
    std::fs::create_dir_all(&elsewhere)?;
    std::os::unix::fs::symlink(&elsewhere, dir.join(HISTORY_DIR))?;
    assert!(matches!(
        VersionStore::open(&dir),
        Err(VersionError::Symlink { .. })
    ));
    std::fs::remove_dir_all(&dir)?;
    Ok(())
}
