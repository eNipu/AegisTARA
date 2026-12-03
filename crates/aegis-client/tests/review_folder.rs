use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use aegis_client::folder::{FolderError, WorkspaceFolder};
use aegis_client::review::{ReviewAction, ReviewChange};
use aegis_client::review_folder::FolderReviews;
use aegis_model::{AssetId, ElementRef, Methodology, Op, Project, Provenance, ReviewTarget};
use serde_json::{Value, json};
use uuid::Uuid;

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        Self(std::env::temp_dir().join(format!("aegis-review-{}", Uuid::now_v7())))
    }

    fn side(&self) -> PathBuf {
        self.0.join("reviews/notes.json")
    }

    fn write(&self, bytes: &[u8]) {
        fs::create_dir_all(self.0.join("reviews")).expect("create reviews directory");
        fs::write(self.side(), bytes).expect("write fixture");
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn project() -> (Arc<Methodology>, Project) {
    let m = Arc::new(Methodology::iso21434_r155().expect("builtin"));
    (Arc::clone(&m), Project::new(m))
}

fn start(target: ElementRef, text: &str) -> ReviewAction {
    ReviewAction::Start {
        target: ReviewTarget::Element(target),
        text: text.into(),
    }
}

fn append(
    folder: &WorkspaceFolder,
    project: &Project,
    reviews: &mut FolderReviews,
    action: ReviewAction,
) {
    folder
        .append_review(project, reviews, action, "reviewer", 123, 7)
        .expect("append");
}

#[test]
fn round_trip_and_compare_two_targets_across_project_saves() {
    let dir = Scratch::new();
    let (m, mut project) = project();
    let a = AssetId::new_v7();
    let b = AssetId::new_v7();
    for (id, name) in [(a, "First"), (b, "Second")] {
        project
            .apply(Op::AddAsset {
                id,
                name: name.into(),
                properties: m.all_properties(),
                provenance: Provenance::human("author", 1),
            })
            .expect("add asset");
    }
    let folder = WorkspaceFolder::create(&dir.0, &project).expect("create");
    let project_bytes = || fs::read(dir.0.join("systems/main/assets.json")).expect("asset file");
    let before = project_bytes();
    let mut reviews = folder.load_reviews().expect("empty");
    append(
        &folder,
        &project,
        &mut reviews,
        start(ElementRef::Asset(a), "First\r\nline"),
    );
    append(
        &folder,
        &project,
        &mut reviews,
        start(ElementRef::Asset(b), "Second"),
    );
    assert_eq!(project_bytes(), before);
    let threads = reviews.threads();
    let thread_id = threads[0].notes[0].entry_id.clone();
    let other_id = threads[1].notes[0].entry_id.clone();
    append(
        &folder,
        &project,
        &mut reviews,
        ReviewAction::Reply {
            thread_id: thread_id.clone(),
            text: "Reply".into(),
        },
    );
    append(
        &folder,
        &project,
        &mut reviews,
        ReviewAction::Resolve {
            thread_id: thread_id.clone(),
        },
    );
    assert!(!reviews.threads()[0].open);
    append(
        &folder,
        &project,
        &mut reviews,
        ReviewAction::Reopen {
            thread_id: thread_id.clone(),
        },
    );
    assert_eq!(project_bytes(), before);
    let notes_bytes = fs::read(dir.side()).expect("notes");
    drop(folder);

    let (mut folder, mut project) = WorkspaceFolder::open(&dir.0, Arc::clone(&m)).expect("reopen");
    let reopened = folder.load_reviews().expect("load");
    assert_eq!(reopened, reviews);
    let threads = reopened.threads();
    assert!(threads[0].open);
    let note = &threads[0].notes[0];
    assert_eq!(
        (
            note.text.as_str(),
            note.author.as_str(),
            note.created_ms,
            note.op_seq
        ),
        ("First\nline", "reviewer", 123, 7)
    );
    assert_eq!(threads[0].notes[1].thread_id, thread_id);
    assert_eq!(
        reopened.changes(&project).expect("changes")[&thread_id],
        ReviewChange::Unchanged
    );

    for (name, expected) in [
        ("Renamed", ReviewChange::Changed),
        ("First", ReviewChange::Unchanged),
    ] {
        project
            .apply(Op::RenameAsset {
                id: a,
                name: name.into(),
                provenance: Provenance::human("different author", 999),
            })
            .expect("rename asset");
        folder.save(&project).expect("ordinary save");
        assert_eq!(fs::read(dir.side()).expect("notes"), notes_bytes);
        drop(folder);
        (folder, project) =
            WorkspaceFolder::open(&dir.0, Arc::clone(&m)).expect("reopen saved project");
        let changes = folder
            .load_reviews()
            .expect("notes")
            .changes(&project)
            .expect("changes");
        assert_eq!(changes[&thread_id], expected);
        assert_eq!(changes[&other_id], ReviewChange::Unchanged);
    }
    project
        .apply(Op::RemoveAsset { id: a })
        .expect("delete asset");
    folder.save(&project).expect("save deletion");
    let changes = folder
        .load_reviews()
        .expect("notes")
        .changes(&project)
        .expect("changes");
    assert_eq!(changes[&thread_id], ReviewChange::Changed);
    assert_eq!(changes[&other_id], ReviewChange::Unchanged);

    let copy = Scratch::new();
    let copy_folder = WorkspaceFolder::create(&copy.0, &project).expect("create copy");
    copy_folder.save_reviews(&reviews).expect("copy reviews");
    assert_eq!(copy_folder.load_reviews().expect("copied notes"), reviews);
}

#[test]
fn only_the_optional_fixed_path_is_read() {
    let dir = Scratch::new();
    let (_, project) = project();
    let folder = WorkspaceFolder::create(&dir.0, &project).expect("create");
    let reviews = folder.load_reviews().expect("empty");
    assert!(reviews.threads().is_empty());
    folder.save_reviews(&reviews).expect("save empty");
    assert!(!dir.0.join("reviews").exists());
    let nested = dir.0.join("reviews/a/b/c/d/e/f/g");
    fs::create_dir_all(&nested).expect("nested");
    fs::write(nested.join("notes.json"), "invalid").expect("decoy");
    fs::write(dir.0.join("reviews/other.json"), "invalid").expect("decoy");
    assert!(
        folder
            .load_reviews()
            .expect("ignore decoys")
            .threads()
            .is_empty()
    );
}

fn entry(ordinal: u64, text: &str) -> Value {
    let id = Uuid::now_v7().to_string();
    json!({
        "ordinal": ordinal, "entry_id": id, "thread_id": id, "kind": "note",
        "target": "project", "op_seq": 0, "author": "reviewer", "created_ms": 0,
        "text": text, "target_digest": "0".repeat(64)
    })
}

fn envelope(entries: Vec<Value>) -> Value {
    json!({"format": "aegis-review-notes", "version": 1, "entries": entries})
}

#[test]
fn refuses_malformed_records_without_replacing_them() {
    let dir = Scratch::new();
    let (_, project) = project();
    let folder = WorkspaceFolder::create(&dir.0, &project).expect("create");
    let mut reviews = FolderReviews::default();
    let mut invalid = vec![b"{".to_vec()];
    let mut wrong_version = envelope(vec![]);
    wrong_version["version"] = json!(2);
    invalid.push(serde_json::to_vec(&wrong_version).expect("encode"));
    for (field, value) in [
        ("unexpected", json!(1)),
        ("ordinal", json!(2)),
        ("entry_id", json!(Uuid::nil().to_string())),
        ("thread_id", json!(Uuid::now_v7().to_string())),
        ("target", json!(" project")),
        ("target", json!("a".repeat(129))),
        ("target_digest", json!("A".repeat(64))),
        ("text", json!("bad\rtext")),
        ("author", json!("a".repeat(513))),
    ] {
        let mut row = entry(1, "valid");
        row[field] = value;
        invalid.push(serde_json::to_vec(&envelope(vec![row])).expect("encode"));
    }
    let root = entry(1, "root");
    let mut reply = entry(2, "reply");
    reply["thread_id"] = root["entry_id"].clone();
    reply["target"] = json!("item_scope");
    invalid.push(serde_json::to_vec(&envelope(vec![root.clone(), reply.clone()])).expect("encode"));
    reply["target"] = root["target"].clone();
    reply["entry_id"] = root["entry_id"].clone();
    invalid.push(serde_json::to_vec(&envelope(vec![root.clone(), reply])).expect("encode"));
    let mut status = entry(2, "unexpected text");
    status["thread_id"] = root["entry_id"].clone();
    status["kind"] = json!("resolve");
    status
        .as_object_mut()
        .expect("status fields")
        .remove("target_digest");
    invalid.push(serde_json::to_vec(&envelope(vec![root, status])).expect("encode"));

    for bytes in invalid {
        dir.write(&bytes);
        assert!(matches!(
            folder.load_reviews(),
            Err(FolderError::Reviews(_))
        ));
        assert!(folder.save_reviews(&reviews).is_err());
        assert!(
            folder
                .append_review(
                    &project,
                    &mut reviews,
                    start(ElementRef::Project, "New"),
                    "reviewer",
                    0,
                    0
                )
                .is_err()
        );
        assert!(reviews.threads().is_empty());
        assert_eq!(fs::read(dir.side()).expect("preserved"), bytes);
    }
}

#[test]
fn enforces_encoded_and_decoded_limits() {
    let dir = Scratch::new();
    let (_, project) = project();
    let folder = WorkspaceFolder::create(&dir.0, &project).expect("create");
    let mut oversized = serde_json::to_vec(&envelope(vec![])).expect("encode");
    oversized.resize(4 * 1024 * 1024 + 1, b' ');
    dir.write(&oversized);
    assert!(matches!(
        folder.load_reviews(),
        Err(FolderError::TooLarge { max: 4_194_304, .. })
    ));
    assert_eq!(fs::read(dir.side()).expect("preserved"), oversized);

    let long = "é".repeat(4_001);
    let total = "é".repeat(4_000);
    for (rows, message) in [
        (vec![entry(1, &long)], "invalid note text"),
        (
            (1..=132).map(|i| entry(i, &total)).collect(),
            "too much note text",
        ),
        (
            (1..=5_001).map(|i| entry(i, "x")).collect(),
            "too many entries",
        ),
    ] {
        let bytes = serde_json::to_vec(&envelope(rows)).expect("encode");
        assert!(bytes.len() < 4 * 1024 * 1024);
        dir.write(&bytes);
        assert!(
            matches!(folder.load_reviews(), Err(FolderError::Reviews(problem)) if problem == message)
        );
    }
}

#[test]
fn append_checks_the_encoded_size_before_replacing_the_file() {
    let dir = Scratch::new();
    let (_, project) = project();
    let folder = WorkspaceFolder::create(&dir.0, &project).expect("create");
    let cap = 4 * 1024 * 1024;
    let author = "\u{0001}".repeat(512);
    let mut row = entry(1, "x");
    row["author"] = json!(author);
    let row_size = serde_json::to_vec(&row).expect("encode row").len();
    // Escaping expands each author's 512 bytes to 3,072 encoded bytes.
    // Leave room for ordinal growth, then fill the remaining space using
    // note text so one permitted append crosses only the encoded cap.
    let count = (cap - 100) / (row_size + 4);
    let mut rows: Vec<_> = (1..=count)
        .map(|i| {
            let mut row = entry(i as u64, "x");
            row["author"] = json!(author);
            row
        })
        .collect();
    let used = serde_json::to_vec(&envelope(rows.clone()))
        .expect("encode")
        .len();
    for (row, chunk) in rows.iter_mut().zip(vec![b'x'; cap - used].chunks(1_000)) {
        row["text"] = json!(format!("x{}", std::str::from_utf8(chunk).expect("ASCII")));
    }
    let bytes = serde_json::to_vec(&envelope(rows)).expect("encode notes");
    assert_eq!(bytes.len(), cap);
    dir.write(&bytes);
    let mut reviews = folder.load_reviews().expect("at the limit");
    let prior = reviews.clone();
    assert!(matches!(
        folder.append_review(
            &project,
            &mut reviews,
            start(ElementRef::Project, "New"),
            "reviewer",
            0,
            0
        ),
        Err(FolderError::TooLarge { max: 4_194_304, .. })
    ));
    assert_eq!(reviews, prior);
    assert_eq!(fs::read(dir.side()).expect("retained old bytes"), bytes);
}

#[cfg(unix)]
#[test]
fn rejects_symlinked_components_and_nonregular_leaf() {
    use std::os::unix::fs::symlink;

    let dir = Scratch::new();
    let outside = Scratch::new();
    let (_, project) = project();
    let folder = WorkspaceFolder::create(&dir.0, &project).expect("create");
    let reviews = FolderReviews::default();
    outside.write(b"preserve me");
    let subdir = dir.0.join("reviews");
    symlink(outside.0.join("reviews"), &subdir).expect("link directory");
    assert!(
        matches!(folder.load_reviews(), Err(FolderError::Symlink { path }) if path == "reviews")
    );
    assert!(folder.save_reviews(&reviews).is_err());
    fs::remove_file(&subdir).expect("remove link");
    fs::create_dir(&subdir).expect("directory");
    symlink(outside.side(), dir.side()).expect("link leaf");
    assert!(
        matches!(folder.load_reviews(), Err(FolderError::Symlink { path }) if path == "reviews/notes.json")
    );
    assert!(folder.save_reviews(&reviews).is_err());
    assert_eq!(fs::read(outside.side()).expect("outside"), b"preserve me");
    fs::remove_file(dir.side()).expect("remove leaf link");
    fs::create_dir(dir.side()).expect("nonregular leaf");
    assert!(matches!(
        folder.load_reviews(),
        Err(FolderError::Reviews("unexpected file type"))
    ));
    assert!(folder.save_reviews(&reviews).is_err());
}

#[test]
fn failed_append_retains_the_existing_record() {
    use std::io::ErrorKind;

    let dir = Scratch::new();
    let (_, project) = project();
    let folder = WorkspaceFolder::create(&dir.0, &project).expect("create");
    let mut reviews = folder.load_reviews().expect("empty");
    let stale = reviews.clone();
    let action = start(ElementRef::Project, "New");
    append(&folder, &project, &mut reviews, action.clone());
    let saved = reviews.clone();
    let bytes = fs::read(dir.side()).expect("notes");
    assert!(matches!(
        folder.save_reviews(&stale),
        Err(FolderError::Reviews("the review record changed on disk"))
    ));
    // Occupy the private writer's temporary names. This exercises the write
    // failure even as root. The test binary uses far fewer than 512 names.
    for seq in 1..=512 {
        let temp = dir
            .0
            .join("reviews")
            .join(format!(".notes.json.{}.{seq}.tmp", std::process::id()));
        fs::write(temp, b"occupied").expect("occupy temporary name");
    }
    assert!(matches!(
        folder.append_review(&project, &mut reviews, action, "reviewer", 0, 0),
        Err(FolderError::Io { source, .. }) if source.kind() == ErrorKind::AlreadyExists
    ));
    assert_eq!(reviews, saved);
    assert_eq!(fs::read(dir.side()).expect("preserved"), bytes);
}
