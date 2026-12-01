//! The update check of the GPUI app (job 233): runs the futures of
//! `aegis_client::update_panel::UpdatePanel` on the tokio runtime and hands
//! their results back on [`Updates::pump`]. Nothing checks on its own: no
//! timer, no check when made or when a page opens; the installer is never
//! run.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};

use aegis_client::update_panel::{AddressError, UpdatePanel};
use aegis_client::updates::{UpdateError, UpdateStatus};
use gpui::Context;

/// A finished check or download, sent from the runtime.
enum Done {
    Checked(Result<UpdateStatus, UpdateError>),
    Downloaded(Result<PathBuf, UpdateError>),
}

/// The update panel of one app window, and the runtime that runs its
/// requests.
pub struct Updates {
    panel: UpdatePanel,
    runtime: Option<tokio::runtime::Handle>,
    tx: Sender<Done>,
    rx: Receiver<Done>,
}

impl Updates {
    /// The panel, idle. Without a runtime nothing can be checked.
    pub fn new(panel: UpdatePanel, runtime: Option<tokio::runtime::Handle>) -> Self {
        let (tx, rx) = channel();
        Self {
            panel,
            runtime,
            tx,
            rx,
        }
    }

    /// The panel's state.
    #[must_use]
    pub fn panel(&self) -> &UpdatePanel {
        &self.panel
    }

    /// Whether a runtime is there to run a check.
    #[must_use]
    pub fn has_runtime(&self) -> bool {
        self.runtime.is_some()
    }

    /// Replaces the panel (tests use one with their own keys).
    pub fn set_panel(&mut self, panel: UpdatePanel, cx: &mut Context<Self>) {
        self.panel = panel;
        cx.notify();
    }

    /// Stores a new update address.
    ///
    /// # Errors
    ///
    /// [`AddressError`], see `UpdatePanel::set_address`.
    pub fn set_address(&mut self, url: &str, cx: &mut Context<Self>) -> Result<(), AddressError> {
        let result = self.panel.set_address(url);
        cx.notify();
        result
    }

    /// Starts a check when there is a runtime and an address; the result
    /// arrives on [`Updates::pump`].
    pub fn check(&mut self, cx: &mut Context<Self>) {
        let Some(runtime) = &self.runtime else {
            return;
        };
        let Some(fut) = self.panel.start_check() else {
            return;
        };
        let tx = self.tx.clone();
        runtime.spawn(async move {
            let r = fut.await;
            let _ = tx.send(Done::Checked(r));
        });
        cx.notify();
    }

    /// Starts the download of the offered release; the result arrives on
    /// [`Updates::pump`]. The saved file is never run.
    pub fn download(&mut self, cx: &mut Context<Self>) {
        let Some(runtime) = &self.runtime else {
            return;
        };
        let Some(fut) = self.panel.start_download() else {
            return;
        };
        let tx = self.tx.clone();
        runtime.spawn(async move {
            let r = fut.await;
            let _ = tx.send(Done::Downloaded(r));
        });
        cx.notify();
    }

    /// Records every finished check and download.
    pub fn pump(&mut self, cx: &mut Context<Self>) {
        let mut any = false;
        while let Ok(done) = self.rx.try_recv() {
            match done {
                Done::Checked(r) => self.panel.finish_check(r),
                Done::Downloaded(r) => self.panel.finish_download(r),
            }
            any = true;
        }
        if any {
            cx.notify();
        }
    }
}
