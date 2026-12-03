//! Versions of a workspace folder (job 203, D32, D40). The history lives in
//! `<folder>/.aegis-history`, a bare git repository written with the
//! pure-Rust `gix` library, so no git installation is needed and no process
//! is started. Only that repository's own config is read. The caller holds
//! the folder's lock (`WorkspaceFolder`) while it saves a version.

use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::path::Path;
use std::sync::Arc;

use aegis_model::{
    MAX_PROJECT_FILE_BYTES, MAX_WORKSPACE_FILE_BYTES, MAX_WORKSPACE_FILES, Methodology, Project,
    StoreError, WorkspaceFile,
};
use gix::bstr::ByteSlice;
use gix::objs::tree::EntryKind;

/// The history folder inside a workspace folder.
pub const HISTORY_DIR: &str = ".aegis-history";
/// Most versions listed.
pub const MAX_VERSIONS: usize = 10_000;
/// Longest version or baseline name, in characters.
pub const MAX_NAME_CHARS: usize = 200;
/// Largest commit or tag object read, in bytes.
const MAX_OBJECT_BYTES: u64 = 64 * 1024;
/// Deepest folder level below the root that is read from a version.
const MAX_DEPTH: usize = 6;
/// Start of every baseline tag name.
const TAG_PREFIX: &str = "baseline-";
/// Longest identity value or shown text, in characters.
const MAX_FIELD_CHARS: usize = 256;
/// Characters of a version id shown in a message.
const SHOWN_ID_CHARS: usize = 12;

/// The identity lines of a version message, in this order: methodology
/// key, version, digest, engine version, engine semantics.
const KEYS: [&str; 5] = [
    "Aegis-Methodology-Key",
    "Aegis-Methodology-Version",
    "Aegis-Methodology-Digest",
    "Aegis-Engine-Version",
    "Aegis-Engine-Semantics",
];

/// Which methodology content and engine made a version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VersionIdentity {
    /// The methodology key, for example `iso21434-r155`.
    pub methodology_key: String,
    /// The methodology definition version.
    pub methodology_version: String,
    /// The methodology pack digest, `sha256:<64 hex>`.
    pub methodology_digest: String,
    /// The engine (crate) version.
    pub engine_version: String,
    /// The engine's calculation semantics version.
    pub engine_semantics: u32,
}

impl VersionIdentity {
    /// The identity of `methodology` with this engine. O(1) plus copies.
    #[must_use]
    pub fn of(methodology: &Methodology) -> Self {
        Self {
            methodology_key: methodology.key().to_owned(),
            methodology_version: methodology.version().to_owned(),
            methodology_digest: methodology.pack_digest().to_owned(),
            engine_version: aegis_model::ENGINE_VERSION.to_owned(),
            engine_semantics: aegis_model::ENGINE_SEMANTICS_VERSION,
        }
    }

    /// Whether `m` has the same key, version and content digest. O(1).
    #[must_use]
    pub fn same_methodology(&self, m: &Methodology) -> bool {
        self.methodology_key == m.key()
            && self.methodology_version == m.version()
            && self.methodology_digest == m.pack_digest()
    }

    fn shown(&self) -> String {
        format!(
            "{} {} {}",
            self.methodology_key, self.methodology_version, self.methodology_digest
        )
    }
}

/// One saved version, as listed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VersionInfo {
    /// The commit id, 40 hex characters.
    pub id: String,
    /// The name given when it was saved.
    pub name: String,
    /// Who saved it.
    pub author: String,
    /// When it was saved, in milliseconds since the Unix epoch (whole seconds).
    pub saved_ms: u64,
    /// Names of the baselines that mark it, sorted.
    pub baselines: Vec<String>,
    /// What made it; `None` when the version does not record it.
    pub identity: Option<VersionIdentity>,
}

