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
//!
//! Any refusal removes the staging folder. A crash leaves either a marked
//! staging folder (removed on the next try) or a finished copy whose marker
//! is removed when it is opened again.
//!
//! O(copied bytes + snapshot + ops).

use std::ffi::{OsStr, OsString};
use std::fmt;
use std::fs::{self, File, TryLockError};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use aegis_client::folder::{WorkspaceFolder, is_workspace};
use aegis_model::{Methodology, Project};
use aegis_server::actor::Loaded;
use aegis_server::store::LoadedProject;
use aegis_server::{FolderStore, ProjectStore};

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
}

/// Why an old folder was not converted.
#[derive(Debug)]
pub enum ConvertError {
    /// The old folder cannot be read.
    Read(String),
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
    Write(String),
    /// Stopped by [`ConvertStop`].
    Stopped,
}

impl fmt::Display for ConvertError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Read(e) => write!(f, "cannot read the old project folder: {e}"),
            Self::NoProject => write!(f, "the folder holds no project"),
            Self::OtherMethodology { found, expected } => {
                write!(f, "the folder uses {found}, but this app opens {expected}")
            }
            Self::Locked => write!(f, "the old project folder is open in another app"),
            Self::Symlink { path } => {
                write!(f, "the old project folder holds a symbolic link: {path}")
            }
            Self::TooManyFiles { max } => {
                write!(f, "the old project folder holds more than {max} files")
            }
            Self::FileTooLarge { path, max } => {
                write!(f, "the old file {path} is larger than {max} bytes")
            }
            Self::TooLarge { max } => {
                write!(f, "the old project folder holds more than {max} bytes")
            }
            Self::NoFreeName => write!(f, "no free name for the converted folder"),
            Self::StagingInUse { path } => {
                write!(f, "the folder {path} is in the way; move or remove it")
            }
            Self::Write(e) => write!(f, "cannot write the converted folder: {e}"),
            Self::Stopped => write!(f, "the conversion was stopped"),
        }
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
) -> Result<Conversion, ConvertError> {
    convert_with(source, methodology, &ConvertLimits::default(), None)
}

