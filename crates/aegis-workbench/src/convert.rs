//! Converting an old standalone project folder (job 107: `manifest.json`,
//! `ops.jsonl`, `ops.meta`, `snapshots/`, `figures/`) into a new workspace
//! folder beside it, `<old name> (converted)` (job 227, slice 227a).
//!
//! The old folder is never written: the old store's crash recovery trims
//! log tails, deletes unreferenced files and creates `.aegis.lock`, so it
//! runs only on a copy. The steps:
//!
//! 1. Take a shared lock on the old `.aegis.lock` if there is one (an app
//!    that has the folder open holds it exclusively) and read the manifest.
//! 2. Look at `(converted)`, `(converted 2)` … `(converted 99)`: one whose
//!    `.aegis-legacy/manifest.json` equals the old manifest is an earlier
//!    copy of this unchanged folder and is opened instead. Otherwise the
//!    first free name is the destination. Existing folders are never written.
//! 3. Create the hidden staging folder `.<destination>.aegis-converting`
//!    beside it, marked by an empty `.aegis-converting` file.
//! 4. Copy the old store's own files into `staging/.aegis-legacy/`, with
//!    file count and sizes checked before the first byte and again while
//!    copying; symbolic links are refused.
//! 5. Read the copy through the server's reader (its recovery changes only
//!    the copy), write the workspace files into staging, and rename staging
//!    to the destination in one step. The copy stays as the archive.
//! 6. While the copy's store is open, write each readable old baseline as a
//!    version in staging's history (oldest first), then the current project.
//! 7. Count what was kept only in the archive (the last committed sequence
//!    number, figures, review entries, access entries) and what stayed in
//!    the old folder (other top-level entries, folders skipped inside
//!    `snapshots/` and `figures/`); [`Conversion::archived`] records it.
//!
//! Any refusal removes the staging folder. A crash leaves either a marked
//! staging folder (removed on the next try) or a finished copy whose marker
//! is removed when it is opened again.
//!
//! O(copied bytes + snapshot + ops + one baseline snapshot at a time).

use std::ffi::{OsStr, OsString};
use std::fmt;
use std::fs::{self, File, TryLockError};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use aegis_client::folder::{WorkspaceFolder, is_workspace};
use aegis_client::phrase::{Explain, Phrase};
use aegis_client::versions::{MAX_NAME_CHARS, VersionIdentity, VersionStore};
use aegis_model::{Methodology, MethodologyPin, Project};
use aegis_server::actor::Loaded;
use aegis_server::store::{BaselineMeta, ProjectMeta};
use aegis_server::{FolderStore, ProjectId, ProjectStore};

const SHOWN_CHARS: usize = 64;
const MAX_MANIFEST_BYTES: u64 = 64 * 1024 * 1024;
const MANIFEST: &str = "manifest.json";
const ROOT_FILES: [&str; 3] = [MANIFEST, "ops.jsonl", "ops.meta"];
const FOLDERS: [&str; 2] = ["snapshots", "figures"];
const OLD_LOCK: &str = ".aegis.lock";
const ARCHIVE: &str = ".aegis-legacy";
const MARKER: &str = ".aegis-converting";
const MAX_COPIES: u32 = 99;

/// Caps on what is copied from an old folder.
#[derive(Clone, Debug)]
pub struct ConvertLimits {
    /// Most entries looked at.
    pub files: usize,
    /// Most bytes in one file.
    pub file_bytes: u64,
    /// Most bytes in all files.
    pub total_bytes: u64,
}

impl Default for ConvertLimits {
    fn default() -> Self {
        Self {
            files: 20_000,
            file_bytes: 2 * 1024 * 1024 * 1024,
            total_bytes: 8 * 1024 * 1024 * 1024,
        }
    }
}

/// Test hook: where [`convert_with`] stops as if the app crashed there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConvertStop {
    /// The old files are copied into staging.
    AfterArchive,
    /// The workspace files are written into staging.
    BeforeRename,
    /// Staging is renamed; its marker is still there.
    AfterRename,
}