/// Why a version could not be saved, listed or read.
#[derive(Debug, thiserror::Error)]
pub enum VersionError {
    /// The git library failed; `problem` is its message, cut.
    #[error("the version history could not be read or written: {problem}")]
    Git { problem: String },
    /// The history folder is a symbolic link.
    #[error("{path} is a symbolic link")]
    Symlink { path: String },
    /// No version has this id.
    #[error("there is no version {}", short(.id))]
    UnknownVersion { id: String },
    /// A version or baseline name is empty, too long or has a control character.
    #[error("a name must have 1 to 200 characters and no line breaks")]
    BadName,
    /// Another version already carries a baseline with this name.
    #[error("a baseline named \"{name}\" already exists")]
    BaselineExists { name: String },
    /// The version has no readable methodology identity.
    #[error("version {} does not record which methodology made it", short(.id))]
    NoIdentity { id: String },
    /// The version was made with other methodology content.
    #[error("version {} was made with methodology {recorded}; this project uses {current}", short(.id))]
    OtherMethodology {
        id: String,
        recorded: String,
        current: String,
    },
    /// The version is over a size, depth or count limit.
    #[error("version {} is over a limit: {what}", short(.id))]
    TooLarge { id: String, what: String },
    /// The version holds something other than a project file.
    #[error("version {} holds {path}, which is not a project file", short(.id))]
    NotProjectFile { id: String, path: String },
    /// The version's files are not a valid project.
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// The version history of one workspace folder.
pub struct VersionStore {
    repo: gix::Repository,
}

impl fmt::Debug for VersionStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "VersionStore({})", self.repo.path().display())
    }
}

impl VersionStore {
    /// Opens the history in `root/.aegis-history`, creating an empty one
    /// when it does not exist. No user or system git config is read.
    ///
    /// # Errors
    ///
    /// [`VersionError::Symlink`] when the history folder is a symbolic
    /// link, [`VersionError::Git`] when it cannot be created or opened.
    ///
    /// O(1).
    pub fn open(root: &Path) -> Result<Self, VersionError> {
        let dir = root.join(HISTORY_DIR);
        if fs::symlink_metadata(&dir).is_ok_and(|m| m.file_type().is_symlink()) {
            return Err(VersionError::Symlink {
                path: cut(&dir.display().to_string(), MAX_FIELD_CHARS),
            });
        }
        let repo = if dir.join("HEAD").is_file() {
            gix::open_opts(&dir, gix::open::Options::isolated()).map_err(git)?
        } else {
            gix::ThreadSafeRepository::init_opts(
                &dir,
                gix::create::Kind::Bare,
                gix::create::Options::default(),
                gix::open::Options::isolated(),
            )
            .map_err(git)?
            .to_thread_local()
        };
        Ok(Self { repo })
    }

    /// Saves `files` as a new version named `name`, recording `identity`.
    /// Returns `None` when the files equal the newest version's.
    ///
    /// # Errors
    ///
    /// [`VersionError::BadName`] for a bad name, [`VersionError::TooLarge`]
    /// for more than [`MAX_WORKSPACE_FILES`] files, [`VersionError::Git`]
    /// when the history cannot be written.
    ///
    /// O(files + bytes).
    pub fn save(
        &self,
        files: &[WorkspaceFile],
        name: &str,
        author: &str,
        now_ms: u64,
        identity: &VersionIdentity,
    ) -> Result<Option<VersionInfo>, VersionError> {
        self.save_with_identity(files, name, author, now_ms, Some(identity))
    }

    /// Saves `files` as a new version named `name`, recording `identity`
    /// when given; with `None` the commit message is the name line only (no
    /// blank line, no trailers) and the listed version's identity is `None`.
    /// Returns `None` when the files equal the newest version's.
    ///
    /// # Errors
    ///
    /// [`VersionError::BadName`] for a bad name, [`VersionError::TooLarge`]
    /// for more than [`MAX_WORKSPACE_FILES`] files, [`VersionError::Git`]
    /// when the history cannot be written.
    ///
    /// O(files + bytes).
    pub fn save_with_identity(
        &self,
        files: &[WorkspaceFile],
        name: &str,
        author: &str,
        now_ms: u64,
        identity: Option<&VersionIdentity>,
    ) -> Result<Option<VersionInfo>, VersionError> {
        let name = checked_name(name)?;
        if files.len() > MAX_WORKSPACE_FILES {
            return Err(VersionError::TooLarge {
                id: String::new(),
                what: format!("more than {MAX_WORKSPACE_FILES} files"),
            });
        }
        let mut editor = self
            .repo
            .edit_tree(gix::ObjectId::empty_tree(self.repo.object_hash()))
            .map_err(git)?;
        for file in files {
            let blob = self.repo.write_blob(&file.bytes).map_err(git)?.detach();
            editor
                .upsert(file.path.as_str(), EntryKind::Blob, blob)
                .map_err(git)?;
        }
        let tree = editor.write().map_err(git)?.detach();
        let mut parents = Vec::new();
        if !self.repo.head().map_err(git)?.is_unborn() {
            let head = self.repo.head_id().map_err(git)?.detach();
            let head_commit = self.repo.find_commit(head).map_err(git)?;
            if head_commit.tree_id().map_err(git)? == tree {
                return Ok(None);
            }
            parents.push(head);
        }
        let mut message = format!("{name}\n");
        if let Some(identity) = identity {
            let values = [
                identity.methodology_key.clone(),
                identity.methodology_version.clone(),
                identity.methodology_digest.clone(),
                identity.engine_version.clone(),
                identity.engine_semantics.to_string(),
            ];
            for (key, value) in KEYS.iter().zip(values) {
                message.push_str(&format!("\n{key}: {value}"));
            }
        }
        let author = signer(author);
        let time = format!("{} +0000", now_ms / 1000);
        let sig = gix::actor::SignatureRef {
            name: author.as_str().into(),
            email: "".into(),
            time: &time,
        };
        let id = self
            .repo
            .commit_as(sig, sig, "HEAD", message, tree, parents)
            .map_err(git)?;
        Ok(Some(VersionInfo {
            id: id.to_string(),
            name,
            author,
            saved_ms: now_ms / 1000 * 1000,
            baselines: Vec::new(),
            identity: identity.cloned(),
        }))
    }

