//! The errors of the client core itself: edits, files, imports, exports, the
//! login and the server.

use aegis_auth::AuthError;
use aegis_auth::tls::TlsError;
use aegis_license::{LicenseError, ManifestError};

use super::{at_path, too_many, too_many_bytes};
use crate::commands::EditError;
use crate::error::{ClientError, ServerCode};
use crate::excel::ExcelError;
use crate::findings::FindingsError;
use crate::folder::FolderError;
use crate::grid::GridError;
use crate::origin::OriginError;
use crate::outline::OutlineError;
use crate::phrase::{Explain, Phrase};
use crate::report::pdf::PdfError;
use crate::reqif::{MAX_REQIF_BYTES, MAX_REQIF_OBJECTS, ReqifError};
use crate::updates::UpdateError;
use crate::versions::VersionError;
use crate::what_if::WhatIfError;
use crate::workspace::{MAX_SUBMIT_OPS, WorkspaceError};

impl Explain for EditError {
    fn phrase(&self) -> Phrase {
        match self {
            Self::RootKind => Phrase::new("edit-root-kind"),
            Self::UnknownLevel | Self::UnknownFactor | Self::UnknownFactorLevel => {
                Phrase::new("edit-unknown-rating")
            }
            Self::UnknownChoice => Phrase::new("edit-unknown-choice"),
            Self::Missing => Phrase::new("edit-missing"),
            Self::EmptyName => Phrase::new("edit-no-name"),
            Self::NoProperties => Phrase::new("model-asset-no-property"),
            Self::AssetInUse(threats) => Phrase::new("edit-asset-in-use").with("n", threats),
            Self::Outline(e) => e.phrase(),
            Self::BadCatalogRef => Phrase::new("edit-catalog-ref"),
            Self::Library(phrase) | Self::PresetDoesNotFit(phrase) => phrase.clone(),
            Self::FragmentCopyLimit { resource, max } => too_many(
                match *resource {
                    "nodes" => "many-tree-nodes",
                    "edges" => "many-links",
                    "fragment_depth" => "many-fragment-levels",
                    "step_conditions" => "many-conditions-of-one",
                    "step_mitigations" => "many-mitigations",
                    _ => "many-exclusions",
                },
                max,
            ),
            Self::AlreadyShared => Phrase::new("edit-already-shared"),
        }
    }
}

impl Explain for WorkspaceError {
    fn phrase(&self) -> Phrase {
        match self {
            Self::Model(e) => e.phrase(),
            Self::NothingToUndo => Phrase::new("workspace-nothing-to-undo"),
            Self::NothingToRedo => Phrase::new("workspace-nothing-to-redo"),
            Self::TooManyPending => Phrase::new("workspace-too-many-pending"),
            Self::TooLarge { ops, max } => Phrase::new("workspace-too-large")
                .with("n", ops)
                .with("max", max),
            Self::Desync { expected, found } => Phrase::new("workspace-out-of-step")
                .with("expected", expected)
                .with("found", found),
            Self::NothingPending => Phrase::new("workspace-nothing-pending"),
            Self::Suggestion(e) => e.phrase(),
        }
    }
}

impl Explain for WhatIfError {
    fn phrase(&self) -> Phrase {
        match self {
            Self::Edit(e) => e.phrase(),
            Self::Apply(e) => e.phrase(),
        }
    }
}

impl Explain for OutlineError {
    fn phrase(&self) -> Phrase {
        let line = |id, line: &usize| Phrase::new(id).with("line", line);
        match self {
            Self::Empty => Phrase::new("outline-empty"),
            Self::TooLong => Phrase::new("outline-too-long"),
            Self::RootIndented(n) => line("outline-root-indented", n),
            Self::SecondRoot(n) => line("outline-second-root", n),
            Self::UnderStep(n) => line("outline-under-step", n),
            Self::NoText(n) => line("outline-no-text", n),
            Self::LabelTooLong(n) => line("outline-label-too-long", n),
            Self::KindConflict(n) => line("outline-kind-conflict", n),
            Self::SharedRedefined(n) => line("outline-shared-redefined", n),
            Self::Cycle(n) => line("outline-cycle", n),
            Self::DuplicateChild(n) => line("outline-duplicate-child", n),
            Self::TooManyNodes { max } => too_many("many-tree-nodes", max),
            Self::UnknownNote(n) => line("outline-unknown-note", n),
            Self::DuplicateNote(n) => line("outline-duplicate-note", n),
            Self::NoteOnGate(n) => line("outline-note-on-gate", n),
            Self::NoteConflict(n) => line("outline-note-conflict", n),
            Self::UnknownItem(n) => line("outline-unknown-item", n),
            Self::UnknownAttackType(n) => line("outline-unknown-attack-type", n),
            Self::UnknownReference(n) => line("outline-unknown-reference", n),
        }
    }
}