/// Who a conversion records as the author of its versions.
pub struct ConvertBy<'a> {
    pub actor: &'a str,
    pub now_ms: u64,
    pub version_name: &'a str,
}

/// What a conversion kept only in the archive (the new folder's
/// `.aegis-legacy/`) and what stayed in the old folder, counted while
/// converting; [`Conversion::archived`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Archived {
    /// The last committed sequence number of the old store.
    pub changes: u64,
    /// Figures listed in the archived store.
    pub figures: usize,
    /// Review entries in the archived store.
    pub reviews: usize,
    /// Access entries in the archived store.
    pub memberships: usize,
    /// Entries of the old folder that are not project files: other top-level
    /// entries, plus folders skipped inside `snapshots/` and `figures/`.
    pub left_behind: usize,
}

/// A converted (or earlier converted) old folder, opened.
pub struct Conversion {
    /// The new folder, locked.
    pub folder: WorkspaceFolder,
    /// Its project.
    pub project: Project,
    /// Where the new folder is.
    pub destination: PathBuf,
    /// An earlier copy of this unchanged old folder was opened; nothing was
    /// written.
    pub reopened: bool,
    /// When a new copy was made: an earlier copy of another state of a
    /// folder with this name.
    pub earlier: Option<PathBuf>,
    /// Old baselines that now mark a version. `0` when reopened.
    pub baselines_kept: usize,
    /// Shown names of baselines left only in the archive. Empty when reopened.
    pub not_imported: Vec<String>,
    /// What was kept only in the archive and what stayed in the old folder.
    /// All zero when reopened.
    pub archived: Archived,
}

/// Why an old folder was not converted.
#[derive(Debug)]
pub enum ConvertError {
    /// The old folder cannot be read.
    Read(Phrase),
    /// It holds no project.
    NoProject,
    /// It was made with another methodology or version (key and version
    /// found in the folder, and those of this app).
    OtherMethodology { found: String, expected: String },
    /// Another app has it open.
    Locked,
    /// It holds a symbolic link at `path` (relative to the old folder).
    Symlink { path: String },
    /// It holds more than `max` entries.
    TooManyFiles { max: usize },
    /// The file at `path` is larger than `max` bytes.
    FileTooLarge { path: String, max: u64 },
    /// All files together are larger than `max` bytes.
    TooLarge { max: u64 },
    /// Every `(converted …)` name is taken.
    NoFreeName,
    /// The staging folder named `path` exists and is not one of ours.
    StagingInUse { path: String },
    /// The new folder cannot be written.
    Write(Phrase),
    /// Stopped by [`ConvertStop`].
    Stopped,
}

impl Explain for ConvertError {
    fn phrase(&self) -> Phrase {
        let failed = |id, error: &Phrase| Phrase::new(id).with_phrase("error", error.clone());
        match self {
            Self::Read(e) => failed("convert-error-read", e),
            Self::NoProject => Phrase::new("convert-error-no-project"),
            Self::OtherMethodology { found, expected } => Phrase::new("convert-error-methodology")
                .with("found", found)
                .with("expected", expected),
            Self::Locked => Phrase::new("convert-error-locked"),
            Self::Symlink { path } => Phrase::new("convert-error-symlink").with("path", path),
            Self::TooManyFiles { max } => Phrase::new("convert-error-too-many").with("max", max),
            Self::FileTooLarge { path, max } => Phrase::new("convert-error-file-too-large")
                .with("path", path)
                .with("max", max),
            Self::TooLarge { max } => Phrase::new("convert-error-too-large").with("max", max),
            Self::NoFreeName => Phrase::new("convert-error-no-name"),
            Self::StagingInUse { path } => Phrase::new("convert-error-in-way").with("path", path),
            Self::Write(e) => failed("convert-error-write", e),
            Self::Stopped => Phrase::new("convert-error-stopped"),
        }
    }
}

/// The English text, for logs.
impl fmt::Display for ConvertError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.phrase().fmt(f)
    }
}

impl std::error::Error for ConvertError {}

