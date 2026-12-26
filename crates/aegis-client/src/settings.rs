//! What the app remembers between runs: the last server, how to reach it,
//! the user name, and the export folder. Never a password or a token (those
//! go to the OS keychain, see the shell).
//!
//! The file is JSON in the user's configuration folder:
//!
//! | OS | Path |
//! |---|---|
//! | Windows | `%APPDATA%\AegisTARA\settings.json` |
//! | macOS | `~/Library/Application Support/AegisTARA/settings.json` |
//! | Linux | `$XDG_CONFIG_HOME/aegistara/settings.json`, else `~/.config/aegistara/settings.json` |
//!
//! Reading is capped at [`MAX_SETTINGS_BYTES`] (R3) and forgiving: a
//! missing, unreadable or damaged file gives the defaults, so the app always
//! starts. Writing goes to a temporary file first and is renamed into place,
//! so a crash never leaves half a file.

use std::collections::BTreeMap;
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::i18n::Language;
use crate::phrase::Phrase;
use crate::report::ReportProfile;
use crate::systems::SystemView;
use crate::table::table_key;
use crate::view::{ColumnKind, ColumnSpec, TableId};

static TMP_SEQ: AtomicU64 = AtomicU64::new(1);

/// Writes `bytes` to `path` via a new owner-only (`0600` on Unix) temporary
/// file in the same directory and renames it into place (SEC-09). Refuses to
/// overwrite a symbolic link.
///
/// # Errors
///
/// The I/O error.
pub fn write_private_file(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    if !dir.as_os_str().is_empty() {
        std::fs::create_dir_all(dir)?;
    }
    if let Ok(meta) = std::fs::symlink_metadata(path)
        && meta.file_type().is_symlink()
    {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            Phrase::Fixed("refusing to overwrite a symbolic link"),
        ));
    }
    let stem = path.file_name().and_then(|n| n.to_str()).unwrap_or("aegis");
    let pid = std::process::id();
    for _ in 0..64 {
        let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp = dir.join(format!(".{stem}.{pid}.{seq}.tmp"));
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt as _;
            opts.mode(0o600);
        }
        match opts.open(&tmp) {
            Ok(mut file) => {
                let res = (|| {
                    file.write_all(bytes)?;
                    file.sync_all()?;
                    drop(file);
                    std::fs::rename(&tmp, path)
                })();
                if res.is_err() {
                    let _ = std::fs::remove_file(&tmp);
                }
                return res;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        Phrase::Fixed("could not allocate a unique temporary file"),
    ))
}

/// Most projects whose view is remembered; the oldest is dropped first.
/// With 16 entries of 64 system IDs the list is about 40 KB, inside
/// `MAX_SETTINGS_BYTES` (64 KB).
pub const MAX_REMEMBERED_VIEWS: usize = 16;

/// The systems one user looks at in one project.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct SystemViewSetting {
    /// `Settings::view_key(user, project)`.
    pub key: String,
    /// System IDs, as text.
    pub systems: Vec<String>,
}

/// The workbench docks of one workspace: which are open and how big they
/// are, in logical pixels (job 182).
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct WorkbenchLayout {
    /// The workspace key; at most [`MAX_LAYOUT_KEY_BYTES`].
    pub key: String,
    /// The explorer dock is open.
    pub left_open: bool,
    /// The inspector dock is open.
    pub right_open: bool,
    /// The bottom dock is open.
    pub bottom_open: bool,
    /// Width of the left dock.
    pub left_width: u32,
    /// Width of the right dock.
    pub right_width: u32,
    /// Height of the bottom dock.
    pub bottom_height: u32,
}

/// Longest workspace key whose layout is remembered.
pub const MAX_LAYOUT_KEY_BYTES: usize = 128;

/// Largest settings file read.
pub const MAX_SETTINGS_BYTES: u64 = 64 * 1024;

