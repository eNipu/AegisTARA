//! Rules of the Figures tab (job 230, ARC-01, RPT-06).
//!
//! Lists the figures of a server project as rows, says what each figure is
//! attached to, decides which selected elements a figure may be attached to,
//! and checks a chosen file's size and picture type before it is uploaded.
//! No UI toolkit: the workbench tab only draws this, so the rules are tested
//! without a window.

use std::io::Read as _;
use std::path::Path;

use aegis_model::{ElementNamesDef, ElementRef, Project};

use crate::i18n::Catalog;
use crate::report::FigureAttachment;
use crate::view::{Selection, element_ref_to_target, target_to_element_ref};

/// The largest figure file the tab uploads. Equals the server's
/// `MAX_FIGURE_BYTES`.
pub const MAX_FIGURE_FILE_BYTES: usize = 5 * 1024 * 1024;

/// The wire target of a figure attached to the project itself.
pub const PROJECT_TARGET: &str = "project";

/// Why a chosen file cannot be uploaded as a figure.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FigureFileError {
    /// The file could not be opened or read (the I/O error text).
    Unreadable(String),
    /// The file is empty.
    Empty,
    /// The file is larger than [`MAX_FIGURE_FILE_BYTES`].
    TooLarge,
    /// The file is not a PNG, JPEG or SVG picture.
    NotAnImage,
}

impl FigureFileError {
    /// The message shown for this error about the file named `file`.
    #[must_use]
    pub fn message(&self, file: &str, catalog: &Catalog) -> String {
        match self {
            Self::Unreadable(error) => catalog.tr_with(
                "figures-file-unreadable",
                &[("file", file), ("error", error.as_str())],
            ),
            Self::Empty => catalog.tr_with("figures-file-empty", &[("file", file)]),
            Self::TooLarge => catalog.tr_with("figures-file-too-large", &[("file", file)]),
            Self::NotAnImage => catalog.tr_with("figures-file-not-image", &[("file", file)]),
        }
    }
}

/// Checks a file's size and picture type and returns its media type.
///
/// This is a quick check so the user hears about a wrong file at once; the
/// server stays the full validator (SVG root element, sanitizing,
/// dimensions).
///
/// # Errors
///
/// [`FigureFileError::Empty`] for no bytes, [`FigureFileError::TooLarge`]
/// above [`MAX_FIGURE_FILE_BYTES`], and [`FigureFileError::NotAnImage`] when
/// the bytes are neither PNG, JPEG nor UTF-8 text holding `<svg`.
pub fn check_figure(bytes: &[u8]) -> Result<&'static str, FigureFileError> {
    if bytes.is_empty() {
        return Err(FigureFileError::Empty);
    }
    if bytes.len() > MAX_FIGURE_FILE_BYTES {
        return Err(FigureFileError::TooLarge);
    }
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Ok("image/png");
    }
    if bytes.starts_with(&[0xFF, 0xD8]) {
        return Ok("image/jpeg");
    }
    // The whole file: the server accepts comments of any length before the
    // root element, so a prefix window would refuse a valid SVG.
    match std::str::from_utf8(bytes) {
        Ok(text) if text.contains("<svg") => Ok("image/svg+xml"),
        _ => Err(FigureFileError::NotAnImage),
    }
}

/// Reads a figure file, never more than one byte past
/// [`MAX_FIGURE_FILE_BYTES`], and checks it with [`check_figure`].
///
/// # Errors
///
/// [`FigureFileError::Unreadable`] when the file cannot be opened or read,
/// else the error of [`check_figure`].
pub fn read_figure(path: &Path) -> Result<Vec<u8>, FigureFileError> {
    let file = std::fs::File::open(path).map_err(|e| FigureFileError::Unreadable(e.to_string()))?;
    let mut bytes = Vec::new();
    file.take(MAX_FIGURE_FILE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| FigureFileError::Unreadable(e.to_string()))?;
    check_figure(&bytes)?;
    Ok(bytes)
}

/// The caption a new figure starts with: the file name without its last
/// extension (`"System diagram.png"` gives `"System diagram"`).
#[must_use]
pub fn caption_from_file_name(file_name: &str) -> String {
    Path::new(file_name).file_stem().map_or_else(
        || file_name.to_owned(),
        |s| s.to_string_lossy().into_owned(),
    )
}

/// The element a figure may be attached to for this selection, or `None`.
///
/// These are the kinds whose pictures the report places
/// (`report/doc.rs` `push_target_figures`); a node of an attack tree gives
/// its tree.
#[must_use]
pub fn figure_target(sel: Selection) -> Option<ElementRef> {
    match sel {
        Selection::Component(id) => Some(ElementRef::Component(id)),
        Selection::Interface(id) => Some(ElementRef::Interface(id)),
        Selection::DataFlow(id) => Some(ElementRef::DataFlow(id)),
        Selection::TrustBoundary(id) => Some(ElementRef::TrustBoundary(id)),
        Selection::Asset(id) => Some(ElementRef::Asset(id)),
        Selection::Threat(id) => Some(ElementRef::Threat(id)),
        Selection::Tree(id) | Selection::TreeNode(id, _) => Some(ElementRef::Tree(id)),
        Selection::Damage(_)
        | Selection::SharedStep(_)
        | Selection::Control(_)
        | Selection::Goal(_)
        | Selection::Claim(_)
        | Selection::Party(_)
        | Selection::Condition(_)
        | Selection::Assumption(_)
        | Selection::MisuseCase(_)
        | Selection::System(_) => None,
    }
}

