//! The update check as a panel, with no server session (job 233).
//!
//! [`UpdatePanel`] holds the update address (from the settings file, or from
//! `AEGIS_UPDATE_URL`, which wins), hands out the check and the download as
//! futures for the caller to run, records their results and turns its state
//! into translated lines. It draws nothing and spawns nothing, so any
//! toolkit can show it.
//!
//! Trust still rests on the signed manifest: the check and the download are
//! the ones in [`crate::updates`] (ADR 0042, ADR 0048). Two rules hold here:
//! no address, no request (an air gapped site sets none and
//! [`UpdatePanel::start_check`] gives no future); and nothing is run, the
//! user starts the saved installer.

use std::fmt;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;

use aegis_auth::http::{HyperClient, is_loopback_url};

use crate::i18n::Catalog;
use crate::phrase::{Explain as _, Phrase};
use crate::settings::Settings;
use crate::updates::{DownloadDir, UpdateChecker, UpdateError, UpdateOffer, UpdateStatus};

/// Whether `url` may be stored as the update address: empty (no checks),
/// `https://`, or `http://` to a loopback host. The same rule as
/// [`crate::updates::fetch_manifest`].
#[must_use]
pub fn address_allowed(url: &str) -> bool {
    url.is_empty()
        || url.starts_with("https://")
        || (url.starts_with("http://") && is_loopback_url(url))
}

/// Where the update check and download stand.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdatePhase {
    /// Nothing asked yet, or a new address was set.
    Idle,
    /// The manifest is being fetched and checked.
    Checking,
    /// This release is the newest.
    UpToDate,
    /// A newer release exists, but not for this computer.
    NoBuild {
        /// The newer release.
        release: String,
    },
    /// A newer release is ready to download.
    Available(UpdateOffer),
    /// The installer is being downloaded.
    Downloading(UpdateOffer),
    /// The installer was saved and matches the signed manifest.
    Downloaded {
        /// The release that was downloaded.
        offer: UpdateOffer,
        /// Where the installer is.
        path: PathBuf,
    },
    /// The check failed; the text of the [`UpdateError`].
    CheckFailed(Phrase),
    /// The download failed; it may be tried again.
    DownloadFailed {
        /// The release that failed to download.
        offer: UpdateOffer,
        /// The text of the [`UpdateError`].
        error: Phrase,
    },
}

/// Why a new update address was not stored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AddressError {
    /// `AEGIS_UPDATE_URL` is set and wins over the settings file.
    FromEnvironment,
    /// The address is not `https://` (or loopback `http://`).
    NotHttps,
    /// A check or download is running.
    Busy,
    /// The settings file could not be written; the I/O error text.
    Save(Phrase),
}

impl AddressError {
    /// The message in the user's language.
    #[must_use]
    pub fn message(&self, catalog: &Catalog) -> String {
        match self {
            AddressError::FromEnvironment => catalog.tr("app-settings-update-address-from-env"),
            AddressError::NotHttps => catalog.tr("app-settings-update-address-not-https"),
            AddressError::Busy => catalog.tr("app-settings-update-address-busy"),
            AddressError::Save(e) => catalog.tr_with(
                "app-settings-update-address-save-failed",
                &[("error", &e.text_in(catalog))],
            ),
        }
    }
}

/// The running update check, boxed so it owns everything it uses.
pub type CheckFuture =
    Pin<Box<dyn Future<Output = Result<UpdateStatus, UpdateError>> + Send + 'static>>;

/// The running download, boxed so it owns everything it uses.
pub type DownloadFuture =
    Pin<Box<dyn Future<Output = Result<PathBuf, UpdateError>> + Send + 'static>>;

/// The update check state for one window: the address, the phase and the
/// parts needed to start a check or a download.
pub struct UpdatePanel {
    address: String,
    from_env: bool,
    settings_path: Option<PathBuf>,
    checker: Arc<UpdateChecker>,
    http: Arc<HyperClient>,
    dir: DownloadDir,
    phase: UpdatePhase,
}

impl fmt::Debug for UpdatePanel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("UpdatePanel")
            .field("address", &self.address)
            .field("from_env", &self.from_env)
            .field("settings_path", &self.settings_path)
            .field("dir", &self.dir)
            .field("phase", &self.phase)
            .finish_non_exhaustive()
    }
}

