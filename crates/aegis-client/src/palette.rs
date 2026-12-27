//! Command palette entries and search (WBX-04).
//!
//! The palette lists the workbench commands and every project element, and
//! finds any of them by visual ID, name or catalog ID. No UI toolkit here.

use std::collections::HashMap;

use aegis_model::ThreatId;
use aegis_model::library::{ItemKind, LibraryPack};

use crate::command_table::{commands, shortcut_label};
use crate::i18n::Catalog;
use crate::pages::palette_elements;
use crate::view::{Page, Selection};
use crate::workspace::Workspace;

/// What picking a palette entry does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PaletteTarget {
    /// Runs the command with this id (see [`crate::command_table`]).
    Command(&'static str),
    /// Selects this element.
    Element(Selection),
    /// Makes a system from the system template at this position of the pack.
    Template(usize),
}

/// Grouping section shown in the v3 command palette (`Palette3.dc.html`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PaletteSection {
    /// Project elements (assets, threats, damage scenarios, controls, systems, trees).
    Elements,
    /// Workbench commands (`>` mode filters to this section).
    Commands,
    /// Shared reusable steps and base library blocks.
    BaseLibrary,
}

impl PaletteSection {
    /// The message ID of the group's heading.
    #[must_use]
    pub const fn label_id(self) -> &'static str {
        match self {
            PaletteSection::Elements => "palette-elements",
            PaletteSection::Commands => "palette-commands",
            PaletteSection::BaseLibrary => "palette-base-library",
        }
    }
}

/// One row of the palette.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaletteEntry {
    /// Command label or element name.
    pub title: String,
    /// Command group or element kind.
    pub detail: String,
    /// Element visual ID (`A00`, `T01`); empty for a command.
    pub visual_id: String,
    /// Catalog IDs of a threat scenario as `"<scheme label> <ref>"`.
    pub catalog: Vec<String>,
    /// Shortcut label of a command; empty if none.
    pub keys: String,
    /// What picking the entry does.
    pub target: PaletteTarget,
}

impl PaletteEntry {
    /// Which v3 palette section this entry belongs to.
    #[must_use]
    pub fn section(&self) -> PaletteSection {
        match self.target {
            PaletteTarget::Command(_) => PaletteSection::Commands,
            PaletteTarget::Element(Selection::SharedStep(_)) => PaletteSection::BaseLibrary,
            PaletteTarget::Element(_) => PaletteSection::Elements,
            PaletteTarget::Template(_) => PaletteSection::BaseLibrary,
        }
    }
}

/// The palette entries: the palette commands in table order, then every
/// element of the project (if one is open). Time O(commands + project size).
#[must_use]
pub fn entries(ws: Option<&Workspace>, catalog: &Catalog, mac: bool) -> Vec<PaletteEntry> {
    let mut out: Vec<PaletteEntry> = commands()
        .iter()
        .filter(|c| c.in_palette)
        .filter(|c| {
            c.id != "show-misuse-cases"
                || ws.is_some_and(|ws| Page::MisuseCases.is_visible(ws.project().methodology()))
        })
        .map(|c| PaletteEntry {
            title: catalog.tr(&c.label_id()),
            detail: catalog.tr(c.group.name_id()),
            visual_id: String::new(),
            catalog: Vec::new(),
            keys: c
                .keys_for(mac)
                .map(|k| shortcut_label(&k, mac))
                .unwrap_or_default(),
            target: PaletteTarget::Command(c.id),
        })
        .collect();
    let Some(ws) = ws else {
        return out;
    };
    let p = ws.project();
    let m = p.methodology();
    let refs: HashMap<ThreatId, Vec<String>> = p
        .threat_scenarios()
        .map(|(_, id, t)| {
            let texts = t
                .catalog_refs()
                .iter()
                .map(|r| {
                    format!(
                        "{} {}",
                        m.catalog_scheme_label(r.scheme()).unwrap_or("?"),
                        m.display_catalog_ref(r)
                    )
                })
                .collect();
            (id, texts)
        })
        .collect();
    out.extend(palette_elements(ws).into_iter().map(|e| {
        let catalog_refs = match e.target {
            Selection::Threat(id) => refs.get(&id).cloned().unwrap_or_default(),
            _ => Vec::new(),
        };
        PaletteEntry {
            title: e.name,
            // The pack names the other kinds; these are the app's own.
            detail: match e.target {
                Selection::MisuseCase(_) => catalog.tr("misuse-case"),
                Selection::SharedStep(_) => catalog.tr("shared-step"),
                Selection::System(_) => catalog.tr("system"),
                _ => e.kind,
            },
            visual_id: e.visual_id,
            catalog: catalog_refs,
            keys: String::new(),
            target: PaletteTarget::Element(e.target),
        }
    }));
    out
}

