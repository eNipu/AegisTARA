//! The `Workbench` view: top bar, dock area and status bar over the sample.
//! It owns the workspace and the explorer state; the panels only render.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::collections::HashMap;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use aegis_client::command_table::{command, commands, shortcut_label};
use aegis_client::commands::Command as SessionCommand;
use aegis_client::explorer::{
    ExplorerIndex, ExplorerKey, ExplorerMode, ExplorerRow, ExplorerState, Folder, Owner, drop_edit,
};
use aegis_client::folder::WorkspaceFolder;
use aegis_client::i18n::{Catalog, Language};
use aegis_client::inspector::inspector_view;
use aegis_client::license_file::LocalLicense;
use aegis_client::pages::{ProjectListKind, problems_in, selection_visual_id};
use aegis_client::palette::{PaletteEntry, PaletteTarget, entries, search, template_entries};
use aegis_client::phrase::{Explain as _, Phrase};
use aegis_client::properties::{self, TextField};
use aegis_client::report::preview::ReportPreview;
use aegis_client::report::{
    EvidenceRevision, ExportKind, ReportContext, ReportLanguage, ReportOptions, ReportProfile,
    export_evidence_bytes,
};
use aegis_client::sample::can_add_sample;
use aegis_client::settings::{
    Appearance, Settings, WorkbenchLayout, default_export_dir, write_private_file,
};
use aegis_client::suggest::{SuggestionAction, SuggestionPlace};
use aegis_client::systems::{
    Scope, SystemView, missing_system_names, selection_systems, system_choices, system_rows,
};
use aegis_client::table::{table_for_folder, tree_table_columns, tree_table_rows};
use aegis_client::view::{ColumnKind, ColumnSpec, ExpandedColumnSpec, Page, Selection, TableId};
use aegis_client::workspace::Workspace;
use aegis_model::library::{LibraryError, LibraryPack};
use aegis_model::{ElementId, ElementNamesDef, Methodology};
use gpui::{
    App, AppContext as _, Context, Entity, EventEmitter, FocusHandle, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, SharedString, Styled as _, Subscription, Window, div,
    px,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::command::{Command, CommandItem, CommandState};
use gpui_component::dock::{
    BasePanel, BasePanelView, DockArea, DockEvent, DockLayout, DockPlacement, DockSkin,
    InsertTarget, NodeId, PaneRef, PanelId, panel_handle,
};
use gpui_component::input::{InputEvent, InputState};
use gpui_component::notification::Notification;
use gpui_component::{ActiveTheme as _, Disableable as _, IconName, Sizable as _};

use super::apply_appearance;
use super::bottom_dock::{BottomPanel, BottomTab, ChangesSnapshot};
use super::commands::{dispatch_id, on_every_command};
use super::excel_import::ExcelImportTab;
use super::figures_tab::FiguresTab;
use super::files::Leave;
use super::findings_tab::FindingsTab;
use super::glossary_documents_tab::GlossaryDocumentsTab;
use super::hosted::HostedLink;
use super::icons::icon;
use super::inspector::InspectorPanel;
use super::item_text_page::EntryView;
use super::layout::{apply_layout, default_layout, read_layout};
use super::overview_tab::OverviewTab;
use super::panels::{
    CloseAllTabs, CloseOtherTabsFor, CloseTabByEntity, ElementTab, ExplorerPanel, ListTab,
    ShortcutGroup, ShortcutsTab,
};
use super::places::{CenterPage, Place, Places};
use super::project_settings_tab::ProjectSettingsTab;
use super::reports_tab::ReportsTab;
use super::review_state::ReviewReportState;
use super::reviews_tab::ReviewsTab;
use super::settings_tab::{AnalysisPage, SettingsTab, SettingsViews};
use super::status_bar::{
    RiskPill, StatusSnapshot, render_notice_bar, render_status_bar, render_top_bar,
};
use super::summary_tab::SummaryTab;
use super::table_tab::TableTab;
use super::trace_tab::{TraceTab, TraceView};
use super::tree_folder_tab::{TreeFolderTab, TreeFolderView};
use super::tree_tab::TreeTab;
use super::versions_tab::VersionsTab;
use super::what_if_tab::{WhatIfTab, WhatIfView};
use super::widgets;
use super::widgets::said;
use crate::local;
use crate::sample::{SAMPLE_KEY, SAMPLE_NAME, workbench_sample};
use crate::theme::{Tokens, dark, light};

const MISUSE_CASES: ExplorerKey = ExplorerKey::Folder(Owner::Project, Folder::MisuseCases);
/// The tab Root, Overview and Systems open.
pub(super) const OVERVIEW: ExplorerKey = ExplorerKey::Folder(Owner::Project, Folder::Overview);
/// The one problems tab every Problems folder opens.
const PROBLEMS: ExplorerKey = ExplorerKey::Folder(Owner::Project, Folder::Problems);
const PROJECT_SETTINGS: ExplorerKey = ExplorerKey::Folder(Owner::Project, Folder::ProjectSettings);
pub(super) const ATTACKER_PROFILE: ExplorerKey =
    ExplorerKey::Folder(Owner::Project, Folder::AttackerProfile);

/// The most results the palette shows.
const PALETTE_LIMIT: usize = 12;
/// The commands of the toolbar, left to right.
const TOOLBAR: [&str; 8] = [
    "go-back",
    "go-forward",
    "palette",
    "undo",
    "redo",
    "toggle-explorer",
    "toggle-inspector",
    "toggle-bottom-dock",
];

/// What a center tab shows, to refresh it after a change.
pub(super) enum Body {
    Overview(Entity<OverviewTab>),
    List(Entity<ListTab>),
    Table(Entity<TableTab>),
    TreeFolder(Entity<TreeFolderTab>),
    Tree(Entity<TreeTab>),
    Item(Entity<super::item_tab::ItemTab>),
    Analysis(Entity<SettingsTab>),
    ProjectSettings(Entity<ProjectSettingsTab>),
    Element(Entity<ElementTab>),
}

pub(super) struct Tab {
    handle: Arc<dyn BasePanelView>,
    pub(super) body: Body,
}

/// The open palette: its entries (built when it opened), the query and
/// where the focus goes back to.
struct Palette {
    state: Entity<CommandState>,
    entries: Vec<PaletteEntry>,
    query: String,
    back: Option<FocusHandle>,
}

/// What an Item definition tab shows, read from the workbench.
pub(super) struct ItemView {
    pub project_name: SharedString,
    pub diagram: Option<aegis_client::item_diagram::ItemDiagram>,
    pub base_marks: HashMap<aegis_model::ComponentId, aegis_client::base::BaseMark>,
    pub strip: Option<super::item_tab::IntegrationStrip>,
    pub review: Option<super::item_tab::ReviewStrip>,
    pub texts: Vec<super::item_text_page::TextSectionView>,
    pub functions: Vec<EntryView>,
    pub assumptions: Vec<EntryView>,
    pub read_only: bool,
    pub source_default: bool,
    pub spell_check: bool,
}

#[derive(PartialEq, Eq)]
enum ReportStamp {
    Local(u64, PathBuf, u64),
    Hosted(u64, String, u64),
}

impl ReportStamp {
    fn generation(&self) -> u64 {
        match self {
            Self::Local(g, ..) | Self::Hosted(g, ..) => *g,
        }
    }
}

fn write_local_evidence(
    workspace: &Workspace,
    kind: ExportKind,
    context: &ReportContext,
    options: &ReportOptions,
    path: &Path,
) -> Result<usize, Phrase> {
    let rev = EvidenceRevision::LocalSaved;
    let bytes = export_evidence_bytes(workspace, kind, context, options, rev)?;
    write_private_file(path, &bytes).map_err(|e| e.phrase())?;
    Ok(bytes.len())
}

/// The window's root view.
pub struct Workbench {
    pub(super) workspace: Workspace,
    index: ExplorerIndex,
    pub(super) state: ExplorerState,
    pub(super) catalog: Rc<Catalog>,
    pub(super) names: ElementNamesDef,
    pub(super) actor: String,
    explorer: Entity<ExplorerPanel>,
    inspector: Entity<InspectorPanel>,
    bottom: Entity<BottomPanel>,
    filter: Entity<InputState>,
    pub(super) area: Entity<DockArea>,
    pub(super) tabs: HashMap<ExplorerKey, Tab>,
    shortcuts: Option<Entity<ShortcutsTab>>,
    pub(super) reports: Option<Entity<ReportsTab>>,
    pub(super) reviews: Option<Entity<ReviewsTab>>,
    pub(super) workspace_generation: u64,
    pub(super) excel_import: Option<Entity<ExcelImportTab>>,
    /// The open import of security test findings.
    pub(super) findings: Option<Entity<FindingsTab>>,
    pub(super) figures: Option<Entity<FiguresTab>>,
    pub(super) versions: Option<Entity<VersionsTab>>,
    trace: Option<Entity<TraceTab>>,
    what_if: Option<Entity<WhatIfTab>>,
    summary: Option<Entity<SummaryTab>>,
    pub(super) glossary_documents: Option<Entity<GlossaryDocumentsTab>>,
    palette: Option<Palette>,
    appearance: Appearance,
    pub(super) compact_density: bool,
    pub(super) picked: Option<(ExplorerKey, String)>,
    pub(super) last_tree_selection: Option<Selection>,
    /// Where back and forward go.
    pub(super) places: Places,
    pub(super) note: Option<String>,
    /// Residual risk pills from the prior workspace state, for delta indicators.
    pub(super) prev_risks: Vec<RiskPill>,
    /// What [`Self::counted`] made last, and of which revision.
    counted: RefCell<Option<((u64, Language), StatusSnapshot)>>,
    light: Tokens,
    dark: Tokens,
    /// The open project folder; `None` for the in-memory sample.
    pub(super) folder: Option<WorkspaceFolder>,
    /// The pack with its labels in the application's language; `None` when
    /// the pack has none for it, or they are the pack's own.
    pub(super) labels: Option<Arc<Methodology>>,
    /// `workspace` with `labels`, made again by `relabel`.
    pub(super) shown: Option<Workspace>,
    /// The confirmed sequence of the workspace when it was last saved.
    pub(super) saved_seq: u64,
    /// Whether any open table tab holds an uncommitted cell-editor draft.
    pub(super) editor_dirty: bool,
    /// The project name: the folder's name, or the sample's.
    pub(super) name: String,
    pub(super) methodology: Arc<Methodology>,
    /// Why the project cannot be changed (expired license, server
    /// project); `None` when it can.
    pub(super) read_only: Option<String>,
    /// The license checked on the start screen; `None` until one is.
    pub(super) license: Option<LocalLicense>,
    /// A leave dialog is open.
    pub(super) asking: bool,
    /// The window may close now.
    pub(super) leaving: bool,
    /// Loaded user settings (column visibility, developer source view, layout).
    pub(super) settings: Settings,
    settings_path: Option<PathBuf>,
    saved: Option<WorkbenchLayout>,
    /// The session of a server project; `None` for a folder or the sample.
    pub(super) hosted: Option<HostedLink>,
    pub(super) hosted_reviews: super::review_state::HostedReviews,
    pub(super) local_reviews: super::review_state::LocalReviews,
    pub(super) review_request_id: u64,
    /// The base library the palette offers system templates from.
    library: Arc<aegis_model::library::LibraryPack>,
    _skin: Rc<DockSkin>,
    _subscriptions: [Subscription; 4],
}

/// What the workbench asks the window around it to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorkbenchEvent {
    /// The project was left; show the start screen.
    BackToStart,
    /// Open the App settings window.
    OpenAppSettings,
    /// Open App settings on the current hosted project.
    OpenProjectManagement,
    /// Open App settings on Updates and check.
    CheckForUpdates,
    /// The workbench applied a theme chosen by its theme command.
    AppearanceChanged(Appearance),
    /// The workbench applied its developer source view command.
    DeveloperSourceChanged(bool),
}

impl EventEmitter<WorkbenchEvent> for Workbench {}

/// Every row of the tree, all nodes expanded. Time O(tree x depth).
fn all_rows(index: &ExplorerIndex) -> Vec<ExplorerRow> {
    let mut state = ExplorerState {
        selected: None,
        ..ExplorerState::default()
    };
    loop {
        let rows = index.rows(&state);
        let closed: Vec<_> = rows
            .iter()
            .filter(|r| r.has_children && !r.expanded)
            .map(|r| r.key)
            .collect();
        if closed.is_empty() {
            return rows;
        }
        state.expanded.extend(closed);
    }
}

/// What the explorer has a row for: a step is shown by its tree.
fn row_of(sel: Selection) -> Selection {
    match sel {
        Selection::TreeNode(tree, _) => Selection::Tree(tree),
        other => other,
    }
}

/// The singular name of the kind of `sel`, if the pack names it.
fn kind(names: &ElementNamesDef, sel: Selection) -> Option<String> {
    let n = match sel {
        Selection::Component(_) => &names.component,
        Selection::Interface(_) => &names.interface,
        Selection::DataFlow(_) => &names.data_flow,
        Selection::TrustBoundary(_) => &names.trust_boundary,
        Selection::Asset(_) => &names.asset,
        Selection::Damage(_) => &names.damage_scenario,
        Selection::Threat(_) => &names.threat_scenario,
        Selection::Tree(_) | Selection::TreeNode(..) => &names.attack_tree,
        Selection::Control(_) => &names.security_control,
        Selection::Goal(_) => &names.cybersecurity_goal,
        Selection::Claim(_) => &names.cybersecurity_claim,
        Selection::Party(_)
        | Selection::Condition(_)
        | Selection::Assumption(_)
        | Selection::SharedStep(_)
        | Selection::MisuseCase(_)
        | Selection::System(_) => return None,
    };
    Some(n.singular.to_string())
}

/// `methodology` with its labels in the language of `catalog`; `None` when
/// that is the pack's own language or the pack has no labels for it.
pub(super) fn translated_labels(
    methodology: &Methodology,
    catalog: &Catalog,
) -> Option<Arc<Methodology>> {
    methodology
        .in_language(catalog.language().code())
        .map(Arc::new)
}

pub(super) fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