/// Whether `root` is an old standalone project folder: its `manifest.json`
/// is a file and it holds no workspace yet. O(1).
#[must_use]
pub fn is_legacy(root: &Path) -> bool {
    root.join("manifest.json").is_file() && !is_workspace(root)
}

/// [`convert_with`] with the default limits and no stop.
///
/// # Errors
///
/// As [`convert_with`].
pub fn convert_legacy(
    source: &Path,
    methodology: Arc<Methodology>,
    by: &ConvertBy<'_>,
) -> Result<Conversion, ConvertError> {
    convert_with(source, methodology, by, &ConvertLimits::default(), None)
}

/// Converts the old folder `source` into a new sibling folder, or opens the
/// earlier copy of it (see the module doc). `source` is never written.
///
/// # Errors
///
/// A [`ConvertError`]; nothing is left behind but for `Stopped`.
///
/// O(copied bytes + snapshot + ops + one baseline snapshot at a time).
pub fn convert_with(
    source: &Path,
    methodology: Arc<Methodology>,
    by: &ConvertBy<'_>,
    limits: &ConvertLimits,
    stop: Option<ConvertStop>,
) -> Result<Conversion, ConvertError> {
    let source = fs::canonicalize(source).map_err(read)?;
    let (name, parent) = match (source.file_name(), source.parent()) {
        (Some(n), Some(p)) => (n.to_os_string(), p.to_path_buf()),
        _ => return Err(ConvertError::Read(Phrase::Fixed("the folder has no name"))),
    };
    let lock = lock_shared(&source)?;
    let manifest = read_capped(&source.join(MANIFEST)).map_err(read)?;
    let mut destination = None;
    let mut earlier = None;
    for candidate in candidates(&parent, &name) {
        if copy_of(&candidate, &manifest) {
            return reopen(candidate, methodology);
        }
        match fs::symlink_metadata(&candidate) {
            Err(e) if e.kind() == io::ErrorKind::NotFound && destination.is_none() => {
                destination = Some(candidate);
            }
            _ if earlier.is_none() && is_file(&candidate.join(ARCHIVE).join(MANIFEST)) => {
                earlier = Some(candidate);
            }
            _ => {}
        }
    }
    let destination = destination.ok_or(ConvertError::NoFreeName)?;
    let mut staging_name = OsString::from(".");
    staging_name.push(destination.file_name().unwrap_or_default());
    staging_name.push(MARKER);
    let staging = parent.join(&staging_name);
    clear_staging(&staging, &staging_name)?;
    fs::create_dir(&staging).map_err(write)?;
    let mut cleanup = Cleanup(Some(staging.as_path()));
    let mut halt = |at| {
        if stop == Some(at) {
            cleanup.0 = None;
            return Err(ConvertError::Stopped);
        }
        Ok(())
    };
    fs::write(staging.join(MARKER), b"").map_err(write)?;
    let archive = staging.join(ARCHIVE);
    let left_behind = copy_archive(&source, &archive, limits)?;
    drop(lock);
    halt(ConvertStop::AfterArchive)?;
    let old = OldStore::open(&archive, &methodology)?;
    let mut archived = old.archived.clone();
    archived.left_behind = left_behind;
    let project = old.project.clone();
    let methodology = Arc::clone(project.methodology());
    drop(WorkspaceFolder::create(&staging, &project).map_err(write)?);
    let (baselines_kept, not_imported) = old.import_versions(&staging, &methodology, by)?;
    drop(old); // the archive's store and lock must be closed before the rename
    halt(ConvertStop::BeforeRename)?;
    fs::rename(&staging, &destination).map_err(write)?;
    // Makes the rename durable, as `aegis-client` does.
    #[cfg(unix)]
    File::open(&parent)
        .and_then(|d| d.sync_all())
        .map_err(write)?;
    halt(ConvertStop::AfterRename)?;
    fs::remove_file(destination.join(MARKER)).map_err(write)?;
    let (folder, project) = WorkspaceFolder::open(&destination, methodology).map_err(write)?;
    cleanup.0 = None;
    Ok(Conversion {
        folder,
        project,
        destination,
        reopened: false,
        earlier,
        baselines_kept,
        not_imported,
        archived,
    })
}

