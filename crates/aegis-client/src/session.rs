//! The client's brain: one task that owns the open project.
//!
//! [`Session`] is a handle; the work happens in one actor task (rule C1)
//! that owns the [`Workspace`], the lease, and the selection. A UI sends
//! [`Command`]s through a bounded channel and reads immutable
//! [`ViewModel`] snapshots from a `watch` channel, so the UI thread never
//! waits for the network and the actor never waits for the UI.
//!
//! # Rule: the actor never awaits the network inline
//!
//! Every network call runs in its own short task and reports back through an
//! internal channel as an `Internal` event. So while a save is in flight,
//! the actor still applies the user's next edit in the same millisecond
//! (optimistic editing) and still answers commands.
//!
//! Events carry an **epoch**. Opening, closing, or resyncing a project starts
//! a new epoch, and events from an older one are dropped, so a late answer
//! can never touch a project it was not meant for.
//!
//! # Modes
//!
//! ```text
//!             BeginEdit: acquire lease          lease lost / released
//!  ReadOnly ─────────────────────────► Editing ───────────────────────► ReadOnly
//!     ▲  every `version_check`: is there    │ the lease is checked by the
//!     │  a newer version? (notice only)     │ renewal and by every save
//!     └──────────────────────────────────┴──── resync (reload) on any doubt
//! ```
//!
//! There is no live stream (decision D23). A read-only user sees the project
//! as last loaded; now and then the client asks the server for the newest
//! sequence number and, if it is ahead, raises a "newer version" flag that
//! the UI turns into a reload offer. The editor is the only writer, so it
//! needs no stream: a lost lease shows in the answer to a renewal or a save.
//! After the project opens and after every confirmed batch the client asks
//! the server for its own risk numbers (`GetRisks`) to check against its
//! engine.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use aegis_auth::layer::CredentialProvider;
use aegis_model::{
    AssetId, ClaimId, ComponentId, ControlId, DamageId, DataFlowId, ElementId, GhostPreview,
    GoalId, InterfaceId, Methodology, OpCodec, Project, SuggestionId, SuggestionItem, ThreatId,
    TreeId, TrustBoundaryId,
};
use aegis_proto as pb;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::JoinHandle;
use tokio::time::Instant;

use crate::commands::{Command, Edit};
use crate::connection::{Connection, ServerInfo};
use crate::error::{ClientError, ServerCode};
use crate::exclusion::{plural_s, risk_changes};
use crate::i18n::{Catalog, Language, shared};
use crate::pages;
use crate::phrase::{Explain as _, Phrase};
use crate::report::{
    EvidenceRevision, ExportKind, FigureAttachment, ReportContext, ReportOptions, ReportProfile,
    export_bytes, export_evidence_bytes,
};
use crate::sample::sample_ops;
use crate::state::{
    AiSettingsView, BaselineRow, ConnectionView, EditRow, HistoryRow, LeaveView, LicenseView, Me,
    MembershipRow, Mode, Notice, NoticeAction, NumbersCheck, PageData, ProjectEntry, ProjectView,
    ServerSettingsView, Severity, SyncView, UserRow, ViewModel,
};
use crate::suggest::{SuggestionAction, SuggestionPlace};
use crate::time::format_ms_lang;
use crate::undo_label::Label;
use crate::updates::{UpdateChecker, UpdateError, UpdateOffer, UpdateStatus};
use crate::view::{
    AdminAction, DraftKind, Page, UiState, inspector, page_descriptions, risks_differ, shown_tree,
    threat_rows, tree_view_cached, use_server_risks,
};
use crate::workspace::{BatchMetadata, Origin, Replica, Workspace, WorkspaceError};

mod company_library;
use company_library::{CompanyEvent, CompanyLibrary};

/// Most notices kept.
const MAX_NOTICES: usize = 5;
/// Commands queued from the UI before it must wait (R4).
const COMMAND_QUEUE: usize = 256;
/// Events queued from tasks before they must wait (R4).
const EVENT_QUEUE: usize = 256;

/// Called after a logout, so the UI can forget the credentials (the session
/// does not know what kind they are).
#[derive(Clone)]
pub struct LogOutHook(pub Arc<dyn Fn() + Send + Sync>);

impl std::fmt::Debug for LogOutHook {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("LogOutHook")
    }
}

/// Tunables.
#[derive(Clone, Debug)]
pub struct SessionConfig {
    /// Who the user is, for provenance and display. Replaced by the
    /// server's answer to `WhoAmI` once connected.
    pub user: String,
    /// The language of the notices, dates and labels in the view model.
    pub language: Language,
    /// Wall clock in milliseconds since the epoch.
    pub clock_ms: fn() -> u64,
    /// Wait before reconnecting or retrying a save.
    pub retry_delay: Duration,
    /// Which protocol to speak.
    pub transport: crate::transport::TransportKind,
    /// Called after [`Command::LogOut`].
    pub on_log_out: Option<LogOutHook>,
    /// How often a read-only client asks whether the project has a newer
    /// version on the server.
    pub version_check: Duration,
    /// Where the signed update manifest is. Empty: no address is set.
    pub update_url: String,
    /// Checks the manifest against the update keys of this build.
    pub update_checker: Arc<UpdateChecker>,
    /// Where a downloaded installer is saved (job 054).
    pub update_dir: crate::updates::DownloadDir,
    /// The HTTP client for update checks and downloads. Tests give it a
    /// client that trusts a test certificate authority.
    pub update_http: Arc<aegis_auth::http::HyperClient>,
}

impl SessionConfig {
    /// Defaults for `user`: system clock, 2 s retry delay, 30 s version
    /// check, the default transport for the server address (decided at
    /// start).
    #[must_use]
    pub fn new(user: &str) -> Self {
        SessionConfig {
            user: user.to_owned(),
            language: Language::default(),
            clock_ms: system_clock_ms,
            retry_delay: Duration::from_secs(2),
            transport: crate::transport::TransportKind::Grpc,
            on_log_out: None,
            version_check: Duration::from_secs(30),
            update_url: String::new(),
            update_checker: Arc::new(UpdateChecker::for_this_build()),
            update_dir: crate::updates::DownloadDir::for_this_user(),
            update_http: Arc::new(aegis_auth::http::HyperClient::new()),
        }
    }

    /// The same, with a chosen transport.
    #[must_use]
    pub fn with_transport(mut self, kind: crate::transport::TransportKind) -> Self {
        self.transport = kind;
        self
    }
}

/// How many events the administration page loads.
const EVENT_ROWS: u32 = 200;

/// How many recent changes the history page shows.
const HISTORY_ROWS: u32 = 200;

fn unix_secs() -> u64 {
    system_clock_ms() / 1000
}

fn system_clock_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// Outcome of draining pending edits before closing or shutting down a session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DrainOutcome {
    /// Every pending edit was accepted by the server and the lease was released.
    Committed,
    /// Pending edits could not be committed before the drain ended (server
    /// rejection, lost lease, or timeout).
    Incomplete {
        /// Number of uncommitted batches still queued when the drain ended.
        pending: usize,
        /// Why the drain could not complete, in the session's language.
        reason: String,
    },
}

struct DrainRequest {
    timeout: Duration,
    reply: oneshot::Sender<DrainOutcome>,
}

/// A handle to a running session.
#[derive(Clone)]
pub struct Session {
    commands: mpsc::Sender<QueuedCommand>,
    drain: mpsc::Sender<DrainRequest>,
    view: watch::Receiver<Arc<ViewModel>>,
    /// Commands sent so far, shared by every clone; locked around each send
    /// so tickets follow channel order.
    tickets: Arc<std::sync::Mutex<u64>>,
}

impl Session {
    /// Starts a session against `url`. Returns at once; connecting happens
    /// in the background and shows up in the view model.
    ///
    /// Must be called inside a tokio runtime.
    pub fn start<P: CredentialProvider>(
        url: &str,
        provider: Arc<P>,
        config: SessionConfig,
    ) -> (Session, JoinHandle<()>) {
        let (commands, command_rx) = mpsc::channel(COMMAND_QUEUE);
        let (drain, drain_rx) = mpsc::channel(4);
        let (events, event_rx) = mpsc::channel(EVENT_QUEUE);
        let initial = Arc::new(ViewModel {
            revision: 0,
            handled: 0,
            connection: ConnectionView::Connecting,
            projects: Vec::new(),
            project: None,
            notices: Vec::new(),
            user: config.user.clone(),
            me: None,
            users: Vec::new(),
            admin_text: None,
            settings: None,
            ai: None,
            events: Vec::new(),
            events_error: None,
            sessions: Vec::new(),
            memberships: Vec::new(),
            memberships_error: None,
            membership_error: None,
        });
        let (view_tx, view) = watch::channel(initial);
        let actor = Actor {
            url: url.to_owned(),
            provider,
            config,
            conn: None,
            info: None,
            server_risks: None,
            verified: None,
            distrusted: None,
            commands: command_rx,
            drain_rx,
            drain: None,
            exiting: false,
            events,
            event_rx,
            view_tx,
            revision: 0,
            connection: ConnectionView::Connecting,
            projects: Vec::new(),
            open: None,
            notices: VecDeque::new(),
            next_notice: 1,
            epoch: 0,
            saving: None,
            renew: None,
            check: None,
            me: None,
            admin_wanted: false,
            users: Vec::new(),
            admin_text: None,
            settings: None,
            ai: None,
            audit_rows: Vec::new(),
            events_error: None,
            session_rows: Vec::new(),
            memberships: Vec::new(),
            memberships_error: None,
            membership_error: None,
            offered: None,
            downloading: false,
            handled: 0,
            replica_rev: 0,
            leave_failed: None,
            review_writes: Default::default(),
            company_writing: false,
        };
        let task = tokio::spawn(actor.run());
        (
            Session {
                commands,
                drain,
                view,
                tickets: Arc::new(std::sync::Mutex::new(0)),
            },
            task,
        )
    }

    /// Drains any in-flight and queued edits up to `timeout`, releases the edit
    /// lease if held, and shuts down the session actor.
    pub async fn drain_and_shutdown(&self, timeout: Duration) -> DrainOutcome {
        let (reply, done) = oneshot::channel();
        if self
            .drain
            .send(DrainRequest { timeout, reply })
            .await
            .is_err()
        {
            return DrainOutcome::Committed;
        }
        done.await.unwrap_or(DrainOutcome::Committed)
    }

    /// Sends a command. Never blocks: if the queue is full (the actor is far
    /// behind) the command is refused and the UI may try again.
    ///
    /// # Errors
    ///
    /// The command back, if the queue is full or the session has stopped.
    pub fn send(&self, command: Command) -> Result<(), Command> {
        self.send_ticket(command, None).map(|_| ())
    }

    /// Queues a review command for the exact revision the caller displayed.
    ///
    /// # Errors
    /// Returns the command if the queue cannot accept it.
    pub fn send_review_at(&self, command: Command, revision: (u64, u64)) -> Result<(), Command> {
        self.send_ticket(command, Some(revision)).map(|_| ())
    }

    fn send_ticket(
        &self,
        command: Command,
        review: Option<ReviewRevision>,
    ) -> Result<u64, Command> {
        let view = self.view();
        let review = review.or_else(|| {
            view.project
                .as_ref()
                .map(|p| (p.review_epoch, p.confirmed_seq))
        });
        let mut tickets = self
            .tickets
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        self.commands
            .try_send((command, review))
            .map_err(|e| e.into_inner().0)?;
        *tickets += 1;
        Ok(*tickets)
    }