impl Workbench {
    /// The workbench over the sample project, with texts from `catalog`.
    /// The dock layout is read from and saved to `settings_path` (none:
    /// the defaults, never saved).
    pub fn new(
        catalog: Rc<Catalog>,
        appearance: Appearance,
        settings_path: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let workspace = workbench_sample();
        let project = workspace.project();
        cx.set_global(super::panels::WindowWords(Rc::clone(&catalog)));
        catalog.speak(project.methodology());
        let names = project
            .methodology()
            .element_names_for_lang(catalog.language().code())
            .clone();
        let labels = translated_labels(project.methodology(), &catalog);
        let shown = labels.as_ref().and_then(|l| workspace.labelled(l));
        let view = shown.as_ref().unwrap_or(&workspace);
        let index = ExplorerIndex::build(view, &names, &catalog, SAMPLE_NAME);
        let tr = |id: &str| SharedString::from(catalog.tr(id));

        let me = cx.weak_entity();
        let overview = cx.new(|cx| {
            OverviewTab::new(
                tr("workbench-overview"),
                SharedString::from(SAMPLE_NAME),
                view,
                Rc::clone(&catalog),
                me.clone(),
                cx,
            )
        });
        let placeholder = tr("cmd-filter-explorer");
        let filter = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        let filtered = cx.subscribe(&filter, |this, input, ev: &InputEvent, cx| {
            if let InputEvent::Change = ev {
                this.state.filter = input.read(cx).value().to_string();
                this.show_rows(cx);
            }
        });
        let explorer = cx
            .new(|cx| ExplorerPanel::new(tr("workbench-explorer"), filter.clone(), me.clone(), cx));
        let inspector = cx.new(|cx| {
            InspectorPanel::new(
                tr("workbench-inspector"),
                Rc::clone(&catalog),
                me.clone(),
                cx,
            )
        });
        let saved_seq = workspace.confirmed_seq();
        let init_changes = ChangesSnapshot {
            project_name: SAMPLE_NAME.to_owned(),
            folder_path: None,
            current_seq: saved_seq,
            saved_seq,
            editor_dirty: false,
            unsaved: false,
            can_undo: workspace.can_undo(),
            can_redo: workspace.can_redo(),
            read_only: None,
            server: None,
        };
        let bottom = cx.new(|cx| {
            BottomPanel::new(
                tr("workbench-bottom"),
                view,
                init_changes,
                Rc::clone(&catalog),
                me,
                cx,
            )
        });

        let settings = settings_path
            .as_deref()
            .map(Settings::load)
            .unwrap_or_default();
        let layout = settings
            .workbench_layout(SAMPLE_KEY)
            .unwrap_or_else(|| default_layout(SAMPLE_KEY));
        let (area, skin) = DockSkin::dock_area("workbench", None, window, cx);
        skin.set_close_button_visible(true, cx);
        let center = DockLayout::tabs().panel_view(panel_handle(overview.clone()), cx);
        let left = DockLayout::tabs().panel_view(panel_handle(explorer.clone()), cx);
        let right = DockLayout::tabs().panel_view(panel_handle(inspector.clone()), cx);
        let below = DockLayout::tabs().panel_view(panel_handle(bottom.clone()), cx);
        let saved = area.update(cx, |area, cx| {
            area.set_center(center, window, cx);
            area.set_dock(DockPlacement::Left, left, window, cx);
            area.set_dock(DockPlacement::Right, right, window, cx);
            area.set_dock(DockPlacement::Bottom, below, window, cx);
            apply_layout(area, &layout, window, cx);
            read_layout(area, SAMPLE_KEY)
        });
        let changed = cx.subscribe(&area, |this, _, ev: &DockEvent, cx| {
            if let DockEvent::LayoutChanged = ev {
                let selection = this.places.current().and_then(|p| p.selection);
                this.note_place(selection, cx);
                let area = this.area.read(cx);
                this.tabs.retain(|_, tab| {
                    !matches!(&tab.body, Body::Analysis(_) | Body::ProjectSettings(_))
                        || area.panel(tab.handle.panel_id(cx)).is_some()
                });
                let is_open = |id: PanelId| area.panel(id).is_some();
                if this
                    .reports
                    .as_ref()
                    .is_some_and(|e| !is_open(panel_handle(e.clone()).panel_id(cx)))
                {
                    this.reports = None;
                }
                if this
                    .reviews
                    .as_ref()
                    .is_some_and(|e| !is_open(panel_handle(e.clone()).panel_id(cx)))
                {
                    this.reviews = None;
                }
                if this
                    .excel_import
                    .as_ref()
                    .is_some_and(|e| !is_open(panel_handle(e.clone()).panel_id(cx)))
                {
                    this.excel_import = None;
                }
                if this
                    .findings
                    .as_ref()
                    .is_some_and(|e| !is_open(panel_handle(e.clone()).panel_id(cx)))
                {
                    this.findings = None;
                }
                if this
                    .figures
                    .as_ref()
                    .is_some_and(|e| !is_open(panel_handle(e.clone()).panel_id(cx)))
                {
                    this.figures = None;
                }
                if this
                    .versions
                    .as_ref()
                    .is_some_and(|e| !is_open(panel_handle(e.clone()).panel_id(cx)))
                {
                    this.versions = None;
                }
                if this
                    .trace
                    .as_ref()
                    .is_some_and(|e| !is_open(panel_handle(e.clone()).panel_id(cx)))
                {
                    this.trace = None;
                }
                if this
                    .what_if
                    .as_ref()
                    .is_some_and(|e| !is_open(panel_handle(e.clone()).panel_id(cx)))
                {
                    this.what_if = None;
                }
                if this
                    .summary
                    .as_ref()
                    .is_some_and(|e| !is_open(panel_handle(e.clone()).panel_id(cx)))
                {
                    this.summary = None;
                }
                if this
                    .glossary_documents
                    .as_ref()
                    .is_some_and(|e| !is_open(panel_handle(e.clone()).panel_id(cx)))
                {
                    this.glossary_documents = None;
                }
                this.sync_company_drawers(cx);
                this.save_layout(cx);
            }
        });
        let me = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            me.update(cx, |w, cx| w.request_close(window, cx))
                .unwrap_or(true)
        });

        let methodology = Arc::clone(project.methodology());
        // What had the keyboard is gone, such as a closed page: the nearest
        // thing around it takes over, else the page in the center.
        let lost = cx.on_focus_lost(window, |this: &mut Self, window, cx| {
            match window.focus_lost_restore_target(cx) {
                Some(near) => window.focus(&near, cx),
                None => this.focus_page(window, cx),
            }
            window.defer(cx, |window, _| window.refresh());
        });
        let follow = cx.observe_window_appearance(window, |this, window, cx| {
            if this.appearance == Appearance::System {
                apply_appearance(this.appearance, window, cx);
            }
        });
        let overview = Tab {
            handle: panel_handle(overview.clone()),
            body: Body::Overview(overview),
        };
        window.focus(&gpui::Focusable::focus_handle(&explorer, cx), cx);
        let mut wb = Self {
            workspace,
            shown,
            labels,
            index,
            state: ExplorerState::default(),
            catalog,
            names,
            actor: local::actor(),
            explorer,
            inspector,
            bottom,
            filter,
            area,
            tabs: HashMap::from([(OVERVIEW, overview)]),
            shortcuts: None,
            reports: None,
            reviews: None,
            workspace_generation: 0,
            excel_import: None,
            findings: None,
            figures: None,
            versions: None,
            trace: None,
            what_if: None,
            summary: None,
            glossary_documents: None,
            palette: None,
            appearance,
            compact_density: settings.compact_density(),
            picked: None,
            last_tree_selection: None,
            places: Places::default(),
            note: None,
            prev_risks: Vec::new(),
            counted: RefCell::default(),
            light: light(),
            dark: dark(),
            folder: None,
            hosted_reviews: Default::default(),
            local_reviews: Default::default(),
            review_request_id: 0,
            saved_seq,
            editor_dirty: false,
            name: SAMPLE_NAME.to_owned(),
            methodology,
            read_only: None,
            license: None,
            asking: false,
            leaving: false,
            settings,
            settings_path,
            saved: Some(saved),
            hosted: None,
            library: Arc::new(aegis_model::library::LibraryPack::builtin_demo()),
            _skin: skin,
            _subscriptions: [changed, follow, filtered, lost],
        };
        wb.prev_risks = wb.counted().risk_pills;
        wb.show_rows(cx);
        wb
    }

    /// The bottom dock panel (`Problems` and `Changes`).
    pub fn bottom_panel(&self) -> Entity<BottomPanel> {
        self.bottom.clone()
    }

    /// The open Overview tab, if present.
    pub fn overview_tab(&self) -> Option<Entity<OverviewTab>> {
        match self.tabs.get(&OVERVIEW).map(|t| &t.body) {
            Some(Body::Overview(e)) => Some(e.clone()),
            _ => None,
        }
    }

    /// Opens the bottom dock, selects the Problems tab, and focuses it.
    pub fn open_bottom_problems(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_dock(DockPlacement::Bottom, window, cx);
        self.bottom
            .update(cx, |b, cx| b.set_tab(BottomTab::Problems, cx));
        window.focus(&gpui::Focusable::focus_handle(&self.bottom, cx), cx);
    }

    /// Opens the project Risk register and toggles an exact residual-risk
    /// filter on `"after"` for `level` (clears it if already filtered solely
    /// to `level`).
    pub fn open_risks_filtered(
        &mut self,
        level: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = ExplorerKey::Folder(Owner::Project, Folder::Risks);
        self.open(key, window, cx);
        let Some(tab) = self.table_tab(key) else {
            return;
        };
        tab.update(cx, |t, cx| {
            let already_only_level = t.filters().column("after").is_some_and(|col| {
                col.query().is_empty() && col.allowed().len() == 1 && col.allowed().contains(level)
            });
            t.clear_filters(cx);
            if !already_only_level {
                t.toggle_column_filter_value("after", level.to_owned(), cx);
            }
        });
        cx.notify();
    }

    /// Resets the active attack-tree canvas zoom back to 100%.
    pub fn reset_active_tree_zoom(&mut self, cx: &mut Context<Self>) {
        let Some(tree) = self.active_tree_tab(cx) else {
            return;
        };
        tree.update(cx, |t, cx| t.zoom_reset(cx));
        cx.notify();
    }

    /// Builds a [`ChangesSnapshot`] for the bottom dock Changes tab.
    pub(super) fn changes_snapshot(&self) -> ChangesSnapshot {
        let (current_seq, saved_seq, can_undo, can_redo) = match &self.hosted {
            Some(link) => {
                let s = &link.status;
                let confirmed = s.confirmed_seq;
                let pending = u64::try_from(s.pending).unwrap_or(u64::MAX);
                (
                    confirmed.saturating_add(pending),
                    confirmed,
                    s.can_undo,
                    s.can_redo,
                )
            }
            None => (
                self.workspace.confirmed_seq(),
                self.saved_seq,
                self.workspace.can_undo(),
                self.workspace.can_redo(),
            ),
        };
        ChangesSnapshot {
            project_name: self.name.clone(),
            folder_path: self.folder.as_ref().map(|f| f.root().display().to_string()),
            current_seq,
            saved_seq,
            editor_dirty: self.editor_dirty,
            unsaved: self.has_unsaved_changes(),
            can_undo,
            can_redo,
            read_only: self.read_only.clone(),
            server: self.hosted.as_ref().map(|link| link.server.clone()),
        }
    }

    /// Refreshes the bottom dock panel from the current workspace and state.
    pub(super) fn refresh_bottom(&self, cx: &mut Context<Self>) {
        let changes = self.changes_snapshot();
        self.bottom
            .update(cx, |b, cx| b.refresh(self.workspace(), changes, cx));
        if let Some(tab) = &self.reports {
            let status = self.report_source_error();
            tab.update(cx, |t, cx| t.set_source_status(status, cx));
        }
    }

    /// Whether "Add the sample TARA" is offered: an editable server project
    /// with no assets whose methodology has a sample.
    #[must_use]
    pub fn sample_offer(&self) -> bool {
        self.hosted.is_some()
            && self.read_only.is_none()
            && can_add_sample(self.workspace().project())
    }

    /// Refreshes the Overview tab from the current workspace and project name.
    pub(super) fn refresh_overview(&self, cx: &mut Context<Self>) {
        if let Some(Body::Overview(e)) = self.tabs.get(&OVERVIEW).map(|t| &t.body) {
            let title = SharedString::from(self.catalog.tr("workbench-overview"));
            let name = SharedString::from(self.name.clone());
            let offer = self
                .sample_offer()
                .then(|| SharedString::from(self.catalog.tr("cmd-add-sample")));
            e.update(cx, |t, cx| {
                t.refresh(title, name, self.workspace(), cx);
                t.set_sample_offer(offer, cx);
            });
        }
    }

    /// Computes breadcrumb segments and optional system colour slot for a table tab.
    pub(super) fn table_breadcrumb(
        &self,
        key: ExplorerKey,
        title: &SharedString,
    ) -> (Vec<SharedString>, Option<u8>) {
        let project = SharedString::from(self.name.clone());
        match key {
            ExplorerKey::Folder(Owner::System(sys_id), _)
            | ExplorerKey::Element(Owner::System(sys_id), _, _) => {
                let row = self.row(ExplorerKey::System(sys_id));
                let sys_name = row
                    .as_ref()
                    .map(|r| SharedString::from(r.label.clone()))
                    .unwrap_or_else(|| SharedString::from(self.catalog.tr("diff-system")));
                let slot = row.and_then(|r| r.system_slot);
                (vec![project, sys_name, title.clone()], slot)
            }
            ExplorerKey::Folder(Owner::Unassigned, _)
            | ExplorerKey::Element(Owner::Unassigned, _, _) => (
                vec![
                    project,
                    SharedString::from(self.catalog.tr("explorer-not-in-system")),
                    title.clone(),
                ],
                None,
            ),
            _ => (
                vec![
                    project,
                    SharedString::from(self.catalog.tr("explorer-shared-analysis")),
                    title.clone(),
                ],
                None,
            ),
        }
    }

    /// The number of rows the explorer dock shows.
    pub fn explorer_row_count(&self, cx: &App) -> usize {
        self.explorer.read(cx).rows().len()
    }

    /// The workspace as the window shows it, for reading only: the
    /// project's own when the pack's labels are already in the
    /// application's language, else a copy with translated labels and no
    /// edit history ([`Workspace::labelled`]). Edits, saves and exports use
    /// the project's own.
    pub fn workspace(&self) -> &Workspace {
        let Some(shown) = &self.shown else {
            return &self.workspace;
        };
        // `relabel` runs after every change.
        debug_assert_eq!(shown.revision(), self.workspace.revision());
        shown
    }

    /// Makes the copy [`workspace`](Self::workspace) returns again, after
    /// the project or its suggestions changed.
    pub(super) fn relabel(&mut self) {
        self.shown = self
            .labels
            .as_ref()
            .and_then(|labels| self.workspace.labelled(labels));
    }

    /// `project`, another state of the project shown (a saved version), with
    /// the labels the window shows.
    pub(super) fn relabelled(&self, project: aegis_model::Project) -> aegis_model::Project {
        self.labels
            .as_ref()
            .and_then(|labels| project.labelled(labels))
            .unwrap_or(project)
    }

    /// Whether the opt-in read-only developer JSON source toggle is enabled.
    #[must_use]
    pub fn developer_source_view(&self) -> bool {
        self.settings.developer_source_view
    }

    /// Visible columns for `table` according to the loaded user settings.
    pub(super) fn visible_columns_for(&self, table: TableId) -> Vec<&'static ColumnSpec> {
        self.settings.visible_columns(table)
    }

    /// The open Attack Trees folder tab for this scope.
    #[must_use]
    pub fn tree_folder_tab(&self, key: ExplorerKey) -> Option<Entity<TreeFolderTab>> {
        match &self.tabs.get(&key)?.body {
            Body::TreeFolder(tab) => Some(tab.clone()),
            _ => None,
        }
    }

    /// Sets the display mode for all Attack Trees folders.
    pub fn set_tree_table_mode(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.edit_tree_table_preferences(|settings| settings.tree_table_mode = enabled, cx);
    }

    /// Sets visibility for one column of the active methodology's tree table.
    pub fn set_tree_table_column_visible(
        &mut self,
        key: &str,
        visible: bool,
        cx: &mut Context<Self>,
    ) {
        let columns = tree_table_columns(self.workspace().project().methodology(), &self.catalog);
        if !columns
            .iter()
            .any(|c| c.key == key && c.kind != ColumnKind::Id)
        {
            return;
        }
        let setting = self.tree_table_setting_key();
        self.edit_tree_table_preferences(
            |settings| {
                let shown = settings.table_columns.get(&setting).map(Vec::as_slice);
                let keys = columns
                    .iter()
                    .filter(|c| {
                        if c.key == key {
                            visible
                        } else {
                            tree_column_visible(c, shown)
                        }
                    })
                    .map(|c| c.key.clone())
                    .collect();
                settings.table_columns.insert(setting.clone(), keys);
            },
            cx,
        );
    }

    pub(super) fn reset_tree_table_columns(&mut self, cx: &mut Context<Self>) {
        let setting = self.tree_table_setting_key();
        self.edit_tree_table_preferences(
            |s| {
                s.table_columns.remove(&setting);
            },
            cx,
        );
    }

    fn tree_table_setting_key(&self) -> String {
        format!(
            "tree-table:{}",
            self.workspace().project().methodology().key()
        )
    }

    fn edit_tree_table_preferences(
        &mut self,
        edit: impl Fn(&mut Settings),
        cx: &mut Context<Self>,
    ) {
        edit(&mut self.settings);
        if let Some(path) = &self.settings_path {
            let result = Settings::load_for_edit(path).and_then(|mut disk| {
                edit(&mut disk);
                disk.save(path)
            });
            if let Err(err) = result {
                self.set_note(Some(err.text_in(&self.catalog)), cx);
            }
        }
        for (&key, tab) in &self.tabs {
            if let (Body::TreeFolder(tab), ExplorerKey::Folder(owner, Folder::Trees)) =
                (&tab.body, key)
                && let Some((title, lines)) = self.tree_folder_content(key, owner)
            {
                let view = self.tree_folder_view(owner, lines);
                tab.update(cx, |tab, cx| tab.set(title, view, cx));
            }
        }
        cx.notify();
    }

    fn tree_folder_content(
        &self,
        key: ExplorerKey,
        owner: Owner,
    ) -> Option<(SharedString, Vec<SharedString>)> {
        if let Some(content) = self.content(key) {
            return Some(content);
        }
        if owner != Owner::Project {
            return None;
        }
        let project = self.workspace().project();
        let mut lines: Vec<SharedString> = project
            .attack_trees()
            .filter(|(idx, _, _)| {
                project.attack_tree_role(*idx) == Some(aegis_model::TreeRole::Threat)
            })
            .map(|(idx, _, tree)| {
                let vid = project.attack_tree_visual_id(idx).unwrap_or_default();
                let name = tree
                    .get(tree.root())
                    .map(aegis_model::Node::label)
                    .unwrap_or_default();
                match (vid.is_empty(), name.is_empty()) {
                    (true, _) => name.to_owned(),
                    (false, true) => vid,
                    (false, false) => format!("{vid} {name}"),
                }
                .into()
            })
            .collect();
        if lines.is_empty() {
            lines.push(self.catalog.tr("workbench-list-empty").into());
        }
        Some((self.names.attack_tree.plural.to_string().into(), lines))
    }

    fn tree_folder_view(&self, owner: Owner, lines: Vec<SharedString>) -> TreeFolderView {
        let mode = self.settings.tree_table_mode;
        let mut columns =
            tree_table_columns(self.workspace().project().methodology(), &self.catalog);
        let shown = self
            .settings
            .table_columns
            .get(&self.tree_table_setting_key())
            .map(Vec::as_slice);
        for column in &mut columns {
            column.visible = tree_column_visible(column, shown);
        }
        let rows = if mode {
            let visible: Vec<_> = columns.iter().filter(|c| c.visible).cloned().collect();
            tree_table_rows(self.workspace(), owner, &visible, &self.catalog)
        } else {
            Vec::new()
        };
        TreeFolderView {
            lines,
            mode,
            columns,
            rows,
        }
    }

    pub(super) fn refresh_tables(
        &self,
        only: Option<TableId>,
        skip: Option<gpui::EntityId>,
        cx: &mut Context<Self>,
    ) {
        let dev_source = self.developer_source_view();
        let updates: Vec<_> = self
            .tabs
            .iter()
            .filter_map(|(&k, t)| match &t.body {
                Body::Table(e) if skip != Some(e.entity_id()) => {
                    let tbl = e.read(cx).table();
                    if only.is_some_and(|want| want != tbl) {
                        return None;
                    }
                    let title = self.table_title(k, tbl);
                    let cols = self.visible_columns_for(tbl);
                    let crumb = self.table_breadcrumb(k, &title);
                    Some((e.clone(), title, cols, self.column_widths_for(tbl), crumb))
                }
                _ => None,
            })
            .collect();
        for (e, title, cols, widths, (segments, slot)) in updates {
            e.update(cx, |t, cx| {
                t.widths = widths;
                t.set_breadcrumb(segments, slot);
                t.refresh(title, self.workspace(), cols, dev_source, skip, cx)
            });
        }
    }

    /// Applies a column choice to the settings and the settings file, and
    /// refreshes every open [`TableTab`] for `table` except `skip`.
    pub(super) fn edit_columns_skipping(
        &mut self,
        table: TableId,
        edit: impl Fn(&mut Settings),
        skip: Option<gpui::EntityId>,
        cx: &mut Context<Self>,
    ) {
        edit(&mut self.settings);
        if let Some(path) = &self.settings_path {
            let mut disk = Settings::load(path);
            edit(&mut disk);
            let _ = disk.save(path);
        }
        self.refresh_tables(Some(table), skip, cx);
        cx.notify();
    }

    /// The user's column widths of `table`, by column key.
    pub(super) fn column_widths_for(&self, table: TableId) -> BTreeMap<&'static str, u16> {
        table
            .columns()
            .iter()
            .map(|c| (c.key, self.settings.column_width(table, c)))
            .collect()
    }

    /// Shows or hides column `key` of `table`, persists the setting, and
    /// refreshes every open [`TableTab`] of that table.
    pub fn set_table_column_visible(
        &mut self,
        table: TableId,
        key: &str,
        visible: bool,
        cx: &mut Context<Self>,
    ) {
        let edit = |s: &mut Settings| s.set_column_visible(table, key, visible);
        self.edit_columns_skipping(table, edit, None, cx);
    }

    /// Localized title for a table folder tab, falling back to the pack or
    /// catalog title when `key` is absent from `ExplorerIndex`.
    pub(super) fn table_title(&self, key: ExplorerKey, table: TableId) -> SharedString {
        if let Some(row) = self.row(key) {
            return SharedString::from(row.label);
        }
        match table {
            TableId::Assets => self.names.asset.plural.to_string().into(),
            TableId::Damage => self.names.damage_scenario.plural.to_string().into(),
            TableId::Threats => self.names.threat_scenario.plural.to_string().into(),
            TableId::MisuseCases => self.catalog.tr("misuse-cases").into(),
            TableId::Risks => self.catalog.tr("explorer-risk-treatment").into(),
            TableId::Controls => self.names.security_control.plural.to_string().into(),
            TableId::Goals => self.names.cybersecurity_goal.plural.to_string().into(),
            TableId::Claims => self.names.cybersecurity_claim.plural.to_string().into(),
            TableId::Problems => self.catalog.tr("explorer-problems").into(),
            TableId::SharedSteps => self.catalog.tr("page-shared-blocks").into(),
            TableId::Fragments => self.catalog.tr("folder-fragments").into(),
        }
    }

    /// The open [`TableTab`] for `key`, if any (normalizing shared keys such as `Problems`).
    #[must_use]
    pub fn table_tab(&self, key: ExplorerKey) -> Option<Entity<TableTab>> {
        match self.tabs.get(&shared(key)).map(|t| &t.body) {
            Some(Body::Table(e)) => Some(e.clone()),
            _ => None,
        }
    }

    /// The explorer tree of the workspace.
    pub fn index(&self) -> &ExplorerIndex {
        &self.index
    }

    /// What is open and selected in the explorer.
    pub fn state(&self) -> &ExplorerState {
        &self.state
    }

    /// The row of `key` with every node expanded, if the tree has it.
    pub fn row(&self, key: ExplorerKey) -> Option<ExplorerRow> {
        all_rows(&self.index).into_iter().find(|r| r.key == key)
    }

    /// Whether a center tab shows `key` (Root, Overview and Systems share
    /// the Overview tab, every Problems folder the problems tab).
    pub fn has_tab(&self, key: ExplorerKey, cx: &App) -> bool {
        self.tabs
            .get(&shared(key))
            .is_some_and(|t| self.area.read(cx).panel(t.handle.panel_id(cx)).is_some())
    }

    /// The dock area.
    pub fn area(&self) -> &Entity<DockArea> {
        &self.area
    }

    /// The explorer dock panel.
    pub fn explorer(&self) -> &Entity<ExplorerPanel> {
        &self.explorer
    }

    /// The right-hand relation-backed inspector dock panel.
    pub fn inspector(&self) -> &Entity<InspectorPanel> {
        &self.inspector
    }

    /// Updates the inspector selection, skipping the inspector entity when its
    /// [`gpui::EntityId`] matches `skip`.
    pub fn select_element_skipping(
        &mut self,
        sel: Option<Selection>,
        skip: Option<gpui::EntityId>,
        cx: &mut Context<Self>,
    ) {
        if let Some(s @ (Selection::Tree(_) | Selection::TreeNode(_, _))) = sel {
            self.last_tree_selection = Some(s);
        }
        if Some(self.inspector.entity_id()) != skip {
            self.inspector.update(cx, |i, cx| {
                i.set_selection(sel, self.workspace(), skip, cx);
            });
        }
        self.figures_selected(sel, cx);
        self.note_place(sel, cx);
    }

    /// Remembers the page on show and `selection` for back and forward.
    fn note_place(&mut self, selection: Option<Selection>, cx: &mut Context<Self>) {
        let Some((panels, at)) = self.center_tabs(cx) else {
            return;
        };
        let Some(&id) = panels.get(at) else { return };
        let mut tabs = self.tabs.iter();
        let row = tabs.find(|(_, t)| t.handle.panel_id(cx) == id);
        let page = row.map_or(CenterPage::Panel(id), |(key, _)| CenterPage::Row(*key));
        self.places.visit(Place { page, selection });
        cx.notify();
    }

    /// Goes back (`-1`) or forward (`1`) to the next place that still exists.
    fn step_place(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        let before = self.places.current();
        while let Some(place) = self.places.step(by) {
            // A closed page or a removed entry can leave two equal places.
            if Some(place) != before && self.show_place(place, window, cx) {
                return;
            }
        }
        // Nothing left in this direction.
        while self.places.current() != before && self.places.step(-by).is_some() {}
    }

    fn show_place(&mut self, place: Place, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let selection = place.selection;
        let gone = |s| inspector_view(self.workspace(), s, &self.catalog).is_none();
        if selection.is_some_and(gone) {
            return false;
        }
        match place.page {
            CenterPage::Row(key) => {
                self.open(key, window, cx);
                if !self.tabs.contains_key(&key) {
                    return false;
                }
            }
            CenterPage::Panel(id) if self.area.read(cx).panel(id).is_none() => return false,
            CenterPage::Panel(id) => {
                self.area.update(cx, |a, cx| {
                    a.select_panel(id, window, cx);
                });
            }
        }
        if let Some(sel) = selection {
            self.reveal(row_of(sel), cx);
            self.show_in_page(sel, cx);
        }
        self.select_element(selection, cx);
        true
    }

    /// Shows `sel` as selected in the table or the attack tree of the center.
    fn show_in_page(&self, sel: Selection, cx: &mut Context<Self>) {
        match (self.active_body(cx), sel) {
            (Some(Body::Table(table)), _) => {
                let table = table.clone();
                cx.defer(move |cx| {
                    table.update(cx, |t, cx| t.select_target(sel, cx));
                });
            }
            (Some(Body::Tree(tree)), Selection::TreeNode(_, node)) => {
                let tree = tree.clone();
                // The tree may be what asked for this.
                cx.defer(move |cx| {
                    tree.update(cx, |t, cx| t.follow(node, cx));
                });
            }
            _ => {}
        }
    }

    /// The most recently selected live attack tree or tree node, if it still exists.
    #[must_use]
    pub fn last_tree_selection(&self) -> Option<Selection> {
        let project = self.workspace().project();
        match self.last_tree_selection {
            Some(Selection::Tree(t)) => project.attack_tree_idx(&t).map(|_| Selection::Tree(t)),
            Some(Selection::TreeNode(t, n)) => project
                .attack_tree_idx(&t)
                .and_then(|i| project.attack_tree(i))
                .and_then(|tree| tree.idx_of(&n))
                .map(|_| Selection::TreeNode(t, n)),
            _ => None,
        }
    }

    /// Creates a bypass fragment tree for `control` from [`Self::last_tree_selection`],
    /// skipping any child entity whose id matches `skip`.
    pub fn create_bypass_from_selection_skipping(
        &mut self,
        control: aegis_model::ControlId,
        skip: Option<gpui::EntityId>,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.refuse_read_only(cx) {
            return false;
        }
        let Some(source) = self.last_tree_selection() else {
            return false;
        };
        let edit = aegis_client::commands::Edit::CreateBypassFromSelection {
            control,
            source,
            id: aegis_model::TreeId::new_v7(),
        };
        self.apply_edit_skipping(&edit, skip, cx)
    }

    /// Updates the inspector selection.
    pub fn select_element(&mut self, sel: Option<Selection>, cx: &mut Context<Self>) {
        self.select_element_skipping(sel, None, cx);
    }

    /// The component being moved with the keyboard, if any.
    pub fn picked(&self) -> Option<ExplorerKey> {
        self.picked.as_ref().map(|(k, _)| *k)
    }

    fn show_rows(&mut self, cx: &mut Context<Self>) {
        let rows = self.index.rows(&self.state);
        let selected = self.state.selected;
        let mode = self.state.mode;
        let counts = rows
            .iter()
            .filter_map(|row| {
                let counts = self.index.base_counts(row.key);
                (counts != (0, 0)).then_some((row.key, counts))
            })
            .collect();
        self.explorer.update(cx, |p, cx| {
            p.set_rows(mode, rows, selected, cx);
            p.set_base_marks(Arc::clone(self.index.base_marks()), counts, cx);
            p.set_base_pack(&self.library, cx);
        });
        cx.notify();
    }

    /// Switches the explorer between `Project` hierarchy and `TARA steps` order,
    /// preserving the current selection.
    pub fn set_explorer_mode(&mut self, mode: ExplorerMode, cx: &mut Context<Self>) {
        if self.state.mode != mode {
            self.state.mode = mode;
            self.show_rows(cx);
        }
    }

    /// The active explorer mode.
    #[must_use]
    pub fn explorer_mode(&self) -> ExplorerMode {
        self.state.mode
    }

    /// Selects `key`.
    pub fn select(&mut self, key: ExplorerKey, cx: &mut Context<Self>) {
        self.state.select(key);
        self.show_rows(cx);
        let sel = match key {
            ExplorerKey::Element(_, _, sel) => sel,
            ExplorerKey::System(id) => Selection::System(id),
            _ => return,
        };
        self.select_element(Some(sel), cx);
    }

    /// Runs a command of a row and shows what it made; a new system is
    /// ready to be named.
    pub fn run_command(
        &mut self,
        c: &properties::Command,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.apply_edit(&c.edit, cx) {
            return;
        }
        let Some(target) = c.then else { return };
        self.open_target(target, window, cx);
        if let aegis_client::commands::Edit::AddSystem { name, .. } = &c.edit {
            self.open_dock(DockPlacement::Right, window, cx);
            let inspector = self.inspector.clone();
            let name = name.clone();
            // The inspector reads the workbench, so it waits for this to end.
            window.defer(cx, move |window, cx| {
                inspector.update(cx, |i, cx| {
                    i.begin_text_edit("property-name", TextField::Name, &name, window, cx);
                });
            });
        }
    }

    /// Selects the first row of `sel` and opens its ancestors.
    pub fn reveal(&mut self, sel: Selection, cx: &mut Context<Self>) {
        self.state.reveal(&self.index, sel);
        self.show_rows(cx);
    }

    /// Expands or collapses `key`.
    pub fn toggle(&mut self, key: ExplorerKey, cx: &mut Context<Self>) {
        self.state.toggle(key);
        self.show_rows(cx);
    }

    /// Expands every expandable node in the explorer tree.
    pub fn expand_all_explorer(&mut self, cx: &mut Context<Self>) {
        let rows = all_rows(&self.index);
        for r in rows {
            if r.has_children {
                self.state.expanded.insert(r.key);
            }
        }
        self.show_rows(cx);
    }

    /// Collapses every node below the project root in the explorer tree.
    pub fn collapse_all_explorer(&mut self, cx: &mut Context<Self>) {
        self.state
            .expanded
            .retain(|k| matches!(k, ExplorerKey::Root));
        self.show_rows(cx);
    }

    /// Clears the explorer filter box and restores all rows.
    pub fn clear_explorer_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.state.filter.clear();
        self.filter
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.show_rows(cx);
    }

    /// Focuses the explorer filter input.
    pub fn focus_explorer_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.filter.update(cx, |input, cx| input.focus(window, cx));
    }

    fn can_open(&self, key: ExplorerKey) -> bool {
        shared(key) != MISUSE_CASES
            || Page::MisuseCases.is_visible(self.workspace().project().methodology())
    }

    /// Opens the tab of `key`, or shows it when it is open already. A
    /// system row expands or collapses instead.
    pub fn open(&mut self, key: ExplorerKey, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_open(key) {
            return;
        }
        let target = match key {
            ExplorerKey::Element(_, _, sel @ Selection::MisuseCase(_)) => Some(sel),
            _ => None,
        };
        let key = shared(key);
        if matches!(key, ExplorerKey::System(_) | ExplorerKey::Unassigned) {
            self.toggle(key, cx);
            return;
        }
        // The parties are added and edited in the tab of the project's lists.
        if key == ExplorerKey::Folder(Owner::Project, Folder::Parties) {
            self.show_project_list(ProjectListKind::Parties, window, cx);
            return;
        }
        if !self.tabs.contains_key(&key)
            && let ExplorerKey::Folder(owner, folder) = key
            && let Some(table_id) = table_for_folder(folder)
        {
            let title = self.table_title(key, table_id);
            let (segments, slot) = self.table_breadcrumb(key, &title);
            let cols = self.visible_columns_for(table_id);
            let dev_source = self.developer_source_view();
            let (cat, wb, ws) = (Rc::clone(&self.catalog), cx.weak_entity(), self.workspace());
            let t = cx.new(|cx| {
                TableTab::new(
                    title, table_id, owner, ws, cols, dev_source, cat, wb, window, cx,
                )
            });
            let widths = self.column_widths_for(table_id);
            t.update(cx, |t, cx| {
                t.set_open_review_targets(self.open_review_targets().clone(), cx);
                t.widths = widths;
                t.compact_density = self.compact_density;
                t.set_breadcrumb(segments, slot);
            });
            let handle = panel_handle(t.clone());
            self.tabs.insert(
                key,
                Tab {
                    handle,
                    body: Body::Table(t),
                },
            );
        }
        if !self.tabs.contains_key(&key)
            && let ExplorerKey::Element(
                _,
                Folder::Trees | Folder::Fragments,
                sel @ (Selection::Tree(_) | Selection::TreeNode(_, _)),
            ) = key
        {
            let (tree_id, sel_node) = match sel {
                Selection::Tree(id) => (id, None),
                Selection::TreeNode(id, n) => (id, Some(n)),
                _ => unreachable!(),
            };
            let title = self
                .content(key)
                .map(|(t, _)| t)
                .unwrap_or_else(|| SharedString::from(self.catalog.tr("tree-caption")));
            let (segments, slot) = self.table_breadcrumb(key, &title);
            let wb = cx.weak_entity();
            let ws = self.workspace();
            let read_only = self.read_only.is_some();
            let catalog = Rc::clone(&self.catalog);
            let tree_tab = cx.new(|cx| {
                TreeTab::new(
                    tree_id,
                    segments,
                    slot,
                    sel_node,
                    ws,
                    self.base_marks(),
                    read_only,
                    wb,
                    catalog,
                    cx,
                )
            });
            let handle = panel_handle(tree_tab.clone());
            self.tabs.insert(
                key,
                Tab {
                    handle,
                    body: Body::Tree(tree_tab),
                },
            );
        }
        if !self.tabs.contains_key(&key)
            && let ExplorerKey::Folder(_, Folder::ItemDefinition) = key
        {
            let title = self
                .content(key)
                .map(|(t, _)| t)
                .unwrap_or_else(|| SharedString::from(self.catalog.tr("section-item-definition")));
            let owner = match key {
                ExplorerKey::Folder(o, _) => o,
                _ => Owner::Project,
            };
            let view = self.item_view(owner);
            let wb = cx.weak_entity();
            let (catalog, handle) = (Rc::clone(&self.catalog), window.window_handle());
            let e = cx.new(|cx| {
                let name = view.project_name.clone();
                let mut t = super::item_tab::ItemTab::new(
                    title, name, None, owner, catalog, handle, wb, cx,
                );
                t.apply_view(view, cx);
                t
            });
            let handle = panel_handle(e.clone());
            self.tabs.insert(
                key,
                Tab {
                    handle,
                    body: Body::Item(e),
                },
            );
        }
        if !self.tabs.contains_key(&key) {
            let tab = if key == PROJECT_SETTINGS {
                let wb = cx.weak_entity();
                let name = self.name.clone().into();
                let catalog = &self.catalog;
                let e = cx.new(|cx| ProjectSettingsTab::new(name, catalog.clone(), wb, cx));
                Tab {
                    handle: panel_handle(e.clone()),
                    body: Body::ProjectSettings(e),
                }
            } else if let ExplorerKey::Folder(
                Owner::Project,
                folder @ (Folder::Configurations | Folder::AttackerProfile),
            ) = key
            {
                let (page, label) = if folder == Folder::Configurations {
                    (AnalysisPage::Configurations, "explorer-configurations")
                } else {
                    (AnalysisPage::AttackerProfile, "explorer-attacker-profile")
                };
                let title = self.catalog.tr(label).into();
                let name = self.name.clone().into();
                let views = self.settings_views();
                let catalog = Rc::clone(&self.catalog);
                let wb = cx.weak_entity();
                let e = cx.new(|cx| SettingsTab::new(title, name, page, views, catalog, wb, cx));
                Tab {
                    handle: panel_handle(e.clone()),
                    body: Body::Analysis(e),
                }
            } else if let ExplorerKey::Folder(owner, Folder::Trees) = key {
                let Some((title, lines)) = self.tree_folder_content(key, owner) else {
                    return;
                };
                let view = self.tree_folder_view(owner, lines);
                let wb = cx.weak_entity();
                let catalog = Rc::clone(&self.catalog);
                let e = cx.new(|cx| TreeFolderTab::new(title, view, catalog, wb, cx));
                e.update(cx, |tab, cx| {
                    tab.set_open_review_targets(self.open_review_targets().clone(), cx);
                });
                Tab {
                    handle: panel_handle(e.clone()),
                    body: Body::TreeFolder(e),
                }
            } else if let Some((title, lines)) = self.content(key) {
                if matches!(key, ExplorerKey::Element(..)) {
                    let e = cx.new(|cx| ElementTab::new(title, None, lines, cx));
                    Tab {
                        handle: panel_handle(e.clone()),
                        body: Body::Element(e),
                    }
                } else {
                    let l = cx.new(|cx| ListTab::new(title, None, lines, cx));
                    Tab {
                        handle: panel_handle(l.clone()),
                        body: Body::List(l),
                    }
                }
            } else {
                return;
            };
            self.tabs.insert(key, tab);
        }
        if let Some(handle) = self.tabs.get(&key).map(|t| t.handle.clone()) {
            self.show_tab(handle, window, cx);
        }
        if let Some(target) = target
            && let Some(tab) = self.table_tab(key)
        {
            tab.update(cx, |t, cx| t.select_target(target, cx));
        }
    }

    /// Adds `handle` to the center if it is not there, and shows it.
    pub(super) fn show_tab(
        &mut self,
        handle: Arc<dyn BasePanelView>,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.area.update(cx, |area, cx| {
            let id = handle.panel_id(cx);
            if area.panel(id).is_none() {
                area.add_panel_view(handle, DockPlacement::Center, None, window, cx);
            }
            area.select_panel(id, window, cx);
        });
    }

    /// The title and lines of the tab of `key`; `None` when the tree no
    /// longer has it.
    fn content(&self, key: ExplorerKey) -> Option<(SharedString, Vec<SharedString>)> {
        let project = self.workspace().project();
        let empty = || vec![SharedString::from(self.catalog.tr("workbench-list-empty"))];
        if key == PROBLEMS {
            let lines: Vec<_> = problems_in(self.workspace(), &self.catalog)
                .into_iter()
                .map(|p| format!("{} {}", p.visual_id, p.text).into())
                .collect();
            let title = self.catalog.tr("explorer-problems").into();
            return Some((title, if lines.is_empty() { empty() } else { lines }));
        }
        let rows = all_rows(&self.index);
        let at = rows.iter().position(|r| r.key == key)?;
        let row = rows.get(at)?;
        if let ExplorerKey::Element(_, _, sel) = key {
            let vid = selection_visual_id(project, sel);
            let name = row
                .label
                .strip_prefix(&vid)
                .unwrap_or(&row.label)
                .trim_start();
            let parent = row.parent.and_then(|p| rows.iter().find(|r| r.key == p));
            let kind = kind(&self.names, sel)
                .or_else(|| parent.map(|p| p.label.clone()))
                .unwrap_or_default();
            let lines = [vid.clone(), name.to_owned(), kind].map(SharedString::from);
            return Some((vid.into(), lines.into()));
        }
        let lines: Vec<_> = rows[at + 1..]
            .iter()
            .take_while(|r| r.depth > row.depth)
            .filter(|r| matches!(r.key, ExplorerKey::Element(..)))
            .map(|r| SharedString::from(r.label.clone()))
            .collect();
        let title = row.label.clone().into();
        Some((title, if lines.is_empty() { empty() } else { lines }))
    }

    /// Sets or clears the transient status-bar note.
    pub(super) fn set_note(&mut self, note: Option<String>, cx: &mut Context<Self>) {
        self.note = note;
        cx.notify();
    }

    /// Rebuilds the tree and every open tab after the project changed,
    /// skipping any child entity whose id matches `skip`.
    pub(super) fn changed_skipping(
        &mut self,
        res: Result<(), String>,
        skip: Option<gpui::EntityId>,
        cx: &mut Context<Self>,
    ) {
        self.relabel();
        self.set_note(res.err(), cx);
        self.index = ExplorerIndex::build(self.workspace(), &self.names, &self.catalog, &self.name);
        let updates: Vec<_> = self
            .tabs
            .iter()
            .filter_map(|(&k, t)| {
                let content = match (&t.body, k) {
                    (Body::TreeFolder(_), ExplorerKey::Folder(owner, Folder::Trees)) => {
                        self.tree_folder_content(k, owner)?
                    }
                    (Body::List(_) | Body::TreeFolder(_) | Body::Element(_), _) => {
                        self.content(k)?
                    }
                    // Refreshed below.
                    _ => return None,
                };
                Some((k, content, &t.body))
            })
            .collect();
        for (key, (title, lines), body) in updates {
            match body {
                Body::List(e) if skip != Some(e.entity_id()) => {
                    e.update(cx, |t, cx| t.set(title, None, lines, cx));
                }
                Body::TreeFolder(e) if skip != Some(e.entity_id()) => {
                    if let ExplorerKey::Folder(owner, Folder::Trees) = key {
                        let view = self.tree_folder_view(owner, lines);
                        e.update(cx, |t, cx| t.set(title, view, cx));
                    }
                }
                Body::Element(e) if skip != Some(e.entity_id()) => {
                    e.update(cx, |t, cx| t.set(title, None, lines, cx));
                }
                _ => {}
            }
        }
        let items: Vec<_> = self
            .tabs
            .iter()
            .filter_map(|(k, t)| match &t.body {
                Body::Item(e) if skip != Some(e.entity_id()) => Some((*k, e.clone())),
                _ => None,
            })
            .collect();
        let project_name = SharedString::from(self.name.clone());
        for (key, e) in items {
            let view = self.item_view(match key {
                ExplorerKey::Folder(o, _) => o,
                _ => Owner::Project,
            });
            e.update(cx, |t, cx| t.apply_view(view, cx));
        }
        self.refresh_tables(None, skip, cx);
        self.refresh_trees(skip, cx);
        let mut views = None;
        for tab in self.tabs.values() {
            match &tab.body {
                Body::Analysis(e) if skip != Some(e.entity_id()) => {
                    let views = views.get_or_insert_with(|| self.settings_views()).clone();
                    e.update(cx, |t, cx| t.set_views(project_name.clone(), views, cx));
                }
                Body::ProjectSettings(e) => {
                    e.update(cx, |t, cx| t.set_project_name(project_name.clone(), cx));
                }
                _ => {}
            }
        }
        if let Some(tab) = self.reports.clone() {
            let opts = ReportOptions {
                profile: tab.read(cx).profile().clone(),
                ..ReportOptions::default()
            };
            let preview = self.report_preview(&opts);
            let systems = self.system_names();
            let name = project_name.clone();
            tab.update(cx, |t, cx| t.set_preview(name, preview, systems, cx));
        }
        self.refresh_excel_import(cx);
        self.refresh_findings(cx);
        if let Some(tab) = self.trace.clone() {
            let view = self.trace_view(tab.read(cx).system_view());
            let name = project_name.clone();
            tab.update(cx, |t, cx| t.set_view(name, view, cx));
        }
        self.refresh_summary(cx);
        self.refresh_glossary_documents(skip, cx);
        if let Some(tab) = self.what_if.clone()
            && skip != Some(tab.entity_id())
        {
            let view = self.what_if_view(&tab.read(cx).view().picks);
            tab.update(cx, |t, cx| t.set_view(project_name, view, cx));
        }
        self.refresh_overview(cx);
        self.refresh_comparison(cx);
        self.refresh_bottom(cx);
        if skip != Some(self.explorer.entity_id()) {
            self.show_rows(cx);
        }
        if Some(self.inspector.entity_id()) != skip {
            let cur = self.inspector.read(cx).selection();
            self.inspector.update(cx, |i, cx| {
                i.set_selection(cur, self.workspace(), skip, cx);
            });
        }
    }

    /// Rebuilds the tree and every open tab after the project changed.
    pub(super) fn changed(&mut self, res: Result<(), String>, cx: &mut Context<Self>) {
        self.changed_skipping(res, None, cx);
    }

    pub(super) fn review_suggestions(
        &mut self,
        place: SuggestionPlace,
        action: SuggestionAction,
        cx: &mut Context<Self>,
    ) {
        if self.hosted_leaving() || self.refuse_read_only(cx) {
            return;
        }
        if self.hosted.is_some() {
            if let Err(error) =
                self.hosted_command(SessionCommand::ReviewSuggestions { place, action }, cx)
            {
                self.set_note(Some(error), cx);
            }
            cx.notify();
            return;
        }
        if matches!(
            action,
            SuggestionAction::Accept(_) | SuggestionAction::AcceptAll(_)
        ) {
            self.capture_prev_risks();
        }
        match local::review_suggestions(&mut self.workspace, place, action, &self.actor, now_ms()) {
            Ok(true) => self.changed(Ok(()), cx),
            Ok(false) => {
                self.relabel();
                self.refresh_trees(None, cx);
                self.set_note(None, cx);
            }
            Err(error) => self.set_note(Some(error.text_in(&self.catalog)), cx),
        }
    }

    pub(super) fn capture_prev_risks(&mut self) {
        self.prev_risks = self.counted().risk_pills;
    }

    /// Applies `edit` to the workspace and refreshes open views, skipping
    /// any child entity whose id matches `skip`.
    pub fn apply_edit_skipping(
        &mut self,
        edit: &aegis_client::commands::Edit,
        skip: Option<gpui::EntityId>,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.hosted_leaving() {
            return false;
        }
        if self.refuse_read_only(cx) {
            return false;
        }
        if self.hosted.is_some() {
            let res = self.hosted_edit(edit, skip, cx);
            let ok = res.is_ok();
            self.hosted_changed(res, skip, cx);
            return ok;
        }
        self.capture_prev_risks();
        let res = local::apply_edit(&mut self.workspace, edit, &self.actor, now_ms())
            .map_err(|e| e.text_in(&self.catalog));
        let ok = res.is_ok();
        self.changed_skipping(res, skip, cx);
        ok
    }

    /// Applies `edit` to the workspace and refreshes every open view.
    pub fn apply_edit(
        &mut self,
        edit: &aegis_client::commands::Edit,
        cx: &mut Context<Self>,
    ) -> bool {
        self.apply_edit_skipping(edit, None, cx)
    }

    /// Reveals `sel` in the explorer, selects its first element row, opens its
    /// element tab, and updates the inspector (respecting `skip`).
    pub fn open_target_skipping(
        &mut self,
        sel: Selection,
        skip: Option<gpui::EntityId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if matches!(sel, Selection::MisuseCase(_)) && !self.can_open(MISUSE_CASES) {
            return;
        }
        let row_sel = row_of(sel);
        self.reveal(row_sel, cx);
        if let Some(key) = all_rows(&self.index).into_iter().find_map(|r| match r.key {
            key @ ExplorerKey::Element(_, _, s) if s == row_sel => Some(key),
            _ => None,
        }) {
            self.state.select(key);
            self.show_rows(cx);
            self.open(key, window, cx);
            self.show_in_page(sel, cx);
        }
        self.select_element_skipping(Some(sel), skip, cx);
    }

    /// Reveals `sel` in the explorer and opens its element tab.
    pub fn open_target(&mut self, sel: Selection, window: &mut Window, cx: &mut Context<Self>) {
        self.open_target_skipping(sel, None, window, cx);
    }

    /// Jumps the inspector and center dock to the primary cause of the current selection.
    pub fn go_to_cause(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Selection> {
        let current = self
            .inspector
            .read(cx)
            .selection()
            .or(match self.state.selected {
                Some(ExplorerKey::Element(_, _, s)) => Some(s),
                _ => None,
            })?;
        let cause = aegis_client::inspector::primary_cause(self.workspace(), current)?;
        self.open_target(cause, window, cx);
        Some(cause)
    }

    /// Drops `dragged` on `target`: moves a component to another system.
    pub fn drop_on(&mut self, dragged: ExplorerKey, target: ExplorerKey, cx: &mut Context<Self>) {
        if self.hosted_leaving() || self.refuse_read_only(cx) {
            return;
        }
        let Some(edit) = drop_edit(self.workspace.project(), &dragged, &target) else {
            return;
        };
        if self.hosted.is_some() {
            let res = self.hosted_edit(&edit, None, cx);
            if res.is_ok() {
                self.picked = None;
            }
            self.hosted_changed(res, None, cx);
            return;
        }
        self.capture_prev_risks();
        let res = local::apply_edit(&mut self.workspace, &edit, &self.actor, now_ms())
            .map_err(|e| e.text_in(&self.catalog));
        if res.is_ok() {
            self.picked = None;
        }
        self.changed(res, cx);
    }

    /// Lets go of the component picked up with the keyboard.
    pub fn let_go(&mut self, cx: &mut Context<Self>) {
        self.picked = None;
        cx.notify();
    }

    pub(super) fn save_layout(&mut self, cx: &App) {
        let Some(path) = &self.settings_path else {
            return;
        };
        let layout = read_layout(self.area.read(cx), SAMPLE_KEY);
        if self.saved.as_ref() == Some(&layout) {
            return;
        }
        // Reload first: other code may have written other fields.
        let mut settings = Settings::load(path);
        settings.set_workbench_layout(layout.clone());
        if let Err(err) = settings.save(path) {
            eprintln!("could not save the layout: {err}");
        }
        self.saved = Some(layout);
    }

    fn rows_then(&mut self, cx: &mut Context<Self>, f: fn(&mut ExplorerState, &[ExplorerRow])) {
        let rows = self.index.rows(&self.state);
        f(&mut self.state, &rows);
        self.show_rows(cx);
    }

    fn pick_up(&mut self, cx: &mut Context<Self>) {
        let Some(key) = self.state.selected else {
            return;
        };
        if let ExplorerKey::Element(_, Folder::Components, Selection::Component(_)) = key {
            let label = self.row(key).map(|r| r.label).unwrap_or_default();
            self.picked = Some((key, label));
            cx.notify();
        }
    }

    /// Runs the command `id` of the command table; every key, menu item,
    /// toolbar button and palette pick ends here.
    ///
    /// The keyboard goes with the page: it is in the page that a command
    /// opened.
    pub fn run(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let explorer = gpui::Focusable::focus_handle(&self.explorer, cx);
        if id == "open-selected"
            && window
                .focused(cx)
                .is_some_and(|f| f != explorer && explorer.contains(&f, window))
        {
            // Enter on a button in the Explorer is for that button.
            cx.propagate();
            return;
        }
        let page = self.page(cx);
        self.run_command_id(id, window, cx);
        if id == "open-selected" && !self.selected_group() || self.page(cx) != page {
            self.focus_page(window, cx);
        }
    }

    /// The page shown in the center.
    fn page(&self, cx: &App) -> Option<PanelId> {
        let (panels, at) = self.center_tabs(cx)?;
        panels.get(at).copied()
    }

    /// Gives the keyboard to the page in the center.
    fn focus_page(&self, window: &mut Window, cx: &mut App) {
        let page = self.page(cx).and_then(|id| self.area.read(cx).panel(id));
        if let Some(handle) = page.map(|p| p.focus_handle(cx)) {
            window.focus(&handle, cx);
        }
    }

    /// Whether the chosen Explorer row opens no page.
    fn selected_group(&self) -> bool {
        matches!(
            self.state.selected,
            None | Some(ExplorerKey::System(_) | ExplorerKey::Unassigned)
        )
    }

    fn run_command_id(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        match id {
            "palette" => self.toggle_palette(window, cx),
            "undo" | "redo" if self.refuse_read_only(cx) => {}
            "undo" | "redo" if self.hosted.is_some() => {
                let step = if id == "undo" {
                    SessionCommand::Undo
                } else {
                    SessionCommand::Redo
                };
                let res = self.hosted_command(step, cx);
                self.hosted_changed(res, None, cx);
            }
            "undo" | "redo" => {
                self.capture_prev_risks();
                let step = if id == "undo" {
                    local::undo
                } else {
                    local::redo
                };
                let res = step(&mut self.workspace).map_err(|e| e.text_in(&self.catalog));
                self.changed(res, cx);
            }
            "toggle-explorer" => self.toggle_dock(DockPlacement::Left, window, cx),
            "toggle-inspector" => self.toggle_dock(DockPlacement::Right, window, cx),
            "toggle-bottom-dock" => self.toggle_dock(DockPlacement::Bottom, window, cx),
            "focus-explorer" => {
                self.open_dock(DockPlacement::Left, window, cx);
                window.focus(&gpui::Focusable::focus_handle(&self.explorer, cx), cx);
            }
            "filter-explorer" => {
                self.open_dock(DockPlacement::Left, window, cx);
                self.filter.update(cx, |f, cx| f.focus(window, cx));
            }
            "explorer-down" => self.rows_then(cx, ExplorerState::down),
            "explorer-up" => self.rows_then(cx, ExplorerState::up),
            "explorer-expand" => self.rows_then(cx, ExplorerState::right),
            "explorer-collapse" => self.rows_then(cx, ExplorerState::left),
            "open-selected" => {
                if let Some(key) = self.state.selected {
                    self.open(key, window, cx);
                }
            }
            "pick-up" => self.pick_up(cx),
            "new-system" => {
                let c = properties::new_system(self.workspace().project(), &self.catalog);
                self.run_command(&c, window, cx);
            }
            "toggle-system-kind" => {
                if let Some(ExplorerKey::System(system)) = self.state.selected {
                    let external =
                        !aegis_client::systems::is_external(self.workspace().project(), system);
                    let edit = aegis_client::commands::Edit::SetSystemKind { system, external };
                    self.apply_edit(&edit, cx);
                } else {
                    self.set_note(Some(self.catalog.tr("workbench-system-kind-pick")), cx);
                }
            }
            "drop-here" => {
                if let (Some((dragged, _)), Some(target)) =
                    (self.picked.clone(), self.state.selected)
                {
                    self.drop_on(dragged, target, cx);
                }
            }
            "find-in-page" => self.find_in_page(window, cx),
            "go-back" => self.step_place(-1, window, cx),
            "go-forward" => self.step_place(1, window, cx),
            "close-tab" => self.close_tab(window, cx),
            "next-tab" => self.step_tab(1, window, cx),
            "previous-tab" => self.step_tab(-1, window, cx),
            "toggle-theme" => self.toggle_theme(window, cx),
            "toggle-developer-source" => self.toggle_developer_source(cx),
            "go-to-cause" => {
                self.go_to_cause(window, cx);
            }
            "grid-copy" | "grid-add-row" | "grid-delete-rows" | "grid-fill-down" | "grid-paste" => {
                self.run_grid_command(id, window, cx)
            }
            "grid-columns" => {
                if let Some(tab) = self.active_table_tab(cx) {
                    tab.update(cx, |t, cx| t.open_chooser_with_keys(window, cx));
                }
            }
            "reset-layout" => {
                let layout = default_layout(SAMPLE_KEY);
                self.area
                    .update(cx, |a, cx| apply_layout(a, &layout, window, cx));
                self.save_layout(cx);
            }
            "show-shortcuts" => self.show_shortcuts(window, cx),
            "show-reports" => self.show_reports(window, cx),
            "show-reviews" => self.show_reviews(window, cx),
            "show-misuse-cases" => self.open(MISUSE_CASES, window, cx),
            "show-settings" => self.open(PROJECT_SETTINGS, window, cx),
            "show-traceability" => self.show_traceability(window, cx),
            "show-what-if" => self.show_what_if(window, cx),
            "show-summary" => self.show_summary(window, cx),
            "show-glossary-documents" => {
                self.show_project_list(ProjectListKind::Glossary, window, cx);
            }
            "show-parties" => self.show_project_list(ProjectListKind::Parties, window, cx),
            "begin-edit" | "end-edit" | "reload-project" if self.hosted.is_none() => {
                let note = self.catalog.tr("workbench-edit-lock-local");
                self.set_note(Some(note), cx);
            }
            "begin-edit" | "end-edit" | "reload-project" => self.run_lock(id, cx),
            "save" if self.hosted.is_some() => {
                if self.commit_active_editors(cx).is_ok() {
                    let server = self.hosted.as_ref().map_or("", |l| l.server.as_str());
                    let note = self
                        .catalog
                        .tr_with("workbench-hosted-save", &[("server", server)]);
                    self.set_note(Some(note), cx);
                }
            }
            "save-as" | "open-folder" if self.hosted.is_some() => {
                let note = self.catalog.tr("workbench-hosted-no-folder");
                self.set_note(Some(note), cx);
            }
            "open-folder" => self.prompt_open(window, cx),
            "save" if self.folder.is_some() => {
                let res = self.save(cx);
                self.changed(res, cx);
            }
            "save" | "save-as" => self.prompt_save_as(None, window, cx),
            "back-to-start" => self.leave(Leave::Start, window, cx),
            "quit" => self.leave(Leave::Quit, window, cx),
            "app-settings" => cx.emit(WorkbenchEvent::OpenAppSettings),
            "project-management" if self.hosted.is_some() => {
                cx.emit(WorkbenchEvent::OpenProjectManagement);
            }
            "check-for-updates" => cx.emit(WorkbenchEvent::CheckForUpdates),
            "add-sample" if self.hosted.is_none() => {
                self.set_note(Some(self.catalog.tr("workbench-sample-server-only")), cx);
            }
            "add-sample" if self.refuse_read_only(cx) => {}
            "add-sample" => {
                let project = self.workspace.project();
                if !can_add_sample(project) {
                    let id = if project.asset_count() > 0 {
                        "workbench-sample-not-empty"
                    } else {
                        "workbench-sample-none"
                    };
                    self.set_note(Some(self.catalog.tr(id)), cx);
                } else {
                    let res = self.hosted_command(SessionCommand::CreateSample, cx);
                    self.hosted_changed(res, None, cx);
                }
            }
            "import-excel" => self.prompt_excel_import(window, cx),
            "import-findings" => self.prompt_findings(window, cx),
            "import-document" => self.prompt_document_import(window, cx),
            "import-reqif" => self.prompt_reqif_import(window, cx),
            "export-reqif" => self.prompt_reqif_export(window, cx),
            "show-figures" => self.show_figures(window, cx),
            "show-versions" => self.show_versions(window, cx),
            _ => {}
        }
    }

    /// Edit, Stop editing or Reload on a server project. Stop editing
    /// commits open cell drafts first and stays when one is refused.
    fn run_lock(&mut self, id: &str, cx: &mut Context<Self>) {
        let command = match id {
            "begin-edit" => SessionCommand::BeginEdit,
            "end-edit" => {
                if self.commit_active_editors(cx).is_err() {
                    return;
                }
                SessionCommand::EndEdit
            }
            _ => SessionCommand::Reload,
        };
        let res = self.hosted_command(command, cx);
        self.hosted_changed(res, None, cx);
    }

    fn toggle_dock(&mut self, placement: DockPlacement, window: &mut Window, cx: &mut App) {
        self.area
            .update(cx, |a, cx| a.toggle_dock(placement, window, cx));
    }

    fn open_dock(&mut self, placement: DockPlacement, window: &mut Window, cx: &mut App) {
        if !self.area.read(cx).is_dock_open(placement) {
            self.toggle_dock(placement, window, cx);
        }
    }

    /// Opens `key` in a new tab group to the right of the first center group.
    /// Without another tab in that group there is nothing to be beside, so
    /// the tab opens as usual.
    pub fn open_beside(&mut self, key: ExplorerKey, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_open(key) {
            return;
        }
        self.open(key, window, cx);
        let Some((node, panels, at)) = self.center_group(cx) else {
            return;
        };
        let Some(&panel) = panels.get(at) else {
            return;
        };
        if panels.len() < 2 {
            return;
        }
        self.area.update(cx, |area, cx| {
            let target = InsertTarget::Split {
                node,
                placement: gpui_component::Placement::Right,
                size: None,
            };
            area.move_panel(panel, target, window, cx);
        });
    }

    /// The number of tab groups in the center.
    #[must_use]
    pub fn center_group_count(&self, cx: &App) -> usize {
        let mut n = 0;
        if let Some(tree) = self.area.read(cx).layout(DockPlacement::Center) {
            tree.root().walk(&mut |node| {
                if matches!(node.kind(), PaneRef::Tabs { .. }) {
                    n += 1;
                }
            });
        }
        n
    }

    fn center_group(&self, cx: &App) -> Option<(NodeId, Vec<PanelId>, usize)> {
        let mut found = None;
        let tree = self.area.read(cx).layout(DockPlacement::Center)?;
        tree.root().walk(&mut |node| {
            if let PaneRef::Tabs { panels, active_ix } = node.kind()
                && found.is_none()
                && !panels.is_empty()
            {
                found = Some((node.id(), panels.to_vec(), active_ix));
            }
        });
        found
    }

    /// The panels of the first center tab group and the shown one's index.
    fn center_tabs(&self, cx: &App) -> Option<(Vec<PanelId>, usize)> {
        let mut found = None;
        let tree = self.area.read(cx).layout(DockPlacement::Center)?;
        tree.root().walk(&mut |node| {
            if let PaneRef::Tabs { panels, active_ix } = node.kind()
                && found.is_none()
                && !panels.is_empty()
            {
                found = Some((panels.to_vec(), active_ix));
            }
        });
        found
    }

    fn active_body(&self, cx: &App) -> Option<&Body> {
        let (panels, at) = self.center_tabs(cx)?;
        let id = *panels.get(at)?;
        let mut tabs = self.tabs.values();
        let tab = tabs.find(|t| t.handle.panel_id(cx) == id)?;
        Some(&tab.body)
    }

    fn active_table_tab(&self, cx: &App) -> Option<Entity<TableTab>> {
        match self.active_body(cx)? {
            Body::Table(e) => Some(e.clone()),
            _ => None,
        }
    }

    /// Opens the search line of the page in the center. A page without one
    /// has its entries in "Go to anything".
    fn find_in_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.active_body(cx) {
            Some(Body::Table(e)) => e.clone().update(cx, |t, cx| t.open_find(window, cx)),
            Some(Body::Tree(e)) => e.clone().update(cx, |t, cx| t.open_find(window, cx)),
            _ => self.run("palette", window, cx),
        }
    }

    fn run_grid_command(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.active_table_tab(cx) else {
            return;
        };
        if !tab.read(cx).can_run_grid_command() {
            return;
        }
        match id {
            "grid-copy" => {
                let _ = tab.update(cx, |t, cx| t.copy_selection(cx));
            }
            "grid-add-row" => {
                if self.refuse_read_only(cx) {
                    return;
                }
                match tab.read(cx).prepare_add_row(self.workspace.project()) {
                    Ok((edit, added)) => {
                        if self.apply_edit(&edit, cx) {
                            let p = self.workspace.project();
                            tab.update(cx, |t, cx| t.focus_added_row_with(added, p, window, cx));
                        }
                    }
                    Err(e) => self.set_note(Some(e.text_in(&self.catalog)), cx),
                }
            }
            "grid-delete-rows" => {
                if self.refuse_read_only(cx) {
                    return;
                }
                if let Some(edit) = tab.read(cx).prepare_delete_selected() {
                    self.apply_edit(&edit, cx);
                }
            }
            "grid-fill-down" => {
                if self.refuse_read_only(cx) {
                    return;
                }
                match tab.read(cx).prepare_fill_down(self.workspace.project()) {
                    Ok(edit) => {
                        self.apply_edit(&edit, cx);
                    }
                    Err(e) => self.set_note(Some(e.text_in(&self.catalog)), cx),
                }
            }
            "grid-paste" => {
                if self.refuse_read_only(cx) {
                    return;
                }
                let Some(tsv) = cx.read_from_clipboard().and_then(|i| i.text()) else {
                    return;
                };
                match tab
                    .read(cx)
                    .prepare_paste_tsv(self.workspace.project(), &tsv)
                {
                    Ok(edit) => {
                        self.apply_edit(&edit, cx);
                    }
                    Err(e) => self.set_note(Some(e.text_in(&self.catalog)), cx),
                }
            }
            _ => {}
        }
    }

    /// Shows the tab `step` places right (negative: left), wrapping round.
    fn step_tab(&mut self, step: isize, window: &mut Window, cx: &mut Context<Self>) {
        let Some((panels, at)) = self.center_tabs(cx) else {
            return;
        };
        let n = panels.len().cast_signed();
        let next = (at.cast_signed() + step).rem_euclid(n).cast_unsigned();
        if let Some(id) = panels.get(next).copied() {
            self.area.update(cx, |a, cx| a.select_panel(id, window, cx));
        }
    }

    /// Closes the tab shown in the center.
    fn close_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self
            .center_tabs(cx)
            .and_then(|(panels, at)| panels.get(at).copied())
        else {
            return;
        };
        self.close_panel_by_id(id, window, cx);
    }

    /// Closes a single center tab identified by its [`PanelId`].
    fn close_panel_by_id(&mut self, id: PanelId, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(e) = &self.shortcuts
            && panel_handle(e.clone()).panel_id(cx) == id
        {
            return remove(&self.area, e, window, cx);
        }
        if let Some(e) = self.reports.clone()
            && panel_handle(e.clone()).panel_id(cx) == id
        {
            self.reports = None;
            return remove(&self.area, &e, window, cx);
        }
        if let Some(e) = self.reviews.clone()
            && panel_handle(e.clone()).panel_id(cx) == id
        {
            self.reviews = None;
            return remove(&self.area, &e, window, cx);
        }
        if let Some(e) = self.excel_import.clone()
            && panel_handle(e.clone()).panel_id(cx) == id
        {
            self.excel_import = None;
            return remove(&self.area, &e, window, cx);
        }
        if let Some(e) = self.findings.clone()
            && panel_handle(e.clone()).panel_id(cx) == id
        {
            self.findings = None;
            return remove(&self.area, &e, window, cx);
        }
        if let Some(e) = self.figures.clone()
            && panel_handle(e.clone()).panel_id(cx) == id
        {
            self.figures = None;
            return remove(&self.area, &e, window, cx);
        }
        if let Some(e) = self.versions.clone()
            && panel_handle(e.clone()).panel_id(cx) == id
        {
            return self.close_versions(window, cx);
        }
        if let Some(e) = self.trace.clone()
            && panel_handle(e.clone()).panel_id(cx) == id
        {
            self.trace = None;
            return remove(&self.area, &e, window, cx);
        }
        if let Some(e) = self.what_if.clone()
            && panel_handle(e.clone()).panel_id(cx) == id
        {
            self.what_if = None;
            return remove(&self.area, &e, window, cx);
        }
        if let Some(e) = self.summary.clone()
            && panel_handle(e.clone()).panel_id(cx) == id
        {
            self.summary = None;
            return remove(&self.area, &e, window, cx);
        }
        if let Some(e) = self.glossary_documents.clone()
            && panel_handle(e.clone()).panel_id(cx) == id
        {
            self.glossary_documents = None;
            return remove(&self.area, &e, window, cx);
        }
        let area = &self.area;
        let tab = self.tabs.values().find(|t| t.handle.panel_id(cx) == id);
        match tab.map(|t| &t.body) {
            Some(Body::Overview(e)) => remove(area, e, window, cx),
            Some(Body::List(e)) => remove(area, e, window, cx),
            Some(Body::TreeFolder(e)) => remove(area, e, window, cx),
            Some(Body::Table(e)) => remove(area, e, window, cx),
            Some(Body::Tree(e)) => remove(area, e, window, cx),
            Some(Body::Item(e)) => remove(area, e, window, cx),
            Some(Body::Analysis(e)) => remove(area, e, window, cx),
            Some(Body::ProjectSettings(e)) => remove(area, e, window, cx),
            Some(Body::Element(e)) => remove(area, e, window, cx),
            None => {}
        }
    }

    /// Closes the center tab whose underlying view entity has `entity_id`.
    pub fn close_tab_by_entity(
        &mut self,
        entity_id: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((panels, _)) = self.center_tabs(cx) else {
            return;
        };
        let target = {
            let area = self.area.read(cx);
            panels.into_iter().find(|&panel_id| {
                area.panel(panel_id)
                    .is_some_and(|p| p.view().entity_id().as_u64() == entity_id)
            })
        };
        if let Some(panel_id) = target {
            self.close_panel_by_id(panel_id, window, cx);
        }
    }

    /// Closes every center tab except the one whose entity has `keep_entity_id`.
    pub fn close_other_tabs(
        &mut self,
        keep_entity_id: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((panels, _)) = self.center_tabs(cx) else {
            return;
        };
        let to_close: Vec<PanelId> = {
            let area = self.area.read(cx);
            panels
                .into_iter()
                .filter(|&panel_id| {
                    area.panel(panel_id)
                        .is_none_or(|p| p.view().entity_id().as_u64() != keep_entity_id)
                })
                .collect()
        };
        for panel_id in to_close {
            self.close_panel_by_id(panel_id, window, cx);
        }
    }

    /// Closes every open center tab, leaving the side and bottom docks intact.
    pub fn close_all_tabs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((panels, _)) = self.center_tabs(cx) else {
            return;
        };
        for panel_id in panels {
            self.close_panel_by_id(panel_id, window, cx);
        }
    }

    /// Switches light and dark and remembers the choice.
    fn toggle_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let appearance = if cx.theme().is_dark() {
            Appearance::Light
        } else {
            Appearance::Dark
        };
        if let Some(path) = &self.settings_path
            && let Err(err) = super::app_settings_preferences::write_preference(path, |settings| {
                settings.appearance = appearance.code().to_owned();
            })
        {
            eprintln!("could not save the appearance: {err}");
            return;
        }
        self.set_appearance(appearance, window, cx);
        cx.emit(WorkbenchEvent::AppearanceChanged(appearance));
    }

    pub(super) fn set_appearance(
        &mut self,
        appearance: Appearance,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.appearance = appearance;
        apply_appearance(appearance, window, cx);
        cx.notify();
    }

    /// Toggles the opt-in read-only developer JSON source view and persists
    /// the preference when a settings file is configured.
    fn toggle_developer_source(&mut self, cx: &mut Context<Self>) {
        let enabled = !self.developer_source_view();
        if let Some(path) = &self.settings_path
            && let Err(err) = super::app_settings_preferences::write_preference(path, |settings| {
                settings.developer_source_view = enabled;
            })
        {
            eprintln!("could not save the developer source view setting: {err}");
            return;
        }
        self.set_developer_source_view(enabled, cx);
        cx.emit(WorkbenchEvent::DeveloperSourceChanged(enabled));
    }

    pub(super) fn set_developer_source_view(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.settings.developer_source_view = enabled;
        self.refresh_tables(None, None, cx);
        cx.notify();
    }

    /// Opens (or shows) the shortcut list tab.
    fn show_shortcuts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let entity = match &self.shortcuts {
            Some(e) => e.clone(),
            None => {
                let os = if cfg!(target_os = "macos") {
                    gpui::OperatingSystem::Mac
                } else if cfg!(target_os = "windows") {
                    gpui::OperatingSystem::Windows
                } else {
                    gpui::OperatingSystem::Linux
                };
                let mut groups: Vec<ShortcutGroup> = Vec::new();
                for c in commands() {
                    let keys = super::commands::launch_keymap(cx)
                        .keys_for(c.id)
                        .and_then(|k| gpui::Keystroke::parse_with_os(k, os).ok());
                    let label = self.catalog.tr(&c.label_id()).into();
                    let row = (icon(c.icon).unwrap_or(IconName::File), label, keys);
                    let name = SharedString::from(self.catalog.tr(c.group.name_id()));
                    match groups.iter_mut().find(|(n, _)| *n == name) {
                        Some((_, rows)) => rows.push(row),
                        None => groups.push((name, vec![row])),
                    }
                }
                let title = self.catalog.tr("cmd-show-shortcuts").into();
                let e = cx.new(|cx| ShortcutsTab {
                    focus_handle: cx.focus_handle(),
                    title,
                    groups,
                });
                self.shortcuts = Some(e.clone());
                e
            }
        };
        self.show_tab(panel_handle(entity), window, cx);
    }

    fn report_context(&self) -> ReportContext {
        ReportContext {
            project: self.project_name().to_owned(),
            user: self.actor.clone(),
            now_ms: now_ms(),
            seq: self.workspace.confirmed_seq(),
            unsaved: self.has_unsaved_changes(),
            // A server project is covered by the server's license.
            community: self.hosted.is_none() && self.license.as_ref().is_none_or(|l| l.community),
        }
    }

    /// What the report of `opts` would print, for the Reports tab.
    #[must_use]
    pub fn report_preview(&self, opts: &ReportOptions) -> ReportPreview {
        if let Some(problem) = self.report_scope_error(&opts.profile) {
            return ReportPreview {
                title: problem,
                watermark: String::new(),
                sections: Vec::new(),
            };
        }
        let mut effective = opts.clone();
        effective.profile.review.clear();
        if effective.profile.review_notes {
            match self.review_report_state() {
                ReviewReportState::Ready(threads) => {
                    effective.profile.review = threads.to_vec();
                }
                ReviewReportState::Loading => {
                    return ReportPreview {
                        title: self.catalog.tr("review-loading"),
                        watermark: String::new(),
                        sections: Vec::new(),
                    };
                }
                ReviewReportState::Unavailable(err) => {
                    return ReportPreview {
                        title: format!("{}: {err}", self.catalog.tr("review-read-error")),
                        watermark: String::new(),
                        sections: Vec::new(),
                    };
                }
            }
        }
        let ctx = self.report_context();
        aegis_client::report::preview::report_preview(&self.workspace, &ctx, &effective)
    }

    fn local_report_options(&self, opts: &ReportOptions) -> Result<ReportOptions, String> {
        let mut effective = opts.clone();
        effective.profile.review.clear();
        if effective.profile.review_notes {
            let Some(folder) = &self.folder else {
                return Err(self.catalog.tr("workbench-report-save"));
            };
            let reviews = folder
                .load_reviews()
                .map_err(|e| e.text_in(&self.catalog))?;
            effective.profile.review = reviews.threads();
        }
        Ok(effective)
    }

    /// System names in the open project, in explorer order.
    #[must_use]
    pub fn system_names(&self) -> Vec<String> {
        system_rows(self.workspace())
            .into_iter()
            .map(|r| r.name)
            .collect()
    }

    pub(super) fn report_source_error(&self) -> Option<String> {
        if self.hosted.is_some() {
            self.has_unsaved_changes()
                .then(|| self.catalog.tr("workbench-report-pending"))
        } else {
            (self.folder().is_none() || self.has_unsaved_changes())
                .then(|| self.catalog.tr("workbench-report-save"))
        }
    }

    pub(super) fn report_scope_error(&self, profile: &ReportProfile) -> Option<String> {
        let missing = missing_system_names(self.workspace().project(), &profile.filters.systems);
        if missing.is_empty() {
            return None;
        }
        let names: String = format!("{missing:?}").chars().take(240).collect();
        Some(
            self.catalog
                .tr_with("workbench-report-invalid-scope", &[("names", &names)]),
        )
    }

    pub(super) fn report_export_error(&self, profile: &ReportProfile) -> Option<String> {
        self.report_source_error()
            .or_else(|| self.report_scope_error(profile))
    }

    fn report_stamp(&self) -> Option<ReportStamp> {
        let g = self.workspace_generation;
        match &self.hosted {
            Some(link) => Some(ReportStamp::Hosted(
                g,
                link.project_id.clone(),
                link.confirmed_seq,
            )),
            None => Some(ReportStamp::Local(
                g,
                self.folder()?.to_path_buf(),
                self.workspace.confirmed_seq(),
            )),
        }
    }

    /// Exports `kind` using `opts` to `path`, returning the written byte count.
    ///
    /// # Errors
    ///
    /// Returns the report-builder or filesystem error string if export fails.
    pub fn export_report_to_path(
        &self,
        kind: ExportKind,
        opts: &ReportOptions,
        path: &Path,
    ) -> Result<usize, String> {
        if self.hosted.is_some() {
            // Writing it here would leave the server's event log without it.
            return Err(self.catalog.tr("export-through-server"));
        }
        if let Some(problem) = self.report_export_error(&opts.profile) {
            return Err(problem);
        }
        let effective = self.local_report_options(opts)?;
        write_local_evidence(
            &self.workspace,
            kind,
            &self.report_context(),
            &effective,
            path,
        )
        .map_err(|e| e.text_in(&self.catalog))
    }

    pub(super) fn export_trace_svg(
        &mut self,
        svg: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.hosted.is_some() {
            self.set_note(Some(self.catalog.tr("workbench-trace-export-hosted")), cx);
            return;
        }
        let Some(source) = self.trace_tab().map(Entity::entity_id) else {
            return;
        };
        let generation = self.workspace_generation;
        let dir = self
            .folder()
            .map(Path::to_path_buf)
            .unwrap_or_else(default_export_dir);
        let rx = cx.prompt_for_new_path(&dir, Some("traceability.svg"));
        let executor = cx.background_executor().clone();
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(path))) = rx.await else {
                return;
            };
            let Ok(Some(task)) = this.update_in(cx, |w, _, _| {
                if w.workspace_generation != generation
                    || w.hosted.is_some()
                    || w.trace_tab().map(Entity::entity_id) != Some(source)
                {
                    return None;
                }
                Some(executor.spawn(async move { write_private_file(&path, svg.as_bytes()) }))
            }) else {
                return;
            };
            let result = task.await;
            let _ = this.update_in(cx, |w, _, cx| {
                if w.workspace_generation == generation {
                    let note = match result {
                        Ok(()) => w.catalog.tr("workbench-trace-export-saved"),
                        Err(error) => w.catalog.tr_with(
                            "workbench-trace-export-error",
                            &[("error", &error.text_in(&w.catalog))],
                        ),
                    };
                    w.set_note(Some(note), cx);
                }
            });
        })
        .detach();
    }

    /// Prompts for a save path and writes the selected report export format.
    pub fn export_report(
        &mut self,
        kind: ExportKind,
        opts: ReportOptions,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(problem) = self.report_export_error(&opts.profile) {
            self.set_note(Some(problem), cx);
            return;
        }
        let Some(stamp) = self.report_stamp() else {
            return;
        };
        let stem: String = self
            .name
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                    c
                } else {
                    '-'
                }
            })
            .collect();
        let stem = stem.trim_matches('-');
        let stem = if stem.is_empty() { "aegis-tara" } else { stem };
        let plan = if kind == ExportKind::TestPlan {
            "-test-plan"
        } else {
            ""
        };
        let filename = format!("{stem}{plan}.{}", kind.extension());
        let dir = self
            .folder()
            .map(Path::to_path_buf)
            .unwrap_or_else(default_export_dir);
        let rx = cx.prompt_for_new_path(&dir, Some(&filename));
        let executor = cx.background_executor().clone();
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(path))) = rx.await else {
                return;
            };
            let Ok(Some(task)) = this.update_in(cx, |w, _, cx| {
                if w.report_stamp().as_ref() != Some(&stamp) {
                    w.set_note(Some(w.catalog.tr("workbench-report-source-changed")), cx);
                    return None;
                }
                if let Some(problem) = w.report_export_error(&opts.profile) {
                    w.set_note(Some(problem), cx);
                    return None;
                }
                if w.hosted.is_some() {
                    w.export_hosted(kind, opts, path, cx);
                    return None;
                }
                let opts = match w.local_report_options(&opts) {
                    Ok(effective) => effective,
                    Err(error) => {
                        w.set_note(Some(error), cx);
                        return None;
                    }
                };
                let project = w.workspace.project().clone();
                let context = w.report_context();
                let label = path.file_name().unwrap_or(path.as_os_str());
                let done = w
                    .catalog
                    .tr_with("report-done", &[("file", &label.to_string_lossy())]);
                Some(executor.spawn(async move {
                    let workspace = Workspace::new(project, context.seq);
                    write_local_evidence(&workspace, kind, &context, &opts, &path).map(|_| done)
                }))
            }) else {
                return;
            };
            let result = task.await;
            let _ = this.update_in(cx, |w, window, cx| {
                if w.workspace_generation == stamp.generation() {
                    let success = result.is_ok();
                    let note = result.unwrap_or_else(|e| e.text_in(&w.catalog));
                    w.set_note(Some(note.clone()), cx);
                    if success {
                        widgets::toast(window, Notification::success(note), cx);
                    }
                }
            });
        })
        .detach();
    }

    /// The attacker profile and conditions for the analysis tabs.
    #[must_use]
    pub fn settings_views(&self) -> SettingsViews {
        SettingsViews::build(self.workspace(), &self.catalog)
    }

    /// The requested analysis tab, when open.
    #[must_use]
    pub fn analysis_tab(&self, page: AnalysisPage) -> Option<&Entity<SettingsTab>> {
        let folder = match page {
            AnalysisPage::Configurations => Folder::Configurations,
            AnalysisPage::AttackerProfile => Folder::AttackerProfile,
        };
        match &self
            .tabs
            .get(&ExplorerKey::Folder(Owner::Project, folder))?
            .body
        {
            Body::Analysis(e) => Some(e),
            _ => None,
        }
    }

    /// The project settings tab, when open.
    #[must_use]
    pub fn project_settings_tab(&self) -> Option<&Entity<ProjectSettingsTab>> {
        match &self.tabs.get(&PROJECT_SETTINGS)?.body {
            Body::ProjectSettings(e) => Some(e),
            _ => None,
        }
    }

    /// Makes a system from system template `item` of the base library and
    /// selects it. The name is the template's, with ` (2)`, ` (3)`, … when a
    /// live system already has it. `None` when the project is read-only or
    /// the edit fails.
    pub fn derive_system(&mut self, item: usize, cx: &mut Context<Self>) -> Option<ElementId> {
        if self.refuse_read_only(cx) {
            return None;
        }
        let base = self.library.items().get(item)?.name.clone();
        let name = aegis_client::systems::free_system_name(self.workspace.project(), &base);
        let id = ElementId::new_v7();
        let edit = aegis_client::commands::Edit::DeriveSystem {
            pack: Arc::clone(&self.library),
            item,
            id,
            name,
            language: self.catalog.language(),
        };
        if !self.apply_edit(&edit, cx) {
            return None;
        }
        self.select(ExplorerKey::System(id), cx);
        Some(id)
    }

    /// The system explicitly selected in the explorer and its current name.
    pub(super) fn base_target(&self) -> Option<(ElementId, &str)> {
        let Some(ExplorerKey::System(id)) = self.state.selected else {
            return None;
        };
        let element = self.workspace().project().element(id)?;
        Some((id, element.name()))
    }

    /// Adds template copies to the selected, unpinned system.
    pub fn derive_into_system(
        &mut self,
        item: usize,
        system: ElementId,
        cx: &mut Context<Self>,
    ) -> bool {
        self.base_target().is_some_and(|(id, _)| id == system)
            && self.apply_edit(
                &aegis_client::commands::Edit::DeriveIntoSystem {
                    pack: Arc::clone(&self.library),
                    item,
                    system,
                    language: self.catalog.language(),
                },
                cx,
            )
    }

    /// Ends inheritance on the selected system, keeping its contents.
    pub fn detach_base(&mut self, system: ElementId, cx: &mut Context<Self>) -> bool {
        self.base_target().is_some_and(|(id, _)| id == system)
            && self.apply_edit(&aegis_client::commands::Edit::DetachBase { system }, cx)
    }

    /// Restores a missing part on the selected system using the active pack.
    pub fn readd_base_part(
        &mut self,
        system: ElementId,
        link: ElementId,
        cx: &mut Context<Self>,
    ) -> bool {
        self.base_target().is_some_and(|(id, _)| id == system)
            && aegis_client::base::missing_system_parts(self.workspace().project(), system)
                .iter()
                .any(|part| part.id == link)
            && self.apply_edit(
                &aegis_client::commands::Edit::ReaddBasePart {
                    pack: Arc::clone(&self.library),
                    link,
                    language: self.catalog.language(),
                },
                cx,
            )
    }

    /// Loads a checked Base pack for this session, keeping the active pack on failure.
    pub fn load_base_library(&mut self, path: &Path, cx: &mut Context<Self>) -> bool {
        self.install_base_library(Self::decode_base_library(path), cx)
    }

    fn decode_base_library(path: &Path) -> Result<LibraryPack, LibraryError> {
        if !path
            .symlink_metadata()
            .map_err(|_| LibraryError::Io)?
            .is_file()
        {
            return Err(LibraryError::Io);
        }
        let mut file = File::open(path).map_err(|_| LibraryError::Io)?;
        if !file.metadata().map_err(|_| LibraryError::Io)?.is_file() {
            return Err(LibraryError::Io);
        }
        LibraryPack::from_reader(&mut file)
    }

    fn install_base_library(
        &mut self,
        decoded: Result<LibraryPack, LibraryError>,
        cx: &mut Context<Self>,
    ) -> bool {
        let error = match decoded {
            Ok(pack) => {
                let active = &self.library;
                if active.id() == pack.id()
                    && active.pack_version() == pack.pack_version()
                    && active.as_ref() != &pack
                {
                    "explorer-base-pack-conflict"
                } else {
                    self.set_library(Arc::new(pack), cx);
                    self.set_note(Some(self.catalog.tr("explorer-base-pack-loaded")), cx);
                    return true;
                }
            }
            Err(LibraryError::TooLarge) => "explorer-base-pack-too-large",
            Err(LibraryError::Io) => "explorer-base-pack-io",
            Err(_) => "explorer-base-pack-invalid",
        };
        self.set_note(Some(self.catalog.tr(error)), cx);
        false
    }

    pub(super) fn prompt_base_library(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let selection = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(self.catalog.tr("explorer-base-load").into()),
        });
        let executor = cx.background_executor().clone();
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = selection.await
                && let Some(path) = paths.into_iter().next()
            {
                let decoded = executor
                    .spawn(async move { Self::decode_base_library(&path) })
                    .await;
                let _ = this.update_in(cx, |w, _, cx| {
                    w.install_base_library(decoded, cx);
                });
            }
        })
        .detach();
    }

    /// The base library the explorer and palette offer system templates from.
    #[must_use]
    pub fn library(&self) -> &Arc<aegis_model::library::LibraryPack> {
        &self.library
    }

    /// Replaces the base library and refreshes the open tabs, so an Item
    /// definition tab shows the Base changed strip of a newer version.
    pub fn set_library(
        &mut self,
        pack: Arc<aegis_model::library::LibraryPack>,
        cx: &mut Context<Self>,
    ) {
        self.library = pack;
        self.changed_skipping(Ok(()), None, cx);
    }

    /// The Base changed strip of `system`'s Item definition tab; `None` when
    /// the library holds no other version of its template.
    #[must_use]
    pub fn review_strip(&self, system: ElementId) -> Option<super::item_tab::ReviewStrip> {
        use aegis_client::base::{BaseField, ReviewKind};
        let project = self.workspace().project();
        let review = aegis_client::base::base_review(project, &self.library, system).ok()??;
        let c = &self.catalog;
        let tr = |id: &str| SharedString::from(c.tr(id));
        let template = self.template_name(&review.template);
        let title = c.tr_with(
            "item-review-title",
            &[
                ("template", &template),
                ("from", &review.from),
                ("to", &review.to),
            ],
        );
        let none = c.tr("inspector-base-none");
        let rows = review.rows.iter().map(|r| {
            let field = r.field.map_or_else(String::new, |f| {
                c.tr(match f {
                    BaseField::Name => "base-field-name",
                    BaseField::Gate => "base-field-gate",
                    BaseField::AttackType => "base-field-attack-type",
                    BaseField::Properties => "base-field-properties",
                    BaseField::Kind => "base-field-kind",
                    BaseField::Category => "base-field-category",
                })
            });
            let value = r.new_base.as_deref().unwrap_or(&none);
            let local = r.local.as_deref().unwrap_or(&none);
            let what = match r.review {
                ReviewKind::Update => c.tr_with("item-review-update", &[("value", value)]),
                ReviewKind::Conflict => c.tr_with(
                    "item-review-conflict",
                    &[("local", local), ("value", value)],
                ),
                ReviewKind::Removed => c.tr("item-review-removed"),
                ReviewKind::Added => c.tr("item-review-added"),
                ReviewKind::Blocked => c.tr("item-review-blocked"),
            };
            let row = c.tr_with("item-review-row", &[("label", &r.label), ("field", &field)]);
            let pick = match r.review {
                ReviewKind::Conflict => Some((tr("item-review-take"), tr("item-review-keep"))),
                ReviewKind::Added => Some((tr("item-review-add"), tr("item-review-skip"))),
                _ => None,
            };
            super::item_tab::ReviewLine {
                text: format!("{row} {what}").into(),
                kind: r.review,
                pick,
            }
        });
        let rows: Vec<_> = rows.collect();
        let choices = rows.iter().map(|r| r.kind == ReviewKind::Added).collect();
        Some(super::item_tab::ReviewStrip {
            system,
            title: title.into(),
            rows,
            choices,
            apply: tr("item-review-apply"),
        })
    }

    /// The name of pinned template `pinned` (`"<pack id>/<item id>"`) when
    /// its item is in the library, else `pinned` itself.
    #[must_use]
    pub fn template_name(&self, pinned: &str) -> String {
        pinned
            .split_once('/')
            .and_then(|(_, iid)| self.library.item_by_id(iid))
            .map_or_else(|| pinned.to_owned(), |(_, it)| it.name.clone())
    }

    /// The integration properties strip of `system`'s Item definition tab;
    /// `None` for a system not made from a template.
    #[must_use]
    pub fn integration_strip(
        &self,
        system: ElementId,
    ) -> Option<super::item_tab::IntegrationStrip> {
        let project = self.workspace().project();
        let (pinned, version) = aegis_client::templates::template_of(project, system)?;
        let template = self.template_name(&pinned);
        let tr = |id: &str| SharedString::from(self.catalog.tr(id));
        Some(super::item_tab::IntegrationStrip {
            system,
            title: tr("item-integration-title"),
            source: self
                .catalog
                .tr_with(
                    "item-integration-from",
                    &[("template", &template), ("version", &version)],
                )
                .into(),
            yes: tr("item-integration-yes"),
            no: tr("item-integration-no"),
            rows: aegis_client::templates::integration_rows(project, &self.library, system),
        })
    }

    /// The Description and Scope texts of the Item definition tab of `owner`.
    #[must_use]
    pub fn item_texts(&self, owner: Owner) -> Vec<super::item_text_page::TextSectionView> {
        use aegis_client::item_text::{SectionKind, display_markdown, item_text_sections};
        let project = self.workspace().project();
        let removed = self.catalog.tr("md-removed");
        item_text_sections(project, owner)
            .into_iter()
            .map(|s| super::item_text_page::TextSectionView {
                target: s.target,
                title: self
                    .catalog
                    .tr(match s.kind {
                        SectionKind::Description => "item-section-description",
                        SectionKind::Scope => "item-section-scope",
                    })
                    .into(),
                project_wide: s.project_wide,
                display: display_markdown(project, &s.text, &removed),
                text: s.text,
            })
            .collect()
    }

    /// The functions of `owner` and the assumptions of the project, for the
    /// Text page.
    #[must_use]
    pub fn item_entries(&self, owner: Owner) -> (Vec<EntryView>, Vec<EntryView>) {
        use aegis_client::item_text::{
            ItemEntry, display_markdown, item_assumptions, item_functions,
        };
        let project = self.workspace().project();
        let removed = self.catalog.tr("md-removed");
        let view = |e: ItemEntry| EntryView {
            target: e.target,
            label: format!("{} {}", e.visual_id, e.name).into(),
            display: display_markdown(project, &e.text, &removed),
            name: e.name,
            text: e.text,
        };
        let functions = item_functions(project, owner);
        (
            functions.into_iter().map(&view).collect(),
            item_assumptions(project).into_iter().map(&view).collect(),
        )
    }

    pub(super) fn set_editor_preferences(
        &mut self,
        source_default: Option<bool>,
        autosave: Option<bool>,
        spell_check: Option<bool>,
        cx: &mut Context<Self>,
    ) {
        self.settings.editor_source_default = source_default;
        self.settings.editor_autosave = autosave;
        self.settings.editor_spell_check = spell_check;
        for tab in self.tabs.values() {
            if let Body::Item(item) = &tab.body {
                item.update(cx, |t, cx| {
                    t.set_editor_preferences(
                        source_default.unwrap_or_default(),
                        spell_check.unwrap_or_default(),
                        cx,
                    );
                });
            }
        }
    }

    /// Everything the Item definition tab of `owner` shows.
    pub(super) fn item_view(&self, owner: Owner) -> ItemView {
        let (functions, assumptions) = self.item_entries(owner);
        let (strip, review) = match owner {
            Owner::System(s) => (self.integration_strip(s), self.review_strip(s)),
            _ => (None, None),
        };
        let diagram = aegis_client::item_diagram::item_diagram(self.workspace().project(), owner);
        let base_marks = diagram
            .iter()
            .flat_map(|d| &d.boxes)
            .filter_map(|b| Some((b.id, *self.base_marks().get(&Selection::Component(b.id))?)))
            .collect();
        ItemView {
            project_name: SharedString::from(self.name.clone()),
            diagram,
            base_marks,
            strip,
            review,
            texts: self.item_texts(owner),
            functions,
            assumptions,
            read_only: self.read_only().is_some(),
            source_default: self.settings.editor_source_default.unwrap_or_default(),
            spell_check: self.settings.editor_spell_check.unwrap_or_default(),
        }
    }

    pub(super) fn base_marks(&self) -> &HashMap<Selection, aegis_client::base::BaseMark> {
        self.index.base_marks()
    }

    /// The item definition schematic tab opened for `key`, if any.
    #[must_use]
    pub fn item_tab(&self, key: ExplorerKey) -> Option<&Entity<super::item_tab::ItemTab>> {
        match self.tabs.get(&key).map(|t| &t.body) {
            Some(Body::Item(e)) => Some(e),
            _ => None,
        }
    }

    /// The Reports tab, when it is open.
    #[must_use]
    pub fn reports_tab(&self) -> Option<&Entity<ReportsTab>> {
        self.reports.as_ref()
    }

    /// The Reviews tab, when it is open.
    #[must_use]
    pub fn reviews_tab(&self) -> Option<&Entity<ReviewsTab>> {
        self.reviews.as_ref()
    }

    /// Opens (or shows) the Reviews queue tab and refreshes review notes.
    fn show_reviews(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.refresh_reviews(cx);
        let entity = match &self.reviews {
            Some(e) => e.clone(),
            None => {
                let title = self.catalog.tr("cmd-show-reviews").into();
                let catalog = Rc::clone(&self.catalog);
                let wb = cx.weak_entity();
                let e = cx.new(|cx| ReviewsTab::new(title, catalog, wb, self, cx));
                self.reviews = Some(e.clone());
                e
            }
        };
        self.show_tab(panel_handle(entity), window, cx);
    }

    /// The workstation default for a fresh report in the current project;
    /// without one, a report in the language of the window.
    #[must_use]
    pub fn default_report_profile(&self) -> ReportProfile {
        let settings = &self.settings;
        let mut profile = settings.report_profile();
        let chosen = |p: &ReportProfile| p.name == settings.report_profile_name;
        if self.catalog.language() == Language::Ja && !settings.report_profiles.iter().any(chosen) {
            profile.language = ReportLanguage::Japanese;
        }
        profile.filters.systems.clear();
        profile
    }

    /// Opens (or shows) the Reports tab.
    fn show_reports(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let entity = match &self.reports {
            Some(e) => e.clone(),
            None => {
                let profile = self.default_report_profile();
                let preview = self.report_preview(&ReportOptions {
                    profile: profile.clone(),
                    ..ReportOptions::default()
                });
                let title = self.catalog.tr("cmd-show-reports").into();
                let project_name = SharedString::from(self.name.clone());
                let catalog = Rc::clone(&self.catalog);
                let systems = self.system_names();
                let wb = cx.weak_entity();
                let status = self.report_source_error();
                let initial = (profile, preview);
                let e = cx.new(|cx| {
                    ReportsTab::new(
                        title,
                        project_name,
                        catalog,
                        initial,
                        systems,
                        status,
                        wb,
                        cx,
                    )
                });
                self.reports = Some(e.clone());
                e
            }
        };
        self.show_tab(panel_handle(entity), window, cx);
    }

    /// The traceability matrix and graph of a system view, and the counts of
    /// the whole project.
    pub(super) fn trace_view(&self, view: &SystemView) -> TraceView {
        let project = self.workspace().project();
        let view = view.normalized(project);
        let names = project
            .methodology()
            .element_names_for_lang(self.catalog.language().code());
        let build = |shows: &dyn Fn(Selection) -> bool| {
            aegis_client::report::screen_graph(self.workspace(), shows, names, &self.catalog)
        };
        let all = build(&|_| true);
        let mut totals = vec![0; all.titles.len()];
        for (column, _, _) in &all.boxes {
            totals[*column] += 1;
        }
        let scope = Scope::new(project, &view);
        let shows = |s| scope.shows(|u| selection_systems(project, u, s));
        TraceView {
            matrix: aegis_client::traceability::traceability(self.workspace(), &shows),
            graph: if view.is_all() { all } else { build(&shows) },
            view,
            choices: system_choices(project),
            totals,
        }
    }

    /// The traceability tab, when it is open.
    #[must_use]
    pub fn trace_tab(&self) -> Option<&Entity<TraceTab>> {
        self.trace.as_ref()
    }

    pub(super) fn refresh_trace_comparison(&self, cx: &mut Context<Self>) {
        let Some(trace) = &self.trace else {
            return;
        };
        if let Some(versions) = &self.versions {
            versions.update(cx, |versions, cx| {
                trace.update(cx, |t, cx| t.set_comparison(versions.comparison(), cx));
            });
        } else {
            trace.update(cx, |t, cx| t.set_comparison(None, cx));
        }
    }

    /// Opens (or shows) the traceability matrix.
    fn show_traceability(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let entity = match &self.trace {
            Some(e) => e.clone(),
            None => {
                let view = self.trace_view(&SystemView::all());
                let title = self.catalog.tr("cmd-show-traceability").into();
                let project_name = SharedString::from(self.name.clone());
                let catalog = Rc::clone(&self.catalog);
                let wb = cx.weak_entity();
                let e = cx.new(|cx| TraceTab::new(title, project_name, view, catalog, wb, cx));
                self.trace = Some(e.clone());
                self.refresh_trace_comparison(cx);
                e
            }
        };
        self.show_tab(panel_handle(entity), window, cx);
    }

    /// The what-if screen for `picks`, without those that no longer change
    /// anything.
    #[must_use]
    pub fn what_if_view(&self, picks: &[aegis_client::what_if::Pick]) -> WhatIfView {
        use aegis_client::what_if::{choices, preview};
        let choices = choices(self.workspace());
        let picks: Vec<_> = picks
            .iter()
            .copied()
            .filter(|p| choices.iter().any(|c| c.offers(*p)))
            .collect();
        let edits: Vec<_> = picks.iter().map(|p| p.edit()).collect();
        // A preview copies and re-evaluates the project, so not without a pick:
        // this runs after every edit while the tab is open.
        let changes = if edits.is_empty() {
            Ok(Vec::new())
        } else {
            preview(self.workspace(), &edits, &self.actor, now_ms())
                .map(|w| w.changes)
                .map_err(|e| e.text_in(&self.catalog))
        };
        WhatIfView {
            choices,
            picks,
            changes,
            read_only: self.read_only.is_some(),
        }
    }

    /// The what-if tab, when it is open.
    #[must_use]
    pub fn what_if_tab(&self) -> Option<&Entity<WhatIfTab>> {
        self.what_if.as_ref()
    }

    /// Opens (or shows) the what-if tab.
    fn show_what_if(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let entity = match &self.what_if {
            Some(e) => e.clone(),
            None => {
                let view = self.what_if_view(&[]);
                let title = self.catalog.tr("cmd-show-what-if").into();
                let project_name = SharedString::from(self.name.clone());
                let catalog = Rc::clone(&self.catalog);
                let wb = cx.weak_entity();
                let e = cx.new(|cx| WhatIfTab::new(title, project_name, view, catalog, wb, cx));
                self.what_if = Some(e.clone());
                e
            }
        };
        self.show_tab(panel_handle(entity), window, cx);
    }

    fn summary_reviews(&self) -> aegis_client::report::preview::SummaryReviews<'_> {
        use aegis_client::report::preview::SummaryReviews;

        if self.hosted.is_none() && self.folder.is_none() {
            return SummaryReviews::None;
        }
        match self.review_report_state() {
            ReviewReportState::Ready(threads) => SummaryReviews::Ready(threads),
            ReviewReportState::Loading => SummaryReviews::Loading,
            ReviewReportState::Unavailable(err) => SummaryReviews::Unavailable(err),
        }
    }

    /// The management summary in the application's language.
    fn summary_blocks(&self) -> Vec<aegis_client::report::doc::Block> {
        let language = match self.catalog.language() {
            aegis_client::i18n::Language::Ja => aegis_client::report::ReportLanguage::Japanese,
            _ => aegis_client::report::ReportLanguage::English,
        };
        aegis_client::report::preview::management_summary(
            &self.workspace,
            &self.report_context(),
            language,
            self.summary_reviews(),
        )
    }

    pub(super) fn refresh_summary(&self, cx: &mut Context<Self>) {
        if let Some(tab) = &self.summary {
            let blocks = self.summary_blocks();
            let name = SharedString::from(self.name.clone());
            tab.update(cx, |t, cx| t.set_blocks(name, blocks, cx));
        }
    }

    /// The summary tab, when it is open.
    #[must_use]
    pub fn summary_tab(&self) -> Option<&Entity<SummaryTab>> {
        self.summary.as_ref()
    }

    /// Opens (or shows) the management summary.
    fn show_summary(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let entity = match &self.summary {
            Some(e) => e.clone(),
            None => {
                let blocks = self.summary_blocks();
                let title = self.catalog.tr("cmd-show-summary").into();
                let project_name = SharedString::from(self.name.clone());
                let e = cx.new(|cx| SummaryTab::new(title, project_name, blocks, cx));
                self.summary = Some(e.clone());
                e
            }
        };
        self.show_tab(panel_handle(entity), window, cx);
    }

    pub(super) fn refresh_glossary_documents(
        &self,
        skip: Option<gpui::EntityId>,
        cx: &mut Context<Self>,
    ) {
        if let Some(tab) = &self.glossary_documents
            && skip != Some(tab.entity_id())
        {
            let (name, ro) = (
                SharedString::from(self.name.clone()),
                self.read_only.is_some(),
            );
            tab.update(cx, |t, cx| t.refresh(name, self.workspace(), ro, cx));
        }
    }

    pub(super) fn refresh_glossary_documents_permission(
        &self,
        skip: Option<gpui::EntityId>,
        cx: &mut Context<Self>,
    ) {
        if let Some(tab) = &self.glossary_documents
            && skip != Some(tab.entity_id())
        {
            let ro = self.read_only.is_some();
            tab.update(cx, |t, cx| t.set_read_only(ro, cx));
        }
    }

    /// The tab of the project's own lists, when it is open.
    #[must_use]
    pub fn glossary_documents_tab(&self) -> Option<&Entity<GlossaryDocumentsTab>> {
        self.glossary_documents.as_ref()
    }

    /// Opens (or shows) the tab of the project's own lists. A tab that is
    /// open keeps its list when that belongs to the same command.
    pub fn show_project_list(
        &mut self,
        list: ProjectListKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let entity = match &self.glossary_documents {
            Some(e) => {
                e.update(cx, |t, cx| t.show_group(list, cx));
                e.clone()
            }
            None => {
                let (name, ro, cat, me) = (
                    SharedString::from(self.name.clone()),
                    self.read_only.is_some(),
                    Rc::clone(&self.catalog),
                    cx.weak_entity(),
                );
                let e = cx.new(|cx| {
                    GlossaryDocumentsTab::new(name, self.workspace(), list, ro, cat, me, cx)
                });
                self.glossary_documents = Some(e.clone());
                e
            }
        };
        self.show_tab(panel_handle(entity), window, cx);
    }

    /// Whether the palette is open.
    pub fn palette_open(&self) -> bool {
        self.palette.is_some()
    }

    /// The shortcut label displayed by a command row in the open palette.
    #[must_use]
    pub fn palette_command_hint(&self, id: &str) -> Option<&str> {
        self.palette
            .as_ref()?
            .entries
            .iter()
            .find_map(|entry| match entry.target {
                PaletteTarget::Command(command) if id == command => Some(entry.keys.as_str()),
                _ => None,
            })
    }

    /// Opens the palette over the window, or closes it when it is open.
    fn toggle_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.palette.is_some() {
            self.close_palette(window, cx);
            return;
        }
        let mac = cfg!(target_os = "macos");
        let mut entries = entries(Some(self.workspace()), &self.catalog, mac);
        for entry in &mut entries {
            if let PaletteTarget::Command(id) = entry.target {
                entry.keys = super::commands::launch_keymap(cx)
                    .keys_for(id)
                    .map(|keys| shortcut_label(keys, mac))
                    .unwrap_or_default();
            }
        }
        if self.read_only.is_none() {
            entries.extend(template_entries(&self.library, &self.catalog));
        }
        let back = window.focused(cx);
        let state = cx.new(|cx| CommandState::new(window, cx));
        state.update(cx, |s, cx| s.focus(window, cx));
        self.palette = Some(Palette {
            state,
            entries,
            query: String::new(),
            back,
        });
        cx.notify();
    }

    fn close_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = self.palette.take() else {
            return;
        };
        let back = p
            .back
            .unwrap_or_else(|| gpui::Focusable::focus_handle(&self.explorer, cx));
        window.focus(&back, cx);
        cx.notify();
    }

    /// Picks result `row` of the palette.
    fn pick(&mut self, row: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.pick_in(row, false, window, cx);
    }

    /// Picks result `row` of the palette; with `beside`, an element opens in
    /// a new tab group to the right of the current one.
    pub fn pick_in(
        &mut self,
        row: usize,
        beside: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(target) = self.palette.as_ref().and_then(|p| {
            let hits = search(&p.entries, &p.query, PALETTE_LIMIT);
            hits.get(row).map(|e| e.target.clone())
        }) else {
            return;
        };
        self.close_palette(window, cx);
        match target {
            PaletteTarget::Element(sel) => {
                self.reveal(sel, cx);
                if let Some(key @ ExplorerKey::Element(_, _, s)) = self.state.selected
                    && s == sel
                {
                    if beside {
                        self.open_beside(key, window, cx);
                    } else {
                        self.open(key, window, cx);
                    }
                    self.focus_page(window, cx);
                }
            }
            PaletteTarget::Command(id) => {
                if let Some(action) = dispatch_id(id) {
                    window.dispatch_action(action, cx);
                }
            }
            PaletteTarget::Template(item) => {
                self.derive_system(item, cx);
            }
        }
    }

    /// The palette over the window: the input and the best results.
    fn palette_layer(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let p = self.palette.as_ref()?;
        let commands_only = p.query.trim_start().starts_with('>');
        let items = search(&p.entries, &p.query, PALETTE_LIMIT)
            .into_iter()
            .map(|e| {
                let section = SharedString::from(self.catalog.tr(e.section().label_id()));
                let cells = [&e.visual_id, &e.title, &e.detail, &e.keys]
                    .map(|t| SharedString::from(t.clone()));
                CommandItem::new()
                    .label(cells[1].clone())
                    .child(move |_, cx| {
                        let theme = cx.theme();
                        let muted = theme.muted_foreground;
                        div()
                            .flex()
                            .items_center()
                            .w_full()
                            .gap_2()
                            .child(
                                div()
                                    .w(px(52.))
                                    .text_xs()
                                    .text_color(muted)
                                    .child(said(cells[0].clone())),
                            )
                            .child(div().flex_1().truncate().child(said(cells[1].clone())))
                            .child(
                                div()
                                    .px_1p5()
                                    .py_0p5()
                                    .rounded_sm()
                                    .bg(theme.title_bar)
                                    .text_xs()
                                    .text_color(muted)
                                    .child(said(section.clone())),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(muted)
                                    .child(said(cells[2].clone())),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(muted)
                                    .child(said(cells[3].clone())),
                            )
                    })
            });
        let (on_query, on_pick, on_cancel) = (cx.weak_entity(), cx.weak_entity(), cx.weak_entity());
        let tip = self.catalog.tr(if commands_only {
            "palette-commands-only"
        } else {
            "cmd-palette-tip"
        });
        let command = Command::new(&p.state)
            .filterable(false)
            .placeholder(tip)
            .items(items)
            .on_query(move |q, _, cx| {
                let _ = on_query.update(cx, |w, cx| {
                    if let Some(p) = &mut w.palette {
                        p.query = q.to_owned();
                    }
                    cx.notify();
                });
            })
            .on_confirm(move |ix, window, cx| {
                let _ = on_pick.update(cx, |w, cx| w.pick(ix.row, window, cx));
            })
            .on_cancel(move |window, cx| {
                let _ = on_cancel.update(cx, |w, cx| w.close_palette(window, cx));
            });
        let theme = cx.theme();
        let footer = div()
            .flex()
            .items_center()
            .gap_3()
            .px_3()
            .py_1p5()
            .border_t_1()
            .border_color(theme.border)
            .bg(theme.title_bar)
            .text_xs()
            .text_color(theme.muted_foreground)
            .children(
                [
                    "palette-hint-move",
                    "palette-hint-open",
                    "palette-hint-beside",
                    "palette-hint-commands",
                    "palette-hint-close",
                ]
                .map(|key| {
                    let keys = if cfg!(target_os = "macos") {
                        "\u{2318}Enter"
                    } else {
                        "Ctrl+Enter"
                    };
                    self.catalog.tr_with(key, &[("keys", keys)])
                }),
            );
        let panel = div()
            .w(px(660.))
            .bg(theme.background)
            .border_1()
            .border_color(theme.border)
            .rounded_md()
            .shadow_lg()
            .overflow_hidden()
            .child(command.bordered(false))
            .child(footer);
        let state = p.state.clone();
        Some(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_start()
                .justify_center()
                .pt(px(80.))
                .capture_key_down(
                    cx.listener(move |this, ev: &gpui::KeyDownEvent, window, cx| {
                        if ev.keystroke.key == "enter" && ev.keystroke.modifiers.secondary(cx) {
                            if let Some(row) = state.read(cx).selected_index().map(|i| i.row) {
                                this.pick_in(row, true, window, cx);
                            }
                            cx.stop_propagation();
                        }
                    }),
                )
                .child(panel)
                .into_any_element(),
        )
    }

    /// The toolbar buttons of [`TOOLBAR`], each with the tooltip
    /// `"<tooltip> (<shortcut>)"` (no brackets without keys).
    fn toolbar(&self, cx: &mut Context<Self>) -> Vec<Button> {
        let mac = cfg!(target_os = "macos");
        TOOLBAR
            .iter()
            .filter_map(|&id| {
                let spec = command(id)?;
                let mut tip = self.catalog.tr(&spec.tooltip_id());
                if let Some(keys) = super::commands::launch_keymap(cx).keys_for(id) {
                    tip = format!("{tip} ({})", shortcut_label(keys, mac));
                }
                let (can_undo, can_redo) = match &self.hosted {
                    Some(link) => (link.status.can_undo, link.status.can_redo),
                    None => (self.workspace.can_undo(), self.workspace.can_redo()),
                };
                let off = match id {
                    "undo" => !can_undo,
                    "redo" => !can_redo,
                    "go-back" => !self.places.can_step(-1),
                    "go-forward" => !self.places.can_step(1),
                    _ => false,
                };
                let button = Button::new(id)
                    .ghost()
                    .small()
                    .icon(icon(spec.icon)?)
                    .accessibility_label(self.catalog.tr(&spec.label_id()))
                    .tooltip(tip)
                    .disabled(off)
                    .on_click(cx.listener(move |w, _, window, cx| w.run(id, window, cx)));
                Some(button)
            })
            .collect()
    }

    /// The counts of the status bar, made once per change of the project.
    pub(super) fn counted(&self) -> StatusSnapshot {
        let ws = self.workspace();
        let key = (ws.revision(), self.catalog.language());
        let mut kept = self.counted.borrow_mut();
        match &*kept {
            Some((of, counts)) if *of == key => counts.clone(),
            _ => {
                let counts = StatusSnapshot::counted(ws, &self.catalog);
                *kept = Some((key, counts.clone()));
                counts
            }
        }
    }

    /// Builds the live status-bar snapshot for rendering and headless tests.
    #[must_use]
    pub fn status_snapshot(&self, cx: &App) -> StatusSnapshot {
        let folder_label = self.folder.as_ref().map(|f| f.root().display().to_string());
        let picked_hint = self.picked.as_ref().map(|(_, name)| {
            let mac = cfg!(target_os = "macos");
            let keys = super::commands::launch_keymap(cx)
                .keys_for("drop-here")
                .map(|k| shortcut_label(k, mac))
                .unwrap_or_default();
            let args = [("name", name.as_str()), ("keys", keys.as_str())];
            self.catalog.tr_with("workbench-picked", &args)
        });
        let table = self.active_table_tab(cx).map(|t| t.read(cx).telemetry());
        let tree_zoom = self.active_tree_tab(cx).map(|t| t.read(cx).zoom_percent());
        let mut snapshot = self.counted().with_window(
            &self.catalog,
            folder_label,
            self.has_unsaved_changes(),
            self.read_only.clone(),
            picked_hint,
            table,
            tree_zoom,
            &self.prev_risks,
        );
        if let Some(link) = &self.hosted {
            snapshot.location = link.status.status_text(&link.server, &self.catalog);
        }
        snapshot
    }

    /// The attack-tree canvas tab currently shown in the center dock, if any.
    pub fn active_tree_tab(&self, cx: &App) -> Option<Entity<TreeTab>> {
        let (panels, at) = self.center_tabs(cx)?;
        let id = *panels.get(at)?;
        self.tabs
            .values()
            .find(|t| t.handle.panel_id(cx) == id)
            .and_then(|t| match &t.body {
                Body::Tree(e) => Some(e.clone()),
                _ => None,
            })
    }

    pub(super) fn sync_company_drawers(&self, cx: &mut Context<Self>) -> bool {
        let Some(link) = &self.hosted else {
            return false;
        };
        let vm = link.session.view();
        let Some(project) = vm
            .project
            .as_ref()
            .filter(|p| p.entry.id == link.project_id)
        else {
            return false;
        };
        let active = self.active_tree_tab(cx).map(|tab| tab.entity_id());
        let mut changed = false;
        for tab in self.tabs.values() {
            if let Body::Tree(tree) = &tab.body {
                changed |= tree.update(cx, |tree, cx| {
                    tree.sync_company(
                        project,
                        vm.revision,
                        vm.handled,
                        active == Some(cx.entity_id()),
                        cx,
                    )
                });
            }
        }
        changed
    }

    pub(super) fn refresh_trees(&self, skip: Option<gpui::EntityId>, cx: &mut Context<Self>) {
        let read_only = self.read_only.is_some();
        let updates: Vec<_> = self
            .tabs
            .iter()
            .filter_map(|(&k, t)| match &t.body {
                Body::Tree(e) if skip != Some(e.entity_id()) => {
                    let title = self
                        .content(k)
                        .map(|(t, _)| t)
                        .unwrap_or_else(|| SharedString::from(self.catalog.tr("tree-caption")));
                    let crumb = self.table_breadcrumb(k, &title);
                    Some((e.clone(), crumb))
                }
                _ => None,
            })
            .collect();
        for (e, (segments, slot)) in updates {
            e.update(cx, |t, cx| {
                t.refresh(
                    segments,
                    slot,
                    self.workspace(),
                    self.base_marks(),
                    read_only,
                    cx,
                );
            });
        }
    }
}

