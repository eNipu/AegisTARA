//! The GPUI window: theme set-up, the `Workbench` view and its panels.

mod app_settings;
mod app_settings_admin;
mod app_settings_developer;
mod app_settings_editor;
mod app_settings_keymap;
mod app_settings_preferences;
mod app_settings_project;
mod app_settings_updates;
mod bottom_dock;
mod commands;
mod doc_import;
mod excel_import;
mod external_refs_editor;
mod figures_tab;
mod files;
mod find_bar;
mod findings_tab;
mod glossary_documents_tab;
mod hosted;
mod icons;
mod inspector;
mod item_edit;
mod item_tab;
mod item_text_page;
mod layout;
mod markdown_editor;
mod overview_tab;
mod panels;
mod picker_view;
mod places;
mod project_settings_tab;
mod reports_tab;
mod reqif_exchange;
mod review_state;
mod review_thread;
mod reviews_tab;
mod server;
mod settings_tab;
mod shell;
mod start;
mod status_bar;
mod suggestions;
mod summary_tab;
mod table_chrome;
mod table_edit;
mod table_popovers;
mod table_tab;
mod trace_links_editor;
mod trace_tab;
mod trace_targets;
mod tree_edit;
mod tree_folder_tab;
mod tree_tab;
mod updates;
mod versions_tab;
mod what_if_tab;
mod widgets;
mod workbench;

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use aegis_client::i18n::Catalog;
use aegis_client::provider::secrets;
use aegis_client::settings::{Appearance, Settings, config_dir};
use aegis_license::TrustedKeys;
use gpui::{
    App, AppContext as _, Bounds, Hsla, TitlebarOptions, Window, WindowBounds, WindowOptions, px,
    size,
};
use gpui_component::{Root, Theme, ThemeMode};

use crate::theme::{Tokens, dark, light, parse_hex};

pub use app_settings::{AppSettingsEvent, AppSettingsView, SettingsSource};
pub use bottom_dock::{BottomPanel, BottomTab, ChangesSnapshot, ProblemFilter};
pub use commands::{
    CheckForUpdates, OpenAppSettings, bind_all, bindings, dispatch_id, init_keymap,
};
pub use excel_import::ExcelImportTab;
pub use external_refs_editor::ExternalRefsEditor;
pub use figures_tab::FiguresTab;
pub use files::Leave;
pub use findings_tab::FindingsTab;
pub use glossary_documents_tab::GlossaryDocumentsTab;
pub use icons::icon;
pub use inspector::{InspectorPanel, InspectorRelationRow};
pub use item_tab::{ItemPage, ItemTab};
pub use item_text_page::{EntryView, TextSectionView};
pub use markdown_editor::{MarkdownEditor, MarkdownEditorEvent, Tool};
pub use overview_tab::OverviewTab;
pub use picker_view::MultiLinkPickerView;
pub use project_settings_tab::ProjectSettingsTab;
pub use reports_tab::ReportsTab;
pub use review_thread::ReviewThreadBody;
pub use reviews_tab::{ReviewQueueItem, ReviewTargetChoice, ReviewsTab};
pub use server::{ServerEvent, ServerPane};
pub use settings_tab::{AnalysisPage, SettingsTab, SettingsViews};
pub use shell::{Screen, Shell};
pub use start::{RuleSet, ServerSetup, StartConfig, StartEvent, StartScreen};
pub use status_bar::{RiskPill, StatusSnapshot, TableTelemetry};
pub use summary_tab::SummaryTab;
pub use table_tab::TableTab;
pub use trace_tab::TraceTab;
pub use tree_edit::NodeAction;
pub use tree_folder_tab::TreeFolderTab;
pub use tree_tab::TreeTab;
pub use updates::Updates;
pub use versions_tab::VersionsTab;
pub use what_if_tab::{WhatIfTab, WhatIfView};
pub use workbench::{Workbench, WorkbenchEvent};