/// Converts the old folder `source` into a new sibling folder, or opens the
/// earlier copy of it (see the module doc). `source` is never written.
///
/// # Errors
///
/// A [`ConvertError`]; nothing is left behind but for `Stopped`.
///
/// O(copied bytes + snapshot + ops).
pub fn convert_with(
    source: &Path,
    methodology: Arc<Methodology>,
    limits: &ConvertLimits,
    stop: Option<ConvertStop>,
) -> Result<Conversion, ConvertError> {
    let source = fs::canonicalize(source).map_err(read)?;
    let (name, parent) = match (source.file_name(), source.parent()) {
        (Some(n), Some(p)) => (n.to_os_string(), p.to_path_buf()),
        _ => return Err(ConvertError::Read("the folder has no name".into())),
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
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                if destination.is_none() {
                    destination = Some(candidate);
                }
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
    let work = Work {
        source: &source,
        staging: &staging,
        destination: &destination,
        parent: &parent,
        limits,
        stop,
    };
    match work.run(lock, methodology) {
        Ok((folder, project)) => Ok(Conversion {
            folder,
            project,
            destination,
            reopened: false,
            earlier,
        }),
        Err(ConvertError::Stopped) => Err(ConvertError::Stopped),
        Err(e) => {
            let _ = fs::remove_dir_all(&staging);
            Err(e)
        }
    }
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

struct Work<'a> {
    source: &'a Path,
    staging: &'a Path,
    destination: &'a Path,
    parent: &'a Path,
    limits: &'a ConvertLimits,
    stop: Option<ConvertStop>,
}

impl Work<'_> {
    fn run(
        &self,
        lock: Option<File>,
        methodology: Arc<Methodology>,
    ) -> Result<(WorkspaceFolder, Project), ConvertError> {
        let stopped = |at| self.stop == Some(at);
        fs::write(self.staging.join(MARKER), b"").map_err(write)?;
        let archive = self.staging.join(ARCHIVE);
        copy_archive(self.source, &archive, self.limits)?;
        drop(lock);
        if stopped(ConvertStop::AfterArchive) {
            return Err(ConvertError::Stopped);
        }
        let project = read_copy(&archive, &methodology)?;
        let created = WorkspaceFolder::create(self.staging, &project).map_err(write)?;
        drop(created);
        if stopped(ConvertStop::BeforeRename) {
            return Err(ConvertError::Stopped);
        }
        fs::rename(self.staging, self.destination).map_err(write)?;
        sync_dir(self.parent).map_err(write)?;
        if stopped(ConvertStop::AfterRename) {
            return Err(ConvertError::Stopped);
        }
        fs::remove_file(self.destination.join(MARKER)).map_err(write)?;
        WorkspaceFolder::open(self.destination, methodology).map_err(write)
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
    match fs::remove_file(copy.join(MARKER)) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(write(e)),
        _ => {}
    }
    let (folder, project) = WorkspaceFolder::open(&copy, methodology).map_err(write)?;
    Ok(Conversion {
        folder,
        project,
        destination: copy,
        reopened: true,
        earlier: None,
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
/// `archive`. O(copied bytes).
fn copy_archive(source: &Path, to: &Path, limits: &ConvertLimits) -> Result<(), ConvertError> {
    let (dirs, files) = copy_set(source, limits)?;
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
    Ok(())
}

/// The folders and files (relative) to copy, checked against `limits`.
/// Entries inside `snapshots/` and `figures/` that are folders are skipped.
fn copy_set(
    source: &Path,
    limits: &ConvertLimits,
) -> Result<(Vec<&'static str>, Vec<PathBuf>), ConvertError> {
    let mut files = Vec::new();
    let mut seen: usize = 0;
    let mut total: u64 = 0;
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
            take(Path::new(dir).join(entry.file_name()), &meta)?;
        }
    }
    Ok((dirs, files))
}

fn too_large_file(rel: &Path, limits: &ConvertLimits) -> ConvertError {
    ConvertError::FileTooLarge {
        path: shown(&rel.display().to_string()),
        max: limits.file_bytes,
    }
}

/// Rebuilds the project of the copied old store `archive` through the
/// server's own reader. Its crash recovery runs on the copy.
fn read_copy(archive: &Path, methodology: &Arc<Methodology>) -> Result<Project, ConvertError> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(read)?;
    let loaded = runtime.block_on(read_old(archive, methodology))?;
    drop(runtime);
    let project = Loaded::rebuild(loaded, Arc::clone(methodology))
        .map_err(read)?
        .project()
        .clone();
    Ok(project)
}

async fn read_old(root: &Path, m: &Methodology) -> Result<LoadedProject, ConvertError> {
    let store = FolderStore::open_existing(root).map_err(read)?;
    let meta = store
        .list(1)
        .await
        .map_err(read)?
        .into_iter()
        .next()
        .ok_or(ConvertError::NoProject)?;
    if meta.methodology_key != m.key() || meta.methodology_version != m.version() {
        return Err(ConvertError::OtherMethodology {
            found: format!(
                "{} {}",
                shown(&meta.methodology_key),
                shown(&meta.methodology_version)
            ),
            expected: shown(&format!("{} {}", m.key(), m.version())),
        });
    }
    let loaded = store
        .load(meta.id)
        .await
        .map_err(read)?
        .ok_or(ConvertError::NoProject)?;
    drop(store);
    Ok(loaded)
}

/// At most `MAX_MANIFEST_BYTES` of the file at `path`.
fn read_capped(path: &Path) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(path)?
        .take(MAX_MANIFEST_BYTES)
        .read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// Makes a rename inside `dir` durable (as `aegis-client` does).
#[cfg(unix)]
fn sync_dir(dir: &Path) -> io::Result<()> {
    File::open(dir)?.sync_all()
}

#[cfg(not(unix))]
fn sync_dir(_: &Path) -> io::Result<()> {
    Ok(())
}

fn is_file(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_file())
}

fn read(e: impl fmt::Display) -> ConvertError {
    ConvertError::Read(shown(&e.to_string()))
}

fn write(e: impl fmt::Display) -> ConvertError {
    ConvertError::Write(e.to_string())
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
