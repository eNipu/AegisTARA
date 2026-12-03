//! The standalone review conversation stored beside the project.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use aegis_model::{Project, ReviewTarget, StoreError};
use aegis_proto as pb;
use serde::{Deserialize, Deserializer, Serialize};
use uuid::{Uuid, Variant, Version};

use crate::folder::{FolderError, WorkspaceFolder, io_at, read_capped};
use crate::review::{ReviewAction, ReviewChange, ReviewThread, threads};
use crate::settings::write_private_file;

const DIR: &str = "reviews";
const FILE: &str = "reviews/notes.json";
const FORMAT: &str = "aegis-review-notes";
const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;
const MAX_TEXT_BYTES: usize = 1024 * 1024;
const MAX_ENTRIES: usize = 5_000;

/// A checked standalone review record. Use the folder to append entries.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FolderReviews {
    entries: Vec<Entry>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope<E> {
    format: String,
    version: u32,
    entries: E,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Note,
    Resolve,
    Reopen,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    ordinal: u64,
    entry_id: String,
    thread_id: String,
    kind: Kind,
    target: String,
    op_seq: u64,
    author: String,
    created_ms: u64,
    text: String,
    #[serde(
        default,
        deserialize_with = "present_digest",
        skip_serializing_if = "Option::is_none"
    )]
    target_digest: Option<String>,
}

// An omitted status digest is valid. An explicit JSON null is not.
fn present_digest<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    String::deserialize(d).map(Some)
}

impl From<&Entry> for pb::ReviewEntry {
    fn from(entry: &Entry) -> Self {
        let kind = match entry.kind {
            Kind::Note => pb::ReviewKind::Note,
            Kind::Resolve => pb::ReviewKind::Resolve,
            Kind::Reopen => pb::ReviewKind::Reopen,
        };
        Self {
            ordinal: entry.ordinal,
            entry_id: entry.entry_id.clone(),
            thread_id: entry.thread_id.clone(),
            kind: kind as i32,
            target: entry.target.clone(),
            op_seq: entry.op_seq,
            author: entry.author.clone(),
            created_ms: entry.created_ms,
            text: entry.text.clone(),
        }
    }
}

impl FolderReviews {
    /// Groups notes and replies and applies their recorded status changes.
    #[must_use]
    pub fn threads(&self) -> Vec<ReviewThread> {
        threads(
            &self
                .entries
                .iter()
                .map(pb::ReviewEntry::from)
                .collect::<Vec<_>>(),
        )
    }

    /// Compares the project with each note's capture, keyed by note ID.
    ///
    /// # Errors
    /// Returns a store error if the requested targets cannot be encoded.
    pub fn changes(&self, project: &Project) -> Result<HashMap<String, ReviewChange>, StoreError> {
        let notes: Vec<_> = self
            .entries
            .iter()
            .filter(|entry| entry.kind == Kind::Note)
            .map(|entry| (entry, entry.target.parse::<ReviewTarget>().ok()))
            .collect();
        let targets = notes.iter().filter_map(|(_, target)| *target).collect();
        let current: HashMap<_, _> = project
            .review_fingerprints(&targets)?
            .into_iter()
            .map(|(target, digest)| (target, hex_digest(&digest)))
            .collect();
        Ok(notes
            .into_iter()
            .map(|(entry, target)| {
                let change = match (target, &entry.target_digest) {
                    (Some(target), Some(old)) if current.get(&target) == Some(old) => {
                        ReviewChange::Unchanged
                    }
                    (Some(_), Some(_)) => ReviewChange::Changed,
                    _ => ReviewChange::Unknown,
                };
                (entry.entry_id.clone(), change)
            })
            .collect())
    }