    /// Marks version `id` as the baseline `name` (an annotated tag).
    ///
    /// # Errors
    ///
    /// [`VersionError::BadName`] for a bad name,
    /// [`VersionError::UnknownVersion`] when `id` is not a version,
    /// [`VersionError::BaselineExists`] when the name is taken,
    /// [`VersionError::Git`] when the tag cannot be written.
    ///
    /// O(tags).
    pub fn mark_baseline(
        &self,
        id: &str,
        name: &str,
        author: &str,
        now_ms: u64,
    ) -> Result<(), VersionError> {
        let name = checked_name(name)?;
        let oid = self.commit_id(id)?;
        if self.baselines()?.into_values().flatten().any(|n| n == name) {
            return Err(VersionError::BaselineExists { name });
        }
        let tag = format!("{TAG_PREFIX}{now_ms}-{}", short(&oid.to_string()));
        let author = signer(author);
        let time = format!("{} +0000", now_ms / 1000);
        let sig = gix::actor::SignatureRef {
            name: author.as_str().into(),
            email: "".into(),
            time: &time,
        };
        self.repo
            .tag(
                tag,
                oid,
                gix::objs::Kind::Commit,
                Some(sig),
                name,
                gix::refs::transaction::PreviousValue::MustNotExist,
            )
            .map_err(git)?;
        Ok(())
    }

    /// Lists the versions newest first, at most [`MAX_VERSIONS`], each with
    /// its baselines.
    ///
    /// # Errors
    ///
    /// [`VersionError::Git`] when the history cannot be read.
    ///
    /// O(versions + tags).
    pub fn list(&self) -> Result<Vec<VersionInfo>, VersionError> {
        if self.repo.head().map_err(git)?.is_unborn() {
            return Ok(Vec::new());
        }
        let mut baselines = self.baselines()?;
        let head = self.repo.head_id().map_err(git)?;
        let walk = head.ancestors().all().map_err(git)?;
        let mut out = Vec::new();
        for info in walk.take(MAX_VERSIONS) {
            let oid = info.map_err(git)?.id;
            let (mut name, mut identity, mut author, mut saved_ms) =
                (String::new(), None, String::new(), 0);
            if self.repo.find_header(oid).map_err(git)?.size() <= MAX_OBJECT_BYTES {
                let commit = self.repo.find_commit(oid).map_err(git)?;
                let message = commit.message_raw().map_err(git)?.to_str_lossy();
                name = first_line(&message, MAX_NAME_CHARS);
                identity = parse_identity(&message);
                let committer = commit.committer().map_err(git)?;
                author = cut(&committer.name.to_str_lossy(), MAX_FIELD_CHARS);
                let seconds = commit.time().map_err(git)?.seconds;
                saved_ms = u64::try_from(seconds).unwrap_or(0).saturating_mul(1000);
            }
            out.push(VersionInfo {
                id: oid.to_string(),
                name,
                author,
                saved_ms,
                baselines: baselines.remove(&oid).unwrap_or_default(),
                identity,
            });
        }
        Ok(out)
    }

    /// Reads the files of version `id` as `/`-separated paths and bytes, in
    /// git tree order (callers that compare must sort).
    ///
    /// # Errors
    ///
    /// [`VersionError::UnknownVersion`] when `id` is not a version,
    /// [`VersionError::TooLarge`] over a depth, size or count limit,
    /// [`VersionError::NotProjectFile`] for a name that is not UTF-8 or an
    /// entry that is not a file or folder, [`VersionError::Git`] when the
    /// history cannot be read.
    ///
    /// O(files + bytes).
    pub fn files(&self, id: &str) -> Result<Vec<(String, Vec<u8>)>, VersionError> {
        let commit = self.commit(id)?;
        let tree = commit.tree_id().map_err(git)?.detach();
        let mut out = Vec::new();
        self.walk(&commit.id.to_string(), tree, "", 0, &mut out, &mut (0, 0))?;
        Ok(out)
    }