/// The earlier copy of the unchanged old folder `source`, if there is one;
/// nothing is written. O(candidates × manifest bytes).
#[must_use]
pub fn converted_copy(source: &Path) -> Option<PathBuf> {
    let source = fs::canonicalize(source).ok()?;
    let manifest = read_capped(&source.join(MANIFEST)).ok()?;
    let name = source.file_name()?;
    candidates(source.parent()?, name).find(|c| copy_of(c, &manifest))
}

/// Removes the staging folder when dropped, unless disarmed (`None`).
struct Cleanup<'a>(Option<&'a Path>);

impl Drop for Cleanup<'_> {
    fn drop(&mut self) {
        if let Some(staging) = self.0 {
            let _ = fs::remove_dir_all(staging);
        }
    }
}

/// `(converted)`, `(converted 2)` … `(converted 99)` beside the old folder.
fn candidates<'a>(parent: &'a Path, name: &'a OsStr) -> impl Iterator<Item = PathBuf> + 'a {
    (1..=MAX_COPIES).map(move |n| {
        let mut c = name.to_os_string();
        c.push(if n == 1 {
            " (converted)".to_owned()
        } else {
            format!(" (converted {n})")
        });
        parent.join(c)
    })
}

/// Whether `candidate` is a real folder holding an archived manifest equal
/// to `manifest`.
fn copy_of(candidate: &Path, manifest: &[u8]) -> bool {
    let archived = candidate.join(ARCHIVE).join(MANIFEST);
    fs::symlink_metadata(candidate).is_ok_and(|m| m.is_dir())
        && is_file(&archived)
        && read_capped(&archived).is_ok_and(|b| b == manifest)
}

fn reopen(copy: PathBuf, methodology: Arc<Methodology>) -> Result<Conversion, ConvertError> {
    let _ = fs::remove_file(copy.join(MARKER)); // best effort; usually absent
    let (folder, project) = WorkspaceFolder::open(&copy, methodology).map_err(write)?;
    Ok(Conversion {
        folder,
        project,
        destination: copy,
        reopened: true,
        earlier: None,
        baselines_kept: 0,
        not_imported: Vec::new(),
        archived: Archived::default(),
    })
}

/// Removes a staging folder left by an interrupted conversion; refuses
/// anything else at that name.
fn clear_staging(staging: &Path, name: &OsStr) -> Result<(), ConvertError> {
    let meta = match fs::symlink_metadata(staging) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        other => other.map_err(write)?,
    };
    let empty = fs::read_dir(staging).is_ok_and(|mut d| d.next().is_none());
    if !meta.is_dir() || !(empty || is_file(&staging.join(MARKER))) {
        return Err(ConvertError::StagingInUse {
            path: shown(&name.to_string_lossy()),
        });
    }
    fs::remove_dir_all(staging).map_err(write)
}

/// A shared lock on the old folder's lock file, if it has one; none is
/// created.
fn lock_shared(source: &Path) -> Result<Option<File>, ConvertError> {
    let path = source.join(OLD_LOCK);
    if !is_file(&path) {
        return Ok(None);
    }
    let file = File::open(&path).map_err(read)?;
    match file.try_lock_shared() {
        Ok(()) => Ok(Some(file)),
        Err(TryLockError::WouldBlock) => Err(ConvertError::Locked),
        Err(TryLockError::Error(e)) => Err(read(e)),
    }
}

