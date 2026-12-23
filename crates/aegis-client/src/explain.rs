//! What each typed error tells the user, as a [`Phrase`].
//!
//! The model and the client report errors as types; this is the one place
//! that gives them words of the user interface. A sentence names the kind of
//! element, a count or a limit, never the name of an element (rule R6) and
//! never an internal ID, which tells the user nothing. The errors of the
//! model are `non_exhaustive`, so a variant this file does not know gets a
//! general sentence; `tests/japanese_words.rs` fails until it has its own.

mod client;
mod model;
mod pack;

pub(crate) use model::kind_id;

use std::io;

use crate::phrase::{Explain, Phrase};

/// "more than `max` `what`"; `what` is the message id of a plural.
pub(crate) fn too_many(what: &'static str, max: impl ToString) -> Phrase {
    Phrase::new("error-too-many")
        .with_phrase("what", Phrase::new(what))
        .with("max", max)
}

/// "`what` is larger than `max` bytes"; `what` is a message id.
pub(crate) fn too_many_bytes(what: &'static str, max: impl ToString) -> Phrase {
    Phrase::new("error-too-many-bytes")
        .with_phrase("what", Phrase::new(what))
        .with("max", max)
}

/// "`path`: `error`".
pub(crate) fn at_path(path: &str, error: Phrase) -> Phrase {
    Phrase::new("error-at-path")
        .with("path", path)
        .with_phrase("error", error)
}

/// The operating system's reason. Its own text is in the language of the
/// system or in English, so the usual reasons have messages here and the
/// rest shows the system's error number.
impl Explain for io::Error {
    fn phrase(&self) -> Phrase {
        use io::ErrorKind as K;
        // A reason the app itself gave, such as a cap on a file it reads.
        if self.raw_os_error().is_none()
            && let Some(inner) = self.get_ref()
            && let Some(phrase) = inner.downcast_ref::<Phrase>()
        {
            return phrase.clone();
        }
        let id = match self.kind() {
            K::NotFound => "io-not-found",
            K::PermissionDenied => "io-permission-denied",
            K::AlreadyExists => "io-already-exists",
            K::NotADirectory => "io-not-a-directory",
            K::IsADirectory => "io-is-a-directory",
            K::DirectoryNotEmpty => "io-directory-not-empty",
            K::ReadOnlyFilesystem => "io-read-only",
            K::StorageFull | K::QuotaExceeded => "io-storage-full",
            K::FileTooLarge => "io-file-too-large",
            K::ResourceBusy | K::ExecutableFileBusy => "io-busy",
            K::InvalidFilename => "io-invalid-filename",
            K::InvalidData | K::UnexpectedEof => "io-invalid-data",
            K::TimedOut => "io-timed-out",
            K::ConnectionRefused => "io-connection-refused",
            K::ConnectionReset | K::ConnectionAborted | K::BrokenPipe | K::NotConnected => {
                "io-connection-lost"
            }
            K::HostUnreachable | K::NetworkUnreachable | K::NetworkDown => "io-unreachable",
            _ if self.raw_os_error().is_some() => "io-other",
            _ => "io-failed",
        };
        Phrase::new(id)
            .with("detail", self)
            .with("number", self.raw_os_error().unwrap_or_default())
    }
}