/// Takes the panel `e` out of the dock area.
pub(super) fn remove<P: BasePanel>(
    area: &Entity<DockArea>,
    e: &Entity<P>,
    window: &mut Window,
    cx: &mut App,
) {
    area.update(cx, |a, cx| a.remove_panel(e.clone(), window, cx));
}

/// The tab key of an explorer key: Root, Overview and Systems share the
/// Overview tab. Problems folders and misuse cases each share a project tab.
fn shared(key: ExplorerKey) -> ExplorerKey {
    match key {
        ExplorerKey::Root
        | ExplorerKey::Folder(_, Folder::Overview)
        | ExplorerKey::Folder(_, Folder::Systems) => OVERVIEW,
        ExplorerKey::Folder(_, Folder::Problems) => PROBLEMS,
        ExplorerKey::Folder(_, Folder::MisuseCases)
        | ExplorerKey::Element(_, _, Selection::MisuseCase(_)) => MISUSE_CASES,
        k => k,
    }
}

fn tree_column_visible(column: &ExpandedColumnSpec, stored: Option<&[String]>) -> bool {
    column.kind == ColumnKind::Id
        || stored.map_or(column.visible, |keys| keys.contains(&column.key))
}

impl Render for Workbench {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        super::widgets::begin_texts(window, cx);
        let snap = self.status_snapshot(cx);
        let tools = self.toolbar(cx);
        let layer = self.palette_layer(cx);
        let root = on_every_command(div().key_context("Workbench"), cx);
        let root = super::widgets::heard_panels(root);
        let (bg, fg, dark_mode) = {
            let theme = cx.theme();
            (theme.background, theme.foreground, theme.is_dark())
        };
        let tokens = if dark_mode {
            self.dark.clone()
        } else {
            self.light.clone()
        };
        let top = render_top_bar(
            &self.name,
            &snap,
            tools,
            &self.catalog,
            &tokens,
            dark_mode,
            cx,
        );
        let notice = self
            .note
            .clone()
            .map(|n| render_notice_bar(&n, &tokens, dark_mode, cx));
        let status = render_status_bar(&snap, &self.catalog, &tokens, dark_mode, cx);
        root.relative()
            .on_action(cx.listener(|w, a: &CloseTabByEntity, window, cx| {
                w.close_tab_by_entity(a.entity_id, window, cx);
            }))
            .on_action(cx.listener(|w, a: &CloseOtherTabsFor, window, cx| {
                w.close_other_tabs(a.entity_id, window, cx);
            }))
            .on_action(cx.listener(|w, _: &CloseAllTabs, window, cx| {
                w.close_all_tabs(window, cx);
            }))
            .on_key_down(cx.listener(|w, ev: &gpui::KeyDownEvent, window, cx| {
                if ev.keystroke.key == "escape" {
                    if w.palette.is_some() {
                        w.close_palette(window, cx);
                        cx.stop_propagation();
                    } else if w.note.is_some() {
                        w.set_note(None, cx);
                        cx.stop_propagation();
                    }
                }
            }))
            .size_full()
            .flex()
            .flex_col()
            .bg(bg)
            .text_color(fg)
            .child(top)
            .child(div().flex_1().min_h_0().child(self.area.clone()))
            .children(notice)
            .child(status)
            .children(layer)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use aegis_client::commands::Edit;
    use aegis_client::i18n::Language;