/// The remembered settings.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Settings {
    /// The server address, for example `https://aegis.example.com`.
    pub server_url: String,
    /// `auto`, `grpc` or `grpc-web`.
    pub transport: String,
    /// The last user name typed at the password login.
    pub username: String,
    /// Where exports are written; empty for the documents folder.
    pub export_dir: String,
    /// Where the signed update manifest is (`https://...`); empty for none.
    /// `AEGIS_UPDATE_URL` overrides it. An air gapped site leaves it empty.
    pub update_url: String,
    /// Last standalone project folder; empty until one is chosen.
    pub standalone_folder: String,
    /// Signed license used for standalone mode; never a password or token.
    pub standalone_license: String,
    /// Saved report profiles (RPT-03), one per project or company.
    pub report_profiles: Vec<ReportProfile>,
    /// The name of the active report profile; empty means the default.
    pub report_profile_name: String,
    /// The UI language: `en`, `ja` or `pseudo`; empty follows the OS
    /// (L10N-02).
    pub language: String,
    /// The appearance: `system`, `light` or `dark`; empty follows the OS
    /// (UI-07.5).
    pub appearance: String,
    /// UI font size in logical pixels; absent uses the default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_size: Option<u16>,
    /// Whether tables use compact vertical spacing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub compact_density: Option<bool>,
    /// Start a new Markdown draft in source mode. Absent is off.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub editor_source_default: Option<bool>,
    /// Save the open standalone folder after applying Markdown. Absent is off.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub editor_autosave: Option<bool>,
    /// Offer an explicit local English spelling check. Absent is off.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub editor_spell_check: Option<bool>,
    /// Custom macOS workbench shortcuts by command ID.
    pub mac_keymap: BTreeMap<String, String>,
    /// Custom workbench shortcuts on other platforms by command ID.
    pub other_keymap: BTreeMap<String, String>,
    /// Width of the left panel (the TARA steps) in logical pixels; `0` is
    /// the default (UI-02).
    pub left_panel: u32,
    /// Width of the right panel (the inspector) in logical pixels; `0`
    /// follows the window (UI-02).
    pub right_panel: u32,
    /// Height of the bottom panel (the history) in logical pixels; `0` is
    /// the default (UI-02).
    pub bottom_panel: u32,
    /// The sidebar groups the user closed, by `PageGroup` key (UI-13).
    pub collapsed_groups: Vec<String>,
    /// The systems each user looks at in each project (SYS-03); never part
    /// of a project.
    pub system_views: Vec<SystemViewSetting>,
    /// The workbench dock layout of each workspace, oldest first.
    pub workbench_layouts: Vec<WorkbenchLayout>,
    /// Visible column keys per table (`table_key` -> ordered keys); absent
    /// means the default [`ColumnSpec::visible`] set (UI-14).
    pub table_columns: BTreeMap<String, Vec<String>>,
    /// Show Attack Trees folders as tables instead of lists.
    pub tree_table_mode: bool,
    /// Chosen column widths per table (`table_key` -> column key -> logical
    /// pixels); a column without one has its [`ColumnSpec::width`].
    pub table_widths: BTreeMap<String, BTreeMap<String, u16>>,
    /// Whether the read-only developer JSON source toggle is enabled (WBX-07).
    pub developer_source_view: bool,
}

/// How the window picks light or dark (UI-07.5).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Appearance {
    /// Follow the operating system, live. The default.
    #[default]
    System,
    /// Always light.
    Light,
    /// Always dark.
    Dark,
}

impl Appearance {
    /// The value stored in the settings file.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }

    /// Reads a stored value; anything unknown follows the OS.
    #[must_use]
    pub fn from_code(code: &str) -> Self {
        match code.trim() {
            "light" => Self::Light,
            "dark" => Self::Dark,
            _ => Self::System,
        }
    }

    /// The position used by the window (`0` System, `1` Light, `2` Dark).
    #[must_use]
    pub const fn index(self) -> i32 {
        match self {
            Self::System => 0,
            Self::Light => 1,
            Self::Dark => 2,
        }
    }