impl UpdatePanel {
    /// A panel for this build. The address is `env_url` when it is not
    /// empty (and then locked), else the settings file's `update_url`, else
    /// empty. Downloads go to `env_dir` when given, else the user's
    /// Downloads folder. No network, no runtime needed.
    #[must_use]
    pub fn new(
        settings_path: Option<PathBuf>,
        env_url: Option<String>,
        env_dir: Option<PathBuf>,
    ) -> Self {
        let env_url = env_url
            .map(|u| u.trim().to_owned())
            .filter(|u| !u.is_empty());
        let from_env = env_url.is_some();
        let address = env_url.unwrap_or_else(|| {
            settings_path
                .as_deref()
                .map(|p| Settings::load(p).update_url.trim().to_owned())
                .unwrap_or_default()
        });
        let dir = env_dir
            .filter(|d| !d.as_os_str().is_empty())
            .map_or_else(DownloadDir::for_this_user, DownloadDir::Folder);
        UpdatePanel {
            address,
            from_env,
            settings_path,
            checker: Arc::new(UpdateChecker::for_this_build()),
            http: Arc::new(HyperClient::new()),
            dir,
            phase: UpdatePhase::Idle,
        }
    }

    /// [`UpdatePanel::new`] with `AEGIS_UPDATE_URL` and `AEGIS_UPDATE_DIR`
    /// (empty means unset).
    #[must_use]
    pub fn for_this_user(settings_path: Option<PathBuf>) -> Self {
        let env_url = std::env::var("AEGIS_UPDATE_URL")
            .ok()
            .filter(|u| !u.is_empty());
        let env_dir = std::env::var_os("AEGIS_UPDATE_DIR")
            .filter(|d| !d.is_empty())
            .map(PathBuf::from);
        Self::new(settings_path, env_url, env_dir)
    }

    /// A panel with explicit parts (tests, tools): no settings file, not
    /// from the environment.
    #[must_use]
    pub fn with_parts(address: &str, checker: Arc<UpdateChecker>, dir: DownloadDir) -> Self {
        UpdatePanel {
            address: address.trim().to_owned(),
            from_env: false,
            settings_path: None,
            checker,
            http: Arc::new(HyperClient::new()),
            dir,
            phase: UpdatePhase::Idle,
        }
    }

    /// Uses `http` for the check and the download (a test certificate
    /// authority, for example).
    #[must_use]
    pub fn with_http(mut self, http: Arc<HyperClient>) -> Self {
        self.http = http;
        self
    }

    /// The update address; empty for none.
    #[must_use]
    pub fn address(&self) -> &str {
        &self.address
    }

    /// Whether the address comes from `AEGIS_UPDATE_URL` (and is locked).
    #[must_use]
    pub fn address_from_env(&self) -> bool {
        self.from_env
    }

    /// Where the check and download stand.
    #[must_use]
    pub fn phase(&self) -> &UpdatePhase {
        &self.phase
    }

    /// Whether a check or a download is running.
    #[must_use]
    pub fn busy(&self) -> bool {
        matches!(
            self.phase,
            UpdatePhase::Checking | UpdatePhase::Downloading(_)
        )
    }

    /// Whether a check may start: an address is set and nothing runs.
    #[must_use]
    pub fn can_check(&self) -> bool {
        !self.address.is_empty() && !self.busy()
    }

    /// Whether a download may start: an offer is waiting, or the last
    /// download failed.
    #[must_use]
    pub fn can_download(&self) -> bool {
        matches!(
            self.phase,
            UpdatePhase::Available(_) | UpdatePhase::DownloadFailed { .. }
        )
    }

    /// The release on offer, if any.
    #[must_use]
    pub fn offer(&self) -> Option<&UpdateOffer> {
        match &self.phase {
            UpdatePhase::Available(offer)
            | UpdatePhase::Downloading(offer)
            | UpdatePhase::Downloaded { offer, .. }
            | UpdatePhase::DownloadFailed { offer, .. } => Some(offer),
            _ => None,
        }
    }

    /// The saved installer, once downloaded.
    #[must_use]
    pub fn downloaded(&self) -> Option<&Path> {
        match &self.phase {
            UpdatePhase::Downloaded { path, .. } => Some(path),
            _ => None,
        }
    }

    /// Stores a new address (trimmed) in the settings file, keeping its
    /// other settings, and forgets the old offer. Empty turns checks off.
    ///
    /// # Errors
    ///
    /// [`AddressError`]: the address is locked by the environment, a check
    /// or download runs, it is not `https://`, or the file could not be
    /// written (the old address is kept).
    pub fn set_address(&mut self, url: &str) -> Result<(), AddressError> {
        let url = url.trim();
        if self.from_env {
            return Err(AddressError::FromEnvironment);
        }
        if self.busy() {
            return Err(AddressError::Busy);
        }
        if !address_allowed(url) {
            return Err(AddressError::NotHttps);
        }
        if let Some(path) = &self.settings_path {
            let mut settings = Settings::load(path);
            url.clone_into(&mut settings.update_url);
            settings
                .save(path)
                .map_err(|e| AddressError::Save(e.phrase()))?;
        }
        url.clone_into(&mut self.address);
        self.phase = UpdatePhase::Idle;
        Ok(())
    }