impl Explain for GridError {
    fn phrase(&self) -> Phrase {
        match self {
            Self::ReadOnlyColumn => Phrase::new("grid-error-column-read-only"),
            Self::NotEditable => Phrase::new("grid-error-not-editable"),
            Self::NoAssetForThreat => Phrase::new("grid-error-no-asset"),
            Self::NothingToFill => Phrase::new("grid-error-nothing-to-fill"),
            Self::EmptyPaste => Phrase::new("grid-error-paste-empty"),
            Self::PasteTooLarge => Phrase::new("grid-error-paste-too-large"),
            Self::TooManyRows => Phrase::new("grid-error-paste-rows"),
            Self::TooManyCols => Phrase::new("grid-error-paste-columns"),
            Self::MalformedQuote { line } => Phrase::new("grid-error-quote").with("line", line),
            Self::EmptyName { row } => Phrase::new("grid-error-no-name").with("row", row),
            // The value is the cell the user just pasted, shown to find it.
            Self::UnknownRating { row, col, value } => Phrase::new("grid-error-rating")
                .with("row", row)
                .with("col", col)
                .with("value", value),
            Self::UnknownLink { row, col, value } => Phrase::new("grid-error-link")
                .with("row", row)
                .with("col", col)
                .with("value", value),
        }
    }
}

impl Explain for ExcelError {
    fn phrase(&self) -> Phrase {
        let because = |id, cause| Phrase::new(id).with_phrase("error", Phrase::Fixed(cause));
        match self {
            Self::TooLarge(cause) => because("excel-error-too-large", cause),
            Self::InvalidArchive(cause) => because("excel-error-not-a-workbook", cause),
            Self::NoSheets => Phrase::new("excel-error-no-sheets"),
            Self::SheetNotFound(sheet) => {
                Phrase::new("excel-error-no-such-sheet").with("sheet", sheet)
            }
            Self::WorksheetLimit(cause) => because("excel-error-sheet-too-large", cause),
            Self::SimulationRollback => Phrase::new("excel-error-rollback"),
            Self::TooManyOperations(max) => Phrase::new("excel-error-too-many").with("max", max),
        }
    }
}

impl Explain for FindingsError {
    fn phrase(&self) -> Phrase {
        Phrase::new(match self {
            Self::TooLarge => "findings-error-too-large",
            Self::TooMany => "findings-error-too-many",
            Self::NotUtf8 => "findings-error-not-utf8",
            Self::UnknownFormat => "findings-error-unknown",
            Self::NoTitle => "findings-error-no-title",
            Self::Empty => "findings-error-empty",
        })
    }
}

impl Explain for FolderError {
    fn phrase(&self) -> Phrase {
        match self {
            Self::Reviews(cause) => at_path("reviews/notes.json", Phrase::Fixed(cause)),
            Self::Io { path, source } => at_path(path, source.phrase()),
            Self::Locked { path } => at_path(path, Phrase::new("folder-locked")),
            Self::NotEmpty { path } => at_path(path, Phrase::new("folder-not-empty")),
            Self::AlreadyWorkspace { path } => {
                at_path(path, Phrase::new("folder-already-a-project"))
            }
            Self::NotAWorkspace { path } => at_path(path, Phrase::new("folder-not-a-project")),
            Self::Symlink { path } => at_path(path, Phrase::new("folder-symlink")),
            Self::TooDeep { path } => at_path(path, Phrase::new("folder-too-deep")),
            Self::TooLarge { path, max } => at_path(path, too_many_bytes("size-file", max)),
            Self::TooManyFiles { max } => too_many("many-files", max),
            Self::TooBig { max } => too_many_bytes("size-all-files", max),
            Self::Store(e) => e.phrase(),
            Self::Journal { problem } => {
                Phrase::new("folder-journal").with_phrase("error", problem.clone())
            }
        }
    }
}