/// One "New system from template" entry per system template of `pack`, in
/// pack order (job 211).
#[must_use]
pub fn template_entries(pack: &LibraryPack, catalog: &Catalog) -> Vec<PaletteEntry> {
    pack.items()
        .iter()
        .enumerate()
        .filter(|(_, item)| item.kind == ItemKind::System)
        .map(|(i, item)| PaletteEntry {
            title: catalog.tr_with("palette-new-system-from-template", &[("name", &item.name)]),
            detail: catalog.tr("library-base"),
            visual_id: String::new(),
            catalog: Vec::new(),
            keys: String::new(),
            target: PaletteTarget::Template(i),
        })
        .collect()
}

/// The best (lowest) match tier of `entry` for a trimmed, lower-cased
/// query, or `None` when it does not match at all.
fn tier(entry: &PaletteEntry, q: &str) -> Option<u8> {
    let vid = entry.visual_id.to_lowercase();
    if vid == q {
        return Some(0);
    }
    if vid.starts_with(q) {
        return Some(1);
    }
    let catalog_hit = entry.catalog.iter().any(|c| {
        let c = c.to_lowercase();
        let ref_part = c.rsplit(' ').next().unwrap_or("");
        ref_part.starts_with(q) || c.starts_with(q)
    });
    if catalog_hit {
        return Some(2);
    }
    let title = entry.title.to_lowercase();
    if title.starts_with(q) {
        return Some(3);
    }
    if title
        .split(|ch: char| ch.is_whitespace() || ch == '-')
        .any(|w| w.starts_with(q))
    {
        return Some(4);
    }
    if title.contains(q) || entry.detail.to_lowercase().contains(q) || vid.contains(q) {
        return Some(5);
    }
    None
}

/// Finds entries for `query`, best match first, at most `limit`.
///
/// Prefixing `query` with `>` filters to commands only (`Palette3.dc.html`).
/// Tiers (lowest wins): 0 visual ID equals the query; 1 visual ID starts
/// with it; 2 a catalog ID's ref or whole text starts with it; 3 title starts
/// with it; 4 a title word starts with it; 5 title, detail or visual ID
/// contains it. Ties keep input order. An empty query returns the first
/// `limit` entries. Time O(entries x query length) plus the sort.
#[must_use]
pub fn search<'a>(entries: &'a [PaletteEntry], query: &str, limit: usize) -> Vec<&'a PaletteEntry> {
    let trimmed = query.trim();
    let (commands_only, raw) = match trimmed.strip_prefix('>') {
        Some(rest) => (true, rest.trim()),
        None => (false, trimmed),
    };
    let q = raw.to_lowercase();
    let pool = entries
        .iter()
        .filter(|e| !commands_only || matches!(e.target, PaletteTarget::Command(_)));
    if q.is_empty() {
        return pool.take(limit).collect();
    }
    let mut hits: Vec<(u8, &PaletteEntry)> =
        pool.filter_map(|e| tier(e, &q).map(|t| (t, e))).collect();
    hits.sort_by_key(|(t, _)| *t);
    hits.into_iter().take(limit).map(|(_, e)| e).collect()
}