    /// Reads version `id` as a project of `methodology`.
    ///
    /// # Errors
    ///
    /// [`VersionError::NoIdentity`] when the version does not record its
    /// methodology, [`VersionError::OtherMethodology`] when it was made with
    /// other methodology content, [`VersionError::Store`] when its files are
    /// not a valid project, and every error of [`Self::files`].
    ///
    /// O(files + bytes).
    pub fn project(
        &self,
        id: &str,
        methodology: Arc<Methodology>,
    ) -> Result<Project, VersionError> {
        let commit = self.commit(id)?;
        let hex = commit.id.to_string();
        let message = commit.message_raw().map_err(git)?.to_str_lossy();
        let identity =
            parse_identity(&message).ok_or_else(|| VersionError::NoIdentity { id: hex.clone() })?;
        if !identity.same_methodology(&methodology) {
            return Err(VersionError::OtherMethodology {
                id: hex,
                recorded: identity.shown(),
                current: VersionIdentity::of(&methodology).shown(),
            });
        }
        let files = self.files(id)?;
        Ok(Project::from_workspace_files(
            files.iter().map(|(p, b)| (p.as_str(), b.as_slice())),
            methodology,
        )?)
    }

    /// The id of commit `id`, checked to exist.
    fn commit_id(&self, id: &str) -> Result<gix::ObjectId, VersionError> {
        let unknown = || VersionError::UnknownVersion {
            id: cut(id, MAX_FIELD_CHARS),
        };
        let oid = gix::ObjectId::from_hex(id.as_bytes()).map_err(|_| unknown())?;
        match self.repo.try_find_header(oid).map_err(git)? {
            Some(h) if h.kind() == gix::objs::Kind::Commit => Ok(oid),
            _ => Err(unknown()),
        }
    }

    /// Commit `id`, checked to exist and be at most [`MAX_OBJECT_BYTES`].
    fn commit(&self, id: &str) -> Result<gix::Commit<'_>, VersionError> {
        let oid = self.commit_id(id)?;
        if self.repo.find_header(oid).map_err(git)?.size() > MAX_OBJECT_BYTES {
            return Err(VersionError::TooLarge {
                id: oid.to_string(),
                what: format!("a version record over {MAX_OBJECT_BYTES} bytes"),
            });
        }
        self.repo.find_commit(oid).map_err(git)
    }

    /// Reads `tree` into `out` below `prefix`, `depth` folders down, with `seen` the bytes and
    /// entries so far (a reused folder counts each time), keeping the caps of [`Self::files`].
    fn walk(
        &self,
        id: &str,
        tree: gix::ObjectId,
        prefix: &str,
        depth: usize,
        out: &mut Vec<(String, Vec<u8>)>,
        seen: &mut (u64, usize),
    ) -> Result<(), VersionError> {
        let too_large = |what: String| VersionError::TooLarge {
            id: id.to_owned(),
            what,
        };
        let not_file = |path: &str| VersionError::NotProjectFile {
            id: id.to_owned(),
            path: cut(path, MAX_FIELD_CHARS),
        };
        if depth > MAX_DEPTH {
            return Err(too_large(format!("folders more than {MAX_DEPTH} deep")));
        }
        if let Some(what) = count(seen, self.repo.find_header(tree).map_err(git)?.size()) {
            return Err(too_large(what));
        }
        for entry in self.repo.find_tree(tree).map_err(git)?.iter() {
            let entry = entry.map_err(git)?;
            let raw = entry.filename();
            let Ok(name) = raw.to_str() else {
                return Err(not_file(&format!("{prefix}{}", raw.to_str_lossy())));
            };
            let path = format!("{prefix}{name}");
            let oid = entry.object_id();
            match entry.mode().kind() {
                EntryKind::Tree => self.walk(id, oid, &format!("{path}/"), depth + 1, out, seen)?,
                EntryKind::Blob => {
                    let size = self.repo.find_header(oid).map_err(git)?.size();
                    if size > MAX_WORKSPACE_FILE_BYTES {
                        return Err(too_large(format!(
                            "{} is over {MAX_WORKSPACE_FILE_BYTES} bytes",
                            cut(&path, MAX_FIELD_CHARS)
                        )));
                    }
                    if let Some(what) = count(seen, size) {
                        return Err(too_large(what));
                    }
                    if out.len() >= MAX_WORKSPACE_FILES {
                        return Err(too_large(format!("more than {MAX_WORKSPACE_FILES} files")));
                    }
                    out.push((path, self.repo.find_blob(oid).map_err(git)?.take_data()));
                }
                _ => return Err(not_file(&path)),
            }
        }
        Ok(())
    }

    /// Per commit, the sorted names of the baselines that mark it.
    fn baselines(&self) -> Result<BTreeMap<gix::ObjectId, Vec<String>>, VersionError> {
        let mut out: BTreeMap<gix::ObjectId, Vec<String>> = BTreeMap::new();
        let refs = self.repo.references().map_err(git)?;
        for r in refs.tags().map_err(git)? {
            let r = r.map_err(git)?;
            if !r.name().shorten().starts_with(TAG_PREFIX.as_bytes()) {
                continue;
            }
            let Some(obj) = r.try_id().map(gix::Id::detach) else {
                continue;
            };
            let Some(header) = self.repo.try_find_header(obj).map_err(git)? else {
                continue;
            };
            if header.kind() != gix::objs::Kind::Tag || header.size() > MAX_OBJECT_BYTES {
                continue;
            }
            let tag = self.repo.find_tag(obj).map_err(git)?;
            let decoded = match tag.decode() {
                Ok(d) if d.target_kind == gix::objs::Kind::Commit => d,
                _ => continue,
            };
            let name = first_line(&decoded.message.to_str_lossy(), MAX_NAME_CHARS);
            out.entry(decoded.target()).or_default().push(name);
        }
        out.values_mut().for_each(|names| names.sort());
        Ok(out)
    }
}