impl Explain for VersionError {
    fn phrase(&self) -> Phrase {
        let id = |id| Phrase::new(id);
        match self {
            // The words of the git library.
            Self::Git { problem } => id("version-history").with("detail", problem),
            Self::Symlink { path } => at_path(path, id("folder-symlink")),
            Self::UnknownVersion { .. } => id("version-gone"),
            Self::BadName => id("version-bad-name"),
            Self::BaselineExists { .. } => id("version-baseline-exists"),
            Self::NoIdentity { .. } => id("version-no-methodology"),
            Self::OtherMethodology {
                recorded, current, ..
            } => id("version-other-methodology")
                .with("recorded", recorded)
                .with("current", current),
            Self::TooLarge { what, .. } => {
                id("version-too-large").with_phrase("error", what.clone())
            }
            Self::NotProjectFile { path, .. } => at_path(path, id("store-file-unknown")),
            Self::Store(e) => e.phrase(),
        }
    }
}

impl Explain for ReqifError {
    fn phrase(&self) -> Phrase {
        match self {
            Self::TooLarge => too_many_bytes("size-file", MAX_REQIF_BYTES),
            // The words of the XML library: a position and a token.
            Self::Xml(e) => Phrase::new("reqif-error-xml")
                .with("detail", e)
                .with("line", e.pos().row)
                .with("column", e.pos().col),
            Self::NotReqif => Phrase::new("reqif-error-not-reqif"),
            Self::TooManyObjects => too_many("many-objects", MAX_REQIF_OBJECTS),
            Self::RepeatedIdentifier(key) => {
                Phrase::new("reqif-error-identifier-twice").with("key", key)
            }
            Self::TooManyChanges(n) => Phrase::new("workspace-too-large")
                .with("n", n)
                .with("max", MAX_SUBMIT_OPS),
            Self::Refused(e) => Phrase::new("reqif-error-refused").with_phrase("error", e.phrase()),
        }
    }
}

impl Explain for PdfError {
    fn phrase(&self) -> Phrase {
        match self {
            Self::Font => Phrase::new("pdf-error-font"),
            Self::Write(detail) => Phrase::new("pdf-error-write").with("detail", detail),
        }
    }
}

impl Explain for OriginError {
    fn phrase(&self) -> Phrase {
        Phrase::new(match self {
            Self::InvalidUrl => "origin-error-url",
            Self::Mismatch => "origin-error-other-server",
        })
    }
}

impl Explain for UpdateError {
    fn phrase(&self) -> Phrase {
        let because = |id, error: Phrase| Phrase::new(id).with_phrase("error", error);
        match self {
            Self::NotHttps => Phrase::new("update-error-not-https"),
            Self::Fetch(reason) => because("update-error-unreachable", reason.clone()),
            Self::Status(status) => Phrase::new("update-error-status").with("status", status),
            Self::NotAManifest => Phrase::new("update-error-no-manifest"),
            Self::Manifest(e) => because("update-error-manifest", e.phrase()),
            Self::DownloadMismatch => Phrase::new("update-error-mismatch"),
            Self::Download(reason) => because("update-error-download", reason.clone()),
            Self::Disk(reason) => because("update-error-disk", reason.clone()),
        }
    }
}

impl Explain for ManifestError {
    fn phrase(&self) -> Phrase {
        match self {
            Self::TooLarge => "update manifest is too large".into(),
            Self::Malformed => "update manifest is malformed".into(),
            Self::UnsupportedVersion(version) => {
                Phrase::new("store-newer-format").with("version", version)
            }
            Self::UnknownKey => "update manifest is signed by an unknown key".into(),
            Self::BadSignature => "update manifest signature is not valid".into(),
            Self::Invalid(cause) => Phrase::Fixed(cause),
            Self::DownloadMismatch => "the download does not match the manifest".into(),
            Self::Signing => "signing failed".into(),
        }
    }
}