    use super::*;

    #[gpui::test]
    fn apply_edit_skipping_avoids_double_lease_and_refreshes_siblings(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(gpui_component::init);
        let catalog = Rc::new(Catalog::load(Language::En));
        let (wb, vcx) = cx.add_window_view(|window, cx| {
            Workbench::new(Rc::clone(&catalog), Appearance::Light, None, window, cx)
        });
        let Some(asset) = vcx.read_entity(&wb, |w, _| {
            w.workspace().project().assets().next().map(|(_, id, _)| id)
        }) else {
            panic!("sample project must contain an asset");
        };

        // Open both an element tab and its parent folder list tab so all three skip arms are live.
        wb.update_in(vcx, |w, window, cx| {
            w.open_target(Selection::Asset(asset), window, cx);
            if let Some(ExplorerKey::Element(owner, folder, _)) = w.state.selected {
                w.open(ExplorerKey::Folder(owner, folder), window, cx);
            }
        });

        let (elem_tab, list_tab, explorer) = vcx.read_entity(&wb, |w, _| {
            let elem = w.tabs.values().find_map(|t| match &t.body {
                Body::Element(e) => Some(e.clone()),
                _ => None,
            });
            let list = w.tabs.values().find_map(|t| match &t.body {
                Body::Table(e) => Some(e.clone()),
                _ => None,
            });
            (elem, list, w.explorer.clone())
        });
        let (Some(elem_tab), Some(list_tab)) = (elem_tab, list_tab) else {
            panic!("both element and list tabs must be open");
        };

        let hits = [
            Rc::new(Cell::new(0usize)),
            Rc::new(Cell::new(0usize)),
            Rc::new(Cell::new(0usize)),
        ];
        let _subs = vcx.update(|_, cx| {
            let [eh, lh, xh] = hits.clone();
            [
                cx.observe(&elem_tab, move |_, _| eh.set(eh.get() + 1)),
                cx.observe(&list_tab, move |_, _| lh.set(lh.get() + 1)),
                cx.observe(&explorer, move |_, _| xh.set(xh.get() + 1)),
            ]
        });
        let rename = |name: &str| Edit::RenameAsset {
            asset,
            name: name.into(),
        };
        let reset = || hits.iter().for_each(|h| h.set(0));
        let has_row = |vcx: &gpui::VisualTestContext, needle: &str| {
            vcx.read_entity(&explorer, |p, _| {
                p.rows().iter().any(|r| r.label.contains(needle))
            })
        };

        // 1. Inside ElementTab::update skipping elem_tab.
        let id = elem_tab.entity_id();
        assert!(elem_tab.update(vcx, |_, cx| {
            wb.update(cx, |w, cx| {
                w.apply_edit_skipping(&rename("Skip Elem"), Some(id), cx)
            })
        }));
        vcx.run_until_parked();
        assert_eq!(hits[0].get(), 0);
        assert!(hits[1].get() > 0 && hits[2].get() > 0 && has_row(vcx, "Skip Elem"));

        // 2. Inside ListTab::update skipping list_tab.
        reset();
        let id = list_tab.entity_id();
        assert!(list_tab.update(vcx, |_, cx| {
            wb.update(cx, |w, cx| {
                w.apply_edit_skipping(&rename("Skip List"), Some(id), cx)
            })
        }));
        vcx.run_until_parked();
        assert_eq!(hits[1].get(), 0);
        assert!(hits[0].get() > 0 && hits[2].get() > 0 && has_row(vcx, "Skip List"));

        // 3. Inside ExplorerPanel::update skipping explorer.
        reset();
        let id = explorer.entity_id();
        assert!(explorer.update(vcx, |_, cx| {
            wb.update(cx, |w, cx| {
                w.apply_edit_skipping(&rename("Skip Explorer"), Some(id), cx)
            })
        }));
        vcx.run_until_parked();
        assert_eq!(hits[2].get(), 0);
        assert!(hits[0].get() > 0 && hits[1].get() > 0);
        assert!(has_row(vcx, "Skip List") && !has_row(vcx, "Skip Explorer"));
    }
}