/// Lists the old store's files (all checks first), then copies them into
/// `archive`. Returns how many entries of the old folder are left behind.
/// O(copied bytes).
fn copy_archive(source: &Path, to: &Path, limits: &ConvertLimits) -> Result<usize, ConvertError> {
    let (dirs, files, left_behind) = copy_set(source, limits)?;
    fs::create_dir(to).map_err(write)?;
    for dir in dirs {
        fs::create_dir(to.join(dir)).map_err(write)?;
    }
    let limit = limits.file_bytes.saturating_add(1);
    let mut total: u64 = 0;
    for rel in files {
        let mut from = File::open(source.join(&rel)).map_err(read)?.take(limit);
        let mut out = File::create_new(to.join(&rel)).map_err(write)?;
        let copied = io::copy(&mut from, &mut out).map_err(write)?;
        if copied > limits.file_bytes {
            return Err(too_large_file(&rel, limits));
        }
        total = total.saturating_add(copied);
        if total > limits.total_bytes {
            return Err(ConvertError::TooLarge {
                max: limits.total_bytes,
            });
        }
        out.sync_all().map_err(write)?;
    }
    Ok(left_behind)
}

/// The folders and files (relative) to copy, checked against `limits`, and
/// how many entries of the old folder are left behind (not project files).
/// Entries inside `snapshots/` and `figures/` that are folders are skipped
/// and counted as left behind. The top level is read only until
/// `limits.files` entries, where the count saturates; no recursion.
fn copy_set(
    source: &Path,
    limits: &ConvertLimits,
) -> Result<(Vec<&'static str>, Vec<PathBuf>, usize), ConvertError> {
    let mut files = Vec::new();
    let mut seen: usize = 0;
    let mut total: u64 = 0;
    let mut left_behind: usize = 0;
    // The top level: everything but the store's own entries stays in the old
    // folder. Only names are read, and only until the file cap.
    let mut top = 0;
    for entry in fs::read_dir(source).map_err(read)? {
        let entry = entry.map_err(read)?;
        top += 1;
        let name = entry.file_name();
        let known = ROOT_FILES.iter().any(|f| name == *f)
            || FOLDERS.iter().any(|f| name == *f)
            || name == OLD_LOCK;
        if !known {
            left_behind += 1;
        }
        if top >= limits.files {
            break;
        }
    }
    let mut take = |rel: PathBuf, meta: &fs::Metadata| -> Result<bool, ConvertError> {
        seen += 1;
        if seen > limits.files {
            return Err(ConvertError::TooManyFiles { max: limits.files });
        }
        if meta.file_type().is_symlink() {
            return Err(ConvertError::Symlink {
                path: shown(&rel.display().to_string()),
            });
        }
        if !meta.is_file() {
            return Ok(false);
        }
        if meta.len() > limits.file_bytes {
            return Err(too_large_file(&rel, limits));
        }
        total = total.saturating_add(meta.len());
        if total > limits.total_bytes {
            return Err(ConvertError::TooLarge {
                max: limits.total_bytes,
            });
        }
        files.push(rel);
        Ok(true)
    };
    for name in ROOT_FILES {
        match fs::symlink_metadata(source.join(name)) {
            Ok(meta) => {
                if !take(PathBuf::from(name), &meta)? && name == MANIFEST {
                    return Err(ConvertError::NoProject);
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound && name != MANIFEST => {}
            Err(e) => return Err(read(e)),
        }
    }
    let mut dirs = Vec::new();
    for dir in FOLDERS {
        let meta = match fs::symlink_metadata(source.join(dir)) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            other => other.map_err(read)?,
        };
        if meta.file_type().is_symlink() {
            return Err(ConvertError::Symlink { path: dir.into() });
        }
        if !meta.is_dir() {
            continue;
        }
        dirs.push(dir);
        for entry in fs::read_dir(source.join(dir)).map_err(read)? {
            let entry = entry.map_err(read)?;
            let meta = fs::symlink_metadata(entry.path()).map_err(read)?;
            if !take(Path::new(dir).join(entry.file_name()), &meta)? {
                left_behind += 1;
            }
        }
    }
    Ok((dirs, files, left_behind))
}

fn too_large_file(rel: &Path, limits: &ConvertLimits) -> ConvertError {
    ConvertError::FileTooLarge {
        path: shown(&rel.display().to_string()),
        max: limits.file_bytes,
    }
}

/// The read step: the copied old store, open through the server's reader
/// (its recovery runs on the copy only), with the project and its baselines
/// listed; each baseline snapshot is loaded on its own.
struct OldStore {
    runtime: tokio::runtime::Runtime,
    store: FolderStore,
    project_id: ProjectId,
    project: Project,
    baselines: Vec<BaselineMeta>,
    archived: Archived,
}

/// The methodology the old project was made with: `given`, or the built-in
/// pack (former versions included) its record names.
fn methodology_of(
    meta: &ProjectMeta,
    given: &Arc<Methodology>,
) -> Result<Arc<Methodology>, ConvertError> {
    let (key, version) = (&meta.methodology_key, &meta.methodology_version);
    if key == given.key() && version == given.version() {
        return Ok(Arc::clone(given));
    }
    let pin = MethodologyPin::LegacyUnpinned {
        key: key.clone(),
        version: version.clone(),
    };
    Methodology::builtin_for(&pin)
        .map(Arc::new)
        .ok_or_else(|| ConvertError::OtherMethodology {
            found: shown(&format!("{key} {version}")),
            expected: shown(&format!("{} {}", given.key(), given.version())),
        })
}

impl OldStore {
    /// Opens `archive` and reads its project, baselines and inventory.
    /// O(snapshot + ops).
    fn open(archive: &Path, methodology: &Arc<Methodology>) -> Result<Self, ConvertError> {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(read)?;
        let (store, project_id, loaded, methodology, baselines, figures, reviews, memberships) =
            runtime.block_on(async {
                let store = FolderStore::open_existing(archive).map_err(read_archive)?;
                let metas = store.list(1).await.map_err(read_archive)?;
                let meta = metas.into_iter().next().ok_or(ConvertError::NoProject)?;
                let methodology = methodology_of(&meta, methodology)?;
                let loaded = store
                    .load(meta.id)
                    .await
                    .map_err(read_archive)?
                    .ok_or(ConvertError::NoProject)?;
                let baselines = store.list_baselines(meta.id).await.map_err(read_archive)?;
                let figures = store
                    .list_figures(meta.id)
                    .await
                    .map_err(read_archive)?
                    .len();
                let reviews = store
                    .review_entries(meta.id)
                    .await
                    .map_err(read_archive)?
                    .len();
                let memberships = store
                    .project_memberships(meta.id)
                    .await
                    .map_err(read_archive)?
                    .len();
                Ok((
                    store,
                    meta.id,
                    loaded,
                    methodology,
                    baselines,
                    figures,
                    reviews,
                    memberships,
                ))
            })?;
        let changes = loaded.ops.last().map_or(loaded.snapshot.seq, |op| op.seq);
        let project = Loaded::rebuild(loaded, methodology)
            .map_err(read_archive)?
            .project()
            .clone();
        Ok(Self {
            runtime,
            store,
            project_id,
            project,
            baselines,
            archived: Archived {
                changes,
                figures,
                reviews,
                memberships,
                left_behind: 0,
            },
        })
    }

    /// One baseline's snapshot, loaded on its own. O(snapshot bytes).
    fn load_baseline(&self, meta: &BaselineMeta) -> Result<Vec<u8>, ConvertError> {
        self.runtime
            .block_on(self.store.load_baseline(self.project_id, meta.id))
            .map_err(read_archive)?
            .map(|(_, bytes)| bytes)
            .ok_or(ConvertError::Read(Phrase::Fixed("the baseline is gone")))
    }

    /// Writes every old baseline as a version in `staging`'s history, oldest
    /// first, each carrying a baseline of its cleaned name, then the current
    /// project as the newest version; the store is dropped before returning.
    /// O(baselines × one snapshot + the project's files).
    fn import_versions(
        &self,
        staging: &Path,
        methodology: &Arc<Methodology>,
        by: &ConvertBy<'_>,
    ) -> Result<(usize, Vec<String>), ConvertError> {
        let store = VersionStore::open(staging).map_err(write)?;
        let mut kept = 0;
        let mut not_imported = Vec::new();
        let mut used: Vec<String> = Vec::new();
        let mut previous: Option<String> = None;
        for (i, meta) in self.baselines.iter().enumerate() {
            let name = baseline_name(&meta.name, i + 1, &used);
            used.push(name.clone());
            let (by, at) = (&meta.created_by, meta.created_ms);
            let identity = baseline_identity(meta);
            let saved = (|| {
                let bytes = self.load_baseline(meta)?;
                let project = Project::load(&bytes[..], Arc::clone(methodology)).map_err(read)?;
                let files = project.to_workspace_files().map_err(read)?;
                store
                    .save_with_identity(&files, &name, by, at, identity.as_ref())
                    .map_err(write)
            })();
            let id = match saved {
                Ok(Some(v)) => {
                    previous = Some(v.id.clone());
                    Some(v.id)
                }
                Ok(None) => previous.clone(),
                Err(_) => None,
            };
            match id {
                Some(id) if store.mark_baseline(&id, &name, by, at).is_ok() => kept += 1,
                _ => not_imported.push(shown(&name)),
            }
        }
        let files = self.project.to_workspace_files().map_err(write)?;
        let identity = VersionIdentity::of(methodology);
        store
            .save_with_identity(
                &files,
                by.version_name,
                by.actor,
                by.now_ms,
                Some(&identity),
            )
            .map_err(write)?;
        drop(store);
        Ok((kept, not_imported))
    }
}

/// The identity a baseline recorded, only when it recorded all of it; the
/// current methodology is never filled in. O(1) plus copies.
fn baseline_identity(meta: &BaselineMeta) -> Option<VersionIdentity> {
    if meta.methodology_key.is_empty()
        || meta.methodology_version.is_empty()
        || meta.methodology_digest.is_empty()
        || meta.engine_version.is_empty()
        || meta.engine_semantics == 0
    {
        return None;
    }
    Some(VersionIdentity {
        methodology_key: meta.methodology_key.clone(),
        methodology_version: meta.methodology_version.clone(),
        methodology_digest: meta.methodology_digest.clone(),
        engine_version: meta.engine_version.clone(),
        engine_semantics: meta.engine_semantics,
    })
}

/// The version name for the old baseline `raw` at 1-based position `n`:
/// control characters become spaces, trimmed, cut to [`MAX_NAME_CHARS`],
/// `Baseline {n}` when empty, ` (2)`, ` (3)` … when already used (the base
/// cut so the whole stays within the limit). O(name).
fn baseline_name(raw: &str, n: usize, used: &[String]) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let mut base: String = cleaned.trim().chars().take(MAX_NAME_CHARS).collect();
    // A cut at a space must not leave a trailing space `checked_name` strips.
    base.truncate(base.trim_end().len());
    let base = if base.is_empty() {
        format!("Baseline {n}")
    } else {
        base
    };
    let mut name = base.clone();
    let mut next = 2;
    while used.contains(&name) {
        let suffix = format!(" ({next})");
        let keep = MAX_NAME_CHARS.saturating_sub(suffix.chars().count());
        name = format!("{}{suffix}", base.chars().take(keep).collect::<String>());
        next += 1;
    }
    name
}

/// At most `MAX_MANIFEST_BYTES` of the file at `path`.
fn read_capped(path: &Path) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(path)?
        .take(MAX_MANIFEST_BYTES)
        .read_to_end(&mut bytes)?;
    Ok(bytes)
}

fn is_file(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_file())
}

fn read(e: impl Explain) -> ConvertError {
    ConvertError::Read(e.phrase())
}

/// An error of the archive's store, which has its text in English only.
fn read_archive(e: impl fmt::Display) -> ConvertError {
    let detail = shown(&e.to_string());
    ConvertError::Read(Phrase::new("convert-error-archive").with("detail", detail))
}

fn write(e: impl Explain) -> ConvertError {
    ConvertError::Write(e.phrase())
}

/// At most `SHOWN_CHARS` characters of a value read from the old folder,
/// with `…` when cut, so a message never carries unbounded input. O(1).
fn shown(value: &str) -> String {
    let mut chars = value.chars();
    let mut out: String = chars.by_ref().take(SHOWN_CHARS).collect();
    if chars.next().is_some() {
        out.push('…');
    }
    out
}
