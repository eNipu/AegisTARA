//! A summary of a report for the workbench's Reports tab: the section
//! switches of a profile and, per section the report would print, how many
//! blocks and table rows it holds. GUI toolkits draw it; they add no logic.

use super::ReportContext;
use super::doc::{Block, Style, report_doc_with_options};
use super::profile::{ReportOptions, ReportSections};
use crate::workspace::Workspace;

/// The section switches of a profile: key, message ID of the label.
pub const SECTION_SWITCHES: [(&str, &str); 13] = [
    ("cover", "report-switch-cover"),
    ("notes", "report-switch-notes"),
    ("executive_summary", "report-switch-executive-summary"),
    ("item_definition", "report-switch-item-definition"),
    ("figures", "report-switch-figures"),
    ("assets", "report-switch-assets"),
    ("damage", "report-switch-damage"),
    ("threats", "report-switch-threats"),
    ("attack_trees", "report-switch-attack-trees"),
    ("risks", "report-switch-risks"),
    ("controls", "report-switch-controls"),
    ("goals_claims", "report-switch-goals-claims"),
    ("problems", "report-switch-problems"),
];

/// Whether the section `key` is on, or `None` for an unknown key.
#[must_use]
pub fn section_enabled(s: &ReportSections, key: &str) -> Option<bool> {
    Some(*section_slot(&mut s.clone(), key)?)
}

/// Turns the section `key` on or off. Returns false for an unknown key.
pub fn set_section(s: &mut ReportSections, key: &str, on: bool) -> bool {
    match section_slot(s, key) {
        Some(slot) => {
            *slot = on;
            true
        }
        None => false,
    }
}

fn section_slot<'a>(s: &'a mut ReportSections, key: &str) -> Option<&'a mut bool> {
    Some(match key {
        "cover" => &mut s.cover,
        "notes" => &mut s.notes,
        "executive_summary" => &mut s.executive_summary,
        "item_definition" => &mut s.item_definition,
        "figures" => &mut s.figures,
        "assets" => &mut s.assets,
        "damage" => &mut s.damage,
        "threats" => &mut s.threats,
        "attack_trees" => &mut s.attack_trees,
        "risks" => &mut s.risks,
        "controls" => &mut s.controls,
        "goals_claims" => &mut s.goals_claims,
        "problems" => &mut s.problems,
        _ => return None,
    })
}

/// One printed section: its heading, blocks and table rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreviewSection {
    /// The level-2 heading.
    pub title: String,
    /// Blocks under the heading.
    pub blocks: usize,
    /// Table rows under the heading.
    pub rows: usize,
}

/// What the report would print.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportPreview {
    /// The document title.
    pub title: String,
    /// The footer mark.
    pub watermark: String,
    /// The sections, in print order.
    pub sections: Vec<PreviewSection>,
}

/// Review notes available when building the management summary.
#[derive(Clone, Copy, Debug)]
pub enum SummaryReviews<'a> {
    /// No review record applies (for example, an unsaved project): omit the section.
    None,
    /// Review notes are being fetched from the server.
    Loading,
    /// Review notes are loaded; may contain zero open threads.
    Ready(&'a [crate::review::ReviewThread]),
    /// Reading the review record failed with a message.
    Unavailable(&'a str),
}

/// The report's executive summary and open review notes (RPT-09), for the
/// whole project in one language.
#[must_use]
pub fn management_summary(
    ws: &Workspace,
    ctx: &ReportContext,
    language: super::ReportLanguage,
    reviews: SummaryReviews<'_>,
) -> Vec<Block> {
    let mut opts = ReportOptions::default();
    opts.profile.language = language;
    for (key, _) in SECTION_SWITCHES {
        set_section(&mut opts.profile.sections, key, key == "executive_summary");
    }
    if let SummaryReviews::Ready(threads) = reviews {
        opts.profile.review_notes = true;
        opts.profile.review = threads.to_vec();
    }
    let doc = report_doc_with_options(ws, ctx, &opts);
    let catalog = crate::i18n::Catalog::load(match language {
        super::ReportLanguage::Japanese => crate::i18n::Language::Ja,
        _ => crate::i18n::Language::En,
    });
    let title = catalog.tr("section-executive-summary");
    let mut blocks: Vec<Block> = doc
        .blocks
        .iter()
        .skip_while(|b| !matches!(b, Block::Heading(2, t) if *t == title))
        .skip(1)
        .take_while(|b| !matches!(b, Block::Heading(2, _)))
        .cloned()
        .collect();
    let review_title = catalog.tr("section-review-notes");
    let review_block = match reviews {
        SummaryReviews::None => return blocks,
        SummaryReviews::Loading => Block::Paragraph(catalog.tr("review-loading"), Style::Muted),
        SummaryReviews::Unavailable(err) => Block::Paragraph(
            format!("{}: {err}", catalog.tr("review-read-error")),
            Style::Muted,
        ),
        SummaryReviews::Ready(_) => doc
            .blocks
            .into_iter()
            .skip_while(|b| !matches!(b, Block::Heading(2, t) if *t == review_title))
            .skip(1)
            .take_while(|b| !matches!(b, Block::Heading(2, _)))
            .find(|b| matches!(b, Block::Table { .. }))
            .filter(|b| matches!(b, Block::Table { rows, .. } if !rows.is_empty()))
            .unwrap_or_else(|| Block::Paragraph(catalog.tr("review-empty"), Style::Muted)),
    };
    blocks.push(Block::Heading(3, review_title));
    blocks.push(review_block);
    blocks
}

/// Builds the report and summarizes it. Time O(report size).
#[must_use]
pub fn report_preview(ws: &Workspace, ctx: &ReportContext, opts: &ReportOptions) -> ReportPreview {
    let doc = report_doc_with_options(ws, ctx, opts);
    let mut sections: Vec<PreviewSection> = Vec::new();
    for block in &doc.blocks {
        match block {
            Block::Heading(2, title) => sections.push(PreviewSection {
                title: title.clone(),
                blocks: 0,
                rows: 0,
            }),
            other => {
                if let Some(s) = sections.last_mut() {
                    s.blocks += 1;
                    if let Block::Table { rows, .. } = other {
                        s.rows += rows.len();
                    }
                }
            }
        }
    }
    ReportPreview {
        title: doc.title,
        watermark: doc.watermark,
        sections,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switches_round_trip_and_reject_unknown_keys() {
        let mut s = ReportSections::default();
        for (key, _) in SECTION_SWITCHES {
            assert_eq!(section_enabled(&s, key), Some(true), "{key}");
            assert!(set_section(&mut s, key, false));
            assert_eq!(section_enabled(&s, key), Some(false), "{key}");
        }
        assert!(!set_section(&mut s, "nope", true));
        assert_eq!(section_enabled(&s, "nope"), None);
    }
}