/// Opens the window on the start screen, opening the project folder
/// `folder` under the remembered license when given, and runs until it
/// closes.
pub fn run(folder: Option<PathBuf>) {
    gpui_platform::application()
        .with_assets(gpui_kit_assets::AllAssets)
        .run(move |cx| {
            gpui_component::init(cx);
            let path = config_dir().map(|dir| Settings::path_in(&dir));
            let settings = path.as_deref().map(Settings::load).unwrap_or_default();
            init_keymap(&settings, cx);
            bind_all(cx);
            let appearance = settings.appearance();
            let catalog = Rc::new(Catalog::load(settings.language()));
            commands::set_menus(&catalog, cx);
            let server = match tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
            {
                Ok(rt) => Some(ServerSetup {
                    runtime: rt.handle().clone(),
                    secrets: secrets(),
                    keep: Some(Arc::new(rt)),
                }),
                Err(err) => {
                    eprintln!("could not start the server runtime: {err}");
                    None
                }
            };
            let (appearance, settings, folder) = (appearance, settings.clone(), folder.clone());
            let bounds = Bounds::centered(None, size(px(1400.), px(900.)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("AegisTARA".into()),
                    ..Default::default()
                }),
                ..Default::default()
            };
            let opened = cx.open_window(options, move |window, cx| {
                let config = StartConfig {
                    catalog,
                    appearance,
                    settings_path: path,
                    keys: TrustedKeys::vendor(),
                    server,
                };
                let shell = cx.new(|cx| Shell::with_launch_settings(config, &settings, window, cx));
                shell.update(cx, |s, cx| s.start_polling(window, cx));
                if let Some(dir) = &folder {
                    shell.update(cx, |s, cx| s.open_path(dir, window, cx));
                }
                cx.new(|cx| Root::new(shell, window, cx))
            });
            // `open_window` returns a task in gpui-pre 0.3.16; await it in a
            // spawned task, then activate or quit from there.
            cx.spawn(async move |cx| match opened.await {
                Ok(_) => {
                    cx.update(|cx| cx.activate(true));
                }
                Err(err) => {
                    eprintln!("could not open the window: {err:#}");
                    cx.update(|cx| cx.quit());
                }
            })
            .detach();
        });
}

/// Switches GPUI's theme to the mode the setting asks for (System follows
/// the window) and paints it with our tokens.
pub fn apply_appearance(appearance: Appearance, window: &mut Window, cx: &mut App) {
    match appearance {
        Appearance::System => Theme::sync_system_appearance(Some(window), cx),
        Appearance::Light => Theme::change(ThemeMode::Light, Some(window), cx),
        Appearance::Dark => Theme::change(ThemeMode::Dark, Some(window), cx),
    }
    let tokens = if Theme::global(cx).is_dark() {
        dark()
    } else {
        light()
    };
    apply_tokens(&tokens, window.rem_size(), cx);
}

fn color(hex: &str) -> Hsla {
    let [r, g, b] = parse_hex(hex).unwrap_or([0, 0, 0]);
    gpui::rgb(u32::from_be_bytes([0, r, g, b])).into()
}

/// Writes our palette over the gpui-component colours. Call after a mode
/// change: loading a mode replaces the colours.
fn apply_tokens(tokens: &Tokens, font_size: gpui::Pixels, cx: &mut App) {
    Theme::update(cx, |theme| {
        // The component root uses this value to set rem size on every draw.
        theme.font_size = font_size;
        let c = &mut theme.colors;
        let (surface, ink, muted) = (
            color(&tokens.surface),
            color(&tokens.ink),
            color(&tokens.ink_muted),
        );
        let (line, accent, wash) = (
            color(&tokens.line),
            color(&tokens.accent),
            color(&tokens.accent_wash),
        );
        let raised = color(&tokens.raised);
        c.background = surface;
        c.foreground = ink;
        c.muted_foreground = muted;
        c.border = line;
        c.sidebar = color(&tokens.sidebar);
        c.sidebar_foreground = ink;
        c.sidebar_border = line;
        c.primary = accent;
        c.primary_hover = accent.blend(ink.opacity(0.12));
        c.primary_active = accent.blend(ink.opacity(0.24));
        c.primary_foreground = surface;
        // Buttons have colours of their own; without them they keep the
        // black of the component library.
        c.button_primary = c.primary;
        c.button_primary_hover = c.primary_hover;
        c.button_primary_active = c.primary_active;
        c.button_primary_foreground = c.primary_foreground;
        c.link = accent;
        c.link_hover = c.primary_hover;
        c.link_active = c.primary_active;
        c.caret = accent;
        c.progress_bar = accent;
        c.slider_bar = accent;
        c.drag_border = accent;
        c.popover = surface;
        c.popover_foreground = ink;
        c.ring = accent;
        c.accent = wash;
        c.list_active = wash;
        c.selection = wash;
        c.tab_bar = raised;
        c.title_bar = raised;
        c.status_bar = raised;
        c.danger = color(&tokens.error);
        c.warning = color(&tokens.warning);
    });
}