    fn validate(&self) -> Result<(), FolderError> {
        if self.entries.len() > MAX_ENTRIES {
            return Err(FolderError::Reviews("too many entries"));
        }
        let mut ids = HashSet::new();
        let mut roots = HashMap::new();
        let mut text_bytes = 0;
        for (index, entry) in self.entries.iter().enumerate() {
            let id = Uuid::parse_str(&entry.entry_id)
                .map_err(|_| FolderError::Reviews("invalid entry ID"))?;
            if id.get_version() != Some(Version::SortRand)
                || id.get_variant() != Variant::RFC4122
                || id.to_string() != entry.entry_id
                || !ids.insert(id)
                || entry.ordinal != index as u64 + 1
            {
                return Err(FolderError::Reviews("invalid entry ID or ordinal"));
            }
            if entry.author.len() > 512 || entry.author.trim().is_empty() {
                return Err(FolderError::Reviews("invalid author"));
            }
            if entry.kind == Kind::Note {
                if entry.text.trim().is_empty()
                    || entry.text.chars().count() > 4_000
                    || entry
                        .text
                        .chars()
                        .any(|c| c.is_control() && c != '\n' && c != '\t')
                {
                    return Err(FolderError::Reviews("invalid note text"));
                }
                if !entry.target_digest.as_ref().is_some_and(|digest| {
                    digest.len() == 64
                        && digest
                            .bytes()
                            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                }) {
                    return Err(FolderError::Reviews("invalid target digest"));
                }
            } else if !entry.text.is_empty() || entry.target_digest.is_some() {
                return Err(FolderError::Reviews("invalid status entry"));
            }
            if entry.kind == Kind::Note && entry.entry_id == entry.thread_id {
                if entry.target.len() > 128
                    || !entry.target.bytes().all(|b| b.is_ascii_graphic())
                    || !entry
                        .target
                        .parse::<ReviewTarget>()
                        .is_ok_and(|t| t.to_string() == entry.target)
                {
                    return Err(FolderError::Reviews("invalid thread target"));
                }
                roots.insert(entry.thread_id.as_str(), entry.target.as_str());
            } else if roots.get(entry.thread_id.as_str()) != Some(&entry.target.as_str()) {
                return Err(FolderError::Reviews("invalid thread or target mismatch"));
            }
            text_bytes += entry.text.len();
            if text_bytes > MAX_TEXT_BYTES {
                return Err(FolderError::Reviews("too much note text"));
            }
        }
        Ok(())
    }
}

fn hex_digest(digest: &[u8; 32]) -> String {
    use std::fmt::Write as _;
    let mut hex = String::with_capacity(64);
    for byte in digest {
        let _ = write!(hex, "{byte:02x}");
    }
    hex
}

fn metadata(path: &Path, rel: &str, directory: bool) -> Result<Option<fs::Metadata>, FolderError> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() => Err(FolderError::Symlink { path: rel.into() }),
        Ok(meta) if (directory && meta.is_dir()) || (!directory && meta.is_file()) => {
            Ok(Some(meta))
        }
        Ok(_) => Err(FolderError::Reviews("unexpected file type")),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(io_at(rel)(error)),
    }
}

impl WorkspaceFolder {
    fn read_reviews(&self) -> Result<Option<FolderReviews>, FolderError> {
        if metadata(&self.root().join(DIR), DIR, true)?.is_none() {
            return Ok(None);
        }
        let path = self.root().join(FILE);
        let Some(meta) = metadata(&path, FILE, false)? else {
            return Ok(None);
        };
        if meta.len() > MAX_FILE_BYTES {
            return Err(FolderError::TooLarge {
                path: FILE.into(),
                max: MAX_FILE_BYTES,
            });
        }
        let bytes = read_capped(&path, FILE, MAX_FILE_BYTES)?;
        let envelope: Envelope<Vec<Entry>> = serde_json::from_slice(&bytes)
            .map_err(|_| FolderError::Reviews("invalid review JSON"))?;
        if envelope.format != FORMAT || envelope.version != 1 {
            return Err(FolderError::Reviews("unsupported review format or version"));
        }
        let reviews = FolderReviews {
            entries: envelope.entries,
        };
        reviews.validate()?;
        Ok(Some(reviews))
    }