/// The name trimmed, or [`VersionError::BadName`].
fn checked_name(name: &str) -> Result<String, VersionError> {
    let name = name.trim();
    let chars = name.chars().count();
    if chars == 0 || chars > MAX_NAME_CHARS || name.chars().any(char::is_control) {
        return Err(VersionError::BadName);
    }
    Ok(name.to_owned())
}

/// The identity recorded after the first blank line of a message: all five
/// keys exactly once, nothing else.
fn parse_identity(message: &str) -> Option<VersionIdentity> {
    let (_, body) = message.split_once("\n\n")?;
    let mut fields: BTreeMap<&str, &str> = BTreeMap::new();
    for line in body.trim_end().lines() {
        let (key, value) = line.split_once(": ")?;
        let chars = value.chars().count();
        if !(1..=MAX_FIELD_CHARS).contains(&chars)
            || !KEYS.contains(&key)
            || fields.insert(key, value).is_some()
        {
            return None;
        }
    }
    let get = |key: &str| fields.get(key).map(|v| (*v).to_owned());
    Some(VersionIdentity {
        methodology_key: get(KEYS[0])?,
        methodology_version: get(KEYS[1])?,
        methodology_digest: get(KEYS[2])?,
        engine_version: get(KEYS[3])?,
        engine_semantics: fields.get(KEYS[4])?.parse().ok()?,
    })
}

/// Adds one entry of `size` bytes to `seen` (bytes, entries); the limit passed, if any.
fn count(seen: &mut (u64, usize), size: u64) -> Option<String> {
    *seen = (seen.0.saturating_add(size), seen.1 + 1);
    if seen.0 > MAX_PROJECT_FILE_BYTES {
        return Some(format!("files over {MAX_PROJECT_FILE_BYTES} bytes in all"));
    }
    (seen.1 > 2 * MAX_WORKSPACE_FILES)
        .then(|| format!("more than {} entries", 2 * MAX_WORKSPACE_FILES))
}

/// The first line of `text`, trimmed and cut to `max` characters.
fn first_line(text: &str, max: usize) -> String {
    cut(text.lines().next().unwrap_or("").trim(), max)
}

/// The author as a signature name: no `<`, `>`, line breaks or NUL,
/// trimmed, cut, `local` when empty.
fn signer(author: &str) -> String {
    let clean = author.replace(['<', '>', '\n', '\r', '\0'], " ");
    let clean = cut(clean.trim(), MAX_FIELD_CHARS);
    if clean.is_empty() {
        "local".to_owned()
    } else {
        clean
    }
}

fn cut(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

fn short(id: &str) -> String {
    cut(id, SHOWN_ID_CHARS)
}

fn git(e: impl fmt::Display) -> VersionError {
    VersionError::Git {
        problem: cut(&e.to_string(), MAX_FIELD_CHARS),
    }
}