    /// Sends a command and waits, up to `timeout`, for a view that shows it
    /// was handled (`handled` reaches its ticket). Returns the last view
    /// seen, which may predate the command if the time ran out.
    ///
    /// For UI threads only: it blocks the calling thread, polling every
    /// millisecond, so it must not be called on a tokio worker (use
    /// `spawn_blocking` from async code).
    ///
    /// # Errors
    ///
    /// The command back, as [`send`](Self::send).
    pub fn send_and_wait(
        &self,
        command: Command,
        timeout: Duration,
    ) -> Result<Arc<ViewModel>, Command> {
        let ticket = self.send_ticket(command, None)?;
        let deadline = std::time::Instant::now() + timeout;
        loop {
            let view = self.view();
            if view.handled >= ticket || std::time::Instant::now() >= deadline {
                return Ok(view);
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// The latest view model.
    #[must_use]
    pub fn view(&self) -> Arc<ViewModel> {
        Arc::clone(&self.view.borrow())
    }

    /// A receiver that wakes on every change.
    #[must_use]
    pub fn subscribe(&self) -> watch::Receiver<Arc<ViewModel>> {
        self.view.clone()
    }
}

// ---------------------------------------------------------------------------
// Internals.
// ---------------------------------------------------------------------------

struct Lease {
    token: String,
    last_ok: Instant,
    length: Duration,
}

type ReviewRevision = (u64, u64);
type ReviewWrite = (u64, Option<u64>);
type ReviewRecord = Result<Arc<crate::review::ReviewSnapshot>, String>;
type QueuedCommand = (Command, Option<ReviewRevision>);

#[derive(Default)]
struct Reviews {
    snapshot: Option<ReviewRecord>,
    write_result: Option<(u64, Result<(), String>)>,
    generation: u64,
    loading: bool,
    current: bool,
}

impl Reviews {
    fn can_add(&self) -> bool {
        matches!(&self.snapshot, Some(Ok(snapshot)) if snapshot.can_add)
    }

    fn refresh(&mut self, invalidate_horizon: bool) {
        if invalidate_horizon
            && let Some(Ok(snapshot)) = &mut self.snapshot
            && snapshot.change_through_seq.is_some()
        {
            Arc::make_mut(snapshot).change_through_seq = None;
        }
        self.generation += 1;
        self.current = false;
    }
}

struct Open {
    epoch: u64,
    id: String,
    entry: ProjectEntry,
    codec: OpCodec,
    ws: Workspace,
    /// The project as last downloaded, on open or reload. Copied once per
    /// download and shared with every view.
    snapshot: Arc<Project>,
    /// The server's sequence number of `snapshot`.
    snapshot_seq: u64,
    ui: UiState,
    mode: Mode,
    lease: Option<Lease>,
    lock_holder: Option<String>,
    /// An acquire call is in flight.
    acquiring: bool,
    /// The project is being reloaded.
    resyncing: bool,
    /// The user asked to stop editing; release once everything is saved.
    ending: bool,
    /// After a reload, continue into edit mode with this lease.
    resume_edit: Option<Lease>,
    /// The server's newest sequence number, when it is ahead of ours.
    newer_seq: Option<u64>,
    /// A status call is in flight.
    status_pending: bool,
    /// A `GetRisks` call is in flight.
    risks_pending: bool,
    /// Another batch was confirmed while a `GetRisks` call was in flight.
    risks_again: bool,
    /// The methodology's labels.
    vocab: Arc<pages::Vocabulary>,
    /// Baselines, oldest first.
    baselines: Vec<BaselineRow>,
    /// The baseline being compared with: its name and project.
    compare: Option<(String, Project)>,
    /// Recent changes.
    history: Vec<HistoryRow>,
    /// The last export written.
    last_export: Option<String>,
    /// Cached laid-out scene for `(tree_id, show_residual)`, invalidated on
    /// workspace edits/undo/redo.
    cached_scene: Option<(aegis_model::TreeId, bool, Arc<aegis_canvas::Scene>)>,
    /// The answers of the model the person has not decided about yet: the audit
    /// entry and the ideas of it that are still pending.
    asked_model: Vec<(u64, Vec<SuggestionId>)>,
    /// Titles of the ideas the model has shown so far, so that it looks for
    /// others when it is asked again.
    ideas_seen: Vec<(SuggestionPlace, String)>,
    /// Cached problem counts (blocking, warnings) for the sidebar badge and
    /// the status bar, invalidated on workspace edits/undo/redo.
    cached_lint_count: Option<(usize, usize)>,
    /// The find filter of the page on screen (UI-16).
    find: Option<crate::find::Find>,
    /// When the last edit reached the server (job 130), and whether edits
    /// were waiting at the last view, to notice the moment they are all in.
    saved_ms: Option<u64>,
    had_pending: bool,
    /// Figures attached to the project or its elements (job 073).
    figures: Vec<FigureAttachment>,
    reviews: Reviews,
    company: CompanyLibrary,
    /// Current dry-run preview of an Excel TARA import (job 080).
    excel_preview: Option<crate::excel::ExcelPreview>,
    /// The last published copy of `ws` and the workspace revision it was
    /// taken at; rebuilt only when the revision changes.
    replica: Option<(u64, Arc<Replica>)>,
}

/// The result of loading a project: everything the actor needs to start.
struct Loaded {
    summary: pb::ProjectSummary,
    last_seq: u64,
    lock_holder: String,
    methodology: Arc<Methodology>,
    project: Project,
}

enum Internal<P> {
    Connected(Box<Result<(Connection<P>, ServerInfo), ClientError>>),
    Projects(Result<Vec<pb::ProjectSummary>, ClientError>),
    Created(Result<pb::ProjectSummary, ClientError>),
    Opened {
        epoch: u64,
        result: Box<Result<Loaded, ClientError>>,
    },
    Acquired {
        epoch: u64,
        result: Result<pb::Lease, ClientError>,
    },
    Renewed {
        epoch: u64,
        result: Result<pb::Lease, ClientError>,
    },
    Released {
        epoch: u64,
    },
    Submitted {
        epoch: u64,
        result: Result<u64, ClientError>,
    },
    Status {
        epoch: u64,
        result: Result<pb::ProjectStatus, ClientError>,
    },
    Risks {
        epoch: u64,
        result: Result<pb::GetRisksResponse, ClientError>,
    },
    RetrySubmit {
        epoch: u64,
    },
    Reconnect,
    Me(Result<pb::WhoAmIResponse, ClientError>),
    Baselines {
        epoch: u64,
        result: Result<Vec<pb::BaselineInfo>, ClientError>,
    },
    Missed {
        epoch: u64,
        place: SuggestionPlace,
        selected_node: Option<aegis_model::NodeId>,
        result: Result<pb::ProposeAiMissedResponse, ClientError>,
    },
    AiDecision(Result<(), ClientError>),
    BaselineCreated {
        epoch: u64,
        result: Result<pb::BaselineInfo, ClientError>,
    },
    Compared {
        epoch: u64,
        name: String,
        result: Box<Result<Project, ClientError>>,
    },
    History {
        epoch: u64,
        result: Result<Vec<pb::HistoryEntry>, ClientError>,
    },
    Company(u64, CompanyEvent),
    ReviewsLoaded(u64, u64, ReviewRecord),
    ReviewAppended(String, ReviewWrite, Result<(), ClientError>),
    Figures {
        epoch: u64,
        result: Result<Vec<FigureAttachment>, ClientError>,
    },
    FigureSaved {
        epoch: u64,
        result: Result<FigureAttachment, ClientError>,
    },
    FigureDeleted {
        epoch: u64,
        figure_id: String,
        result: Result<(), ClientError>,
    },
    Exported {
        epoch: u64,
        evidence: bool,
        result: Result<String, Phrase>,
    },
    Renamed {
        epoch: u64,
        result: Result<pb::ProjectSummary, ClientError>,
    },
    Deleted {
        id: String,
        result: Result<(), ClientError>,
    },
    Users(Result<Vec<pb::UserInfo>, ClientError>),
    Updates(Result<UpdateStatus, UpdateError>),
    Downloaded(Result<std::path::PathBuf, UpdateError>),
    Events(Result<Vec<pb::EventInfo>, ClientError>),
    Sessions(Result<Vec<pb::SessionInfo>, ClientError>),
    Memberships(Result<Vec<pb::MembershipInfo>, ClientError>),
    MembershipDone {
        what: Phrase,
        result: Result<(), ClientError>,
    },
    Settings(Result<pb::ServerSettings, ClientError>),
    SettingsSet(Result<pb::ServerSettings, ClientError>),
    Ai(Result<pb::ListAiProvidersResponse, ClientError>),
    AiSet(Result<bool, ClientError>),
    AdminDone {
        what: Phrase,
        result: Result<(), ClientError>,
        reload_users: bool,
    },
    Audit(Result<pb::VerifyAuditResponse, ClientError>),
    PasswordChanged(Result<(), ClientError>),
    LoggedOut,
}

enum DrainAction {
    EndEdit,
    CloseProject,
    OpenProject(String),
    Shutdown,
}

struct DrainState {
    action: DrainAction,
    deadline: Option<Instant>,
    reply: Option<oneshot::Sender<DrainOutcome>>,
}

struct Actor<P: CredentialProvider> {
    url: String,
    provider: Arc<P>,
    config: SessionConfig,
    conn: Option<Connection<P>>,
    info: Option<ServerInfo>,
    /// The latest recomputed risks the server sent, and for which project.
    server_risks: Option<(String, pb::GetRisksResponse)>,
    /// The project and the sequence number at which the local numbers last
    /// matched the server's.
    verified: Option<(String, u64)>,
    /// A project whose local numbers disagreed with the server's: its
    /// numbers come from the server from then on.
    distrusted: Option<String>,
    commands: mpsc::Receiver<QueuedCommand>,
    drain_rx: mpsc::Receiver<DrainRequest>,
    drain: Option<DrainState>,
    exiting: bool,
    events: mpsc::Sender<Internal<P>>,
    event_rx: mpsc::Receiver<Internal<P>>,
    view_tx: watch::Sender<Arc<ViewModel>>,
    revision: u64,
    connection: ConnectionView,
    projects: Vec<ProjectEntry>,
    open: Option<Open>,
    notices: VecDeque<Notice>,
    next_notice: u64,
    epoch: u64,
    /// The save on its way to the server, if any.
    saving: Option<tokio::task::AbortHandle>,
    renew: Option<tokio::time::Interval>,
    /// Asks a read-only client's server for a newer version.
    check: Option<tokio::time::Interval>,
    me: Option<Me>,
    /// An administration list was asked for before the server said who
    /// the user is; it loads once the server does.
    admin_wanted: bool,
    users: Vec<UserRow>,
    admin_text: Option<String>,
    settings: Option<ServerSettingsView>,
    ai: Option<AiSettingsView>,
    audit_rows: Vec<crate::audit::EventRow>,
    events_error: Option<String>,
    session_rows: Vec<crate::audit::SessionRow>,
    /// The open project's membership rows (project access, job 058).
    memberships: Vec<MembershipRow>,
    /// Why the membership list is empty when it could not be read.
    memberships_error: Option<String>,
    /// The last membership add/change/remove error, shown inline.
    membership_error: Option<String>,
    /// The release the last update check offered, for "Download update".
    offered: Option<UpdateOffer>,
    /// An installer download is running.
    downloading: bool,
    /// Commands received from the UI so far.
    handled: u64,
    /// Changes every time the published replica is rebuilt.
    replica_rev: u64,
    /// Why the last close or switch of the project could not save.
    leave_failed: Option<String>,
    review_writes: std::collections::HashMap<String, ReviewWrite>,
    company_writing: bool,
}

impl<P: CredentialProvider> Actor<P> {
    async fn run(mut self) {
        self.connect();
        self.publish();
        while !self.exiting {
            let renew_tick = async {
                match self.renew.as_mut() {
                    Some(interval) => {
                        interval.tick().await;
                    }
                    None => std::future::pending().await,
                }
            };
            let check_tick = async {
                match self.check.as_mut() {
                    Some(interval) => {
                        interval.tick().await;
                    }
                    None => std::future::pending().await,
                }
            };
            let drain_deadline = async {
                match self.drain.as_ref().and_then(|d| d.deadline) {
                    Some(at) => tokio::time::sleep_until(at).await,
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                command = self.commands.recv() => {
                    match command {
                        Some((Command::Shutdown, _)) => {
                            self.handled += 1;
                            self.begin_drain(
                                DrainAction::Shutdown,
                                Some(Duration::from_secs(5)),
                                None,
                            )
                            .await;
                        }
                        None => break,
                        Some(command) => {
                            self.handled += 1;
                            self.on_command(command);
                        }
                    }
                }
                Some(req) = self.drain_rx.recv() => {
                    self.begin_drain(
                        DrainAction::Shutdown,
                        Some(req.timeout),
                        Some(req.reply),
                    )
                    .await;
                }
                Some(event) = self.event_rx.recv() => self.on_event(event),
                () = renew_tick => self.renew_lease(),
                () = check_tick => self.request_status(),
                () = drain_deadline => {
                    self.abort_drain("timed out waiting for pending edits to save");
                }
            }
            if !self.exiting
                && self.drain.is_some()
                && self
                    .open
                    .as_ref()
                    .is_none_or(|o| o.ws.pending_batches() == 0)
            {
                self.finish_drain().await;
            }
            self.publish();
        }
        self.close_project(false);
    }

    // ---- plumbing --------------------------------------------------------

    /// `phrase` in the language of the window.
    fn say(&self, phrase: &Phrase) -> String {
        phrase.text_for(self.config.language)
    }

    /// A project role in words, or its key when only the server knows it.
    fn role_name(&self, key: &str) -> String {
        shared(self.config.language)
            .find(&crate::app_settings::role_label_id(key))
            .unwrap_or_else(|| key.to_owned())
    }

    fn notice(&mut self, severity: Severity, text: impl Into<Phrase>) {
        self.notice_with(severity, text, None);
    }

    fn notice_with(
        &mut self,
        severity: Severity,
        text: impl Into<Phrase>,
        action: Option<NoticeAction>,
    ) {
        let text = self.say(&text.into());
        if self.notices.len() == MAX_NOTICES {
            self.notices.pop_front();
        }
        if action.is_some() {
            // UI-10.9: a toast with a button replaces the previous one.
            self.notices.retain(|n| n.action.is_none());
        }
        let id = self.next_notice;
        self.next_notice += 1;
        self.notices.push_back(Notice {
            id,
            severity,
            text,
            action,
        });
    }

    /// UI-10.7: says so when the undo history was dropped (a rejected edit,
    /// a reload, a lost lock).
    fn history_cleared(&mut self, why: impl Into<Phrase>) {
        let steps = self.open.as_mut().map_or(0, |o| o.ws.take_cleared());
        if steps > 0 {
            self.notice(
                Severity::Info,
                Phrase::new("session-history-cleared").with_phrase("why", why.into()),
            );
        }
    }

    /// Runs `work` in a task and delivers its result as an event.
    fn spawn<F, Fut>(&self, work: F) -> Option<tokio::task::AbortHandle>
    where
        F: FnOnce(Connection<P>) -> Fut,
        Fut: std::future::Future<Output = Internal<P>> + Send + 'static,
        P: 'static,
    {
        let conn = self.conn.clone()?;
        let events = self.events.clone();
        let fut = work(conn);
        let task = tokio::spawn(async move {
            let event = fut.await;
            // The actor may be gone; then nobody wants the result.
            let _ = events.send(event).await;
        });
        Some(task.abort_handle())
    }

    fn after(&self, delay: Duration, event: Internal<P>)
    where
        P: 'static,
    {
        let events = self.events.clone();
        tokio::spawn(async move {
            tokio::time::sleep(delay).await;
            let _ = events.send(event).await;
        });
    }

    // ---- connection ------------------------------------------------------

    fn connect(&self)
    where
        P: 'static,
    {
        let (url, provider, events, kind) = (
            self.url.clone(),
            Arc::clone(&self.provider),
            self.events.clone(),
            self.config.transport,
        );
        tokio::spawn(async move {
            let result = async {
                let conn = Connection::connect_with(&url, kind, provider).await?;
                let info = conn.info().await?;
                Ok((conn, info))
            }
            .await;
            let _ = events.send(Internal::Connected(Box::new(result))).await;
        });
    }

    fn on_connected(&mut self, result: Result<(Connection<P>, ServerInfo), ClientError>) {
        match result {
            Ok((conn, info)) => {
                let compat = aegis_model::check_client_compatibility(
                    &aegis_model::ClientContract::current(),
                    &info.engine_contract(),
                );
                let engine_ok = compat.is_ok();
                if let Err(err) = compat {
                    self.notice(Severity::Warning, err.phrase());
                }
                let license = info
                    .license
                    .as_ref()
                    .and_then(|l| LicenseView::from_info(l, unix_secs()));
                if let Some((severity, text)) = license.as_ref().and_then(LicenseView::reminder) {
                    self.notice(severity, text);
                }
                self.connection = ConnectionView::Online {
                    server_version: info.server_version.clone(),
                    engine_ok,
                    license,
                    ai_enabled: info.ai_enabled,
                };
                self.conn = Some(conn);
                self.info = Some(info);
                self.refresh_projects();
                self.spawn(|conn| async move { Internal::Me(conn.who_am_i().await) });
            }
            Err(ClientError::LoginRequired) => self.connection = ConnectionView::LoginRequired,
            Err(e) => {
                self.connection = ConnectionView::Offline {
                    reason: self.say(&e.phrase()),
                };
                let delay = self.config.retry_delay;
                self.after(delay, Internal::Reconnect);
            }
        }
    }

    fn engine_incompatibility(&self) -> Option<aegis_model::CompatibilityError> {
        let info = self.info.as_ref()?;
        aegis_model::check_client_compatibility(
            &aegis_model::ClientContract::current(),
            &info.engine_contract(),
        )
        .err()
    }

    fn engine_ok(&self) -> bool {
        self.info.is_some() && self.engine_incompatibility().is_none()
    }

    fn refresh_projects(&self) {
        self.spawn(|conn| async move { Internal::Projects(conn.list_projects().await) });
    }

    /// A failed call tells us if the login is the problem.
    fn on_failure(&mut self, what: impl Into<Phrase>, error: &ClientError) {
        match error {
            ClientError::LoginRequired => {
                self.connection = ConnectionView::LoginRequired;
                self.notice(
                    Severity::Warning,
                    "Your login has expired. Please log in again.",
                );
            }
            ClientError::Transport(_) => {
                self.notice(
                    Severity::Error,
                    Phrase::new("session-failed-offline").with_phrase("what", what.into()),
                );
            }
            other => self.notice(Severity::Error, failed(what, other)),
        }
    }

    // ---- events ----------------------------------------------------------

    fn on_event(&mut self, event: Internal<P>) {
        match event {
            Internal::Connected(result) => self.on_connected(*result),
            Internal::Reconnect => self.connect(),
            Internal::Projects(Ok(list)) => {
                self.projects = list.into_iter().map(entry_of).collect();
            }
            Internal::Projects(Err(e)) => self.on_failure("Could not load the project list", &e),
            Internal::Created(Ok(summary)) => {
                let id = summary.project_id.clone();
                self.projects.push(entry_of(summary));
                self.open_project(&id);
            }
            Internal::Created(Err(e)) => self.on_failure("Could not create the project", &e),
            Internal::Opened { epoch, result } => self.on_opened(epoch, *result),
            Internal::Acquired { epoch, result } => self.on_acquired(epoch, result),
            Internal::Renewed { epoch, result } => self.on_renewed(epoch, result),
            Internal::Released { epoch } => {
                if self.open.as_ref().is_some_and(|o| o.epoch == epoch) {
                    self.set_read_only();
                }
            }
            Internal::Submitted { epoch, result } => self.on_submitted(epoch, result),
            Internal::Status { epoch, result } => self.on_status(epoch, result),
            Internal::Risks { epoch, result } => self.on_risks(epoch, result),
            Internal::RetrySubmit { epoch } => {
                if self.open.as_ref().is_some_and(|o| o.epoch == epoch) {
                    self.resend();
                }
            }
            other => self.on_tool_event(other),
        }
    }

    /// Answers of the calls around the editing core: account, versions,
    /// history, exports, administration.
    #[allow(clippy::too_many_lines)]
    fn on_tool_event(&mut self, event: Internal<P>) {
        let language = self.config.language;
        let current =
            |open: &Option<Open>, epoch: u64| open.as_ref().is_some_and(|o| o.epoch == epoch);
        match event {
            Internal::Me(Ok(me)) => {
                // The lease holder and the audit actor are the server's
                // subject: use exactly that, or our own lease looks foreign.
                if !me.subject.is_empty() {
                    self.config.user.clone_from(&me.subject);
                }
                self.me = Some(Me {
                    subject: me.subject,
                    display_name: me.display_name,
                    admin: me.admin,
                    method: me.method,
                });
                if std::mem::take(&mut self.admin_wanted) {
                    self.load_users();
                    self.load_settings();
                    self.load_sessions();
                    self.load_events();
                }
            }
            // An older server without WhoAmI: keep the configured name.
            Internal::Me(Err(_)) => self.admin_wanted = false,
            Internal::Baselines { epoch, result } => match result {
                Ok(list) if current(&self.open, epoch) => {
                    if let Some(open) = self.open.as_mut() {
                        open.baselines = list
                            .into_iter()
                            .map(|b| BaselineRow {
                                id: b.baseline_id,
                                name: b.name,
                                seq: b.seq,
                                created_by: b.created_by,
                                created: format_ms_lang(b.created_ms, language),
                                engine_version: b.engine_version,
                                engine_semantics: b.engine_semantics_version,
                                methodology_key: b.methodology_key,
                                methodology_version: b.methodology_version,
                                methodology_digest: b.methodology_digest,
                            })
                            .collect();
                    }
                }
                Ok(_) => {}
                Err(e) => self.on_failure("Could not load the baselines", &e),
            },
            Internal::Missed {
                epoch,
                place,
                selected_node,
                result,
            } => {
                if current(&self.open, epoch) {
                    self.show_missed(place, selected_node, result);
                }
            }
            Internal::AiDecision(Ok(())) => {}
            Internal::AiDecision(Err(e)) => {
                self.on_failure("Could not record your decision on the suggestion", &e);
            }
            Internal::BaselineCreated { epoch, result } => match result {
                Ok(b) => {
                    self.notice(
                        Severity::Info,
                        Phrase::new("session-baseline-saved")
                            .with("name", &b.name)
                            .with("seq", b.seq),
                    );
                    if current(&self.open, epoch) {
                        self.load_baselines();
                    }
                }
                Err(e) => self.on_failure("Could not create the baseline", &e),
            },
            Internal::Compared {
                epoch,
                name,
                result,
            } => match *result {
                Ok(project) if current(&self.open, epoch) => {
                    if let Some(open) = self.open.as_mut() {
                        open.compare = Some((name, project));
                    }
                }
                Ok(_) => {}
                Err(e) => self.on_failure("Could not load the baseline", &e),
            },
            Internal::History { epoch, result } => match result {
                Ok(entries) if current(&self.open, epoch) => {
                    if let Some(open) = self.open.as_mut() {
                        open.history = entries
                            .into_iter()
                            .map(|h| HistoryRow {
                                seq: h.seq,
                                actor: h.actor,
                                when: format_ms_lang(h.timestamp_ms, language),
                                kind: change_name(&h.kind, &shared(language)),
                            })
                            .collect();
                    }
                }
                Ok(_) => {}
                Err(e) => self.on_failure("Could not load the history", &e),
            },
            Internal::Company(epoch, event) => self.on_company_event(epoch, event),
            Internal::ReviewsLoaded(epoch, generation, result) => {
                if !current(&self.open, epoch) {
                    tracing::debug!(target: "aegis_client::review::stale_list", "Received a review list from a previous project view");
                }
                if let Some(open) = self.open.as_mut().filter(|open| open.epoch == epoch) {
                    open.reviews.loading = false;
                    if open.reviews.generation == generation {
                        open.reviews.snapshot = Some(result);
                    }
                }
            }
            Internal::ReviewAppended(project, write, result) => {
                if !current(&self.open, write.0) {
                    tracing::debug!(target: "aegis_client::review::stale_append", "Received a review append outcome from a previous project view");
                }
                if self.review_writes.remove(&project) == Some(write)
                    && let Some(open) = self.open.as_mut().filter(|open| open.id == project)
                {
                    let (epoch, request_id) = write;
                    open.reviews.refresh(result.is_ok() || open.epoch != epoch);
                    if open.epoch == epoch {
                        let outcome = result.map_err(|error| {
                            Phrase::new("session-review-unconfirmed")
                                .with_phrase("error", error.phrase())
                        });
                        if let Some(id) = request_id {
                            let shown = outcome.clone().map_err(|e| e.text_for(language));
                            open.reviews.write_result = Some((id, shown));
                        }
                        if let Err(error) = outcome {
                            self.notice(Severity::Warning, error);
                        }
                    }
                }
            }
            Internal::Figures { epoch, result } => match result {
                Ok(figs) if current(&self.open, epoch) => {
                    if let Some(open) = self.open.as_mut() {
                        open.figures = figs;
                    }
                }
                Ok(_) => {}
                Err(e) => tracing::debug!(error = %e, "could not load figures"),
            },
            Internal::FigureSaved { epoch, result } => match result {
                Ok(fig) => {
                    self.notice(
                        Severity::Info,
                        Phrase::new("session-figure-saved").with(
                            "name",
                            if fig.caption.is_empty() {
                                &fig.figure_id
                            } else {
                                &fig.caption
                            },
                        ),
                    );
                    if current(&self.open, epoch)
                        && let Some(open) = self.open.as_mut()
                    {
                        if let Some(existing) = open
                            .figures
                            .iter_mut()
                            .find(|f| f.figure_id == fig.figure_id)
                        {
                            existing.caption = fig.caption;
                            existing.target = fig.target;
                            existing.updated_by = fig.updated_by;
                            existing.updated_at_ms = fig.updated_at_ms;
                            if !fig.data.is_empty() {
                                existing.data = fig.data;
                            }
                        } else {
                            open.figures.push(fig);
                        }
                    }
                }
                Err(e) => self.on_failure("Could not save the figure", &e),
            },
            Internal::FigureDeleted {
                epoch,
                figure_id,
                result,
            } => match result {
                Ok(()) => {
                    self.notice(Severity::Info, "The figure was deleted.");
                    if current(&self.open, epoch)
                        && let Some(open) = self.open.as_mut()
                    {
                        open.figures.retain(|f| f.figure_id != figure_id);
                    }
                }
                Err(e) => self.on_failure("Could not delete the figure", &e),
            },
            Internal::Exported {
                epoch,
                evidence: true,
                ..
            } if !current(&self.open, epoch) => {}
            Internal::Exported { epoch, result, .. } => match result {
                Ok(path) => {
                    self.notice(
                        Severity::Info,
                        Phrase::new("session-saved").with("path", &path),
                    );
                    if current(&self.open, epoch)
                        && let Some(open) = self.open.as_mut()
                    {
                        open.last_export = Some(path);
                    }
                }
                Err(why) => self.notice(
                    Severity::Error,
                    Phrase::new("session-export-failed").with_phrase("error", why),
                ),
            },
            Internal::Renamed { epoch, result } => match result {
                Ok(summary) => {
                    for p in &mut self.projects {
                        if p.id == summary.project_id {
                            p.name.clone_from(&summary.name);
                        }
                    }
                    if current(&self.open, epoch)
                        && let Some(open) = self.open.as_mut()
                    {
                        open.entry.name = summary.name;
                    }
                }
                Err(e) => self.on_failure("Could not rename the project", &e),
            },
            Internal::Deleted { id, result } => match result {
                Ok(()) => {
                    self.notice(Severity::Info, "The project was deleted.");
                    if self.open.as_ref().is_some_and(|o| o.id == id) {
                        self.close_project(false);
                    }
                    self.projects.retain(|p| p.id != id);
                }
                Err(e) => self.on_failure("Could not delete the project", &e),
            },
            Internal::Users(result) => match result {
                Ok(users) => {
                    self.users = users
                        .into_iter()
                        .map(|u| UserRow {
                            username: u.username,
                            display_name: u.display_name,
                            admin: u.admin,
                            disabled: u.disabled,
                            last_login: if u.last_login_ms == 0 {
                                Phrase::Fixed("never").text_for(language)
                            } else {
                                format_ms_lang(u.last_login_ms, language)
                            },
                            sessions: u.sessions,
                        })
                        .collect();
                }
                Err(e) => self.on_failure("Could not load the users", &e),
            },
            Internal::Events(result) => match result {
                Ok(events) => {
                    let words = shared(language);
                    self.audit_rows = events
                        .iter()
                        .map(|e| crate::audit::event_row(e, &words))
                        .collect();
                    self.events_error = None;
                }
                Err(e) => {
                    self.audit_rows.clear();
                    self.events_error =
                        Some(
                            self.say(&match e.code() {
                                Some(ServerCode::Other(c)) if c == "no_event_log" => {
                                    Phrase::Fixed("This server keeps no event log.")
                                }
                                _ => Phrase::new("session-events-failed")
                                    .with_phrase("error", e.phrase()),
                            }),
                        );
                }
            },
            Internal::Sessions(result) => match result {
                Ok(list) => {
                    let words = shared(language);
                    self.session_rows = list
                        .iter()
                        .map(|s| crate::audit::session_row(s, &words))
                        .collect();
                }
                Err(e) => {
                    self.session_rows.clear();
                    self.on_failure("Could not load the sessions", &e);
                }
            },
            Internal::Memberships(result) => match result {
                Ok(list) => {
                    self.memberships = list
                        .into_iter()
                        .map(|m| MembershipRow {
                            name: member_name(&m.member).to_owned(),
                            member: m.member,
                            role: m.role,
                        })
                        .collect();
                    self.memberships_error = None;
                    self.membership_error = None;
                }
                Err(e) => {
                    self.memberships.clear();
                    self.memberships_error = Some(self.say(
                        &Phrase::new("session-members-failed").with_phrase("error", e.phrase()),
                    ));
                }
            },
            Internal::MembershipDone { what, result } => match result {
                Ok(()) => {
                    self.notice(Severity::Info, done(what));
                    self.membership_error = None;
                    self.load_memberships();
                }
                Err(e) => {
                    self.membership_error = Some(self.say(&e.phrase()));
                    self.notice(Severity::Error, failed(what, &e));
                }
            },
            Internal::Updates(result) => match result {
                Ok(UpdateStatus::UpToDate) => {
                    self.notice(Severity::Info, "AegisTARA is up to date.");
                }
                Ok(UpdateStatus::NoBuildForThisPlatform { release }) => self.notice(
                    Severity::Warning,
                    Phrase::new("session-update-not-here").with("release", release),
                ),
                Ok(UpdateStatus::Available(offer)) => {
                    let notes: String = offer.notes.chars().take(300).collect();
                    self.notice(
                        Severity::Info,
                        Phrase::new("session-update-available")
                            .with("release", &offer.release)
                            .with("size", offer.bytes().div_ceil(1_000_000))
                            .with("url", offer.url())
                            .with("notes", notes),
                    );
                    self.offered = Some(offer);
                }
                Err(e) => self.notice(
                    Severity::Error,
                    Phrase::new("session-update-check-failed").with_phrase("error", e.phrase()),
                ),
            },
            Internal::Downloaded(result) => {
                self.downloading = false;
                match result {
                    Ok(path) => self.notice(
                        Severity::Info,
                        Phrase::new("session-update-downloaded").with("path", path.display()),
                    ),
                    Err(e) => self.notice(
                        Severity::Error,
                        Phrase::new("session-update-download-failed")
                            .with_phrase("error", e.phrase()),
                    ),
                }
            }
            Internal::Settings(result) => match result {
                Ok(s) => self.settings = Some(settings_view(&s)),
                Err(e) => self.on_failure("Could not load the server settings", &e),
            },
            // An older server has no such settings: then there is no switch.
            Internal::Ai(result) => self.ai = result.ok().map(ai_view),
            Internal::AiSet(result) => {
                let text = match result {
                    Ok(on) => {
                        if let Some(ai) = &mut self.ai {
                            ai.enabled = on;
                        }
                        if let ConnectionView::Online { ai_enabled, .. } = &mut self.connection {
                            *ai_enabled = on;
                        }
                        Phrase::Fixed(if on {
                            "AI suggestions are on. Other users see them after they connect again."
                        } else {
                            "AI suggestions are off."
                        })
                    }
                    Err(e) => Phrase::new("session-ai-unchanged").with_phrase("error", e.phrase()),
                };
                self.admin_text = Some(self.say(&text));
                self.notice(Severity::Info, text);
            }
            Internal::SettingsSet(result) => match result {
                Ok(s) => {
                    let text = if s.password_login_enabled {
                        "Password login is on."
                    } else {
                        "Password login is off. Everyone logs in with the company account."
                    };
                    self.admin_text = Some(self.say(&text.into()));
                    self.notice(Severity::Info, text);
                    self.settings = Some(settings_view(&s));
                    // The server ended every password session, this one too.
                    // Say so now instead of at the next failed request.
                    if !s.password_login_enabled
                        && self.me.as_ref().is_some_and(|m| m.method == "password")
                    {
                        self.on_event(Internal::LoggedOut);
                    }
                }
                Err(e) => {
                    let text = match e.code() {
                        Some(ServerCode::NoCompanyLogin) => Phrase::Fixed(
                            "Password login stays on: this server has no company login to use instead.",
                        ),
                        _ => {
                            Phrase::new("session-login-unchanged").with_phrase("error", e.phrase())
                        }
                    };
                    self.admin_text = Some(self.say(&text));
                    self.notice(Severity::Error, text);
                }
            },
            Internal::AdminDone {
                what,
                result,
                reload_users,
            } => {
                match result {
                    Ok(()) => {
                        let text = done(what);
                        self.admin_text = Some(self.say(&text));
                        self.notice(Severity::Info, text);
                    }
                    Err(e) => {
                        self.admin_text = Some(self.say(&failed(what.clone(), &e)));
                        self.on_failure(what, &e);
                    }
                }
                if reload_users {
                    self.load_users();
                    self.load_sessions();
                }
            }
            Internal::Audit(result) => {
                let (severity, text) = match result {
                    Ok(r) if r.intact => (
                        Severity::Info,
                        Phrase::new("session-audit-intact").with("n", r.verified_ops),
                    ),
                    Ok(r) => (
                        Severity::Error,
                        Phrase::new("session-audit-broken").with("seq", r.first_bad_seq),
                    ),
                    Err(e) => (
                        Severity::Error,
                        Phrase::new("session-audit-failed").with_phrase("error", e.phrase()),
                    ),
                };
                self.admin_text = Some(self.say(&text));
                self.notice(severity, text);
            }
            Internal::PasswordChanged(result) => match result {
                Ok(()) => self.notice(
                    Severity::Info,
                    "Your password was changed. Your other sessions were logged out.",
                ),
                Err(e) => self.notice(
                    Severity::Error,
                    Phrase::new("session-password-unchanged").with_phrase("error", e.phrase()),
                ),
            },
            Internal::LoggedOut => {
                self.close_project(false);
                self.conn = None;
                self.me = None;
                self.admin_wanted = false;
                self.users.clear();
                self.settings = None;
                self.ai = None;
                self.audit_rows.clear();
                self.events_error = None;
                self.session_rows.clear();
                self.memberships.clear();
                self.memberships_error = None;
                self.membership_error = None;
                self.projects.clear();
                if let Some(hook) = &self.config.on_log_out {
                    (hook.0)();
                }
                self.connection = ConnectionView::LoginRequired;
            }
            _ => {}
        }
    }

    fn load_baselines(&self) {
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let (epoch, id) = (open.epoch, open.id.clone());
        self.spawn(move |conn| async move {
            Internal::Baselines {
                epoch,
                result: conn.baselines(&id).await,
            }
        });
    }

    fn load_history(&self) {
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let (epoch, id) = (open.epoch, open.id.clone());
        self.spawn(move |conn| async move {
            Internal::History {
                epoch,
                result: conn.history(&id, HISTORY_ROWS).await,
            }
        });
    }

    fn load_reviews(&mut self) {
        let Some(open) = self.open.as_mut() else {
            return;
        };
        if open.reviews.current || open.reviews.loading || open.resyncing || self.conn.is_none() {
            return;
        }
        open.reviews.loading = true;
        open.reviews.current = true;
        let (epoch, generation, id) = (open.epoch, open.reviews.generation, open.id.clone());
        let language = self.config.language;
        self.spawn(move |conn| async move {
            let result = conn
                .review_entries_with_changes(&id)
                .await
                .map_err(|error| error.phrase())
                .and_then(crate::review::ReviewSnapshot::checked)
                .map(Arc::new)
                .map_err(|error| error.text_for(language));
            Internal::ReviewsLoaded(epoch, generation, result)
        });
    }

    fn append_review(
        &mut self,
        revision: Option<ReviewRevision>,
        request_id: Option<u64>,
        action: crate::review::ReviewAction,
    ) {
        let Some(open) = self
            .open
            .as_mut()
            .filter(|o| revision.is_some_and(|r| r.0 == o.epoch))
        else {
            return;
        };
        let seq = open.ws.confirmed_seq();
        let reason = if open.ws.pending_batches() > 0 {
            Some("Save pending edits before adding a review note.")
        } else if revision != Some((open.epoch, seq))
            || open.resyncing
            || self.drain.is_some()
            || self.conn.is_none()
            || self.review_writes.contains_key(&open.id)
            || !open.reviews.can_add()
        {
            Some("Review submissions are unavailable for this project.")
        } else {
            None
        };
        if let Some(reason) = reason {
            if let Some(id) = request_id {
                let shown = Phrase::Fixed(reason).text_for(self.config.language);
                open.reviews.write_result = Some((id, Err(shown)));
            }
            self.notice(Severity::Warning, reason);
            return;
        }
        let (epoch, project_id) = (open.epoch, open.id.clone());
        let request = action.request(project_id.clone(), seq);
        let write = (epoch, request_id);
        self.review_writes.insert(project_id.clone(), write);
        self.spawn(move |conn| async move {
            let result = conn.add_review_entry(request).await.map(|_| ());
            Internal::ReviewAppended(project_id, write, result)
        });
    }

    fn load_figures(&self) {
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let (epoch, id) = (open.epoch, open.id.clone());
        self.spawn(move |conn| async move {
            let result = async {
                let infos = conn.list_figures(&id).await?;
                let mut out = Vec::with_capacity(infos.len());
                for info in infos {
                    let data = match conn.get_figure(&id, &info.figure_id).await {
                        Ok((_, bytes)) => bytes,
                        Err(_) => Vec::new(),
                    };
                    out.push(figure_from_pb(info, data));
                }
                Ok(out)
            }
            .await;
            Internal::Figures { epoch, result }
        });
    }

    fn load_users(&self) {
        if self
            .me
            .as_ref()
            .is_some_and(|m| m.admin && m.method == "password")
        {
            self.spawn(|conn| async move { Internal::Users(conn.users().await) });
        }
    }

    /// Fetches the signed manifest in the background. Needs no server
    /// connection: an air gapped site simply sets no address.
    fn check_for_updates(&mut self) {
        if self.config.update_url.is_empty() {
            self.notice(
                Severity::Info,
                "No update address is set. Your administrator can set update_url in the settings file.",
            );
            return;
        }
        let (url, checker, http) = (
            self.config.update_url.clone(),
            Arc::clone(&self.config.update_checker),
            Arc::clone(&self.config.update_http),
        );
        let events = self.events.clone();
        tokio::spawn(async move {
            let result = checker.check_url(&*http, &url).await;
            let _ = events.send(Internal::Updates(result)).await;
        });
    }

    /// Downloads the installer of the release the last check offered, in the
    /// background. Nothing is run or opened.
    fn download_update(&mut self) {
        let Some(offer) = self.offered.clone() else {
            self.notice(
                Severity::Info,
                "There is no update to download. Choose Help, Check for updates first.",
            );
            return;
        };
        if self.downloading {
            self.notice(Severity::Info, "The update is already being downloaded.");
            return;
        }
        self.downloading = true;
        self.notice(
            Severity::Info,
            Phrase::new("session-update-downloading")
                .with("release", &offer.release)
                .with("size", offer.bytes().div_ceil(1_000_000)),
        );
        let (target, events, http) = (
            self.config.update_dir.clone(),
            self.events.clone(),
            Arc::clone(&self.config.update_http),
        );
        tokio::spawn(async move {
            let result = offer.download(&*http, &target, |_| {}).await;
            let _ = events.send(Internal::Downloaded(result)).await;
        });
    }

    fn load_sessions(&self) {
        if self
            .me
            .as_ref()
            .is_some_and(|m| m.admin && m.method == "password")
        {
            self.spawn(|conn| async move { Internal::Sessions(conn.sessions().await) });
        }
    }

    /// Loads the open project's membership rows. Needs a project; the
    /// server checks the caller's `read` permission (job 058).
    fn load_memberships(&self) {
        let Some(id) = self.open.as_ref().map(|o| o.id.clone()) else {
            return;
        };
        self.spawn(move |conn| async move { Internal::Memberships(conn.memberships(&id).await) });
    }

    fn load_events(&self) {
        if self.me.as_ref().is_some_and(|m| m.admin) {
            self.spawn(|conn| async move { Internal::Events(conn.events(EVENT_ROWS).await) });
        }
    }

    fn load_settings(&self) {
        if self.me.as_ref().is_some_and(|m| m.admin) {
            self.spawn(|conn| async move { Internal::Settings(conn.server_settings().await) });
            self.spawn(|conn| async move { Internal::Ai(conn.list_ai_providers().await) });
        }
    }

    fn admin(&self, action: AdminAction) {
        if let AdminAction::SetPasswordLogin { enabled } = action {
            self.spawn(move |conn| async move {
                Internal::SettingsSet(conn.set_password_login(enabled).await)
            });
            return;
        }
        if let AdminAction::SetAi { enabled } = action {
            self.spawn(move |conn| async move {
                Internal::AiSet(conn.set_ai_gateway_enabled(enabled).await)
            });
            return;
        }
        let (id, username) = match &action {
            AdminAction::CreateUser { username, .. } => ("session-user-create", username),
            AdminAction::SetAdmin { username, admin } => (
                if *admin {
                    "session-user-grant"
                } else {
                    "session-user-revoke"
                },
                username,
            ),
            AdminAction::SetDisabled { username, disabled } => (
                if *disabled {
                    "session-user-disable"
                } else {
                    "session-user-enable"
                },
                username,
            ),
            AdminAction::ResetPassword { username, .. } => ("session-user-password", username),
            AdminAction::DeleteUser { username } => ("session-user-delete", username),
            AdminAction::RevokeSession { username, .. } => ("session-user-end-session", username),
            AdminAction::SetPasswordLogin { .. } | AdminAction::SetAi { .. } => return,
        };
        let what = Phrase::new(id).with("user", username);
        self.spawn(move |conn| async move {
            let result = match action {
                AdminAction::CreateUser {
                    username,
                    display_name,
                    password,
                    admin,
                } => conn
                    .create_user(pb::CreateUserRequest {
                        username,
                        display_name,
                        password,
                        admin,
                    })
                    .await
                    .map(|_| ()),
                AdminAction::SetAdmin { username, admin } => conn
                    .update_user(pb::UpdateUserRequest {
                        username,
                        admin: Some(admin),
                        ..pb::UpdateUserRequest::default()
                    })
                    .await
                    .map(|_| ()),
                AdminAction::SetDisabled { username, disabled } => conn
                    .update_user(pb::UpdateUserRequest {
                        username,
                        disabled: Some(disabled),
                        ..pb::UpdateUserRequest::default()
                    })
                    .await
                    .map(|_| ()),
                AdminAction::ResetPassword { username, password } => conn
                    .update_user(pb::UpdateUserRequest {
                        username,
                        password: Some(password),
                        ..pb::UpdateUserRequest::default()
                    })
                    .await
                    .map(|_| ()),
                AdminAction::DeleteUser { username } => conn.delete_user(&username).await,
                AdminAction::RevokeSession { id, .. } => conn.revoke_session(&id).await,
                // Sent on their own above; never reach here.
                AdminAction::SetPasswordLogin { .. } | AdminAction::SetAi { .. } => Ok(()),
            };
            Internal::AdminDone {
                what,
                result,
                reload_users: true,
            }
        });
    }

    /// Builds the export on the blocking pool from a copy of the project
    /// (O(project size), R5), writes it, and records it on the server with
    /// the report profile in the audit event (RPT-03).
    fn export(
        &mut self,
        kind: ExportKind,
        path: std::path::PathBuf,
        mut profile: ReportProfile,
        expected: Option<(&str, u64)>,
    ) {
        let Some(open) = self.open.as_ref() else {
            if expected.is_some() {
                self.notice(
                    Severity::Warning,
                    "Open the project before exporting evidence.",
                );
            }
            return;
        };
        let revision = if let Some((id, seq)) = expected {
            if open.id != id || open.entry.id != id || open.ws.confirmed_seq() != seq {
                self.notice(Severity::Warning, "Project revision changed; export again.");
                return;
            }
            if open.ws.pending_batches() > 0 {
                self.notice(
                    Severity::Warning,
                    "Wait to confirm pending edits before exporting evidence.",
                );
                return;
            }
            Some(EvidenceRevision::ServerConfirmed(seq))
        } else {
            None
        };
        let evidence = revision.is_some();
        if profile.figures.is_empty() {
            profile.figures = open.figures.clone();
        }
        let ctx = ReportContext {
            project: open.entry.name.clone(),
            user: self
                .me
                .as_ref()
                .map_or_else(|| self.config.user.clone(), |m| m.display_name.clone()),
            now_ms: (self.config.clock_ms)(),
            seq: open.ws.confirmed_seq(),
            unsaved: open.ws.pending_batches() > 0,
            community: false,
        };
        let tree = shown_tree(&open.ws, &open.ui);
        let residual = open.ui.show_residual;
        if kind == ExportKind::TreeSvg && tree.is_none() {
            self.notice(Severity::Warning, "Open an attack tree first.");
            return;
        }
        if evidence
            || matches!(
                kind,
                ExportKind::Report
                    | ExportKind::ReportPdf
                    | ExportKind::ReportDocx
                    | ExportKind::ReportXlsx
                    | ExportKind::TestPlan
            )
        {
            let missing =
                crate::systems::missing_system_names(open.ws.project(), &profile.filters.systems);
            if !missing.is_empty() {
                let names = missing
                    .iter()
                    .map(|n| self.say(&Phrase::new("session-quoted").with("name", n)))
                    .collect::<Vec<_>>()
                    .join(", ");
                self.notice(
                    Severity::Warning,
                    Phrase::new("session-export-no-system").with("names", names),
                );
                return;
            }
        }
        let project = open.ws.project().clone();
        let seq = open.ws.confirmed_seq();
        let (epoch, id) = (open.epoch, open.id.clone());
        let conn = self.conn.clone();
        let events = self.events.clone();
        // Only live systems reach the audit detail and the report.
        profile.filters.systems = crate::systems::view_names(
            open.ws.project(),
            &crate::systems::view_of_names(open.ws.project(), &profile.filters.systems),
        );
        let detail = profile.audit_summary();
        tokio::spawn(async move {
            if profile.review_notes
                && let Some(conn) = &conn
            {
                let read = match conn.review_entries(&id).await {
                    Ok(answer) => crate::review::checked_threads(&answer),
                    Err(e) => Err(e.phrase()),
                };
                match read {
                    Ok(threads) => profile.review = threads,
                    Err(why) => {
                        let result = Err(why);
                        let _ = events
                            .send(Internal::Exported {
                                epoch,
                                evidence,
                                result,
                            })
                            .await;
                        return;
                    }
                }
            }
            // Building and writing are both blocking work (R5).
            let written = tokio::task::spawn_blocking(move || {
                let ws = Workspace::new(project, seq);
                let opts = ReportOptions {
                    profile,
                    baseline_project: None,
                };
                let bytes = match revision {
                    Some(rev) => export_evidence_bytes(&ws, kind, &ctx, &opts, rev)?,
                    None => export_bytes(&ws, kind, &ctx, &opts, tree, residual)?,
                };
                crate::settings::write_private_file(&path, &bytes).map_err(|e| {
                    Phrase::new("session-cannot-write")
                        .with("path", path.display())
                        .with_phrase("error", e.phrase())
                })?;
                Ok::<_, Phrase>(path.display().to_string())
            })
            .await
            .unwrap_or_else(|_| Err("the export was interrupted".into()));
            let mut result = written;
            if let (Ok(path), Some(conn)) = (&result, &conn)
                && let Err(e) = conn.record_export(&id, kind.audit_name(), &detail).await
            {
                // The file is written either way; a failed audit call is logged.
                tracing::warn!(error = %e, "the export was not recorded on the server");
                if evidence {
                    result = Err(Phrase::new("session-export-unrecorded")
                        .with("path", path)
                        .with_phrase("error", e.phrase()));
                }
            }
            let _ = events
                .send(Internal::Exported {
                    epoch,
                    evidence,
                    result,
                })
                .await;
        });
    }

    // ---- opening and closing --------------------------------------------

    fn open_project(&mut self, id: &str) {
        self.close_project(true);
        self.epoch += 1;
        let epoch = self.epoch;
        self.start_open(epoch, id.to_owned());
    }

    /// Downloads the project and its methodology and builds the model.
    fn start_open(&self, epoch: u64, id: String) {
        self.spawn(move |conn| async move {
            let result = async {
                let downloaded = conn.open_project(&id).await?;
                let key = downloaded.summary.methodology_key.clone();
                let version = downloaded.summary.methodology_version.clone();
                let (methodology, project) =
                    load_snapshot(&conn, &key, &version, downloaded.snapshot).await?;
                Ok(Loaded {
                    summary: downloaded.summary,
                    last_seq: downloaded.last_seq,
                    lock_holder: downloaded.lock_holder,
                    methodology,
                    project,
                })
            }
            .await;
            Internal::Opened {
                epoch,
                result: Box::new(result),
            }
        });
    }

    fn on_opened(&mut self, epoch: u64, result: Result<Loaded, ClientError>) {
        if epoch != self.epoch {
            return;
        }
        let loaded = match result {
            Ok(l) => l,
            Err(e) => {
                self.on_failure("Could not open the project", &e);
                if let Some(open) = self.open.as_mut() {
                    open.resyncing = false;
                }
                return;
            }
        };
        let holder = Some(loaded.lock_holder).filter(|h| !h.is_empty());
        let snapshot = Arc::new(loaded.project.clone());
        let snapshot_seq = loaded.last_seq;
        let ws = Workspace::new(loaded.project, loaded.last_seq);
        let entry = entry_of(loaded.summary);
        match self.open.as_mut().filter(|o| o.epoch == epoch) {
            // A resync: keep the selection, replace the data.
            Some(open) => {
                open.ws = ws;
                open.snapshot = snapshot;
                open.snapshot_seq = snapshot_seq;
                open.lock_holder = holder;
                open.newer_seq = None;
                open.resyncing = false;
                open.mode = Mode::ReadOnly;
                open.lease = None;
                self.renew = None;
                if let Some(lease) = self.open.as_mut().and_then(|o| o.resume_edit.take()) {
                    self.enter_edit(lease);
                }
            }
            None => {
                let ui = UiState {
                    selected_threat: threat_rows(&ws).first().map(|t| t.id),
                    ..UiState::default()
                };
                let vocab = Arc::new(pages::vocabulary(&loaded.methodology));
                self.open = Some(Open {
                    epoch,
                    id: entry.id.clone(),
                    vocab,
                    baselines: Vec::new(),
                    compare: None,
                    history: Vec::new(),
                    last_export: None,
                    codec: OpCodec::new(loaded.methodology),
                    entry,
                    ws,
                    snapshot,
                    snapshot_seq,
                    ui,
                    mode: Mode::ReadOnly,
                    lease: None,
                    lock_holder: holder,
                    acquiring: false,
                    resyncing: false,
                    ending: false,
                    resume_edit: None,
                    newer_seq: None,
                    status_pending: false,
                    risks_pending: false,
                    risks_again: false,
                    cached_scene: None,
                    asked_model: Vec::new(),
                    ideas_seen: Vec::new(),
                    cached_lint_count: None,
                    find: None,
                    saved_ms: None,
                    had_pending: false,
                    figures: Vec::new(),
                    reviews: Reviews::default(),
                    company: CompanyLibrary::default(),
                    excel_preview: None,
                    replica: None,
                });
            }
        }
        let period = self.config.version_check.max(Duration::from_millis(50));
        let mut interval = tokio::time::interval_at(Instant::now() + period, period);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        self.check = Some(interval);
        self.request_risks();
        self.load_figures();
        if self.open.as_ref().is_some_and(|o| o.ui.page == Page::Admin) {
            self.load_memberships();
        }
    }

    fn close_project(&mut self, release: bool) {
        self.leave_failed = None;
        self.renew = None;
        self.check = None;
        let Some(mut open) = self.open.take() else {
            return;
        };
        self.memberships.clear();
        self.memberships_error = None;
        if release
            && let Some(lease) = open.lease.take()
            && let Some(conn) = self.conn.clone()
        {
            // Best effort: the lease expires by itself if this fails.
            let id = open.id.clone();
            tokio::spawn(async move {
                let _ = conn.release(&id, &lease.token).await;
            });
        }
        self.epoch += 1;
    }

    /// Reloads the open project from the server, in read-only mode.
    fn resync(&mut self, reason: &str) {
        let Some(open) = self.open.as_mut() else {
            return;
        };
        if open.resyncing {
            return;
        }
        tracing::info!(reason, "resyncing project");
        // The old workspace goes away with its undo history (UI-10.7).
        let steps = open.ws.take_cleared();
        open.resyncing = true;
        open.company = CompanyLibrary::default();
        open.reviews.refresh(true);
        open.reviews.loading = false;
        open.reviews.write_result = self
            .review_writes
            .get(&open.id)
            .filter(|(epoch, _)| *epoch == open.epoch)
            .and_then(|(_, id)| *id)
            .map(|id| {
                let why = Phrase::Fixed("Reload interrupted the review submission.");
                (id, Err(why.text_for(self.config.language)))
            });
        open.status_pending = false;
        open.risks_pending = false;
        open.risks_again = false;
        open.mode = Mode::ReadOnly;
        open.ending = false;
        self.renew = None;
        // The old lease, if any, is dropped; the server frees it on expiry.
        if let Some(lease) = open.lease.take()
            && let Some(conn) = self.conn.clone()
        {
            let id = open.id.clone();
            tokio::spawn(async move {
                let _ = conn.release(&id, &lease.token).await;
            });
        }
        self.epoch += 1;
        open.epoch = self.epoch;
        let (epoch, id) = (self.epoch, open.id.clone());
        if steps > 0 {
            self.notice(
                Severity::Info,
                Phrase::new("session-history-cleared")
                    .with_phrase("why", "the project was reloaded from the server".into()),
            );
        }
        self.start_open(epoch, id);
    }

    // ---- version check and server numbers --------------------------------

    /// Asks the server for the project's newest sequence number and lock
    /// holder. Only a read-only client needs the answer: an editor is the
    /// only writer.
    fn request_status(&mut self) {
        let Some(open) = self.open.as_mut() else {
            return;
        };
        if open.mode != Mode::ReadOnly || open.resyncing || open.status_pending {
            return;
        }
        open.status_pending = true;
        let (epoch, id) = (open.epoch, open.id.clone());
        self.spawn(move |conn| async move {
            Internal::Status {
                epoch,
                result: conn.status(&id).await,
            }
        });
    }

    fn on_status(&mut self, epoch: u64, result: Result<pb::ProjectStatus, ClientError>) {
        let Some(open) = self.open.as_mut().filter(|o| o.epoch == epoch) else {
            return;
        };
        open.status_pending = false;
        match result {
            // Only a read-only view follows what the server says; an editor
            // holds the lease itself.
            Ok(status) if open.mode == Mode::ReadOnly && !open.resyncing => {
                open.lock_holder = Some(status.lock_holder).filter(|h| !h.is_empty());
                open.newer_seq = Some(status.last_seq).filter(|seq| *seq > open.ws.confirmed_seq());
            }
            Ok(_) => {}
            Err(ClientError::LoginRequired) => {
                self.on_failure(
                    "Could not check for a newer version",
                    &ClientError::LoginRequired,
                );
            }
            // A missed check is not worth a message; the next one tries again.
            Err(e) => tracing::debug!(error = %e, "version check failed"),
        }
    }

    /// Asks the server for its own risk numbers, to check this engine's
    /// (accuracy: two engines must agree) or to show them when the engines
    /// differ. One call at a time; a batch confirmed meanwhile asks again.
    fn request_risks(&mut self) {
        let Some(open) = self.open.as_mut() else {
            return;
        };
        if open.resyncing {
            return;
        }
        if open.risks_pending {
            open.risks_again = true;
            return;
        }
        open.risks_pending = true;
        let (epoch, id) = (open.epoch, open.id.clone());
        self.spawn(move |conn| async move {
            Internal::Risks {
                epoch,
                result: conn.risks(&id).await,
            }
        });
    }

    fn on_risks(&mut self, epoch: u64, result: Result<pb::GetRisksResponse, ClientError>) {
        let Some(open) = self.open.as_mut().filter(|o| o.epoch == epoch) else {
            return;
        };
        open.risks_pending = false;
        let again = std::mem::take(&mut open.risks_again);
        match result {
            Ok(risks) => {
                self.server_risks = Some((open.id.clone(), risks));
                self.compare_server_risks();
            }
            // The numbers stay "being checked"; the next batch asks again.
            Err(e) => tracing::debug!(error = %e, "server numbers not fetched"),
        }
        if again {
            self.request_risks();
        }
    }

    /// Compares the newest server numbers with this computer's, if they
    /// describe exactly the state shown. Runs when the server's numbers
    /// arrive and again when one of our own batches is confirmed (the
    /// numbers may have been fetched a moment before the answer to our
    /// `SubmitOps` came). O(threats).
    fn compare_server_risks(&mut self) {
        let engine_ok = self.engine_ok();
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let Some((project, risks)) = self.server_risks.as_ref() else {
            return;
        };
        let comparable = *project == open.id
            && !open.resyncing
            && open.ws.pending_batches() == 0
            && risks.as_of_seq == open.ws.confirmed_seq();
        if !engine_ok || !comparable {
            return;
        }
        let id = open.id.clone();
        let verified_seq = risks.as_of_seq;
        if !risks_differ(&open.ws, risks) {
            self.verified = Some((id, verified_seq));
            return;
        }
        if self.distrusted.as_deref() == Some(id.as_str()) {
            return;
        }
        self.distrusted = Some(id);
        tracing::error!("the local risk numbers differ from the server's");
        self.notice(
            Severity::Error,
            "The risk numbers on this computer differ from the server's. The project was reloaded and the server's numbers are shown. Please report this.",
        );
        self.resync("the local risks differ from the server's");
    }

    // ---- editing mode ----------------------------------------------------

    /// Reloads the open project from the server (the "newer version" offer).
    /// An editor is always current, so only a read-only view reloads.
    fn reload(&mut self) {
        if self.open.as_ref().is_some_and(|o| o.mode == Mode::ReadOnly) {
            self.resync("the user asked to reload");
        }
    }

    fn begin_edit(&mut self) {
        if !self.engine_ok() {
            let reason = self.engine_incompatibility().map_or_else(
                || {
                    Phrase::Fixed(
                        "Editing is off because this app is incompatible with the server.",
                    )
                },
                |e| e.phrase(),
            );
            self.notice(Severity::Warning, reason);
            return;
        }
        let Some(open) = self.open.as_mut() else {
            return;
        };
        if open.mode == Mode::Editing || open.acquiring || open.resyncing {
            return;
        }
        open.acquiring = true;
        let (epoch, id) = (open.epoch, open.id.clone());
        self.spawn(move |conn| async move {
            Internal::Acquired {
                epoch,
                result: conn.acquire(&id).await,
            }
        });
    }

    fn on_acquired(&mut self, epoch: u64, result: Result<pb::Lease, ClientError>) {
        let Some(open) = self.open.as_mut().filter(|o| o.epoch == epoch) else {
            return;
        };
        open.acquiring = false;
        match result {
            Err(e) if matches!(e.code(), Some(ServerCode::LicenseExpired)) => {
                self.notice(
                    Severity::Warning,
                    "The license has expired, so editing is off. You can still read. Ask your administrator to renew it.",
                );
            }
            Err(e) if matches!(e.code(), Some(ServerCode::LicenseSeatsFull)) => {
                self.notice(
                    Severity::Warning,
                    "All licensed seats are in use by other people, so you can look but not change anything. Ask your administrator for more seats.",
                );
            }
            Err(e) if matches!(e.code(), Some(ServerCode::IncompatibleClient)) => {
                self.notice(Severity::Warning, e.phrase());
            }
            Err(e) => {
                let held = matches!(e.code(), Some(ServerCode::LockHeld));
                if held {
                    self.notice(
                        Severity::Warning,
                        Phrase::new("session-look-only").with_phrase("error", e.phrase()),
                    );
                } else {
                    self.on_failure("Could not take the edit lock", &e);
                }
            }
            Ok(lease) => {
                open.lock_holder = Some(lease.holder.clone()).filter(|h| !h.is_empty());
                let length = Duration::from_millis(lease.expires_in_ms.max(1000));
                let mine = Lease {
                    token: lease.token,
                    last_ok: Instant::now(),
                    length,
                };
                if lease.last_seq == open.ws.confirmed_seq() {
                    self.enter_edit(mine);
                } else {
                    // Someone edited since we looked: reload, then continue.
                    open.resume_edit = Some(mine);
                    self.resync("the project changed before the lock was granted");
                }
            }
        }
    }

    fn enter_edit(&mut self, lease: Lease) {
        let Some(open) = self.open.as_mut() else {
            return;
        };
        let length = lease.length;
        open.lease = Some(lease);
        open.mode = Mode::Editing;
        open.ending = false;
        // Renew at a third of the lease length: two misses are survivable.
        let period = (length / 3).max(Duration::from_millis(500));
        let mut interval = tokio::time::interval_at(Instant::now() + period, period);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        self.renew = Some(interval);
    }

    fn set_read_only(&mut self) {
        self.renew = None;
        if let Some(open) = self.open.as_mut() {
            open.lease = None;
            open.mode = Mode::ReadOnly;
            open.ending = false;
            // We held it; the next version check says who has it now.
            open.lock_holder = None;
        }
    }

    /// The user is done editing: save what is pending, then release.
    fn end_edit(&mut self) {
        let Some(open) = self.open.as_mut() else {
            return;
        };
        if open.mode != Mode::Editing {
            return;
        }
        open.ending = true;
        self.drain = Some(DrainState {
            action: DrainAction::EndEdit,
            deadline: None,
            reply: None,
        });
        self.finish_ending();
    }

    async fn begin_drain(
        &mut self,
        action: DrainAction,
        timeout: Option<Duration>,
        reply: Option<oneshot::Sender<DrainOutcome>>,
    ) {
        if let Some(prev) = self.drain.take()
            && let Some(tx) = prev.reply
        {
            let _ = tx.send(DrainOutcome::Incomplete {
                pending: self.open.as_ref().map_or(0, |o| o.ws.pending_batches()),
                reason: self.say(&"superseded by another drain".into()),
            });
        }
        let has_pending = self
            .open
            .as_ref()
            .is_some_and(|o| o.ws.pending_batches() > 0 && o.lease.is_some());
        if let Some(open) = self.open.as_mut()
            && has_pending
        {
            open.ending = true;
        }
        self.drain = Some(DrainState {
            action,
            deadline: timeout.map(|t| Instant::now() + t),
            reply,
        });
        if has_pending {
            self.pump();
        } else {
            self.finish_drain().await;
        }
    }

    async fn finish_drain(&mut self) {
        let Some(drain) = self.drain.take() else {
            return;
        };
        match drain.action {
            DrainAction::EndEdit => self.finish_ending(),
            DrainAction::CloseProject => {
                self.close_project(true);
            }
            DrainAction::OpenProject(id) => {
                self.open_project(&id);
            }
            DrainAction::Shutdown => {
                if let Some(open) = self.open.as_mut()
                    && let Some(lease) = open.lease.take()
                    && let Some(conn) = self.conn.clone()
                {
                    let id = open.id.clone();
                    let _ = tokio::time::timeout(
                        Duration::from_secs(1),
                        conn.release(&id, &lease.token),
                    )
                    .await;
                }
                self.close_project(false);
                if let Some(tx) = drain.reply {
                    let _ = tx.send(DrainOutcome::Committed);
                }
                self.exiting = true;
            }
        }
    }

    /// Drops a waiting close or switch of the project (not an end of edit or
    /// a shutdown). Returns whether one was dropped.
    fn take_leave_drain(&mut self) -> bool {
        let leaving = self.drain.as_ref().is_some_and(|d| {
            matches!(
                d.action,
                DrainAction::CloseProject | DrainAction::OpenProject(_)
            )
        });
        if leaving {
            self.drain = None;
        }
        leaving
    }

    fn abort_drain(&mut self, reason: impl Into<Phrase>) {
        let Some(drain) = self.drain.take() else {
            return;
        };
        let reason = self.say(&reason.into());
        let pending = self.open.as_ref().map_or(0, |o| o.ws.pending_batches());
        if let Some(open) = self.open.as_mut() {
            open.ending = false;
        }
        match drain.action {
            DrainAction::Shutdown => {
                if let Some(tx) = drain.reply {
                    let _ = tx.send(DrainOutcome::Incomplete { pending, reason });
                }
                self.exiting = true;
            }
            DrainAction::CloseProject | DrainAction::OpenProject(_) => {
                self.notice(
                    Severity::Warning,
                    Phrase::new("session-leave-failed").with("reason", &reason),
                );
                self.leave_failed = Some(reason);
            }
            DrainAction::EndEdit => {}
        }
    }

    /// The user is done editing: save what is pending, then release.
    ///
    /// Editing stops when the release goes out, not when its answer comes
    /// back: the release itself makes the server announce a free lock, and a
    /// renew that was in flight when we asked may still be refused. Neither
    /// says anything was lost, and read-only is what the user asked for.
    fn finish_ending(&mut self) {
        let (epoch, id, token) = {
            let Some(open) = self.open.as_mut() else {
                return;
            };
            if !open.ending || open.ws.pending_batches() > 0 {
                return;
            }
            let Some(lease) = open.lease.take() else {
                return;
            };
            (open.epoch, open.id.clone(), lease.token.clone())
        };
        self.set_read_only();
        self.spawn(move |conn| async move {
            // Whether or not the release call works, we stop editing: the
            // lease expires on its own if the call never arrives.
            let _ = conn.release(&id, &token).await;
            Internal::Released { epoch }
        });
    }

    fn renew_lease(&mut self) {
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let Some(lease) = open.lease.as_ref() else {
            return;
        };
        let (epoch, id, token) = (open.epoch, open.id.clone(), lease.token.clone());
        self.spawn(move |conn| async move {
            Internal::Renewed {
                epoch,
                result: conn.renew(&id, &token).await,
            }
        });
    }

    fn on_renewed(&mut self, epoch: u64, result: Result<pb::Lease, ClientError>) {
        let Some(open) = self.open.as_mut().filter(|o| o.epoch == epoch) else {
            return;
        };
        // The lease is already gone: we released it, or lost it and went
        // read-only. A refusal now says nothing, so do not report one.
        if open.mode != Mode::Editing {
            return;
        }
        match result {
            Ok(_) => {
                if let Some(lease) = open.lease.as_mut() {
                    lease.last_ok = Instant::now();
                }
            }
            Err(e) => {
                let gone = matches!(
                    e.code(),
                    Some(ServerCode::LockInvalid | ServerCode::NotLocked | ServerCode::LockHeld)
                );
                let expired = open
                    .lease
                    .as_ref()
                    .is_none_or(|l| l.last_ok.elapsed() >= l.length);
                if gone || expired {
                    self.lose_lease("The edit lock was lost.");
                }
            }
        }
    }

    /// The lease is gone: unsaved edits cannot be saved. Roll them back,
    /// go read-only, and reload so the user sees the server's truth.
    fn lose_lease(&mut self, why: &'static str) {
        self.abort_drain(why);
        let Some(open) = self.open.as_mut() else {
            return;
        };
        let lost = open.ws.on_rejected();
        let text = Phrase::new(if lost > 0 {
            "session-lost-changes"
        } else {
            "session-lost-read-only"
        });
        self.notice(
            Severity::Warning,
            text.with_phrase("why", why.into()).with("n", lost),
        );
        self.history_cleared(Phrase::new("session-why-lock-lost"));
        self.resync("lease lost");
    }

    // ---- saving ----------------------------------------------------------

    /// Sends the next batch of edits if nothing is in flight.
    fn pump(&mut self) {
        let Some(open) = self.open.as_mut() else {
            return;
        };
        if open.lease.is_none() || open.resyncing {
            return;
        }
        let Some(submission) = open.ws.next_submission() else {
            return;
        };
        self.send_submission(&submission);
    }

    fn resend(&mut self) {
        let Some(open) = self.open.as_mut() else {
            return;
        };
        if let Some(submission) = open.ws.in_flight_submission() {
            self.send_submission(&submission);
        }
    }

    fn send_submission(&mut self, submission: &crate::workspace::Submission) {
        let Some(open) = self.open.as_mut() else {
            return;
        };
        let Some(lease) = open.lease.as_ref() else {
            return;
        };
        let encoded: Result<Vec<_>, _> = submission
            .ops
            .iter()
            .map(|op| open.codec.encode(op).map(bytes::Bytes::from))
            .collect();
        let ops = match encoded {
            Ok(ops) => ops,
            Err(_) => {
                open.ws.on_rejected();
                self.notice(
                    Severity::Error,
                    "That change cannot be saved: it is too large.",
                );
                return;
            }
        };
        let (epoch, id, token, base) = (
            open.epoch,
            open.id.clone(),
            lease.token.clone(),
            submission.base_seq,
        );
        let uses = submission.company_library_item_ids.clone();
        self.saving = self.spawn(move |conn| async move {
            Internal::Submitted {
                epoch,
                result: conn
                    .submit_with_library_uses(&id, &token, base, ops, uses)
                    .await,
            }
        });
    }

    fn on_submitted(&mut self, epoch: u64, result: Result<u64, ClientError>) {
        if self.open.as_ref().is_none_or(|o| o.epoch != epoch) {
            return;
        }
        match result {
            Ok(last_seq) => {
                let accepted = self.open.as_mut().map(|o| {
                    o.reviews.refresh(true);
                    o.ws.accept_with_company_metadata(last_seq)
                });
                if matches!(accepted, Some(Err(WorkspaceError::Desync { .. }))) {
                    self.resync("the server's sequence does not match");
                    return;
                }
                if let Some(Ok((Some(tree), _))) = accepted
                    && let Some(open) = self.open.as_mut()
                {
                    open.company.offer = Some(crate::state::CompanyLibraryOffer {
                        tree,
                        token: self.revision + 1,
                    });
                }
                if matches!(accepted, Some(Ok((_, true)))) {
                    self.load_company_library();
                }
                self.pump();
                self.compare_server_risks();
                if self
                    .open
                    .as_ref()
                    .is_some_and(|o| o.ws.pending_batches() == 0)
                {
                    self.request_risks();
                }
            }
            Err(e) => self.on_submit_failed(epoch, &e),
        }
    }

    fn on_submit_failed(&mut self, epoch: u64, error: &ClientError) {
        match error.code() {
            Some(ServerCode::StaleBase { .. }) => {
                self.abort_drain("the project changed on the server");
                if let Some(open) = self.open.as_mut() {
                    open.ws.on_rejected();
                }
                self.notice(Severity::Warning, "The project changed on the server. It was reloaded; your last change was not saved.");
                self.history_cleared("the project was reloaded");
                self.resync("stale base");
            }
            Some(ServerCode::LockInvalid | ServerCode::NotLocked | ServerCode::LockHeld) => {
                self.lose_lease("The edit lock was lost.");
            }
            Some(ServerCode::MalformedOp | ServerCode::RejectedOp) => {
                self.abort_drain(
                    Phrase::new("session-refused-reason").with_phrase("error", error.phrase()),
                );
                if let Some(open) = self.open.as_mut() {
                    open.ws.on_rejected();
                }
                self.notice(
                    Severity::Error,
                    Phrase::new("session-refused").with_phrase("error", error.phrase()),
                );
                self.history_cleared("the server refused a change");
            }
            _ if error.is_transient() => {
                // Keep the edits; try the same call again shortly.
                let delay = self.config.retry_delay;
                self.after(delay, Internal::RetrySubmit { epoch });
                self.notice(
                    Severity::Warning,
                    "Saving is delayed: the server cannot be reached. Retrying.",
                );
            }
            _ => {
                self.abort_drain(
                    Phrase::new("session-unsaved-reason").with_phrase("error", error.phrase()),
                );
                if let Some(open) = self.open.as_mut() {
                    open.ws.on_rejected();
                }
                self.on_failure("Could not save the change", error);
                self.history_cleared("a change could not be saved");
            }
        }
    }

    // ---- commands --------------------------------------------------------

    fn on_command(&mut self, (command, review): QueuedCommand) {
        match command {
            Command::Shutdown => {}
            Command::Reconnect => {
                self.connection = ConnectionView::Connecting;
                self.connect();
            }
            Command::Refresh => self.refresh_projects(),
            Command::CreateProject {
                name,
                methodology_key,
            } => {
                self.spawn(move |conn| async move {
                    Internal::Created(conn.create_project(&name, &methodology_key).await)
                });
            }
            Command::OpenProject { id } => {
                self.leave_failed = None;
                if self
                    .open
                    .as_ref()
                    .is_some_and(|o| o.ws.pending_batches() > 0 && o.lease.is_some())
                {
                    if let Some(open) = self.open.as_mut() {
                        open.ending = true;
                    }
                    self.drain = Some(DrainState {
                        action: DrainAction::OpenProject(id),
                        deadline: None,
                        reply: None,
                    });
                    self.pump();
                } else {
                    self.open_project(&id);
                }
            }
            Command::CloseProject => {
                self.leave_failed = None;
                if self
                    .open
                    .as_ref()
                    .is_some_and(|o| o.ws.pending_batches() > 0 && o.lease.is_some())
                {
                    if let Some(open) = self.open.as_mut() {
                        open.ending = true;
                    }
                    self.drain = Some(DrainState {
                        action: DrainAction::CloseProject,
                        deadline: None,
                        reply: None,
                    });
                    self.pump();
                } else {
                    self.close_project(true);
                }
            }
            Command::SelectThreat(position) => {
                if let Some(open) = self.open.as_mut() {
                    open.ui.selected_threat = shown_threats(open).get(position).map(|t| t.id);
                    open.ui.selected_node = None;
                }
            }
            Command::SelectNode(position) => self.select_node(position),
            Command::ShowResidual(on) => {
                if let Some(open) = self.open.as_mut() {
                    open.ui.show_residual = on;
                }
            }
            Command::SetSystemView(view) => {
                if let Some(open) = self.open.as_mut() {
                    open.ui.system_view = view.normalized(open.ws.project());
                }
            }
            Command::Reload => self.reload(),
            Command::BeginEdit => {
                self.leave_failed = None;
                self.begin_edit();
            }
            Command::CancelLeave => {
                if self.take_leave_drain()
                    && let Some(open) = self.open.as_mut()
                {
                    open.ending = false;
                }
                self.leave_failed = None;
            }
            Command::DiscardAndClose => {
                self.take_leave_drain();
                // A save that still waits for the network must not get through
                // once the network is back.
                if let Some(saving) = self.saving.take() {
                    saving.abort();
                }
                if let Some(open) = self.open.as_mut() {
                    let lost = open.ws.on_rejected();
                    if lost > 0 {
                        self.notice(
                            Severity::Warning,
                            Phrase::new("session-discarded").with("n", lost),
                        );
                    }
                }
                self.leave_failed = None;
                self.close_project(true);
            }
            Command::EndEdit => self.end_edit(),
            Command::Edit(edit) => {
                self.edit(&edit);
            }
            Command::BeginDraft(kind) => self.begin_draft(kind),
            Command::CreateClaimFromAssumption(id) => {
                if self
                    .open
                    .as_ref()
                    .is_some_and(|o| o.ws.project().assumption_idx(&id).is_some())
                    && self.can_edit()
                {
                    if let Some(open) = self.open.as_mut() {
                        open.ui.selected_assumption = Some(id);
                        open.ui.page = Page::Assumptions;
                    }
                    self.begin_draft(DraftKind::Claim);
                }
            }
            Command::CommitDraft { name, next } => self.commit_draft(&name, next),
            Command::CancelDraft => self.set_draft(None),
            Command::SetDraftAsset(asset) => {
                if let Some(open) = self.open.as_mut() {
                    open.ui.draft_asset = Some(asset);
                }
                self.pump();
            }
            Command::SetDraftCategory(category) => {
                if let Some(open) = self.open.as_mut() {
                    open.ui.draft_category = Some(category);
                }
                self.pump();
            }
            Command::SetDraftComponent(component) => {
                if let Some(open) = self.open.as_mut() {
                    open.ui.draft_component = Some(component);
                }
                self.pump();
            }
            Command::SetDraftTo(component) => {
                if let Some(open) = self.open.as_mut() {
                    open.ui.draft_to = Some(component);
                }
                self.pump();
            }
            Command::SetDraftInterfaceKind(kind) => {
                if let Some(open) = self.open.as_mut() {
                    open.ui.draft_interface_kind = Some(kind);
                }
                self.pump();
            }
            Command::SuggestTreeNodes => self.suggest_tree_nodes(),
            Command::ReviewSuggestions { place, action } => self.review(place, action),
            Command::AcceptSuggestion(index) => self.accept_suggestion(index),
            Command::AcceptAllSuggestions => self.accept_all_suggestions(),
            Command::RejectSuggestion(index) => self.reject_suggestion(index),
            Command::RejectAllSuggestions => self.reject_all_suggestions(),
            Command::ShowPage(page) => self.show_page(page),
            Command::SetFind { text, regex } => {
                if let Some(open) = self.open.as_mut() {
                    open.find = crate::find::Find::new(&text, regex);
                }
            }
            Command::Select {
                selection,
                navigate,
            } => {
                if let Some(open) = self.open.as_mut() {
                    let prev_page = open.ui.page;
                    open.ui.draft = None;
                    open.ui.draft_assumption = None;
                    pages::select(&mut open.ui, selection);
                    if navigate {
                        let page = pages::page_of(selection);
                        if prev_page != page {
                            open.find = None;
                        }
                        self.show_page(page);
                    }
                }
            }
            Command::RenameProject(name) => {
                let Some(open) = self.open.as_ref() else {
                    return;
                };
                let Some(lease) = open.lease.as_ref() else {
                    self.notice(Severity::Info, "Press Edit to take the edit lock first.");
                    return;
                };
                let (epoch, id, token) = (open.epoch, open.id.clone(), lease.token.clone());
                self.spawn(move |conn| async move {
                    Internal::Renamed {
                        epoch,
                        result: conn.rename_project(&id, &token, &name).await,
                    }
                });
            }
            Command::DeleteProject(id) => {
                self.spawn(move |conn| async move {
                    let result = conn.delete_project(&id).await;
                    Internal::Deleted { id, result }
                });
            }
            Command::LoadBaselines => self.load_baselines(),
            Command::CreateBaseline(name) => {
                let Some(open) = self.open.as_ref() else {
                    return;
                };
                if open.ws.pending_batches() > 0 {
                    self.notice(
                        Severity::Info,
                        "Some changes are not saved yet. Try again in a moment, so the baseline includes them.",
                    );
                    return;
                }
                let (epoch, id) = (open.epoch, open.id.clone());
                self.spawn(move |conn| async move {
                    Internal::BaselineCreated {
                        epoch,
                        result: conn.create_baseline(&id, &name).await,
                    }
                });
            }
            Command::CompareWith(None) => {
                if let Some(open) = self.open.as_mut() {
                    open.compare = None;
                }
            }
            Command::CompareWith(Some(baseline)) => self.compare_with(baseline),
            Command::LoadHistory => self.load_history(),
            Command::LoadCompanyLibrary => self.load_company_library(),
            Command::LoadCompanyLibraryItem { item_id } => self.load_company_item(item_id),
            Command::SaveCompanyLibraryDraft {
                item,
                sources,
                confirm_internal_sharing,
            } => {
                self.save_company_draft(*item, sources, confirm_internal_sharing);
            }
            Command::SetCompanyLibraryState { item_id, state } => {
                self.set_company_state(item_id, state)
            }
            Command::InsertCompanyLibrary {
                item_id,
                mode,
                options,
                slots,
            } => {
                self.insert_company_item(item_id, mode, options, &slots);
            }
            Command::LoadFigures => self.load_figures(),
            Command::LoadReviews => {
                if let Some(open) = self.open.as_mut()
                    && !open.reviews.loading
                    && review.is_some_and(|r| r.0 == open.epoch)
                {
                    open.reviews.current = false;
                }
            }
            Command::AddReview(action) => self.append_review(review, None, action),
            Command::AppendReview { request_id, action } => {
                self.append_review(review, Some(request_id), action)
            }
            Command::PutFigure {
                caption,
                target,
                data,
            } => {
                let Some(open) = self.open.as_ref() else {
                    return;
                };
                let Some(lease) = open.lease.as_ref() else {
                    self.notice(Severity::Info, "Press Edit to take the edit lock first.");
                    return;
                };
                let (epoch, id, token) = (open.epoch, open.id.clone(), lease.token.clone());
                self.spawn(move |conn| async move {
                    let result = conn
                        .put_figure(&id, &token, &caption, &target, data.clone())
                        .await
                        .map(|info| figure_from_pb(info, data));
                    Internal::FigureSaved { epoch, result }
                });
            }
            Command::UpdateFigure {
                figure_id,
                caption,
                target,
            } => {
                let Some(open) = self.open.as_ref() else {
                    return;
                };
                let Some(lease) = open.lease.as_ref() else {
                    self.notice(Severity::Info, "Press Edit to take the edit lock first.");
                    return;
                };
                let (epoch, id, token) = (open.epoch, open.id.clone(), lease.token.clone());
                self.spawn(move |conn| async move {
                    let result = conn
                        .update_figure(&id, &token, &figure_id, &caption, &target)
                        .await
                        .map(|info| figure_from_pb(info, Vec::new()));
                    Internal::FigureSaved { epoch, result }
                });
            }
            Command::DeleteFigure { figure_id } => {
                let Some(open) = self.open.as_ref() else {
                    return;
                };
                let Some(lease) = open.lease.as_ref() else {
                    self.notice(Severity::Info, "Press Edit to take the edit lock first.");
                    return;
                };
                let (epoch, id, token) = (open.epoch, open.id.clone(), lease.token.clone());
                self.spawn(move |conn| async move {
                    let result = conn.delete_figure(&id, &token, &figure_id).await;
                    Internal::FigureDeleted {
                        epoch,
                        figure_id,
                        result,
                    }
                });
            }
            Command::PreviewExcelImport { bytes, mapping } => {
                self.preview_excel_import(&bytes, &mapping);
            }
            Command::ApplyExcelImport => self.apply_excel_import(),
            Command::ClearExcelPreview => {
                if let Some(open) = self.open.as_mut() {
                    open.excel_preview = None;
                }
            }
            Command::Export {
                kind,
                path,
                profile,
            } => self.export(kind, path, *profile, None),
            Command::ExportEvidence {
                kind,
                path,
                profile,
                project_id,
                confirmed_seq,
            } => self.export(kind, path, *profile, Some((&project_id, confirmed_seq))),
            Command::CheckForUpdates => self.check_for_updates(),
            Command::DownloadUpdate => self.download_update(),
            Command::LoadEvents | Command::LoadSessions | Command::LoadUsers
                if self.me.is_none() =>
            {
                self.admin_wanted = true;
            }
            Command::LoadEvents => self.load_events(),
            Command::LoadSessions => self.load_sessions(),
            Command::LoadMemberships => self.load_memberships(),
            Command::SetMembership { member, role } => {
                let Some(id) = self.open.as_ref().map(|o| o.id.clone()) else {
                    return;
                };
                let what = Phrase::new("session-member-set")
                    .with("member", member_name(&member))
                    .with("role", self.role_name(&role));
                self.spawn(move |conn| async move {
                    let result = conn.set_membership(&id, &member, &role).await.map(|_| ());
                    Internal::MembershipDone { what, result }
                });
            }
            Command::RemoveMembership { member } => {
                let Some(id) = self.open.as_ref().map(|o| o.id.clone()) else {
                    return;
                };
                let what =
                    Phrase::new("session-member-remove").with("member", member_name(&member));
                self.spawn(move |conn| async move {
                    let result = conn.remove_membership(&id, &member).await;
                    Internal::MembershipDone { what, result }
                });
            }
            Command::LoadUsers => {
                self.load_users();
                self.load_settings();
            }
            Command::Admin(action) => self.admin(action),
            Command::BreakLock => {
                let Some(open) = self.open.as_ref() else {
                    return;
                };
                let id = open.id.clone();
                self.spawn(move |conn| async move {
                    Internal::AdminDone {
                        what: "Break the edit lock".into(),
                        result: conn.break_lock(&id).await,
                        reload_users: false,
                    }
                });
            }
            Command::VerifyAudit => {
                let Some(open) = self.open.as_ref() else {
                    return;
                };
                let id = open.id.clone();
                self.spawn(
                    move |conn| async move { Internal::Audit(conn.verify_audit(&id).await) },
                );
            }
            Command::ChangePassword { current, new } => {
                self.spawn(move |conn| async move {
                    Internal::PasswordChanged(conn.change_password(&current, &new).await)
                });
            }
            Command::LogOut => {
                self.close_project(true);
                let events = self.events.clone();
                match self.conn.clone() {
                    Some(conn) => {
                        tokio::spawn(async move {
                            // Best effort: the session ends on the server at
                            // its expiry anyway.
                            let _ = conn.log_out().await;
                            let _ = events.send(Internal::LoggedOut).await;
                        });
                    }
                    None => {
                        tokio::spawn(async move {
                            let _ = events.send(Internal::LoggedOut).await;
                        });
                    }
                }
            }
            Command::Undo => self.history(true, 1),
            Command::UndoTo(n) => self.history(true, n),
            Command::Redo => self.history(false, 1),
            Command::CreateSample => {
                let (user, now) = (self.config.user.clone(), (self.config.clock_ms)());
                let _ = self.apply_edit(
                    |project| {
                        if project.asset_count() > 0 {
                            return Err("the project already has content".into());
                        }
                        sample_ops(project.methodology(), &user, now)
                            .ok_or_else(|| "this methodology has no sample".into())
                    },
                    Origin::Edit,
                );
            }
            Command::DismissNotice(id) => self.notices.retain(|n| n.id != id),
        }
    }

    fn select_node(&mut self, position: Option<usize>) {
        let Some(open) = self.open.as_mut() else {
            return;
        };
        let Some(position) = position else {
            open.ui.selected_node = None;
            return;
        };
        let Some(view) = tree_view_cached(&open.ws, &open.ui, open.cached_scene.as_ref()) else {
            return;
        };
        let Some(idx) = u32::try_from(position)
            .ok()
            .and_then(|p| view.scene.node_idx(p))
        else {
            return;
        };
        let project = open.ws.project();
        let node = project
            .attack_tree_idx(&view.tree)
            .and_then(|t| project.attack_tree(t))
            .and_then(|t| t.id_of(idx))
            .or_else(|| {
                open.ws
                    .suggestions()
                    .and_then(|b| b.preview_tree(project, view.tree))
                    .and_then(|(pt, _)| pt.id_of(idx))
            });
        open.ui.selected_node = node;
    }

    fn review(&mut self, place: SuggestionPlace, action: SuggestionAction) {
        if !self.can_edit() {
            return;
        }
        let asks = matches!(
            action,
            SuggestionAction::Generate { .. } | SuggestionAction::Explain
        );
        if asks && self.ask_model(place, action) {
            return;
        }
        self.review_here(place, action);
    }

    /// Asks the company's model what `place` does not have. False if there is
    /// no server to ask or no threat the tree belongs to.
    fn ask_model(&mut self, place: SuggestionPlace, action: SuggestionAction) -> bool {
        let selected_node = match action {
            SuggestionAction::Generate { selected_node } => selected_node,
            _ => None,
        };
        let explain = action == SuggestionAction::Explain;
        let Some(open) = self.open.as_ref().filter(|_| self.conn.is_some()) else {
            return false;
        };
        let (kind, threat, looking) = match place {
            SuggestionPlace::Threats if explain => (
                "threat_reasons",
                String::new(),
                "Writing reasons for the threats that say least about why they are here.",
            ),
            SuggestionPlace::Damages if explain => (
                "damage_reasons",
                String::new(),
                "Writing reasons for the damage scenarios that say least about why they are here.",
            ),
            SuggestionPlace::Threats => (
                "threats",
                String::new(),
                "Looking for threats this analysis does not have yet.",
            ),
            SuggestionPlace::Damages => (
                "damages",
                String::new(),
                "Looking for damage scenarios this analysis does not have yet.",
            ),
            SuggestionPlace::Tree(tree) => {
                let project = open.ws.project();
                let idx = project.attack_tree_idx(&tree);
                let Some((_, threat, _)) = project
                    .threat_scenarios()
                    .find(|(_, _, t)| idx.is_some() && t.attack_tree() == idx)
                else {
                    return false;
                };
                (
                    "paths",
                    threat.to_string(),
                    "Looking for attack paths this tree does not have yet.",
                )
            }
        };
        let (epoch, id) = (open.epoch, open.id.clone());
        let seen = open
            .ideas_seen
            .iter()
            .filter(|(at, _)| *at == place && !explain)
            .map(|(_, title)| title.clone())
            .collect();
        self.notice(Severity::Info, looking);
        self.spawn(move |conn| async move {
            Internal::Missed {
                epoch,
                place,
                selected_node,
                result: conn.propose_ai_missed(&id, kind, &threat, seen).await,
            }
        });
        true
    }

    /// Shows the model's ideas above those that still wait here. Without any a
    /// tree gets the steps of the local table; for threats and damage there is
    /// no other source.
    fn show_missed(
        &mut self,
        place: SuggestionPlace,
        selected_node: Option<aegis_model::NodeId>,
        result: Result<pb::ProposeAiMissedResponse, ClientError>,
    ) {
        if !self.can_edit() {
            return;
        }
        let Some(open) = self.open.as_mut() else {
            return;
        };
        // A reason is not kept: it can be asked for again, and two for the same
        // entry would overwrite each other.
        let is_new = |i: &SuggestionItem| !matches!(i.preview(), GhostPreview::Modification { .. });
        let old = open.ws.suggestions().map_or(&[][..], |b| b.items());
        // The steps of the local table make room for the model's ideas.
        let by_model = |i: &SuggestionItem| {
            let mut answers = open.asked_model.iter();
            answers.any(|(_, ideas)| ideas.contains(&i.id()))
        };
        let (waiting, dropped): (Vec<_>, Vec<_>) = old
            .iter()
            .cloned()
            .partition(|i| place.has(i) && is_new(i) && by_model(i));
        let nothing_waits = waiting.is_empty();
        let shown = result.map_err(|e| e.phrase()).and_then(|answer| {
            let mut branch = crate::suggest::branch_of(&answer, open.ws.project())?;
            let ideas: Vec<_> = branch.items().iter().map(SuggestionItem::id).collect();
            let titles: Vec<_> = branch
                .items()
                .iter()
                .filter(|i| is_new(i))
                .map(|i| (place, i.title().to_owned()))
                .collect();
            let mut both = branch.clone();
            if waiting.into_iter().try_for_each(|i| both.push(i)).is_ok()
                && both.validate(open.ws.project()).is_ok()
            {
                branch = both;
            }
            open.ws
                .set_suggestions(Some(branch))
                .map_err(|e| e.phrase())?;
            Ok((answer.audit_id, ideas, titles))
        });
        match shown {
            Ok((audit, ideas, titles)) => {
                // Nobody has decided about what had to make room, so it may
                // come back.
                open.ideas_seen
                    .retain(|(_, title)| !dropped.iter().any(|i| i.title() == title));
                open.ideas_seen.extend(titles);
                let pending = open.ws.suggestions();
                open.asked_model.retain(|(_, of)| {
                    of.iter()
                        .any(|i| pending.is_some_and(|b| b.get(*i).is_some()))
                });
                open.asked_model.push((audit, ideas));
                open.cached_scene = None;
            }
            Err(reason) if matches!(place, SuggestionPlace::Tree(_)) && nothing_waits => {
                self.notice(
                    Severity::Info,
                    Phrase::new("session-suggest-built-in").with_phrase("error", reason),
                );
                self.review_here(place, SuggestionAction::Generate { selected_node });
            }
            Err(reason) => self.notice(
                Severity::Warning,
                Phrase::new("session-suggest-none").with_phrase("error", reason),
            ),
        }
    }

    fn review_here(&mut self, place: SuggestionPlace, action: SuggestionAction) {
        use SuggestionAction::{Accept, AcceptAll, Explain, Generate, Reject, RejectAll};
        let (user, now) = (&self.config.user, (self.config.clock_ms)());
        let Some(open) = self.open.as_mut() else {
            return;
        };
        match crate::suggest::review(&mut open.ws, place, action, user, now) {
            Ok(queued) => {
                // The first one accepted, or the last one rejected, is the
                // person's decision on an answer of the model.
                let accepted = matches!(action, Accept(_) | AcceptAll(_));
                let decided = open.asked_model.extract_if(.., |(_, ideas)| match action {
                    Accept(id) => ideas.contains(&id),
                    Reject(id) => {
                        let before = ideas.len();
                        ideas.retain(|i| *i != id);
                        ideas.is_empty() && before == 1
                    }
                    AcceptAll(_) | RejectAll(_) => true,
                    Generate { .. } | Explain => false,
                });
                let decided: Vec<_> = decided.map(|(audit, _)| audit).collect();
                for audit in decided {
                    self.spawn(move |conn| async move {
                        Internal::AiDecision(conn.record_ai_decision(audit, accepted).await)
                    });
                }
                let Some(open) = self.open.as_mut() else {
                    return;
                };
                open.cached_scene = None;
                if queued {
                    open.cached_lint_count = None;
                    self.pump();
                }
            }
            Err(e) => self.notice(
                Severity::Warning,
                Phrase::new("session-suggestions-refused").with_phrase("error", e),
            ),
        }
    }

    fn suggest_tree_nodes(&mut self) {
        if !self.can_edit() {
            return;
        }
        let Some(open) = self.open.as_mut() else {
            return;
        };
        let branch = match crate::suggest::suggest_tree_nodes(&open.ws, &open.ui) {
            Ok(branch) => branch,
            Err(e) => {
                self.notice(
                    Severity::Warning,
                    Phrase::new("session-suggest-failed").with_phrase("error", e.phrase()),
                );
                return;
            }
        };
        let count = branch.len();
        if let Err(e) = open.ws.set_suggestions(Some(branch)) {
            self.notice(
                Severity::Warning,
                Phrase::new("session-suggest-unstaged").with_phrase("error", e.phrase()),
            );
            return;
        }
        open.cached_scene = None;
        self.notice(
            Severity::Info,
            Phrase::new("session-suggested").with("n", count),
        );
    }

    fn accept_suggestion(&mut self, index: usize) {
        if !self.can_edit() {
            return;
        }
        let (user, now) = (self.config.user.clone(), (self.config.clock_ms)());
        let Some(open) = self.open.as_mut() else {
            return;
        };
        let Some(id) = open
            .ws
            .suggestions()
            .and_then(|branch| branch.items().get(index))
            .map(aegis_model::SuggestionItem::id)
        else {
            return;
        };
        match open.ws.accept_suggestion(id, &user, now) {
            Ok(()) => {
                open.cached_scene = None;
                open.cached_lint_count = None;
                self.pump();
            }
            Err(e) => {
                self.notice(
                    Severity::Warning,
                    Phrase::new("session-suggestion-refused").with_phrase("error", e.phrase()),
                );
            }
        }
    }

    fn accept_all_suggestions(&mut self) {
        if !self.can_edit() {
            return;
        }
        let (user, now) = (self.config.user.clone(), (self.config.clock_ms)());
        let Some(open) = self.open.as_mut() else {
            return;
        };
        match open.ws.accept_all_suggestions(&user, now) {
            Ok(count) if count > 0 => {
                open.cached_scene = None;
                open.cached_lint_count = None;
                self.pump();
            }
            Ok(_) => {}
            Err(e) => {
                self.notice(
                    Severity::Warning,
                    Phrase::new("session-suggestions-refused").with_phrase("error", e.phrase()),
                );
            }
        }
    }

    fn reject_suggestion(&mut self, index: usize) {
        let Some(open) = self.open.as_mut() else {
            return;
        };
        let Some(id) = open
            .ws
            .suggestions()
            .and_then(|branch| branch.items().get(index))
            .map(aegis_model::SuggestionItem::id)
        else {
            return;
        };
        if open.ws.reject_suggestion(id).is_ok() {
            open.cached_scene = None;
        }
    }

    fn reject_all_suggestions(&mut self) {
        let Some(open) = self.open.as_mut() else {
            return;
        };
        if open.ws.reject_all_suggestions() > 0 {
            open.cached_scene = None;
        }
    }

    fn preview_excel_import(&mut self, bytes: &[u8], mapping: &crate::excel::ExcelMapping) {
        let (user, now) = (self.config.user.clone(), (self.config.clock_ms)());
        let Some(open) = self.open.as_mut() else {
            return;
        };
        let wb = match crate::excel::read_workbook(bytes) {
            Ok(wb) => wb,
            Err(e) => {
                self.notice(
                    Severity::Warning,
                    Phrase::new("session-excel-unreadable").with_phrase("error", e.phrase()),
                );
                return;
            }
        };
        match crate::excel::preview_import(open.ws.project(), &wb, mapping, &user, now) {
            Ok(preview) => {
                let summary = Phrase::new("session-excel-preview")
                    .with("sheet", &preview.active_sheet)
                    .with_phrase("summary", preview.summary_phrase());
                open.excel_preview = Some(preview);
                self.notice(Severity::Info, summary);
            }
            Err(e) => {
                self.notice(
                    Severity::Warning,
                    Phrase::new("session-excel-preview-failed").with_phrase("error", e.phrase()),
                );
            }
        }
    }

    fn apply_excel_import(&mut self) {
        if !self.can_edit() {
            return;
        }
        let ops = {
            let Some(open) = self.open.as_mut() else {
                return;
            };
            let Some(preview) = open.excel_preview.take() else {
                self.notice(
                    Severity::Info,
                    "Preview an Excel workbook first before applying the import.",
                );
                return;
            };
            preview.ops
        };
        if ops.is_empty() {
            self.notice(
                Severity::Info,
                "The Excel preview has no new elements to import.",
            );
            return;
        }
        let count = ops.len();
        if self.apply_edit(|_| Ok(ops), Origin::Edit) {
            self.notice(
                Severity::Info,
                Phrase::new("session-excel-imported").with("n", count),
            );
        }
    }

    /// Whether edits are allowed right now; tells the user why not.
    fn can_edit(&mut self) -> bool {
        let state = self.open.as_ref().map(|o| (o.mode, o.resyncing));
        match state {
            Some((Mode::Editing, false)) => true,
            Some((_, true)) => {
                self.notice(
                    Severity::Info,
                    "The project is reloading. Try again in a moment.",
                );
                false
            }
            Some((Mode::ReadOnly, false)) => {
                self.notice(Severity::Info, "Press Edit to take the edit lock first.");
                false
            }
            None => false,
        }
    }

    /// Applies an edit locally and queues it. Returns whether it was applied.
    fn apply_edit(
        &mut self,
        build: impl FnOnce(&Project) -> Result<Vec<aegis_model::Op>, Phrase>,
        origin: Origin,
    ) -> bool {
        self.apply_edit_as(build, origin, None, None)
    }

    /// [`apply_edit`](Self::apply_edit) with the label the undo step gets.
    fn apply_edit_as(
        &mut self,
        build: impl FnOnce(&Project) -> Result<Vec<aegis_model::Op>, Phrase>,
        origin: Origin,
        label: Option<Label>,
        mut metadata: Option<BatchMetadata>,
    ) -> bool {
        if !self.can_edit() {
            return false;
        }
        let Some(open) = self.open.as_mut() else {
            return false;
        };
        let ops = match build(open.ws.project()) {
            Ok(ops) => ops,
            Err(why) => {
                // UI-10.11: an action error is a sticky error toast.
                self.notice(
                    Severity::Error,
                    Phrase::new("session-change-impossible").with_phrase("error", why),
                );
                return false;
            }
        };
        if ops.is_empty() {
            return true;
        }
        let setting_snap = (origin == Origin::Edit)
            .then(|| setting_toast_before(&open.ws, &ops, &shared(self.config.language)))
            .flatten();
        let condition_snap = (origin == Origin::Edit)
            .then(|| crate::exclusion::ConditionSnapshot::capture(&open.ws, &ops))
            .flatten();
        if let Some(meta) = metadata.as_mut() {
            meta.offer_tree = meta.offer_tree.filter(|tree| {
                ops.iter()
                    .any(|op| company_library::affects_tree(op, *tree))
            });
        }
        let result = match metadata {
            Some(meta) => open.ws.apply_attributed(ops, origin, label, Some(meta)),
            None => open.ws.apply_labeled(ops, origin, label),
        };
        match result {
            Ok(()) => {
                open.cached_scene = None;
                open.cached_lint_count = None;
                let words = shared(self.config.language);
                let toast = if let Some(snap) = setting_snap {
                    Some(setting_toast_after(&open.ws, snap, &words))
                } else if let Some(snap) = condition_snap {
                    Some(snap.toast_in(&open.ws, &words))
                } else {
                    // UI-10.9: a removal happens at once; the toast says what was
                    // removed and offers the way back.
                    (origin == Origin::Edit)
                        .then(|| {
                            open.ws
                                .undo_label()
                                .filter(|l| l.is_removal() || l.is_bulk())
                                .map(|l| l.past_in(&words))
                        })
                        .flatten()
                };
                if let Some(text) = toast {
                    self.notice_with(Severity::Info, Phrase::Text(text), Some(NoticeAction::Undo));
                }
                self.pump();
                true
            }
            Err(e) => {
                self.notice(
                    Severity::Error,
                    Phrase::new("session-change-refused").with_phrase("error", e.phrase()),
                );
                false
            }
        }
    }

    /// Applies one edit as the user; true if it was applied.
    fn edit(&mut self, edit: &Edit) -> bool {
        self.edit_with_company_use(edit, None)
    }

    fn edit_with_company_use(&mut self, edit: &Edit, company_item_id: Option<String>) -> bool {
        let (user, now) = (self.config.user.clone(), (self.config.clock_ms)());
        // A bulk edit counts only the elements it changes (UI-04).
        let pruned = matches!(edit, Edit::Batch(_))
            .then(|| {
                let open = self.open.as_ref()?;
                Some(edit.clone().changing(open.ws.project()))
            })
            .flatten();
        let edit = pruned.as_ref().unwrap_or(edit);
        let offer_tree = match edit {
            Edit::InsertLibraryItem { mode, .. } => Some(company_library::insert_tree(mode)),
            Edit::Batch(items) if items.len() >= 5 => self
                .open
                .as_ref()
                .filter(|o| o.ui.page == Page::Trees)
                .and_then(|o| o.ui.selected_tree),
            _ => None,
        };
        let metadata =
            (company_item_id.is_some() || offer_tree.is_some()).then_some(BatchMetadata {
                company_item_id,
                offer_tree,
            });
        let created = edit.created();
        let applied = self.apply_edit_as(
            |project| edit.to_ops(project, &user, now).map_err(|e| e.phrase()),
            Origin::Edit,
            edit.bulk_label(),
            metadata,
        );
        if applied
            && let Some(selection) = created
            && let Some(open) = self.open.as_mut()
        {
            pages::select(&mut open.ui, selection);
        }
        applied
    }

    /// Sets or clears the draft; a new draft gets a new sequence number.
    fn set_draft(&mut self, draft: Option<DraftKind>) {
        if let Some(open) = self.open.as_mut() {
            open.ui.draft = draft;
            open.ui.draft_error = None;
            if draft.is_some() {
                open.ui.draft_seq += 1;
            } else {
                open.ui.draft_assumption = None;
            }
            self.pump();
        }
    }

    fn begin_draft(&mut self, kind: DraftKind) {
        if !self.can_edit() {
            return;
        }
        let prev_page = self.open.as_ref().map(|o| o.ui.page);
        // The page opens first: leaving a page drops its draft.
        self.show_page(kind.page());
        if let Some(open) = self.open.as_mut() {
            // UI-08.2: fill what the context gives: the selected asset, or the
            // only asset there is.
            let assets = pages::asset_rows(&open.ws);
            open.ui.draft_category = None;
            open.ui.draft_to = None;
            open.ui.draft_interface_kind = None;
            open.ui.draft_damage = None;
            open.ui.draft_threat = None;
            open.ui.draft_control = None;
            // Row-action context (UI-09): the selected element of the page the
            // user came from becomes the parent of the new element.
            open.ui.draft_damage = open.ui.selected_damage;
            open.ui.draft_threat = open.ui.selected_threat;
            open.ui.draft_control = open.ui.selected_control;
            open.ui.draft_assumption = (kind == DraftKind::Claim
                && prev_page == Some(Page::Assumptions))
            .then_some(open.ui.selected_assumption)
            .flatten()
            .filter(|id| open.ws.project().assumption_idx(id).is_some());
            let components = pages::component_rows(&open.ws);
            let only_component = match components.as_slice() {
                [only] => Some(only.id),
                _ => None,
            };
            open.ui.draft_component = open
                .ui
                .selected_component
                .filter(|id| components.iter().any(|c| c.id == *id))
                .or(only_component);
            let only = match assets.as_slice() {
                [only] => Some(only.id),
                _ => None,
            };
            open.ui.draft_asset = open
                .ui
                .selected_asset
                .filter(|id| assets.iter().any(|a| a.id == *id))
                .or(only);
        }
        self.set_draft(Some(kind));
    }

    /// UI-08: the draft becomes one element, or nothing. An empty name drops
    /// the draft without an op; a refused edit keeps it (and says why).
    fn commit_draft(&mut self, name: &str, next: bool) {
        let Some(kind) = self.open.as_ref().and_then(|o| o.ui.draft) else {
            return;
        };
        let name = name.trim();
        if name.is_empty() {
            self.set_draft(None);
            return;
        }
        // UI-08.2: nothing is created until every required field has a value.
        let Some(open) = self.open.as_ref() else {
            return;
        };
        if open.ui.draft_incomplete() {
            return;
        }
        let (asset, category) = (open.ui.draft_asset, open.ui.draft_category);
        let (component, to, interface_kind) = (
            open.ui.draft_component,
            open.ui.draft_to,
            open.ui.draft_interface_kind,
        );
        let (damage, threat, control) = (
            open.ui.draft_damage,
            open.ui.draft_threat,
            open.ui.draft_control,
        );
        let name = name.to_owned();
        let edit = match kind {
            DraftKind::Asset => {
                let count = self.open.as_ref().map_or(0, |o| {
                    pages::vocabulary(o.ws.project().methodology())
                        .properties
                        .len()
                });
                let properties = (0..count).collect();
                match component {
                    Some(component) => Edit::AddAssetBound {
                        id: AssetId::new_v7(),
                        name,
                        properties,
                        component,
                    },
                    None => Edit::AddAsset {
                        id: AssetId::new_v7(),
                        name,
                        properties,
                    },
                }
            }
            DraftKind::Damage => Edit::AddDamage {
                id: DamageId::new_v7(),
                name,
            },
            DraftKind::Control => Edit::AddControl {
                id: ControlId::new_v7(),
                name,
            },
            DraftKind::Threat => {
                let (Some(asset), Some(category)) = (asset, category) else {
                    return;
                };
                match damage {
                    Some(damage) => Edit::AddThreatLeading {
                        id: ThreatId::new_v7(),
                        name,
                        asset,
                        category,
                        damage,
                    },
                    None => Edit::AddThreat {
                        id: ThreatId::new_v7(),
                        name,
                        asset,
                        category,
                    },
                }
            }
            DraftKind::Goal => match control {
                Some(control) => Edit::AddGoalFor {
                    id: GoalId::new_v7(),
                    name,
                    control,
                },
                None => Edit::AddGoal {
                    id: GoalId::new_v7(),
                    name,
                },
            },
            DraftKind::Claim => match open.ui.draft_assumption {
                Some(assumption) => Edit::AddClaimFor {
                    id: ClaimId::new_v7(),
                    name,
                    assumption,
                },
                None => Edit::AddClaim {
                    id: ClaimId::new_v7(),
                    name,
                },
            },
            DraftKind::Tree => Edit::NewTree {
                id: TreeId::new_v7(),
                root: name,
                threat,
            },
            DraftKind::Component => Edit::AddComponent {
                id: ComponentId::new_v7(),
                name,
                parent: None,
            },
            DraftKind::Interface => {
                let (Some(component), Some(kind)) = (component, interface_kind) else {
                    return;
                };
                Edit::AddInterface {
                    id: InterfaceId::new_v7(),
                    name,
                    component,
                    kind,
                }
            }
            DraftKind::DataFlow => {
                let (Some(from), Some(to)) = (component, to) else {
                    return;
                };
                Edit::AddDataFlow {
                    id: DataFlowId::new_v7(),
                    name,
                    from,
                    to,
                    interface: None,
                }
            }
            DraftKind::TrustBoundary => Edit::AddTrustBoundary {
                id: TrustBoundaryId::new_v7(),
                name,
            },
            DraftKind::System => Edit::AddSystem {
                id: ElementId::new_v7(),
                name,
            },
        };
        let notice_before = self.next_notice;
        if self.edit(&edit) {
            self.set_draft(next.then_some(kind));
        } else {
            // UI-08.6, UI-10.11: the reason is shown in the draft, which keeps the
            // user's text, instead of as a toast.
            let reason = if self.next_notice > notice_before {
                self.notices.pop_back().map(|n| n.text)
            } else {
                None
            };
            let reason = reason.unwrap_or_else(|| self.say(&"That could not be created.".into()));
            if let Some(open) = self.open.as_mut() {
                open.ui.draft_error = Some(reason);
            }
            self.pump();
        }
    }

    fn show_page(&mut self, page: Page) {
        let Some(open) = self.open.as_mut() else {
            return;
        };
        if !page.is_visible(open.ws.project().methodology()) {
            return;
        }
        if open.ui.page != page {
            open.ui.draft = None;
            open.ui.draft_assumption = None;
            open.find = None;
        }
        open.ui.page = page;
        if page == Page::Assumptions {
            let p = open.ws.project();
            open.ui.selected_assumption = open
                .ui
                .selected_assumption
                .filter(|id| p.assumption_idx(id).is_some())
                .or_else(|| p.assumptions().next().map(|(_, id, _)| id));
        }
        if page == Page::SharedBlocks {
            let p = open.ws.project();
            open.ui.selected_shared_step = open
                .ui
                .selected_shared_step
                .filter(|id| p.shared_step_idx(id).is_some())
                .or_else(|| p.shared_steps().next().map(|(_, id, _)| id));
        }
        match page {
            Page::Versions => self.load_baselines(),
            Page::History => self.load_history(),
            Page::Admin => {
                self.load_events();
                self.load_users();
                self.load_settings();
            }
            _ => {}
        }
    }

    /// Downloads a baseline and builds its project for the comparison.
    /// Refuses, with a notice, a baseline that does not record its methodology, or was made
    /// with other methodology content (job 223: never guess a pack).
    fn compare_with(&mut self, baseline: String) {
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let row = open.baselines.iter().find(|b| b.id == baseline);
        let name = row.map(|b| b.name.clone()).unwrap_or_default();
        let methodology = Arc::clone(open.ws.project().methodology());
        let refusal = match row.and_then(crate::timeline::baseline_identity) {
            None => Some(
                "This baseline does not record which methodology made it, so it is not compared.",
            ),
            Some(identity) if !identity.same_methodology(&methodology) => Some(
                "This baseline was made with other methodology content, so it is not compared.",
            ),
            Some(_) => None,
        };
        let (epoch, id) = (open.epoch, open.id.clone());
        if let Some(text) = refusal {
            self.notice(Severity::Warning, text);
            return;
        }
        self.spawn(move |conn| async move {
            let result = async {
                let (_, bytes) = conn.baseline(&id, &baseline).await?;
                tokio::task::spawn_blocking(move || Project::load(bytes.as_slice(), methodology))
                    .await
                    .map_err(|_| ClientError::Protocol("loading was interrupted".into()))?
                    .map_err(|e| ClientError::Protocol(e.phrase()))
            }
            .await;
            Internal::Compared {
                epoch,
                name,
                result: Box::new(result),
            }
        });
    }

    fn history(&mut self, undo: bool, count: usize) {
        if !self.can_edit() {
            return;
        }
        let Some(open) = self.open.as_mut() else {
            return;
        };
        let mut label = if undo {
            open.ws.undo_label()
        } else {
            open.ws.redo_label()
        }
        .cloned();
        if undo && count > 1 {
            // The batch is named after its oldest edit.
            label = open
                .ws
                .edits()
                .nth(count - 1)
                .map(|(l, _)| l.clone().with_more(count - 1));
        }
        let result = if !undo {
            open.ws.redo()
        } else if count > 1 {
            open.ws.undo_to(count)
        } else {
            open.ws.undo()
        };
        match result {
            Ok(()) => {
                open.cached_scene = None;
                open.cached_lint_count = None;
                // UI-10.5: say what changed and offer the way back.
                let (bare, named, action) = if undo {
                    ("session-undone", "session-undone-what", NoticeAction::Redo)
                } else {
                    ("session-redone", "session-redone-what", NoticeAction::Undo)
                };
                let words = shared(self.config.language);
                let shown = label.as_ref().and_then(|l| l.selection(open.ws.project()));
                let mut text = label.map_or_else(
                    || words.tr(bare),
                    |l| words.tr_with(named, &[("what", &l.imperative_in(&words))]),
                );
                // The view is a display choice: grow it, add no op.
                if let Some(sel) = shown
                    && let Some(open) = self.open.as_mut()
                    && let Some((view, name)) =
                        crate::systems::reveal(open.ws.project(), &open.ui.system_view, sel)
                {
                    open.ui.system_view = view;
                    text =
                        words.tr_with("session-view-includes", &[("text", &text), ("name", &name)]);
                }
                self.notice_with(Severity::Info, Phrase::Text(text), Some(action));
                // Open the page of the element and select it.
                if let Some(sel) = shown
                    && let Some(open) = self.open.as_mut()
                {
                    pages::select(&mut open.ui, sel);
                    self.show_page(pages::page_of(sel));
                }
                self.pump();
            }
            Err(e @ (WorkspaceError::NothingToUndo | WorkspaceError::NothingToRedo)) => {
                self.notice(
                    Severity::Info,
                    Phrase::new("session-sentence").with_phrase("text", e.phrase()),
                );
            }
            Err(e) => self.notice(
                Severity::Warning,
                Phrase::new("session-change-refused").with_phrase("error", e.phrase()),
            ),
        }
    }

    // ---- view ------------------------------------------------------------

    /// Keeps the selection pointing at something that exists: the first threat
    /// when nothing is selected (a project that just got its first threats)
    /// or when the selected one is gone (an edit was rolled back).
    fn ensure_selection(&mut self) {
        let Some(open) = self.open.as_mut() else {
            return;
        };
        let threats = shown_threats(open);
        let still_there = open
            .ui
            .selected_threat
            .is_some_and(|id| threats.iter().any(|t| t.id == id));
        if !still_there {
            open.ui.selected_threat = threats.first().map(|t| t.id);
            open.ui.selected_node = None;
        }
    }

    fn publish(&mut self) {
        self.load_reviews();
        self.ensure_selection();
        let engine_ok = self.engine_ok();
        let words = shared(self.config.language);
        self.revision += 1;
        let Some(open) = self.open.as_mut() else {
            self.view_tx.send_replace(Arc::new(ViewModel {
                revision: self.revision,
                handled: self.handled,
                connection: self.connection.clone(),
                projects: self.projects.clone(),
                project: None,
                notices: self.notices.iter().cloned().collect(),
                user: self
                    .me
                    .as_ref()
                    .map_or_else(|| self.config.user.clone(), |m| m.display_name.clone()),
                me: self.me.clone(),
                users: self.users.clone(),
                admin_text: self.admin_text.clone(),
                settings: self.settings,
                ai: self.ai.clone(),
                events: self.audit_rows.clone(),
                events_error: self.events_error.clone(),
                sessions: self.session_rows.clone(),
                memberships: self.memberships.clone(),
                memberships_error: self.memberships_error.clone(),
                membership_error: self.membership_error.clone(),
            }));
            return;
        };
        let project = {
            let mut threats = shown_threats(open);
            // This engine's numbers are shown, except when it cannot be
            // trusted: it differs from the server's, or disagreed with it.
            let distrust = !engine_ok || self.distrusted.as_deref() == Some(open.id.as_str());
            if distrust
                && let Some((project, risks)) = &self.server_risks
                && *project == open.id
                && risks.as_of_seq == open.ws.confirmed_seq()
                && open.ws.pending_batches() == 0
            {
                use_server_risks(&open.ws, &mut threats, risks);
            }
            let numbers = if !engine_ok {
                NumbersCheck::NotComparable
            } else if self.distrusted.as_deref() == Some(open.id.as_str()) {
                NumbersCheck::ServerNumbersShown
            } else if open.ws.pending_batches() == 0
                && !open.resyncing
                && self
                    .verified
                    .as_ref()
                    .is_some_and(|(p, seq)| *p == open.id && *seq == open.ws.confirmed_seq())
            {
                NumbersCheck::Checked
            } else {
                NumbersCheck::Checking
            };
            let threat_counts = match (&open.find, open.ui.page) {
                (Some(f), Page::Threats) => {
                    let p = open.ws.project();
                    Some(keep(&mut threats, |t| {
                        f.hit(&[
                            &t.visual_id,
                            &t.name,
                            described(p, aegis_model::ElementRef::Threat(t.id)),
                        ])
                    }))
                }
                _ => None,
            };
            let selected_threat = open
                .ui
                .selected_threat
                .and_then(|id| threats.iter().position(|t| t.id == id));
            let tree = tree_view_cached(&open.ws, &open.ui, open.cached_scene.as_ref());
            if let Some(tv) = &tree {
                open.cached_scene = Some((tv.tree, tv.residual, Arc::clone(&tv.scene)));
            }
            if open.cached_lint_count.is_none() {
                open.cached_lint_count = Some(lint_counts(open.ws.project()));
            }
            let pending = open.ws.pending_batches() > 0;
            if open.had_pending && !pending && !open.resyncing {
                open.saved_ms = Some((self.config.clock_ms)());
            }
            open.had_pending = pending;
            let selected_node = tree.as_ref().and_then(|t| t.selected);
            let suggestions = crate::suggest::suggestion_rows(&open.ws, &words);
            let selected_suggestion = open.ui.selected_node.and_then(|nid| {
                let branch = open.ws.suggestions()?;
                let t = shown_tree(&open.ws, &open.ui)?;
                let (_, ghosts) = branch.preview_tree(open.ws.project(), t)?;
                let sid = ghosts.iter().find(|g| g.node_id == nid)?.suggestion_id;
                suggestions.iter().position(|r| r.id == sid)
            });
            let mut data = page_data(open, &words);
            let find = open.find.as_ref().map(|f| {
                let (shown, total) = threat_counts
                    .unwrap_or_else(|| find_rows(f, open.ws.project(), open.ui.page, &mut data));
                crate::state::FindView {
                    text: f.text().to_owned(),
                    regex: f.is_regex(),
                    error: f.error(),
                    shown,
                    total,
                }
            });
            let comparison = (open.ui.page == Page::Versions)
                .then(|| {
                    open.compare.as_ref().and_then(|(name, base)| {
                        pages::comparison_words(
                            base,
                            name,
                            open.ws.project(),
                            &open.ui.system_view,
                            &words,
                        )
                        .ok()
                    })
                })
                .flatten();
            let current = match &open.replica {
                Some((rev, replica)) if *rev == open.ws.revision() => Arc::clone(replica),
                _ => {
                    let replica = Arc::new(open.ws.replica());
                    open.replica = Some((open.ws.revision(), Arc::clone(&replica)));
                    self.replica_rev += 1;
                    replica
                }
            };
            let leaving = if let Some(reason) = &self.leave_failed {
                LeaveView::Failed {
                    reason: reason.clone(),
                }
            } else if self.drain.as_ref().is_some_and(|d| {
                matches!(
                    d.action,
                    DrainAction::CloseProject | DrainAction::OpenProject(_)
                )
            }) {
                LeaveView::Waiting {
                    pending: open.ws.pending_batches(),
                }
            } else {
                LeaveView::Staying
            };
            Some(ProjectView {
                current,
                current_rev: self.replica_rev,
                leaving,
                page: open.ui.page,
                vocab: Arc::clone(&open.vocab),
                data,
                baselines: open.baselines.clone(),
                comparison,
                history: open.history.clone(),
                last_export: open.last_export.clone(),
                nav_counts: nav_counts(open),
                nav_dots: nav_dots(open),
                problem_counts: open.cached_lint_count.unwrap_or_default(),
                saved_ms: open.saved_ms,
                find,
                suggestions,
                suggestion_branch: open.ws.suggestions().cloned(),
                selected_suggestion,
                figures: open.figures.clone(),
                company_library: crate::state::CompanyLibraryView {
                    writing: self.company_writing,
                    can_insert: self.conn.is_some()
                        && self.drain.is_none()
                        && open.mode == Mode::Editing
                        && !open.resyncing
                        && !open.ending,
                    ..open.company.view.clone()
                },
                company_library_offer: open.company.offer,
                reviews: open.reviews.snapshot.clone(),
                review_write_result: open.reviews.write_result.clone(),
                can_append_review: self.conn.is_some()
                    && self.drain.is_none()
                    && !open.resyncing
                    && open.ws.pending_batches() == 0
                    && !self.review_writes.contains_key(&open.id)
                    && open.reviews.can_add(),
                review_epoch: open.epoch,
                excel_preview: open.excel_preview.clone(),
                palette_elements: pages::palette_elements(&open.ws),
                entry: open.entry.clone(),
                mode: open.mode,
                lock_holder: open.lock_holder.clone(),
                newer_version: open.newer_seq.is_some() && open.mode == Mode::ReadOnly,
                sync: if open.resyncing {
                    SyncView::Resyncing
                } else if open.ws.pending_batches() > 0 {
                    SyncView::Syncing {
                        pending: open.ws.pending_batches(),
                    }
                } else {
                    SyncView::Synced
                },
                descriptions: page_descriptions(&open.ws, &open.ui),
                languages: open
                    .ws
                    .project()
                    .languages()
                    .iter()
                    .map(|l| l.to_string())
                    .collect(),
                is_empty: open.ws.project().asset_count() == 0,
                inspector: inspector(&open.ws, &open.ui),
                can_undo: open.ws.can_undo(),
                can_redo: open.ws.can_redo(),
                edits: open
                    .ws
                    .edits()
                    .map(|(label, at)| EditRow {
                        what: label.imperative_in(&words),
                        when: format_ms_lang(at, words.language()),
                    })
                    .collect(),
                undo_label: open.ws.undo_label().map(|l| l.imperative_in(&words)),
                redo_label: open.ws.redo_label().map(|l| l.imperative_in(&words)),
                draft: open.ui.draft,
                draft_seq: open.ui.draft_seq,
                draft_error: open.ui.draft_error.clone(),
                draft_asset: open.ui.draft_asset,
                draft_category: open.ui.draft_category,
                draft_component: open.ui.draft_component,
                draft_to: open.ui.draft_to,
                draft_interface_kind: open.ui.draft_interface_kind,
                draft_assumption: open.ui.draft_assumption,
                draft_incomplete: open.ui.draft_incomplete(),
                show_residual: open.ui.show_residual,
                view_menu: crate::systems::view_menu(
                    open.ws.project(),
                    &open.ui.system_view,
                    &words,
                ),
                view_commands: crate::systems::view_commands(
                    open.ws.project(),
                    &open.ui.system_view,
                    &words,
                ),
                confirmed_seq: open.ws.confirmed_seq(),
                snapshot: Arc::clone(&open.snapshot),
                snapshot_seq: open.snapshot_seq,
                numbers,
                risks_verified_seq: self
                    .verified
                    .as_ref()
                    .filter(|(project, _)| *project == open.id)
                    .map(|(_, seq)| *seq),
                threats,
                selected_threat,
                tree,
                selected_node,
            })
        };
        self.view_tx.send_replace(Arc::new(ViewModel {
            revision: self.revision,
            handled: self.handled,
            connection: self.connection.clone(),
            projects: self.projects.clone(),
            project,
            notices: self.notices.iter().cloned().collect(),
            user: self
                .me
                .as_ref()
                .map_or_else(|| self.config.user.clone(), |m| m.display_name.clone()),
            me: self.me.clone(),
            users: self.users.clone(),
            admin_text: self.admin_text.clone(),
            settings: self.settings,
            ai: self.ai.clone(),
            events: self.audit_rows.clone(),
            events_error: self.events_error.clone(),
            sessions: self.session_rows.clone(),
            memberships: self.memberships.clone(),
            memberships_error: self.memberships_error.clone(),
            membership_error: self.membership_error.clone(),
        }));
    }
}

/// The rows of the page on screen. Time O(entities of that page).
fn page_data(open: &Open, words: &Catalog) -> PageData {
    let ws = &open.ws;
    let ui = &open.ui;
    let mut d = PageData::default();
    match ui.page {
        Page::Overview => d.overview = Some(pages::overview_in(ws, &ui.system_view)),
        Page::Item => {
            d.components = pages::component_rows(ws);
            d.systems = crate::systems::system_rows_in(ws, words);
            d.component = ui
                .selected_component
                .and_then(|id| pages::component_detail_in(ws, id, words));
            d.interfaces = pages::interface_rows(ws);
            d.interface = ui
                .selected_interface
                .and_then(|id| pages::interface_detail(ws, id));
            d.data_flows = pages::data_flow_rows(ws);
            d.data_flow = ui
                .selected_data_flow
                .and_then(|id| pages::data_flow_detail(ws, id));
            d.trust_boundaries = pages::trust_boundary_rows(ws);
            d.trust_boundary = ui
                .selected_trust_boundary
                .and_then(|id| pages::trust_boundary_detail(ws, id));
        }
        Page::Assets => {
            d.assets = pages::asset_rows(ws);
            d.asset = ui.selected_asset.and_then(|id| pages::asset_detail(ws, id));
        }
        Page::Damage => {
            d.damages = pages::damage_rows(ws);
            d.damage = ui
                .selected_damage
                .and_then(|id| pages::damage_detail(ws, id));
        }
        Page::Threats | Page::Risks => {
            if ui.page == Page::Threats {
                d.assets = pages::asset_rows(ws);
                // The goal and claim choices of the bulk bar (UI-04).
                d.goals = pages::goal_rows(ws);
                d.claims = pages::claim_rows(ws);
            } else {
                d.risks = pages::risk_rows(ws);
            }
            d.threat = ui
                .selected_threat
                .and_then(|id| pages::threat_detail(ws, id));
        }
        Page::Trees => {
            d.trees = pages::tree_rows(ws);
            let project = ws.project();
            d.outline = shown_tree(ws, ui)
                .and_then(|t| project.attack_tree_idx(&t))
                .and_then(|i| crate::outline::to_outline_annotated(project, i));
            d.controls = pages::control_rows(ws);
        }
        Page::Controls => {
            d.controls = pages::control_rows(ws);
            d.control = ui
                .selected_control
                .and_then(|id| pages::control_detail(ws, id));
        }
        Page::Goals => {
            d.goals = pages::goal_rows(ws);
            d.goal = ui.selected_goal.and_then(|id| pages::goal_detail(ws, id));
            d.claims = pages::claim_rows(ws);
            d.claim = ui.selected_claim.and_then(|id| pages::claim_detail(ws, id));
        }
        Page::Assumptions => {
            d.assumptions = Some(crate::assumptions::assumptions_view(ws, ui, words));
        }
        Page::AttackerProfile => {
            d.attacker_profile = Some(crate::attacker_profile::attacker_profile_view(ws, words));
        }
        Page::Problems => d.problems = pages::problems(ws),
        Page::Versions
        | Page::History
        | Page::Reports
        | Page::Admin
        | Page::Scope
        | Page::Configuration
        | Page::SharedBlocks
        | Page::MisuseCases => {}
    }
    crate::systems::filter_page(ws.project(), &ui.system_view, ui.page, &mut d);
    d
}

/// The threat rows the system view shows; a position in this list always
/// means the same row.
fn shown_threats(open: &Open) -> Vec<crate::view::ThreatRow> {
    let mut rows = threat_rows(&open.ws);
    crate::systems::filter_threats(open.ws.project(), &open.ui.system_view, &mut rows);
    rows
}

/// Keeps the rows `hit` accepts; returns (kept, before). Time O(rows).
fn keep<T>(rows: &mut Vec<T>, hit: impl Fn(&T) -> bool) -> (usize, usize) {
    let total = rows.len();
    rows.retain(hit);
    (rows.len(), total)
}

fn described(p: &Project, e: aegis_model::ElementRef) -> &str {
    p.description(e).unwrap_or("")
}

/// Filters the table rows of `page` by visual ID, name and description
/// (UI-16); lists that only feed choices are left alone. The Threats page
/// is filtered by the caller. Returns (shown, total). Time O(rows + text).
fn find_rows(f: &crate::find::Find, p: &Project, page: Page, d: &mut PageData) -> (usize, usize) {
    use aegis_model::ElementRef as E;
    let row = |v: &str, n: &str, e: E| f.hit(&[v, n, described(p, e)]);
    let sum = |list: &[(usize, usize)]| list.iter().fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
    match page {
        Page::Item => sum(&[
            keep(&mut d.components, |r| {
                row(&r.visual_id, &r.name, E::Component(r.id))
            }),
            keep(&mut d.interfaces, |r| {
                row(&r.visual_id, &r.name, E::Interface(r.id))
            }),
            keep(&mut d.data_flows, |r| {
                row(&r.visual_id, &r.name, E::DataFlow(r.id))
            }),
            keep(&mut d.trust_boundaries, |r| {
                row(&r.visual_id, &r.name, E::TrustBoundary(r.id))
            }),
        ]),
        Page::Assets => keep(&mut d.assets, |r| {
            row(&r.visual_id, &r.name, E::Asset(r.id))
        }),
        Page::Damage => keep(&mut d.damages, |r| {
            row(&r.visual_id, &r.name, E::Damage(r.id))
        }),
        Page::Risks => keep(&mut d.risks, |r| {
            row(&r.visual_id, &r.threat, E::Threat(r.id))
        }),
        Page::Trees => keep(&mut d.trees, |r| row(&r.visual_id, &r.title, E::Tree(r.id))),
        Page::SharedBlocks => {
            let steps = p
                .shared_steps()
                .fold((0, 0), |(shown, total), (idx, id, s)| {
                    (
                        shown
                            + usize::from(f.hit(&[
                                &p.shared_step_visual_id(idx).unwrap_or_default(),
                                s.name(),
                                described(p, E::SharedStep(id)),
                            ])),
                        total + 1,
                    )
                });
            let fragments = p
                .attack_trees()
                .filter(|(idx, _, _)| {
                    p.attack_tree_role(*idx) == Some(aegis_model::TreeRole::Fragment)
                })
                .fold((0, 0), |(shown, total), (idx, id, t)| {
                    let root = t
                        .get(t.root())
                        .map(aegis_model::Node::label)
                        .unwrap_or_default();
                    (
                        shown
                            + usize::from(f.hit(&[
                                &p.attack_tree_visual_id(idx).unwrap_or_default(),
                                root,
                                described(p, E::Tree(id)),
                            ])),
                        total + 1,
                    )
                });
            sum(&[steps, fragments])
        }
        Page::Controls => keep(&mut d.controls, |r| {
            row(&r.visual_id, &r.name, E::Control(r.id))
        }),
        Page::Goals => sum(&[
            keep(&mut d.goals, |r| row(&r.visual_id, &r.name, E::Goal(r.id))),
            keep(&mut d.claims, |r| {
                row(&r.visual_id, &r.name, E::Claim(r.id))
            }),
        ]),
        Page::Assumptions => d.assumptions.as_mut().map_or((0, 0), |v| {
            keep(&mut v.rows, |r| {
                row(&r.visual_id, &r.name, E::Assumption(r.id))
            })
        }),
        Page::Problems => keep(&mut d.problems, |r| f.hit(&[&r.visual_id, &r.text])),
        _ => (0, 0),
    }
}

/// Blocking problems and warnings. Time O(project).
fn lint_counts(p: &Project) -> (usize, usize) {
    let findings = p.lint();
    let errors = findings
        .iter()
        .filter(|f| f.severity() == aegis_model::LintSeverity::Error)
        .count();
    (errors, findings.len() - errors)
}

/// The sidebar counts. Time O(project) for the lint; the rest O(1).
fn nav_counts(open: &Open) -> Vec<Option<usize>> {
    let p = open.ws.project();
    let lint = open
        .cached_lint_count
        .map_or_else(|| p.lint().len(), |(e, w)| e + w);
    // One counting rule for the sidebar and the process map (`pages::page_count`).
    Page::ALL
        .iter()
        .map(|&page| {
            if !page.is_visible(p.methodology()) {
                return None;
            }
            let n = pages::page_count(p, page, open.baselines.len(), lint);
            match page {
                Page::Overview
                | Page::Scope
                | Page::AttackerProfile
                | Page::Reports
                | Page::History
                | Page::Admin => None,
                Page::Item | Page::Configuration | Page::Assumptions | Page::Versions => {
                    Some(n).filter(|n| *n > 0)
                }
                _ => Some(n),
            }
        })
        .collect()
}

/// The sidebar accent dots, in `Page::ALL` order. Time O(1).
fn nav_dots(open: &Open) -> Vec<bool> {
    let non_default = !open.ws.project().attack_filter().is_default();
    Page::ALL
        .iter()
        .map(|&page| page == Page::AttackerProfile && non_default)
        .collect()
}

/// Builds the model from a downloaded snapshot, with the built-in
/// methodology its header names, or else the server's.
pub(crate) async fn load_snapshot<P: CredentialProvider>(
    conn: &Connection<P>,
    key: &str,
    version: &str,
    snapshot: Vec<u8>,
) -> Result<(Arc<Methodology>, Project), ClientError> {
    let pin = aegis_model::inspect_methodology_pin(&snapshot).unwrap_or_else(|_| {
        aegis_model::MethodologyPin::LegacyUnpinned {
            key: key.to_owned(),
            version: version.to_owned(),
        }
    });
    let methodology = match Methodology::builtin_for(&pin) {
        Some(builtin) => Arc::new(builtin),
        None => conn.methodology(key).await?,
    };
    let m = Arc::clone(&methodology);
    let project = tokio::task::spawn_blocking(move || Project::load(snapshot.as_slice(), m))
        .await
        .map_err(|_| ClientError::Protocol("loading was interrupted".into()))?
        .map_err(|e| ClientError::Protocol(e.phrase()))?;
    Ok((methodology, project))
}

pub(crate) fn figure_from_pb(info: pb::FigureInfo, data: Vec<u8>) -> FigureAttachment {
    FigureAttachment {
        figure_id: info.figure_id,
        media_type: info.media_type,
        caption: info.caption,
        target: info.target,
        width_px: info.width,
        height_px: info.height,
        size_bytes: info.byte_len,
        data,
        updated_by: info.created_by,
        updated_at_ms: i64::try_from(info.created_ms).unwrap_or(0),
    }
}

/// "`what`: `error`".
fn failed(what: impl Into<Phrase>, error: &ClientError) -> Phrase {
    Phrase::new("session-failed")
        .with_phrase("what", what.into())
        .with_phrase("error", error.phrase())
}

/// "`what`: done."
fn done(what: Phrase) -> Phrase {
    Phrase::new("session-done").with_phrase("what", what)
}

/// The stored change `kind`, such as `AddAsset`, in words. A kind that only a
/// newer server knows is spelled out in English.
fn change_name(kind: &str, words: &Catalog) -> String {
    let english = kind_words(kind);
    let id = format!("change-{}", english.to_ascii_lowercase().replace(' ', "-"));
    words.find(&id).unwrap_or(english)
}

/// `AddAsset` as "Add asset".
fn kind_words(kind: &str) -> String {
    let mut out = String::with_capacity(kind.len() + 4);
    for (i, c) in kind.chars().enumerate() {
        if c.is_ascii_uppercase() && i > 0 {
            out.push(' ');
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// The name shown for a stored member key: the user or group name, or the
/// company user ID without the issuer in front of it.
fn member_name(key: &str) -> &str {
    match key.split_once(':') {
        Some(("oidc", rest)) => rest.rsplit_once(':').map_or(rest, |(_, id)| id),
        Some((_, name)) => name,
        None => key,
    }
}

fn entry_of(summary: pb::ProjectSummary) -> ProjectEntry {
    ProjectEntry {
        id: summary.project_id,
        name: summary.name,
        methodology: summary.methodology_key,
    }
}

fn settings_view(s: &pb::ServerSettings) -> ServerSettingsView {
    ServerSettingsView {
        password_login_enabled: s.password_login_enabled,
        company_login_available: s.company_login_available,
    }
}

fn ai_view(r: pb::ListAiProvidersResponse) -> AiSettingsView {
    AiSettingsView {
        enabled: r.enabled,
        ready: r.ready,
        models: r.providers.into_iter().map(|p| p.model).collect(),
    }
}

struct SettingSnapshot {
    lead: String,
    control: aegis_model::ControlId,
    risks: Vec<(aegis_model::ThreatId, Option<aegis_model::RiskLevel>)>,
}

fn setting_toast_before(
    ws: &Workspace,
    ops: &[aegis_model::Op],
    words: &Catalog,
) -> Option<SettingSnapshot> {
    use aegis_model::Op;
    if ops.iter().any(|op| {
        matches!(
            op,
            Op::RemoveComponent { .. }
                | Op::RemoveInterface { .. }
                | Op::RemoveSecurityControl { .. }
        )
    }) {
        return None;
    }
    let project = ws.project();
    let cname_of = |id: aegis_model::ControlId| -> Option<String> {
        project
            .security_control_idx(&id)
            .and_then(|i| project.security_control(i))
            .map(|c| c.name().to_owned())
            .or_else(|| {
                ops.iter().find_map(|op| match op {
                    Op::AddSecurityControl { id: cid, name, .. } if *cid == id => {
                        Some(name.to_string())
                    }
                    _ => None,
                })
            })
    };
    let (lead, control) = if let Some(Op::ApplyControl {
        control, target, ..
    }) = ops.iter().find(|op| matches!(op, Op::ApplyControl { .. }))
    {
        (
            words.tr_with(
                "toast-control-applied",
                &[
                    ("control", &cname_of(*control)?),
                    ("target", &crate::view::through_label(project, *target)),
                ],
            ),
            *control,
        )
    } else if let Some(Op::UnapplyControl {
        control, target, ..
    }) = ops
        .iter()
        .find(|op| matches!(op, Op::UnapplyControl { .. }))
    {
        (
            words.tr_with(
                "toast-control-removed",
                &[
                    ("control", &cname_of(*control)?),
                    ("target", &crate::view::through_label(project, *target)),
                ],
            ),
            *control,
        )
    } else if let Some(Op::SetControlRule { control, .. }) = ops
        .iter()
        .find(|op| matches!(op, Op::SetControlRule { .. }))
    {
        (
            words.tr_with("toast-control-rules", &[("control", &cname_of(*control)?)]),
            *control,
        )
    } else {
        return None;
    };
    let risks = project
        .threat_scenarios()
        .map(|(_, tid, _)| {
            (
                tid,
                ws.cache()
                    .evaluate_residual_risk(project, tid)
                    .ok()
                    .and_then(aegis_model::ThreatRisk::max_risk),
            )
        })
        .collect();
    Some(SettingSnapshot {
        lead,
        control,
        risks,
    })
}

fn setting_toast_after(ws: &Workspace, snap: SettingSnapshot, words: &Catalog) -> String {
    let project = ws.project();
    let m = project.methodology();
    let c_idx = project.security_control_idx(&snap.control);
    let mut capped = 0usize;
    for (t_idx, _, tree) in project.attack_trees() {
        for (n_idx, _, _) in tree.iter() {
            if project
                .effective_step_feasibility(t_idx, n_idx)
                .zip(project.residual_step_feasibility(t_idx, n_idx))
                .is_some_and(|(inh, res)| res < inh)
                && c_idx.is_none_or(|cid| {
                    project
                        .step_ceilings(t_idx, n_idx)
                        .iter()
                        .any(|c| c.control() == cid)
                })
            {
                capped += 1;
            }
        }
    }
    let (mut moved, mut lowered) = (Vec::new(), Vec::new());
    for (tid, before_r) in snap.risks {
        let after_r = ws
            .cache()
            .evaluate_residual_risk(project, tid)
            .ok()
            .and_then(aegis_model::ThreatRisk::max_risk);
        if before_r != after_r {
            let idx = project.threat_scenario_idx(&tid);
            let vis = idx
                .and_then(|i| project.threat_scenario_visual_id(i))
                .unwrap_or_default();
            let name = idx
                .and_then(|i| project.threat_scenario(i))
                .map_or("", aegis_model::ThreatScenario::name);
            let label = |level: Option<aegis_model::RiskLevel>| {
                level
                    .and_then(|l| m.risk_level_label_for_lang(l, words.language().code()))
                    .map_or_else(|| words.tr("toast-unrated"), str::to_owned)
            };
            lowered.push(before_r.zip(after_r).is_some_and(|(b, a)| a < b));
            moved.push((vis, name, label(before_r), label(after_r)));
        }
    }
    let steps = capped.to_string();
    let mut args = vec![
        ("lead", snap.lead.as_str()),
        ("steps", steps.as_str()),
        ("s", plural_s(&steps)),
    ];
    if moved.is_empty() {
        return words.tr_with("toast-capped", &args);
    }
    let changes: Vec<_> = moved
        .iter()
        .map(|(id, name, before, after)| (id.as_str(), *name, before.clone(), after.clone()))
        .collect();
    let risks = moved.len().to_string();
    let details = risk_changes(&changes, words);
    args.extend([
        ("risks", risks.as_str()),
        ("r", plural_s(&risks)),
        ("details", details.as_str()),
    ]);
    let id = if lowered.iter().all(|l| *l) {
        "toast-capped-lowered"
    } else if lowered.iter().all(|l| !l) {
        "toast-capped-raised"
    } else {
        "toast-capped-moved"
    };
    words.tr_with(id, &args)
}
