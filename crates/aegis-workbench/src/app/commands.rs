//! One GPUI action per command of the command table, and the key bindings
//! and app menu built from that table, so a shortcut or a label is written
//! in one place only (WBX-11).

use std::rc::Rc;
use std::sync::LazyLock;

use aegis_client::command_table::{CommandGroup, Keymap, command, commands};
use aegis_client::i18n::Catalog;
use aegis_client::settings::Settings;
use gpui::{
    Action, App, Context, Div, Global, InteractiveElement as _, KeyBinding,
    KeyBindingContextPredicate, Menu, MenuItem, actions,
};

use super::workbench::Workbench;

/// Defines the actions, [`dispatch_id`] and the handlers of every command.
macro_rules! command_actions {
    ($($id:literal => $action:ident,)*) => {
        actions!(workbench, [$($action),*]);

        /// The action of a command id; `None` for an id the table lacks.
        #[must_use]
        pub fn dispatch_id(id: &str) -> Option<Box<dyn Action>> {
            match id {
                $($id => Some(Box::new($action)),)*
                _ => None,
            }
        }

        /// Hands every command action that reaches `el` to [`Workbench::run`].
        pub(super) fn on_every_command(el: Div, cx: &mut Context<Workbench>) -> Div {
            el $(.on_action(cx.listener(|w, _: &$action, window, cx| w.run($id, window, cx))))*
        }
    };
}

command_actions! {
    "palette" => Palette,
    "open-folder" => OpenFolder,
    "save" => Save,
    "save-as" => SaveAs,
    "back-to-start" => BackToStart,
    "undo" => Undo,
    "redo" => Redo,
    "toggle-explorer" => ToggleExplorer,
    "toggle-inspector" => ToggleInspector,
    "toggle-bottom-dock" => ToggleBottomDock,
    "focus-explorer" => FocusExplorer,
    "filter-explorer" => FilterExplorer,
    "explorer-down" => ExplorerDown,
    "explorer-up" => ExplorerUp,
    "explorer-expand" => ExplorerExpand,
    "explorer-collapse" => ExplorerCollapse,
    "open-selected" => OpenSelected,
    "pick-up" => PickUp,
    "drop-here" => DropHere,
    "close-tab" => CloseTab,
    "next-tab" => NextTab,
    "previous-tab" => PreviousTab,
    "toggle-theme" => ToggleTheme,
    "reset-layout" => ResetLayout,
    "show-shortcuts" => ShowShortcuts,
    "show-reports" => ShowReports,
    "show-settings" => ShowSettings,
    "show-traceability" => ShowTraceability,
    "show-what-if" => ShowWhatIf,
    "show-summary" => ShowSummary,
    "quit" => Quit,
    "grid-add-row" => GridAddRow,
    "grid-delete-rows" => GridDeleteRows,
    "grid-fill-down" => GridFillDown,
    "grid-copy" => GridCopy,
    "grid-paste" => GridPaste,
    "grid-columns" => GridColumns,
    "toggle-developer-source" => ToggleDeveloperSource,
    "go-to-cause" => GoToCause,
    "begin-edit" => BeginEdit,
    "end-edit" => EndEdit,
    "reload-project" => ReloadProject,
    "go-back" => GoBack,
    "go-forward" => GoForward,
    "find-in-page" => FindInPage,
    "new-system" => NewSystem,
    "toggle-system-kind" => ToggleSystemKind,
    "app-settings" => OpenAppSettings,
    "check-for-updates" => CheckForUpdates,
    "add-sample" => AddSample,
    "import-excel" => ImportExcel,
    "import-findings" => ImportFindings,
    "import-document" => ImportDocument,
    "import-reqif" => ImportReqif,
    "export-reqif" => ExportReqif,
    "show-figures" => ShowFigures,
    "show-versions" => ShowVersions,
    "show-reviews" => ShowReviews,
    "show-misuse-cases" => ShowMisuseCases,
    "show-glossary-documents" => ShowGlossaryDocuments,
    "show-parties" => ShowParties,
}

const MAC: bool = cfg!(target_os = "macos");

struct LaunchKeymap(Keymap);

impl Global for LaunchKeymap {}

/// Resolves the startup settings before registering workbench shortcuts.
pub fn init_keymap(settings: &Settings, cx: &mut App) {
    let overrides = if MAC {
        &settings.mac_keymap
    } else {
        &settings.other_keymap
    };
    let keys = Keymap::resolve(overrides, MAC).unwrap_or_else(|_| Keymap::defaults(MAC));
    cx.set_global(LaunchKeymap(keys));
}

pub(super) fn launch_keymap(cx: &App) -> &Keymap {
    static DEFAULTS: LazyLock<Keymap> = LazyLock::new(|| Keymap::defaults(MAC));
    cx.try_global::<LaunchKeymap>()
        .map(|map| &map.0)
        .unwrap_or(&DEFAULTS)
}

/// The key binding of every command with keys, on this platform's
/// spelling and in the command's context.
#[must_use]
pub fn bindings(cx: &App) -> Vec<KeyBinding> {
    let keymap = launch_keymap(cx);
    commands()
        .iter()
        .filter_map(|spec| {
            let keys = keymap.keys_for(spec.id)?;
            let action = dispatch_id(spec.id)?;
            let context = spec
                .context
                .and_then(|c| KeyBindingContextPredicate::parse(c).ok())
                .map(Rc::new);
            KeyBinding::load(keys, action, context, false, None, cx)
                .map_err(|err| eprintln!("cannot bind {keys} to {}: {err}", spec.id))
                .ok()
        })
        .collect()
}

/// Binds the keys of every command.
pub fn bind_all(cx: &mut App) {
    let all = bindings(cx);
    cx.bind_keys(all);
}

/// The app menu: AegisTARA, File, Edit, View and Navigate, labels from `catalog`.
/// The native menu cannot draw icons; the toolbar and palette do.
pub fn set_menus(catalog: &Catalog, cx: &App) {
    let item = |id: &str| {
        Some(MenuItem::Action {
            name: catalog.tr(&command(id)?.label_id()).into(),
            action: dispatch_id(id)?,
            os_action: None,
            checked: false,
            disabled: false,
        })
    };
    let menu = |name: &str, ids: &[&str]| {
        Menu::new(name.to_owned()).items(ids.iter().filter_map(|id| item(id)))
    };
    cx.set_menus([
        menu(
            "AegisTARA",
            &[
                "app-settings",
                "check-for-updates",
                "show-shortcuts",
                "toggle-theme",
                "quit",
            ],
        ),
        menu(
            &catalog.tr(CommandGroup::File.name_id()),
            &[
                "open-folder",
                "save",
                "save-as",
                "import-excel",
                "import-findings",
                "import-document",
                "import-reqif",
                "export-reqif",
            ],
        ),
        menu(&catalog.tr(CommandGroup::Edit.name_id()), &["undo", "redo"]),
        menu(
            &catalog.tr(CommandGroup::View.name_id()),
            &[
                "toggle-explorer",
                "toggle-inspector",
                "toggle-bottom-dock",
                "focus-explorer",
                "filter-explorer",
                "reset-layout",
                "close-tab",
                "next-tab",
                "previous-tab",
                "show-reviews",
            ],
        ),
        menu(
            &catalog.tr(CommandGroup::Navigate.name_id()),
            &[
                "go-back",
                "go-forward",
                "find-in-page",
                "palette",
                "go-to-cause",
            ],
        ),
    ]);
}