/// The methodology's singular name of an element kind, or `None` for kinds
/// without one.
fn kind_name(r: ElementRef, names: &ElementNamesDef) -> Option<&str> {
    let def = match r {
        ElementRef::Component(_) => &names.component,
        ElementRef::Interface(_) => &names.interface,
        ElementRef::DataFlow(_) => &names.data_flow,
        ElementRef::TrustBoundary(_) => &names.trust_boundary,
        ElementRef::Asset(_) => &names.asset,
        ElementRef::Damage(_) => &names.damage_scenario,
        ElementRef::Threat(_) => &names.threat_scenario,
        ElementRef::Tree(_) => &names.attack_tree,
        ElementRef::Control(_) => &names.security_control,
        ElementRef::Goal(_) => &names.cybersecurity_goal,
        ElementRef::Claim(_) => &names.cybersecurity_claim,
        ElementRef::Project
        | ElementRef::ItemDescription
        | ElementRef::ItemScope
        | ElementRef::Assumption(_)
        | ElementRef::SharedStep(_)
        | ElementRef::Element(_)
        | ElementRef::Condition(_)
        | ElementRef::Party(_) => return None,
    };
    Some(&def.singular)
}

/// The text that says what a figure with this wire target is attached to
/// (`"Project"`, `"Asset A00"`, `"Removed element"`). An unreadable target is
/// shown as given.
#[must_use]
pub fn target_label(
    target: &str,
    project: &Project,
    names: &ElementNamesDef,
    catalog: &Catalog,
) -> String {
    let Some(r) = target_to_element_ref(target) else {
        return target.to_owned();
    };
    match r {
        ElementRef::Project => catalog.tr("figures-target-project"),
        ElementRef::ItemDescription => catalog.tr("item-description"),
        ElementRef::ItemScope => catalog.tr("item-scope"),
        _ => match project.visual_id(r) {
            Some(vid) => match kind_name(r, names) {
                Some(name) => format!("{name} {vid}"),
                None => vid,
            },
            None => catalog.tr("figures-target-removed"),
        },
    }
}

/// The format of a picture as people call it: `"SVG"` for `image/svg+xml`.
#[must_use]
pub fn format_name(media_type: &str) -> String {
    let name = media_type.trim_start_matches("image/");
    name.split('+').next().unwrap_or(name).to_uppercase()
}

/// The selected element offered as a figure target: its wire target and
/// label, or `None` when nothing attachable and live is selected.
#[must_use]
pub fn element_choice(
    sel: Option<Selection>,
    project: &Project,
    names: &ElementNamesDef,
    catalog: &Catalog,
) -> Option<(String, String)> {
    let r = figure_target(sel?)?;
    project.visual_id(r)?;
    let wire = element_ref_to_target(r);
    let label = target_label(&wire, project, names, catalog);
    Some((wire, label))
}

/// One row of the Figures tab.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FigureRow {
    /// The figure's identifier.
    pub figure_id: String,
    /// The caption as stored.
    pub caption: String,
    /// The wire target ([`PROJECT_TARGET`] for the project).
    pub target: String,
    /// What the figure is attached to, as shown.
    pub target_label: String,
    /// `PNG`, `JPEG`, `SVG`, or the media type when it is none of these.
    pub format: String,
    /// Width by height in pixels (`"640 × 480"`).
    pub dimensions: String,
    /// The stored size (`"999 B"`, `"2 KB"`, `"5.0 MB"`).
    pub size: String,
}

/// One row per figure, in input order. The picture bytes are not copied.
#[must_use]
pub fn figure_rows(
    figures: &[FigureAttachment],
    project: &Project,
    names: &ElementNamesDef,
    catalog: &Catalog,
) -> Vec<FigureRow> {
    figures
        .iter()
        .map(|f| {
            let target = if f.target.is_empty() {
                PROJECT_TARGET.to_owned()
            } else {
                f.target.clone()
            };
            let format = match f.media_type.as_str() {
                "image/png" => "PNG".to_owned(),
                "image/jpeg" => "JPEG".to_owned(),
                "image/svg+xml" => "SVG".to_owned(),
                other => other.to_owned(),
            };
            FigureRow {
                figure_id: f.figure_id.clone(),
                caption: f.caption.clone(),
                target_label: target_label(&target, project, names, catalog),
                target,
                format,
                dimensions: format!("{} × {}", f.width_px, f.height_px),
                size: size_text(f.size_bytes),
            }
        })
        .collect()
}

/// Bytes as `B`, rounded `KB`, or `MB` with one decimal (integers only).
fn size_text(n: u64) -> String {
    if n < 1024 {
        format!("{n} B")
    } else if n < 1_048_576 {
        format!("{} KB", (n + 512) / 1024)
    } else {
        let t = (n * 10 + 524_288) / 1_048_576;
        format!("{}.{} MB", t / 10, t % 10)
    }
}
