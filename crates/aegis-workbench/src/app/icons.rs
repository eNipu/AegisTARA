//! Lucide icon names from `aegis-client` (explorer rows and the command
//! table) to the icons gpui-component and `gpui-kit-assets` ship.

use aegis_client::explorer::{ExplorerKey, ExplorerRow, Folder};
use aegis_client::view::Selection;
use gpui_component::{Icon, IconName};

/// The icon for a Lucide name; `None` for one we do not ship in the default
/// component set.
#[must_use]
pub fn icon(key: &str) -> Option<IconName> {
    Some(match key {
        "book-open" => IconName::BookOpen,
        "square" => IconName::Square,
        "chart-pie" => IconName::ChartPie,
        "cpu" => IconName::Cpu,
        "triangle-alert" => IconName::TriangleAlert,
        "folder" => IconName::Folder,
        "folder-open" => IconName::FolderOpen,
        "file" => IconName::File,
        "hard-drive" => IconName::HardDrive,
        "search" => IconName::Search,
        "undo" => IconName::Undo,
        "redo" => IconName::Redo,
        "panel-left" => IconName::PanelLeft,
        "panel-right" => IconName::PanelRight,
        "panel-bottom" => IconName::PanelBottom,
        "case-sensitive" => IconName::CaseSensitive,
        "arrow-down" => IconName::ArrowDown,
        "arrow-up" => IconName::ArrowUp,
        "arrow-left" => IconName::ArrowLeft,
        "arrow-right" => IconName::ArrowRight,
        "chevron-left" => IconName::ChevronLeft,
        "chevron-right" => IconName::ChevronRight,
        "external-link" => IconName::ExternalLink,
        "copy" => IconName::Copy,
        "inbox" => IconName::Inbox,
        "close" => IconName::Close,
        "moon" => IconName::Moon,
        "layout-dashboard" => IconName::LayoutDashboard,
        "info" => IconName::Info,
        "window-close" => IconName::WindowClose,
        "plus" => IconName::Plus,
        "delete" => IconName::Delete,
        "replace" => IconName::Replace,
        "square-terminal" => IconName::SquareTerminal,
        "settings-2" => IconName::Settings2,
        "check" => IconName::Check,
        "asterisk" => IconName::Asterisk,
        "eye" => IconName::Eye,
        "refresh-cw" => IconName::RefreshCw,
        _ => return None,
    })
}

/// Loads any bundled Lucide SVG icon from `gpui_kit_assets::AllAssets`.
#[must_use]
pub fn lucide_icon(name: &str) -> Icon {
    Icon::default().path(format!("icons/{name}.svg"))
}

/// Returns a domain-specific monochrome Lucide icon for an explorer row.
#[must_use]
pub fn explorer_row_icon(row: &ExplorerRow) -> Icon {
    if row.icon == "external-link" {
        return lucide_icon("external-link");
    }
    let name = match row.key {
        ExplorerKey::Root => "book-open",
        ExplorerKey::System(_) => "cpu",
        ExplorerKey::Unassigned => "layers",
        ExplorerKey::Folder(_, folder) => match folder {
            Folder::Overview => "chart-pie",
            Folder::ProjectDefinition => "book-open",
            Folder::Configurations | Folder::ProjectSettings => "sliders-horizontal",
            Folder::AttackerProfile => "eye",
            Folder::Parties => "user",
            Folder::SharedAnalysis => "layers",
            Folder::Systems => "cpu",
            Folder::ItemDefinition => "network",
            Folder::Components => "component",
            Folder::Interfaces | Folder::DataFlows => "workflow",
            Folder::TrustBoundaries => "lock",
            Folder::Assets => "database",
            Folder::Damage | Folder::Threats | Folder::MisuseCases => "shield-alert",
            Folder::Trees => "git-branch",
            Folder::Controls => "shield-check",
            Folder::Risks => "triangle-alert",
            Folder::GoalsAndClaims | Folder::Goals | Folder::Claims => "shield",
            Folder::SharedSteps | Folder::Fragments => "blocks",
            Folder::Problems => "triangle-alert",
        },
        ExplorerKey::Element(_, _, sel) => match sel {
            Selection::Component(_) => "component",
            Selection::Interface(_) | Selection::DataFlow(_) => "workflow",
            Selection::TrustBoundary(_) => "lock",
            Selection::Asset(_) => "key",
            Selection::Damage(_) | Selection::Threat(_) | Selection::MisuseCase(_) => {
                "shield-alert"
            }
            Selection::Tree(_) | Selection::TreeNode(..) => "git-fork",
            Selection::Control(_) => "shield-check",
            Selection::Goal(_) | Selection::Claim(_) => "shield",
            Selection::SharedStep(_) => "blocks",
            Selection::Condition(_) => "sliders-horizontal",
            Selection::Party(_) => "user",
            Selection::Assumption(_) => "file-text",
            Selection::System(_) => "cpu",
        },
    };
    lucide_icon(name)
}