impl Explain for LicenseError {
    fn phrase(&self) -> Phrase {
        match self {
            Self::TooLarge => "license file is too large".into(),
            Self::Malformed => "license file is malformed".into(),
            Self::UnsupportedVersion(version) => {
                Phrase::new("store-newer-format").with("version", version)
            }
            Self::UnknownKey => "license is signed by an unknown key".into(),
            Self::BadSignature => "license signature is not valid".into(),
            Self::Invalid(cause) => {
                Phrase::new("license-content").with_phrase("error", Phrase::Fixed(cause))
            }
            Self::BadKeyList(cause) => {
                Phrase::new("license-key-list").with_phrase("error", Phrase::Fixed(cause))
            }
            Self::Signing => "signing failed".into(),
        }
    }
}

impl Explain for TlsError {
    fn phrase(&self) -> Phrase {
        match self {
            Self::NoRoots => "the system has no trusted root certificates".into(),
            Self::Setup(detail) => Phrase::new("tls-setup").with("detail", detail),
        }
    }
}

impl Explain for AuthError {
    fn phrase(&self) -> Phrase {
        use AuthError as E;
        // The English catalog shows the exact reason, which is technical; the
        // other languages say what it means for the user.
        let because = |id, detail: &str| Phrase::new(id).with("detail", detail);
        let text = self.to_string();
        match self {
            E::LoginRequired => Phrase::new("client-login-required"),
            E::Timeout => because("auth-timeout", &text),
            E::Http(_) => because("auth-network", &text),
            E::Idp(reason) => because("auth-refused", reason),
            E::Store(reason) => because("auth-store", reason),
            E::Expired | E::NotYetValid => because("auth-clock", &text),
            E::Malformed
            | E::TooLarge
            | E::UnsupportedAlgorithm
            | E::BadSignature
            | E::UnknownKey
            | E::BadKey
            | E::Claim(_)
            | E::WrongIssuer
            | E::WrongAudience
            | E::DpopRequired
            | E::Dpop(_)
            | E::Replay
            | E::StateMismatch
            | E::Protocol => because("auth-answer", &text),
        }
    }
}

/// The message for a refusal of the server. The server writes English, and
/// often says more than its code (who holds the lock, which change), so the
/// English catalog shows that text; the other languages have a sentence for
/// each code.
fn server_message(code: &ServerCode) -> &'static str {
    use ServerCode as C;
    match code {
        C::LockHeld => "server-lock-held",
        C::NotLocked | C::LockInvalid => "server-lock-lost",
        C::StaleBase { .. } => "server-stale-base",
        C::MalformedOp => "server-malformed-change",
        C::RejectedOp => "server-rejected-change",
        C::Busy => "server-busy",
        C::UnknownProject => "server-unknown-project",
        C::NotAdmin => "server-not-admin",
        C::LicenseExpired => "server-license-expired",
        C::LicenseSeatsFull => "server-license-seats",
        C::Unavailable => "server-unavailable",
        C::InvalidCredentials => "server-credentials",
        C::Throttled { .. } => "server-throttled",
        C::WeakPassword => "server-weak-password",
        C::InvalidUsername => "server-invalid-username",
        C::UnknownUser => "server-unknown-user",
        C::UserExists => "server-user-exists",
        C::LastAdmin => "server-last-admin",
        C::PasswordLoginOff => "server-password-login-off",
        C::NoCompanyLogin => "server-no-company-login",
        C::QuotaExceeded => "server-quota",
        C::IncompatibleClient => "server-incompatible",
        C::Other(code) => match code.as_str() {
            "not_authorized" => "server-not-authorized",
            "unknown_methodology" => "server-unknown-methodology",
            "invalid_display_name" => "server-invalid-display-name",
            "unknown_session" => "server-unknown-session",
            "account_limit" => "server-account-limit",
            "no_event_log" => "server-no-event-log",
            "shutting_down" => "server-shutting-down",
            _ => "server-other",
        },
    }
}

impl Explain for ClientError {
    fn phrase(&self) -> Phrase {
        match self {
            Self::LoginRequired => Phrase::new("client-login-required"),
            Self::Server { code, message } => Phrase::new(server_message(code))
                .with("message", message)
                .with(
                    "code",
                    match code {
                        ServerCode::Other(code) => code,
                        _ => "",
                    },
                ),
            Self::Transport(reason) => {
                Phrase::new("client-network").with_phrase("error", reason.clone())
            }
            Self::Protocol(reason) => {
                Phrase::new("client-protocol").with_phrase("error", reason.clone())
            }
            Self::EngineMismatch { server, client } => Phrase::new("client-other-engine")
                .with("server", server)
                .with("client", client),
        }
    }
}