    fn write_reviews(&self, reviews: &FolderReviews) -> Result<(), FolderError> {
        reviews.validate()?;
        let bytes = serde_json::to_vec(&Envelope {
            format: FORMAT.into(),
            version: 1,
            entries: &reviews.entries,
        })
        .map_err(|_| FolderError::Reviews("could not encode review JSON"))?;
        if bytes.len() as u64 > MAX_FILE_BYTES {
            return Err(FolderError::TooLarge {
                path: FILE.into(),
                max: MAX_FILE_BYTES,
            });
        }
        let dir = self.root().join(DIR);
        if metadata(&dir, DIR, true)?.is_none() {
            fs::create_dir(&dir).map_err(io_at(DIR))?;
        }
        let path = self.root().join(FILE);
        metadata(&path, FILE, false)?;
        write_private_file(&path, &bytes).map_err(io_at(FILE))
    }

    /// Loads the review record while this folder holds its lock.
    ///
    /// # Errors
    /// Returns a folder error for invalid storage or failed reads.
    pub fn load_reviews(&self) -> Result<FolderReviews, FolderError> {
        Ok(self.read_reviews()?.unwrap_or_default())
    }

    /// Saves the review record, including into a new workspace on Save As.
    ///
    /// # Errors
    /// Returns a folder error for a different existing record or failed writes.
    pub fn save_reviews(&self, reviews: &FolderReviews) -> Result<(), FolderError> {
        match self.read_reviews()? {
            Some(existing) if &existing == reviews => Ok(()),
            Some(_) => Err(FolderError::Reviews("the review record changed on disk")),
            None if reviews.entries.is_empty() => Ok(()),
            None => self.write_reviews(reviews),
        }
    }

    /// Appends an action and publishes it to the caller after persistence.
    ///
    /// # Errors
    /// Returns a folder error if the record changed, the action is invalid,
    /// the target cannot be captured, or writing failed.
    pub fn append_review(
        &self,
        project: &Project,
        reviews: &mut FolderReviews,
        action: ReviewAction,
        actor: &str,
        now_ms: u64,
        seq: u64,
    ) -> Result<(), FolderError> {
        if self.load_reviews()? != *reviews {
            return Err(FolderError::Reviews("the review record changed on disk"));
        }
        let entry_id = Uuid::now_v7().to_string();
        let (thread_id, kind, start, text) = match action {
            ReviewAction::Start { target, text } => {
                (entry_id.clone(), Kind::Note, Some(target), text)
            }
            ReviewAction::Reply { thread_id, text } => (thread_id, Kind::Note, None, text),
            ReviewAction::Resolve { thread_id } => (thread_id, Kind::Resolve, None, String::new()),
            ReviewAction::Reopen { thread_id } => (thread_id, Kind::Reopen, None, String::new()),
        };
        let target = match start {
            Some(target) => target.to_string(),
            None => reviews
                .entries
                .iter()
                .find(|entry| entry.entry_id == thread_id && entry.thread_id == thread_id)
                .ok_or(FolderError::Reviews("unknown thread"))?
                .target
                .clone(),
        };
        let target_digest = if kind == Kind::Note {
            let typed = target
                .parse()
                .map_err(|_| FolderError::Reviews("invalid thread target"))?;
            let digests = project.review_fingerprints(&HashSet::from([typed]))?;
            Some(hex_digest(
                digests
                    .get(&typed)
                    .ok_or(FolderError::Reviews("the note target is missing"))?,
            ))
        } else {
            None
        };
        let mut candidate = reviews.clone();
        candidate.entries.push(Entry {
            ordinal: candidate.entries.len() as u64 + 1,
            entry_id,
            thread_id,
            kind,
            target,
            op_seq: seq,
            author: actor.into(),
            created_ms: now_ms,
            text: text.replace("\r\n", "\n"),
            target_digest,
        });
        self.write_reviews(&candidate)?;
        *reviews = candidate;
        Ok(())
    }
}