    /// Starts a check: `None` when there is no address or something runs,
    /// so no address means no request. The caller runs the future and
    /// passes its result to [`UpdatePanel::finish_check`].
    pub fn start_check(&mut self) -> Option<CheckFuture> {
        if !self.can_check() {
            return None;
        }
        self.phase = UpdatePhase::Checking;
        let (checker, http, url) = (
            Arc::clone(&self.checker),
            Arc::clone(&self.http),
            self.address.clone(),
        );
        Some(Box::pin(
            async move { checker.check_url(&*http, &url).await },
        ))
    }

    /// Records the result of a check. Ignored unless a check is running.
    pub fn finish_check(&mut self, result: Result<UpdateStatus, UpdateError>) {
        if self.phase != UpdatePhase::Checking {
            return;
        }
        self.phase = match result {
            Ok(UpdateStatus::UpToDate) => UpdatePhase::UpToDate,
            Ok(UpdateStatus::NoBuildForThisPlatform { release }) => {
                UpdatePhase::NoBuild { release }
            }
            Ok(UpdateStatus::Available(offer)) => UpdatePhase::Available(offer),
            Err(e) => UpdatePhase::CheckFailed(e.phrase()),
        };
    }

    /// Starts the download of the offered release: `None` unless one is
    /// offered. The caller runs the future and passes its result to
    /// [`UpdatePanel::finish_download`]. Nothing is run afterwards.
    pub fn start_download(&mut self) -> Option<DownloadFuture> {
        if !self.can_download() {
            return None;
        }
        let offer = self.offer()?.clone();
        self.phase = UpdatePhase::Downloading(offer.clone());
        let (http, dir) = (Arc::clone(&self.http), self.dir.clone());
        Some(Box::pin(async move {
            offer.download(&*http, &dir, |_| {}).await
        }))
    }

    /// Records the result of a download. Ignored unless one is running.
    pub fn finish_download(&mut self, result: Result<PathBuf, UpdateError>) {
        let UpdatePhase::Downloading(offer) = &self.phase else {
            return;
        };
        let offer = offer.clone();
        self.phase = match result {
            Ok(path) => UpdatePhase::Downloaded { offer, path },
            Err(e) => UpdatePhase::DownloadFailed {
                offer,
                error: e.phrase(),
            },
        };
    }

    /// The panel's text in the user's language: this version, the address,
    /// then where the check stands.
    #[must_use]
    pub fn lines(&self, catalog: &Catalog) -> Vec<String> {
        let mut lines = vec![catalog.tr_with(
            "app-settings-update-version",
            &[("version", env!("CARGO_PKG_VERSION"))],
        )];
        if self.address.is_empty() {
            lines.push(catalog.tr("app-settings-update-no-address"));
        } else {
            lines.push(catalog.tr_with(
                "app-settings-update-address-line",
                &[("address", &self.address)],
            ));
            if self.from_env {
                lines.push(catalog.tr("app-settings-update-from-env"));
            }
        }
        let mb = |offer: &UpdateOffer| offer.bytes().div_ceil(1_000_000).to_string();
        match &self.phase {
            UpdatePhase::Idle => {}
            UpdatePhase::Checking => lines.push(catalog.tr("app-settings-update-checking")),
            UpdatePhase::UpToDate => lines.push(catalog.tr("app-settings-update-up-to-date")),
            UpdatePhase::NoBuild { release } => {
                lines.push(catalog.tr_with("app-settings-update-no-build", &[("release", release)]))
            }
            UpdatePhase::Available(offer) => {
                lines.push(catalog.tr_with(
                    "app-settings-update-available",
                    &[("release", &offer.release), ("mb", &mb(offer))],
                ));
                if !offer.notes.is_empty() {
                    let notes: String = offer.notes.chars().take(300).collect();
                    lines.push(catalog.tr_with("app-settings-update-notes", &[("notes", &notes)]));
                }
            }
            UpdatePhase::Downloading(offer) => lines.push(catalog.tr_with(
                "app-settings-update-downloading",
                &[("release", &offer.release), ("mb", &mb(offer))],
            )),
            UpdatePhase::Downloaded { path, .. } => {
                let path = path.display().to_string();
                lines.push(catalog.tr_with("app-settings-update-downloaded", &[("path", &path)]));
                lines.push(catalog.tr("app-settings-update-never-runs"));
            }
            UpdatePhase::CheckFailed(error) => lines.push(catalog.tr_with(
                "app-settings-update-check-failed",
                &[("error", &error.text_in(catalog))],
            )),
            UpdatePhase::DownloadFailed { error, .. } => lines.push(catalog.tr_with(
                "app-settings-update-download-failed",
                &[("error", &error.text_in(catalog))],
            )),
        }
        lines
    }
}