    /// The inverse of [`Appearance::index`]; out of range follows the OS.
    #[must_use]
    pub const fn from_index(index: i32) -> Self {
        match index {
            1 => Self::Light,
            2 => Self::Dark,
            _ => Self::System,
        }
    }
}

/// The configuration folder of this app, if the OS tells us one.
#[must_use]
pub fn config_dir() -> Option<PathBuf> {
    let var = |name: &str| {
        std::env::var_os(name)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    if cfg!(target_os = "windows") {
        var("APPDATA").map(|p| p.join("AegisTARA"))
    } else if cfg!(target_os = "macos") {
        var("HOME").map(|p| p.join("Library/Application Support/AegisTARA"))
    } else {
        var("XDG_CONFIG_HOME")
            .or_else(|| var("HOME").map(|h| h.join(".config")))
            .map(|p| p.join("aegistara"))
    }
}

/// The default export folder: `Documents/AegisTARA` in the home folder, or
/// the current folder when there is no home.
#[must_use]
pub fn default_export_dir() -> PathBuf {
    let home = std::env::var_os(if cfg!(target_os = "windows") {
        "USERPROFILE"
    } else {
        "HOME"
    })
    .filter(|v| !v.is_empty())
    .map(PathBuf::from);
    home.map_or_else(
        || PathBuf::from("."),
        |h| h.join("Documents").join("AegisTARA"),
    )
}

impl Settings {
    /// The settings file in `dir`.
    #[must_use]
    pub fn path_in(dir: &Path) -> PathBuf {
        dir.join("settings.json")
    }

    /// Reads the settings from `path`, or the defaults.
    #[must_use]
    pub fn load(path: &Path) -> Settings {
        let Ok(file) = std::fs::File::open(path) else {
            return Settings::default();
        };
        let mut text = String::new();
        if file
            .take(MAX_SETTINGS_BYTES)
            .read_to_string(&mut text)
            .is_err()
        {
            return Settings::default();
        }
        serde_json::from_str(&text).unwrap_or_default()
    }

    /// Reads the latest settings for an edit, with defaults for a missing file.
    ///
    /// # Errors
    ///
    /// Returns an error for unreadable, malformed or oversized settings.
    pub fn load_for_edit(path: &Path) -> std::io::Result<Self> {
        let file = match std::fs::File::open(path) {
            Ok(file) => file,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(err) => return Err(err),
        };
        let mut bytes = Vec::new();
        file.take(MAX_SETTINGS_BYTES + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX_SETTINGS_BYTES {
            return Err(std::io::Error::other(Phrase::Fixed(
                "settings exceed the size limit",
            )));
        }
        serde_json::from_slice(&bytes).map_err(std::io::Error::other)
    }

    /// Writes the settings to `path`, creating the folder.
    ///
    /// # Errors
    ///
    /// The I/O error.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let text = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        write_private_file(path, text.as_bytes())
    }

    /// The active report profile, or the default when none is chosen.
    #[must_use]
    pub fn report_profile(&self) -> ReportProfile {
        self.report_profiles
            .iter()
            .find(|p| p.name == self.report_profile_name)
            .cloned()
            .unwrap_or_default()
    }

    /// The UI language, defaulting to the OS locale when none is chosen.
    #[must_use]
    pub fn language(&self) -> Language {
        if self.language.trim().is_empty() {
            Language::from_os()
        } else {
            Language::from_code(self.language.trim())
        }
    }

    /// The chosen appearance, defaulting to the OS.
    #[must_use]
    pub fn appearance(&self) -> Appearance {
        Appearance::from_code(&self.appearance)
    }

    /// The chosen UI font size in logical pixels.
    #[must_use]
    pub fn font_size(&self) -> u16 {
        self.font_size
            .filter(|size| matches!(size, 14 | 16 | 18 | 20))
            .unwrap_or(16)
    }

    /// Whether tables use compact vertical spacing.
    #[must_use]
    pub fn compact_density(&self) -> bool {
        self.compact_density.unwrap_or_default()
    }

    /// The key of a user's view in a project. `project` is the server
    /// address plus the project ID, or the folder path in standalone mode.
    #[must_use]
    pub fn view_key(user: &str, project: &str) -> String {
        format!("{user}\n{project}")
    }

    /// The remembered view, or all systems. Text that is not a valid ID is
    /// skipped; at most `MAX_SYSTEMS` IDs are read.
    #[must_use]
    pub fn system_view(&self, key: &str) -> SystemView {
        let Some(entry) = self.system_views.iter().find(|v| v.key == key) else {
            return SystemView::all();
        };
        SystemView::of(
            entry
                .systems
                .iter()
                .take(aegis_model::MAX_SYSTEMS)
                .filter_map(|t| t.parse::<aegis_model::ElementId>().ok()),
        )
    }

    /// Remembers the view for `key`; all systems removes the entry. The
    /// oldest entries are dropped beyond `MAX_REMEMBERED_VIEWS`.
    pub fn set_system_view(&mut self, key: &str, view: &SystemView) {
        self.system_views.retain(|v| v.key != key);
        if !view.is_all() {
            self.system_views.push(SystemViewSetting {
                key: key.to_owned(),
                systems: view.systems().map(|id| id.to_string()).collect(),
            });
        }
        let extra = self.system_views.len().saturating_sub(MAX_REMEMBERED_VIEWS);
        self.system_views.drain(..extra);
    }

    /// The remembered workbench layout of `key`, with the dock widths
    /// clamped to 160..=800 and the height to 80..=600; `None` when none is
    /// stored or the key is longer than [`MAX_LAYOUT_KEY_BYTES`].
    #[must_use]
    pub fn workbench_layout(&self, key: &str) -> Option<WorkbenchLayout> {
        if key.len() > MAX_LAYOUT_KEY_BYTES {
            return None;
        }
        let mut layout = self
            .workbench_layouts
            .iter()
            .find(|l| l.key == key)?
            .clone();
        layout.left_width = layout.left_width.clamp(160, 800);
        layout.right_width = layout.right_width.clamp(160, 800);
        layout.bottom_height = layout.bottom_height.clamp(80, 600);
        Some(layout)
    }

    /// Remembers `layout` under its key as the newest entry; the oldest
    /// entries are dropped beyond `MAX_REMEMBERED_VIEWS`.
    pub fn set_workbench_layout(&mut self, layout: WorkbenchLayout) {
        self.workbench_layouts.retain(|l| l.key != layout.key);
        self.workbench_layouts.push(layout);
        let extra = self
            .workbench_layouts
            .len()
            .saturating_sub(MAX_REMEMBERED_VIEWS);
        self.workbench_layouts.drain(..extra);
    }

    /// The export folder to use.
    #[must_use]
    pub fn export_dir(&self) -> PathBuf {
        if self.export_dir.trim().is_empty() {
            default_export_dir()
        } else {
            PathBuf::from(self.export_dir.trim())
        }
    }

    /// Visible columns of `table`, in the user's order (UI-14). Without a
    /// stored choice: the [`ColumnSpec::visible`] columns in
    /// [`TableId::columns`] order. The [`ColumnKind::Id`] column is always
    /// there; unknown and repeated keys in a stored list are skipped.
    #[must_use]
    pub fn visible_columns(&self, table: TableId) -> Vec<&'static ColumnSpec> {
        let cols = table.columns();
        let Some(stored) = self.table_columns.get(table_key(table)) else {
            return cols.iter().filter(|c| c.visible).collect();
        };
        let mut shown: Vec<&'static ColumnSpec> = Vec::with_capacity(cols.len());
        for key in stored {
            if let Some(col) = cols.iter().find(|c| c.key == key)
                && !shown.iter().any(|s| s.key == col.key)
            {
                shown.push(col);
            }
        }
        for (at, id) in cols.iter().filter(|c| c.kind == ColumnKind::Id).enumerate() {
            if !shown.iter().any(|s| s.key == id.key) {
                shown.insert(at.min(shown.len()), id);
            }
        }
        shown
    }

    /// Shows or hides column `key` of `table`. A column shown again goes
    /// after the nearest shown column that precedes it in
    /// [`TableId::columns`]. Unknown keys and hiding [`ColumnKind::Id`] are
    /// ignored.
    pub fn set_column_visible(&mut self, table: TableId, key: &str, visible: bool) {
        let cols = table.columns();
        let Some(at) = cols.iter().position(|c| c.key == key) else {
            return;
        };
        let Some(col) = cols.get(at) else { return };
        if !visible && col.kind == ColumnKind::Id {
            return;
        }
        let mut shown = self.visible_columns(table);
        match (shown.iter().position(|c| c.key == key), visible) {
            (Some(i), false) => {
                shown.remove(i);
            }
            (None, true) => {
                let after = cols
                    .iter()
                    .take(at)
                    .rev()
                    .find_map(|p| shown.iter().position(|s| s.key == p.key));
                shown.insert(after.map_or(0, |i| i + 1), col);
            }
            _ => {}
        }
        self.store_columns(table, &shown);
    }

    /// Moves the shown column `key` one place to the right (`right`) or the
    /// left. The [`ColumnKind::Id`] column does not move and nothing moves
    /// past it; a hidden or unknown key is ignored.
    pub fn move_column(&mut self, table: TableId, key: &str, right: bool) {
        let mut shown = self.visible_columns(table);
        let Some(from) = shown.iter().position(|c| c.key == key) else {
            return;
        };
        let Some(to) = (if right {
            Some(from + 1)
        } else {
            from.checked_sub(1)
        }) else {
            return;
        };
        let fixed = |i: usize| shown.get(i).is_none_or(|c| c.kind == ColumnKind::Id);
        if fixed(from) || fixed(to) {
            return;
        }
        shown.swap(from, to);
        self.store_columns(table, &shown);
    }

    fn store_columns(&mut self, table: TableId, shown: &[&'static ColumnSpec]) {
        let keys = shown.iter().map(|c| c.key.to_owned()).collect();
        self.table_columns.insert(table_key(table).to_owned(), keys);
    }

    /// The width of `col` in `table`, within
    /// [`MIN_COLUMN_WIDTH`]..=[`MAX_COLUMN_WIDTH`] when the user chose it.
    #[must_use]
    pub fn column_width(&self, table: TableId, col: &ColumnSpec) -> u16 {
        self.table_widths
            .get(table_key(table))
            .and_then(|w| w.get(col.key))
            .map_or(col.width, |w| {
                (*w).clamp(MIN_COLUMN_WIDTH, MAX_COLUMN_WIDTH)
            })
    }

    /// Remembers the width of column `key`, clamped; unknown keys are
    /// ignored.
    pub fn set_column_width(&mut self, table: TableId, key: &str, width: u16) {
        if table.columns().iter().any(|c| c.key == key) {
            self.table_widths
                .entry(table_key(table).to_owned())
                .or_default()
                .insert(
                    key.to_owned(),
                    width.clamp(MIN_COLUMN_WIDTH, MAX_COLUMN_WIDTH),
                );
        }
    }

    /// Forgets the user's columns, order and widths of `table`.
    pub fn reset_columns(&mut self, table: TableId) {
        self.table_columns.remove(table_key(table));
        self.table_widths.remove(table_key(table));
    }
}

/// The narrowest column a user can choose, in logical pixels.
pub const MIN_COLUMN_WIDTH: u16 = 40;
/// The widest column a user can choose, in logical pixels.
pub const MAX_COLUMN_WIDTH: u16 = 800;

/// A file name for an export: the project name with anything but letters,
/// digits, `-` and `_` replaced, the date, and the extension. Never a path
/// separator, so it cannot leave the export folder.
#[must_use]
pub fn export_file_name(project: &str, what: &str, now_ms: u64, extension: &str) -> String {
    let safe: String = project
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let safe = safe.trim_matches('-');
    let safe = if safe.is_empty() { "project" } else { safe };
    let short: String = safe.chars().take(60).collect();
    format!(
        "{short}-{what}-{}.{extension}",
        crate::time::date_ms(now_ms)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_round_trip_and_survive_damage() {
        let dir = std::env::temp_dir().join(format!("aegis-settings-{}", std::process::id()));
        let path = Settings::path_in(&dir);
        assert_eq!(Settings::load(&path), Settings::default());
        let s = Settings {
            server_url: "https://aegis.example.com".into(),
            transport: "grpc-web".into(),
            username: "mira".into(),
            update_url: "https://updates.example.com/m".into(),
            export_dir: String::new(),
            standalone_folder: "/work/brake.aegis".into(),
            standalone_license: "/work/vendor.aegis".into(),
            report_profiles: vec![ReportProfile {
                name: "Submission".into(),
                ..ReportProfile::default()
            }],
            report_profile_name: "Submission".into(),
            language: "ja".into(),
            appearance: "dark".into(),
            font_size: Some(18),
            compact_density: Some(true),
            editor_source_default: Some(true),
            editor_autosave: Some(false),
            editor_spell_check: Some(true),
            mac_keymap: BTreeMap::new(),
            other_keymap: BTreeMap::new(),
            left_panel: 240,
            right_panel: 420,
            bottom_panel: 0,
            collapsed_groups: vec!["assets-threats".into()],
            system_views: Vec::new(),
            workbench_layouts: Vec::new(),
            table_columns: BTreeMap::new(),
            tree_table_mode: true,
            table_widths: BTreeMap::new(),
            developer_source_view: false,
        };
        s.save(&path).expect("save");
        assert_eq!(Settings::load(&path), s);
        assert_eq!(s.appearance(), Appearance::Dark);
        assert_eq!(s.font_size(), 18);
        assert!(s.compact_density());
        let legacy: Settings =
            serde_json::from_str(r#"{"language":"pseudo","appearance":"light"}"#)
                .expect("legacy settings");
        assert_eq!(legacy.language(), Language::Pseudo);
        assert_eq!(legacy.appearance(), Appearance::Light);
        assert_eq!(legacy.font_size(), 16);
        assert!(!legacy.compact_density());
        assert_eq!(
            Settings {
                font_size: Some(17),
                ..legacy
            }
            .font_size(),
            16
        );
        assert_eq!(Settings::default().appearance(), Appearance::System);
        for a in [Appearance::System, Appearance::Light, Appearance::Dark] {
            assert_eq!(Appearance::from_code(a.code()), a);
            assert_eq!(Appearance::from_index(a.index()), a);
        }
        assert_eq!(Appearance::from_code("sepia"), Appearance::System);
        std::fs::write(&path, "{ not json").expect("write");
        assert_eq!(Settings::load(&path), Settings::default());
        // Unknown fields from a newer app are ignored, missing ones default.
        std::fs::write(&path, r#"{"server_url":"x","future":1}"#).expect("write");
        assert_eq!(Settings::load(&path).server_url, "x");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            s.save(&path).expect("save again");
            let mode = std::fs::metadata(&path).expect("meta").permissions().mode() & 0o777;
            assert_eq!(mode, 0o600, "settings file must be owner-only (0600)");
            let link = dir.join("symlink.json");
            std::os::unix::fs::symlink(&path, &link).expect("symlink");
            assert!(
                write_private_file(&link, b"nope").is_err(),
                "must refuse to overwrite a symbolic link"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn export_names_stay_in_the_folder() {
        assert_eq!(
            export_file_name("../Brake ECU/x", "report", 1_792_956_600_000, "html"),
            "Brake-ECU-x-report-2026-10-25.html"
        );
        assert_eq!(
            export_file_name("///", "risks", 0, "csv"),
            "project-risks-1970-01-01.csv"
        );
    }
}
