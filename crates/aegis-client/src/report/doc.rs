//! The one report document model (RPT-01, ADR 0056): [`ReportDoc`] and its
//! [`Block`]s are built once by [`report_doc`] and rendered by the HTML, PDF
//! and XLSX writers in this module, so the three cannot drift apart.
//!
//! The block builder is the superset of the old `report_html` (job 041) and
//! the old `pdf::report_doc` (job 050); a test keeps the section list of the
//! HTML and PDF outputs equal. A [`ReportOptions`](super::ReportOptions)
//! selects sections, filters (risk level, asset, baseline), language and
//! branding (RPT-02 to RPT-04).

use std::collections::BTreeSet;
use std::sync::Arc;

use aegis_canvas::{
    RenderOptions, Size as CanvasSize, TileLimits, plan_tiles, render as render_view,
};
use aegis_model::{ElementKind, ElementRef, ItemRef, Project, ThreatId, TreeId};

use crate::base::{BaseMark, base_marks};
use crate::commands::TREATMENTS;
use crate::i18n::{Catalog, Language};
use crate::outline::to_outline_referenced;
use crate::pages::{self, RiskRow, control_status_label, treatment_label};
use crate::relations::{self, RelationKey};
use crate::systems::Scope;
use crate::time::format_ms_lang;
use crate::view::{Selection, tree_scene_in};
use crate::workspace::Workspace;

use super::profile::{Classification, FigureAttachment, ReportFilters, ReportOptions};
use super::{ReportContext, markdown};

/// How a paragraph looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    /// Body text.
    Normal,
    /// Grey, for notes.
    Muted,
    /// Bold, for the draft warning.
    Draft,
}

/// How a part of a formatted text looks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Look {
    /// Bold.
    pub bold: bool,
    /// Slanted.
    pub italic: bool,
    /// With a line through it.
    pub struck: bool,
}

/// A part of a formatted text with one look.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    /// The text.
    pub text: String,
    /// Its look.
    pub look: Look,
}

/// One block of the report.
#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    /// A heading of level 1 (title), 2 (section) or 3.
    Heading(u8, String),
    /// A paragraph.
    Paragraph(String, Style),
    /// A paragraph with formatting, from a description.
    Text(Vec<Run>),
    /// A list, from a description.
    List {
        /// The number of the first item; `None` for a list without numbers.
        start: Option<usize>,
        /// The blocks of each item.
        items: Vec<Vec<Block>>,
    },
    /// A table. No rows means "None.".
    Table {
        /// Column titles.
        headers: Vec<String>,
        /// Rows of cells.
        rows: Vec<Vec<String>>,
    },
    /// Lines whose indentation matters (an attack tree outline).
    Preformatted(String),
    /// A drawing: an attack tree as one or more panels.
    Figure(Figure),
    /// The logo or an attached figure.
    Image(Image),
}

impl Block {
    /// What stands before item `ix` of a list that begins with `start`.
    pub(super) fn mark(start: Option<usize>, ix: usize) -> String {
        start.map_or_else(|| "•".to_owned(), |n| format!("{}.", n.saturating_add(ix)))
    }
}

/// A PNG, JPEG or SVG picture: the logo or an attached figure.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    /// MIME type, for example `image/png`.
    pub media_type: String,
    /// The bytes, capped by the profile.
    pub bytes: Vec<u8>,
    /// Alternative text; empty for a figure without a caption.
    pub alt: String,
    /// The logo is small and has no caption.
    pub logo: bool,
}

impl Image {
    /// The line below the picture, if it needs one. With `drawn` false the
    /// line says that a picture is missing.
    #[must_use]
    pub fn caption(&self, drawn: bool, words: &Catalog) -> Option<String> {
        let text = [("text", self.alt.as_str())];
        match drawn {
            true if self.logo || self.alt.is_empty() => None,
            true => Some(words.tr_with("report-figure-caption", &text)),
            false => Some(words.tr_with("report-image-missing", &text)),
        }
    }
}

/// A drawing made of panels, each a canvas display list on its own frame.
#[derive(Clone, Debug, PartialEq)]
pub struct Figure {
    /// The panels, in reading order.
    pub panels: Vec<Panel>,
    /// Detail panels left out because the figure has a limit.
    pub omitted: usize,
}

/// One framed drawing.
#[derive(Clone, Debug, PartialEq)]
pub struct Panel {
    /// Printed above the frame.
    pub caption: String,
    /// Frame width and height in points.
    pub size: (f32, f32),
    /// What to draw, in frame coordinates (origin at the top-left corner).
    pub list: Arc<aegis_canvas::DisplayList>,
}

/// Panel area on a page: the full text width and this height in points.
pub(crate) const FIGURE_H: f32 = 540.0;

/// The report before it is laid out.
#[derive(Clone, Debug, PartialEq)]
pub struct ReportDoc {
    /// Document title for the PDF properties.
    pub title: String,
    /// Printed at the foot of every page (the classification mark and the
    /// exporter, RPT-04).
    pub watermark: String,
    /// The report language, as a BCP 47 tag for the PDF metadata.
    pub language: String,
    /// The content.
    pub blocks: Vec<Block>,
}

impl ReportDoc {
    /// The words a renderer adds around the content, in the language of the
    /// report.
    pub(super) fn words(&self) -> std::rc::Rc<Catalog> {
        crate::i18n::shared(Language::from_code(&self.language))
    }
}

// ---- content helpers ------------------------------------------------------

/// The panels for one attack tree (the inherent view, as the HTML report
/// shows it). `None` if the tree is gone or has no nodes.
fn tree_figure(ws: &Workspace, tree: TreeId, catalog: &Catalog) -> Option<Figure> {
    let scene = tree_scene_in(ws, tree, false, catalog)?;
    if scene.is_empty() {
        return None;
    }
    let area = CanvasSize::new(super::pdf::CONTENT_W, FIGURE_H);
    let plan = plan_tiles(&scene, area, &TileLimits::default());
    let words = crate::canvas_words::CanvasWords::new(catalog);
    let options = RenderOptions {
        selected: None,
        words: words.node_words(),
    };
    let panel = |caption: String, view: &aegis_canvas::Viewport| Panel {
        caption,
        size: (view.size.w, view.size.h),
        list: Arc::new(render_view(&scene, view, &options)),
    };
    let mut panels = Vec::new();
    let caption = if plan.needs_detail {
        catalog.tr("tree-overview-caption")
    } else {
        catalog.tr("tree-caption")
    };
    panels.push(panel(caption, &plan.overview));
    for tile in &plan.detail {
        panels.push(panel(
            catalog.tr_with(
                "tree-detail-caption",
                &[
                    ("row", &(tile.row + 1).to_string()),
                    ("rows", &plan.rows.to_string()),
                    ("col", &(tile.col + 1).to_string()),
                    ("cols", &plan.cols.to_string()),
                ],
            ),
            &tile.view,
        ));
    }
    Some(Figure {
        panels,
        omitted: plan.omitted,
    })
}

/// The descriptions of a section, if any element has one.
fn desc_list(b: &mut Vec<Block>, items: &[(String, String)], catalog: &Catalog) {
    if items.is_empty() {
        return;
    }
    b.push(Block::Heading(3, catalog.tr("descriptions")));
    for (name, text) in items {
        b.push(Block::Paragraph(name.clone(), Style::Muted));
        b.extend(markdown::blocks(text));
    }
}

fn table(headers: &[String], rows: Vec<Vec<String>>) -> Block {
    Block::Table {
        headers: headers.to_vec(),
        rows,
    }
}

fn risk_cell_text(catalog: &Catalog, r: Option<&crate::view::RiskView>) -> String {
    r.map_or_else(|| catalog.tr("not-rated"), |v| v.label.clone())
}

fn risk_rows_block(catalog: &Catalog, rows: &[RiskRow]) -> Block {
    table(
        &[
            catalog.tr("threat-scenario"),
            catalog.tr("asset"),
            catalog.tr("deciding-damage"),
            catalog.tr("impact"),
            catalog.tr("feasibility"),
            catalog.tr("pair-rationale"),
            catalog.tr("risk-before"),
            catalog.tr("risk-after"),
            catalog.tr("reduced-by"),
            catalog.tr("treatment"),
            catalog.tr("goal-or-claim"),
        ],
        rows.iter()
            .map(|r| {
                vec![
                    format!("{} · {}", r.visual_id, r.threat),
                    r.asset.clone(),
                    r.damage.clone(),
                    r.impact.clone(),
                    r.feasibility.clone(),
                    r.rationale.clone(),
                    risk_cell_text(catalog, r.inherent.as_ref()),
                    risk_cell_text(catalog, r.residual.as_ref()),
                    pages::reduced_by_text(r, catalog).unwrap_or_else(|| {
                        r.deciding_step.as_ref().map_or_else(String::new, |s| {
                            catalog.tr_with("reduced-by-none", &[("step", &s.label)])
                        })
                    }),
                    r.treatment.clone(),
                    r.backing.clone(),
                ]
            })
            .collect(),
    )
}

/// `"not rated"` (localized by the caller where needed).
#[must_use]
pub fn risk_text(r: Option<&crate::view::RiskView>) -> String {
    r.map_or_else(|| "not rated".to_owned(), |v| v.label.clone())
}

/// A report section whose elements may carry descriptions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Described {
    Item,
    Assets,
    Damage,
    Controls,
    Goals,
    Claims,
    Assumptions,
}

/// `(name, text)` of the elements of a section that have a description, in
/// project order. Empty when none has. For a non-English language the text is
/// the translation when one exists, else the source. Time O(n log n).
pub(crate) fn section_descriptions(
    ws: &Workspace,
    section: Described,
    lang: Language,
) -> Vec<(String, String)> {
    let p = ws.project();
    let mut out = Vec::new();
    let mut add = |name: &str, target: ElementRef| {
        if let Some(text) = description_of(ws, target, lang) {
            let label = match p.visual_id(target) {
                Some(vis) => format!("{vis} · {name}"),
                None => name.to_owned(),
            };
            out.push((label, text));
        }
    };
    match section {
        Described::Item => {
            p.components()
                .for_each(|(_, id, x)| add(x.name(), ElementRef::Component(id)));
            p.interfaces()
                .for_each(|(_, id, x)| add(x.name(), ElementRef::Interface(id)));
            p.data_flows()
                .for_each(|(_, id, x)| add(x.name(), ElementRef::DataFlow(id)));
            p.trust_boundaries()
                .for_each(|(_, id, x)| add(x.name(), ElementRef::TrustBoundary(id)));
        }
        Described::Assets => p
            .assets()
            .for_each(|(_, id, x)| add(x.name(), ElementRef::Asset(id))),
        Described::Damage => p
            .damage_scenarios()
            .for_each(|(_, id, x)| add(x.name(), ElementRef::Damage(id))),
        Described::Controls => p
            .security_controls()
            .for_each(|(_, id, x)| add(x.name(), ElementRef::Control(id))),
        Described::Goals => p
            .cybersecurity_goals()
            .for_each(|(_, id, x)| add(x.name(), ElementRef::Goal(id))),
        Described::Claims => p
            .cybersecurity_claims()
            .for_each(|(_, id, x)| add(x.name(), ElementRef::Claim(id))),
        Described::Assumptions => p
            .assumptions()
            .for_each(|(_, id, x)| add(x.name(), ElementRef::Assumption(id))),
    }
    out
}

pub(crate) struct AssumptionReportRow {
    pub(crate) visual_id: String,
    pub(crate) name: String,
    pub(crate) holds: String,
    pub(crate) claims: String,
    pub(crate) conditions: String,
    pub(crate) excludes: String,
}

fn format_links(p: &Project, sels: Vec<Selection>) -> String {
    sels.into_iter()
        .filter_map(|sel| {
            let vis = pages::selection_visual_id(p, sel);
            let name = crate::table::selection_label(p, sel);
            match (vis.trim(), name.trim()) {
                ("", "") => None,
                (v, "") => Some(v.to_owned()),
                ("", n) => Some(n.to_owned()),
                (v, n) => Some(format!("{v} · {n}")),
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

pub(crate) fn assumption_report_rows(p: &Project, catalog: &Catalog) -> Vec<AssumptionReportRow> {
    p.assumptions()
        .map(|(idx, id, a)| {
            let sel = Selection::Assumption(id);
            AssumptionReportRow {
                visual_id: p.assumption_visual_id(idx).unwrap_or_default(),
                name: a.name().to_owned(),
                holds: catalog.tr(if a.holds() { "yes" } else { "no" }),
                claims: format_links(
                    p,
                    relations::reverse_related(p, RelationKey::CLAIM_ASSUMPTIONS, sel),
                ),
                conditions: format_links(
                    p,
                    relations::related(p, RelationKey::ASSUMPTION_CONDITIONS, sel),
                ),
                excludes: format_links(
                    p,
                    relations::related(p, RelationKey::ASSUMPTION_EXCLUDES, sel),
                ),
            }
        })
        .collect()
}

/// The description text of one element, if it has any. For a non-English
/// language this is the translation when one exists, else the source
/// (FND-04, L10N-08).
pub(crate) fn description_of(ws: &Workspace, target: ElementRef, lang: Language) -> Option<String> {
    if lang == Language::Ja
        && let Some(text) = ws.project().description_translation(target, "ja")
    {
        return Some(crate::item_text::mentions_as_text(ws.project(), text));
    }
    ws.project()
        .description(target)
        .map(|t| crate::item_text::mentions_as_text(ws.project(), t))
}

pub(crate) fn section_8_heading_lang(
    names: &aegis_model::ElementNamesDef,
    lang: Language,
) -> String {
    if names.cybersecurity_goal.plural.as_ref() == "Cybersecurity goals"
        && names.cybersecurity_claim.plural.as_ref() == "Cybersecurity claims"
    {
        "8. Cybersecurity goals and claims".to_owned()
    } else if lang == Language::Ja {
        format!(
            "8. {}と{}",
            names.cybersecurity_goal.plural, names.cybersecurity_claim.plural
        )
    } else {
        format!(
            "8. {} and {}",
            names.cybersecurity_goal.plural,
            names.cybersecurity_claim.plural.to_lowercase()
        )
    }
}

pub(crate) fn methodology_line(project: &Project, catalog: &Catalog) -> String {
    let m = project.methodology();
    catalog.tr_with(
        "report-methodology-line",
        &[
            ("name", m.label_for_lang(catalog.language().code())),
            ("key", m.key()),
            ("version", m.version()),
        ],
    )
}

fn scalability_key(scalability: aegis_model::ScalabilityFilter) -> &'static str {
    match scalability {
        aegis_model::ScalabilityFilter::Any => "attacker-profile-scalability-any",
        aegis_model::ScalabilityFilter::ScaledOnly => "attacker-profile-scalability-scaled",
        aegis_model::ScalabilityFilter::UnscaledOnly => "attacker-profile-scalability-unscaled",
    }
}

fn attacker_type_text(
    m: &aegis_model::Methodology,
    lang: &str,
    t: aegis_model::AttackerType,
) -> String {
    m.attacker_type_label_for_lang(t, lang)
        .or_else(|| m.attacker_type_key(t))
        .unwrap_or_default()
        .to_owned()
}

fn attacker_profile_cover_summary(p: &Project, catalog: &Catalog) -> String {
    let m = p.methodology();
    let lang = catalog.language().code();
    let filter = p.attack_filter();
    let mut parts = Vec::new();
    let mut factor_parts = Vec::new();
    for factor in m.feasibility_factors() {
        let excluded: Vec<String> = m
            .factor_levels(factor)
            .filter(|&level| !filter.allows(factor, level))
            .map(|level| {
                m.factor_level_label_for_lang(factor, level, lang)
                    .or_else(|| m.factor_level_key(factor, level))
                    .unwrap_or_default()
                    .to_owned()
            })
            .collect();
        if !excluded.is_empty() {
            let f_label = m
                .feasibility_factor_label_for_lang(factor, lang)
                .or_else(|| m.feasibility_factor_key(factor))
                .unwrap_or_default();
            factor_parts.push(format!("{f_label}: {}", excluded.join(", ")));
        }
    }
    if !factor_parts.is_empty() {
        parts.push(format!(
            "{}: {}",
            catalog.tr("report-attacker-profile-excluded"),
            factor_parts.join("; ")
        ));
    }
    let excluded_types: Vec<String> = m
        .attacker_types()
        .filter(|&t| filter.is_attacker_type_excluded(t))
        .map(|t| attacker_type_text(m, lang, t))
        .collect();
    if !excluded_types.is_empty() {
        parts.push(format!(
            "{}: {}",
            catalog.tr("report-attacker-profile-excluded-attacker-types"),
            excluded_types.join(", ")
        ));
    }
    if filter.scalability().is_active() {
        parts.push(format!(
            "{}: {}",
            catalog.tr("report-attacker-profile-scalability"),
            catalog.tr(scalability_key(filter.scalability()))
        ));
    }
    parts.join("; ")
}

pub(crate) fn attacker_profile_table(
    p: &Project,
    catalog: &Catalog,
) -> (Vec<String>, Vec<Vec<String>>) {
    let m = p.methodology();
    let lang = catalog.language().code();
    let filter = p.attack_filter();
    let headers = vec![
        catalog.tr("report-attacker-profile-factor"),
        catalog.tr("report-attacker-profile-allowed"),
        catalog.tr("report-attacker-profile-excluded"),
    ];
    let mut rows = Vec::new();
    for factor in m.feasibility_factors() {
        let f_label = m
            .feasibility_factor_label_for_lang(factor, lang)
            .or_else(|| m.feasibility_factor_key(factor))
            .unwrap_or_default()
            .to_owned();
        let mut allowed = Vec::new();
        let mut excluded = Vec::new();
        for level in m.factor_levels(factor) {
            let label = m
                .factor_level_label_for_lang(factor, level, lang)
                .or_else(|| m.factor_level_key(factor, level))
                .unwrap_or_default()
                .to_owned();
            if filter.allows(factor, level) {
                allowed.push(label);
            } else {
                excluded.push(label);
            }
        }
        let allowed_cell = if excluded.is_empty() {
            catalog.tr("report-attacker-profile-all-allowed")
        } else if allowed.is_empty() {
            catalog.tr("report-attacker-profile-none-excluded")
        } else {
            allowed.join(", ")
        };
        let excluded_cell = if excluded.is_empty() {
            catalog.tr("report-attacker-profile-none-excluded")
        } else {
            excluded.join(", ")
        };
        rows.push(vec![f_label, allowed_cell, excluded_cell]);
    }
    if m.attacker_type_count() > 0 {
        let (excluded, allowed): (Vec<_>, Vec<_>) = m
            .attacker_types()
            .partition(|&t| filter.is_attacker_type_excluded(t));
        let text = |ts: &[aegis_model::AttackerType]| {
            ts.iter()
                .map(|&t| attacker_type_text(m, lang, t))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let allowed_cell = if excluded.is_empty() {
            catalog.tr("report-attacker-profile-all-allowed")
        } else if allowed.is_empty() {
            catalog.tr("report-attacker-profile-none-excluded")
        } else {
            text(&allowed)
        };
        let excluded_cell = if excluded.is_empty() {
            catalog.tr("report-attacker-profile-none-excluded")
        } else {
            text(&excluded)
        };
        rows.push(vec![
            catalog.tr("report-attacker-profile-attacker-type"),
            allowed_cell,
            excluded_cell,
        ]);
    }
    rows.push(vec![
        catalog.tr("report-attacker-profile-scalability"),
        catalog.tr(scalability_key(filter.scalability())),
        String::new(),
    ]);
    (headers, rows)
}

fn push_target_figures(b: &mut Vec<Block>, figures: &[FigureAttachment], target: ElementRef) {
    for f in figures {
        if f.data.is_empty() {
            continue;
        }
        let Some(t) = crate::view::target_to_element_ref(&f.target) else {
            continue;
        };
        if t == target {
            b.push(Block::Image(Image {
                media_type: f.media_type.clone(),
                bytes: f.data.clone(),
                alt: f.caption.clone(),
                logo: false,
            }));
        }
    }
}

/// The per-page footer: the classification mark (if any), the exporter and,
/// in the Community edition, the noncommercial note.
#[must_use]
pub fn report_watermark(
    ctx: &ReportContext,
    classification: Classification,
    catalog: &Catalog,
    lang: Language,
) -> String {
    let when = format_ms_lang(ctx.now_ms, lang);
    let mut out = catalog.tr_with(
        "report-exported-by",
        &[("user", &ctx.user), ("when", &when)],
    );
    if classification != Classification::None {
        out = catalog.tr_with(
            "report-classified",
            &[("mark", &classification.label(catalog)), ("text", &out)],
        );
    }
    if ctx.community {
        out = format!("{out} {}", catalog.tr("report-community"));
    }
    out
}

// ---- filtering ------------------------------------------------------------

fn component_assets(ws: &Workspace, filters: &ReportFilters) -> Option<BTreeSet<String>> {
    let comp = filters.component.as_deref()?.trim();
    if comp.is_empty() {
        return None;
    }
    Some(
        pages::asset_rows(ws)
            .into_iter()
            .filter(|a| a.component == comp)
            .map(|a| a.name)
            .collect(),
    )
}

fn row_matches(
    r: &RiskRow,
    filters: &ReportFilters,
    comp_assets: Option<&BTreeSet<String>>,
) -> bool {
    if let Some(allowed) = comp_assets
        && !allowed.contains(&r.asset)
    {
        return false;
    }
    if !filters.assets.is_empty() && !filters.assets.iter().any(|a| a == &r.asset) {
        return false;
    }
    if !filters.risk_levels.is_empty() {
        let label = r
            .residual
            .as_ref()
            .map_or("not rated", |v| v.label.as_str());
        if !filters.risk_levels.iter().any(|l| l == label) {
            return false;
        }
    }
    true
}

/// The threats kept by the filters, or empty when no filter is active (the
/// empty set also means "everything", so callers check [`has_filter`]).
fn matching_threats(
    ws: &Workspace,
    filters: &ReportFilters,
    comp_assets: Option<&BTreeSet<String>>,
    scope: &Scope,
) -> BTreeSet<ThreatId> {
    pages::risk_rows(ws)
        .iter()
        .filter(|r| row_matches(r, filters, comp_assets) && threat_shows(ws.project(), scope, r.id))
        .map(|r| r.id)
        .collect()
}

/// Whether a threat shows in the report's systems. Time O(log n).
fn threat_shows(project: &Project, scope: &Scope, id: ThreatId) -> bool {
    scope.shows(|u| Some(u.threat(project.threat_scenario_idx(&id)?)))
}

fn has_filter(filters: &ReportFilters) -> bool {
    !filters.risk_levels.is_empty()
        || !filters.assets.is_empty()
        || filters
            .component
            .as_ref()
            .is_some_and(|c| !c.trim().is_empty())
}

fn asset_matches(
    name: &str,
    filters: &ReportFilters,
    comp_assets: Option<&BTreeSet<String>>,
) -> bool {
    comp_assets.is_none_or(|allowed| allowed.contains(name))
        && (filters.assets.is_empty() || filters.assets.iter().any(|asset| asset == name))
}

/// Live inheritance rows, scoped and filtered by selection identity before
/// formatting. Node IDs are qualified by the owning tree's visible ID.
pub(super) fn base_inheritance_rows(
    project: &Project,
    scope: &Scope,
    catalog: &Catalog,
    includes: impl Fn(Selection, &str) -> bool,
) -> Vec<Vec<String>> {
    fn identity(project: &Project, selection: Selection) -> Option<(String, &str)> {
        let visible = pages::selection_visual_id(project, selection);
        let id_or = |id: &dyn std::fmt::Display| {
            if visible.is_empty() {
                id.to_string()
            } else {
                visible.clone()
            }
        };
        Some(match selection {
            Selection::Component(id) => (
                id_or(&id),
                project.component(project.component_idx(&id)?)?.name(),
            ),
            Selection::Interface(id) => (
                id_or(&id),
                project.interface(project.interface_idx(&id)?)?.name(),
            ),
            Selection::Asset(id) => (id_or(&id), project.asset(project.asset_idx(&id)?)?.name()),
            Selection::Threat(id) => (
                id_or(&id),
                project
                    .threat_scenario(project.threat_scenario_idx(&id)?)?
                    .name(),
            ),
            Selection::Tree(id) => {
                let tree = project.attack_tree(project.attack_tree_idx(&id)?)?;
                (id_or(&id), tree.get(tree.root())?.label())
            }
            Selection::TreeNode(id, node) => {
                let tree = project.attack_tree(project.attack_tree_idx(&id)?)?;
                (
                    format!("{} / {node}", id_or(&id)),
                    tree.get(tree.idx_of(&node)?)?.label(),
                )
            }
            _ => return None,
        })
    }

    let inherited = catalog.tr(BaseMark::Inherited.text_key());
    let overridden = catalog.tr(BaseMark::Overridden.text_key());
    let mut rows: Vec<_> = base_marks(project)
        .into_iter()
        .filter_map(|(selection, mark)| {
            let (id, name) = identity(project, selection)?;
            if !includes(selection, name)
                || !scope.shows(|u| crate::systems::selection_systems(project, u, selection))
            {
                return None;
            }
            let status = match mark {
                BaseMark::Inherited => &inherited,
                BaseMark::Overridden => &overridden,
            };
            Some(vec![id, name.to_owned(), status.clone()])
        })
        .collect();
    rows.sort_unstable();
    rows
}

/// Management summary (RPT-09): who answers for which goal and claim, in the
/// report's systems. Nothing when no party is responsible for any.
/// Time O(parties × (goals + claims)).
fn summary_by_party(b: &mut Vec<Block>, ws: &Workspace, scope: &Scope, catalog: &Catalog) {
    let project = ws.project();
    let mut goals = pages::goal_rows(ws);
    goals.retain(|g| scope.shows(|u| Some(u.goal(project.cybersecurity_goal_idx(&g.id)?))));
    let mut claims = pages::claim_rows(ws);
    claims.retain(|c| scope.shows(|u| Some(u.claim(project.cybersecurity_claim_idx(&c.id)?))));
    let rows: Vec<Vec<String>> = project
        .parties()
        .filter_map(|(idx, _, party)| {
            let label = format!("{} — {}", project.party_visual_id(idx)?, party.name());
            let goals: Vec<&str> = goals
                .iter()
                .filter(|g| g.responsible.contains(&label))
                .map(|g| g.visual_id.as_str())
                .collect();
            let claims: Vec<&str> = claims
                .iter()
                .filter(|c| c.responsible.contains(&label))
                .map(|c| c.visual_id.as_str())
                .collect();
            (!goals.is_empty() || !claims.is_empty())
                .then(|| vec![label, goals.join(", "), claims.join(", ")])
        })
        .collect();
    if !rows.is_empty() {
        b.push(Block::Heading(3, catalog.tr("report-by-party")));
        b.push(table(
            &[
                catalog.tr("responsible"),
                catalog.tr("goals"),
                catalog.tr("claims"),
            ],
            rows,
        ));
    }
}

/// Management summary (RPT-09): how many elements and steps each exclusion
/// reason removes. Counts the whole project, like the excluded list.
fn summary_excluded(b: &mut Vec<Block>, project: &Project, catalog: &Catalog) {
    let mut by_reason = std::collections::BTreeMap::<String, usize>::new();
    for (_, reason) in crate::exclusion::excluded_entries_in(project, catalog) {
        *by_reason.entry(reason).or_default() += 1;
    }
    if !by_reason.is_empty() {
        b.push(Block::Heading(3, catalog.tr("report-excluded-by-reason")));
        b.push(table(
            &[
                catalog.tr("report-excluded-reason"),
                catalog.tr("report-excluded-count"),
            ],
            by_reason
                .into_iter()
                .map(|(reason, n)| vec![reason, n.to_string()])
                .collect(),
        ));
    }
}

// ---- the builder ----------------------------------------------------------

/// The report as blocks for one language. Sections and filters come from the
/// profile; the numbers of the sections stay fixed (1 to 9) so a disabled
/// section leaves a gap instead of renumbering the ones after it.
#[allow(clippy::too_many_lines)]
fn build(ws: &Workspace, ctx: &ReportContext, opts: &ReportOptions, lang: Language) -> Vec<Block> {
    use Block::{Heading, Paragraph};
    let catalog = Catalog::load(lang);
    let profile = &opts.profile;
    let sections = profile.sections;
    let project = ws.project();
    let m = project.methodology();
    catalog.speak(m);
    let names = m.element_names_for_lang(lang.code());
    let vocab = pages::vocabulary_for_lang(m, lang.code());
    let meth_line = methodology_line(project, &catalog);
    let view = crate::systems::view_of_names(project, &profile.filters.systems);
    let scope = Scope::new(project, &view);
    let mut b: Vec<Block> = Vec::new();

    // ---- cover (RPT-04) ----
    if sections.cover {
        b.push(Heading(
            1,
            catalog.tr_with("report-title", &[("project", &ctx.project)]),
        ));
        b.push(Paragraph(
            catalog.tr_with(
                "report-subtitle",
                &[
                    ("methodology", &meth_line),
                    ("seq", &ctx.seq.to_string()),
                    ("engine", aegis_model::ENGINE_VERSION),
                ],
            ),
            Style::Muted,
        ));
        if ctx.unsaved {
            b.push(Paragraph(catalog.tr("draft-warning"), Style::Draft));
        }
        let branding = &profile.branding;
        let mut cover = vec![
            vec![
                catalog.tr("document-id"),
                if branding.document_id.is_empty() {
                    "—".to_owned()
                } else {
                    branding.document_id.clone()
                },
            ],
            vec![
                catalog.tr("classification"),
                branding.classification.label(&catalog),
            ],
            vec![catalog.tr("date"), format_ms_lang(ctx.now_ms, lang)],
            vec![catalog.tr("methodology"), meth_line],
            vec![
                catalog.tr("report-engine"),
                catalog.tr_with(
                    "report-engine-value",
                    &[
                        ("version", aegis_model::ENGINE_VERSION),
                        (
                            "semantics",
                            &aegis_model::ENGINE_SEMANTICS_VERSION.to_string(),
                        ),
                    ],
                ),
            ],
            vec![
                catalog.tr("report-pack"),
                project
                    .methodology_pin()
                    .map_or_else(|| catalog.tr("report-pack-unpinned"), str::to_owned),
            ],
        ];
        if project.elements(ElementKind::System).next().is_some() {
            let shown = if view.is_all() {
                catalog.tr("report-all-systems")
            } else {
                crate::systems::view_names(project, &view).join(", ")
            };
            cover.push(vec![catalog.tr("report-systems"), shown]);
        }
        if project.conditions().next().is_some() {
            let total = project.conditions().count();
            let present = project.conditions().filter(|(_, _, c)| c.present()).count();
            let absent: Vec<&str> = project
                .conditions()
                .filter(|(_, _, c)| !c.present())
                .map(|(_, _, c)| c.name())
                .collect();
            cover.push(vec![
                catalog.tr("report-configuration"),
                catalog.tr_with(
                    "report-configuration-value",
                    &[
                        ("present", &present.to_string()),
                        ("total", &total.to_string()),
                    ],
                ),
            ]);
            if !absent.is_empty() {
                cover.push(vec![
                    catalog.tr("report-absent-conditions"),
                    absent.join(", "),
                ]);
            }
        }
        if project.assumptions().next().is_some() {
            let total = project.assumptions().count();
            let holding = project.assumptions().filter(|(_, _, a)| a.holds()).count();
            cover.push(vec![
                catalog.tr("report-assumptions"),
                catalog.tr_with(
                    "report-assumptions-value",
                    &[
                        ("holding", &holding.to_string()),
                        ("total", &total.to_string()),
                    ],
                ),
            ]);
        }
        if !project.attack_filter().is_default() {
            cover.push(vec![
                catalog.tr("report-attacker-profile"),
                attacker_profile_cover_summary(project, &catalog),
            ]);
        }
        b.push(table(&[catalog.tr("field"), catalog.tr("value")], cover));
        if !branding.approvers.is_empty() {
            b.push(Heading(3, catalog.tr("approvers")));
            b.push(Paragraph(branding.approvers.join(", "), Style::Normal));
        }
        if !branding.revisions.is_empty() {
            b.push(Heading(3, catalog.tr("revision")));
            b.push(table(
                &[
                    catalog.tr("revision"),
                    catalog.tr("date"),
                    catalog.tr("description"),
                ],
                branding
                    .revisions
                    .iter()
                    .map(|r| vec![r.revision.clone(), r.date.clone(), r.description.clone()])
                    .collect(),
            ));
        }
        if let Some(logo) = &branding.logo {
            b.push(Block::Image(Image {
                media_type: logo_media_type(logo),
                bytes: logo.clone(),
                alt: ctx.project.clone(),
                logo: true,
            }));
        }
    }

    if sections.notes
        && let Some(notes) = description_of(ws, ElementRef::Project, lang)
    {
        b.push(Heading(2, catalog.tr("project-notes")));
        b.extend(markdown::blocks(&notes));
    }

    if sections.notes {
        for (kind, heading) in [
            (ElementKind::Term, "section-glossary"),
            (ElementKind::Document, "section-documents"),
        ] {
            let (headers, rows) = pages::project_list(ws, kind);
            if !rows.is_empty() {
                b.push(Heading(2, catalog.tr(heading)));
                b.push(table(&headers.map(|id| catalog.tr(id)), rows));
            }
        }
    }

    let figures: Vec<&FigureAttachment> = profile
        .figures
        .iter()
        .filter(|f| crate::systems::figure_shows(project, &scope, &f.target))
        .collect();
    if sections.figures && !figures.is_empty() {
        b.push(Heading(2, catalog.tr("section-figures")));
        b.push(table(
            &[
                catalog.tr("caption"),
                catalog.tr("target"),
                catalog.tr("format"),
                catalog.tr("dimensions"),
            ],
            figures
                .iter()
                .map(|f| {
                    vec![
                        if f.caption.is_empty() {
                            f.figure_id.clone()
                        } else {
                            f.caption.clone()
                        },
                        if f.target.is_empty() {
                            "project".to_owned()
                        } else {
                            f.target.clone()
                        },
                        f.media_type.clone(),
                        format!("{}x{}", f.width_px, f.height_px),
                    ]
                })
                .collect(),
        ));
        push_target_figures(&mut b, &profile.figures, ElementRef::Project);
    }

    let comp_assets = component_assets(ws, &profile.filters);
    let filtered = matching_threats(ws, &profile.filters, comp_assets.as_ref(), &scope);
    let filter_on = has_filter(&profile.filters) || scope.is_on();

    // ---- executive summary ----
    if sections.executive_summary {
        let ov = pages::overview_words(ws, &view, &catalog);
        b.push(Heading(2, catalog.tr("section-executive-summary")));
        let above: usize = ov.residual.iter().take(2).map(|c| c.count).sum();
        let (threats, assets) = if scope.is_on() {
            let u = scope.usage();
            let shown = |s: aegis_model::SystemSet| scope.shows(|_| Some(s));
            (
                project
                    .threat_scenarios()
                    .filter(|(i, _, _)| shown(u.threat(*i)))
                    .count(),
                project
                    .assets()
                    .filter(|(i, _, _)| shown(u.asset(*i)))
                    .count(),
            )
        } else {
            (project.threat_scenario_count(), project.asset_count())
        };
        let threats = threats.to_string();
        let threats_label = names.threat_scenario.plural.to_lowercase();
        let assets = assets.to_string();
        let assets_label = names.asset.plural.to_lowercase();
        let above = above.to_string();
        let threat_singular = names.threat_scenario.singular.to_lowercase();
        let errors = ov.errors.to_string();
        let warnings = ov.warnings.to_string();
        b.push(Paragraph(
            catalog.tr_with(
                "summary-counts",
                &[
                    ("threats", threats.as_str()),
                    ("threats_label", threats_label.as_str()),
                    ("assets", assets.as_str()),
                    ("assets_label", assets_label.as_str()),
                    ("above", above.as_str()),
                    ("threat_singular", threat_singular.as_str()),
                    ("errors", errors.as_str()),
                    ("warnings", warnings.as_str()),
                ],
            ),
            Style::Normal,
        ));
        b.push(Heading(3, catalog.tr("risks-by-level")));
        b.push(table(
            &[
                catalog.tr("risk-level"),
                catalog.tr("before-controls"),
                catalog.tr("after-controls"),
            ],
            ov.inherent
                .iter()
                .zip(&ov.residual)
                .map(|(a, c)| vec![a.label.clone(), a.count.to_string(), c.count.to_string()])
                .collect(),
        ));
        b.push(Heading(3, catalog.tr("highest-risks")));
        let top: Vec<RiskRow> = ov
            .top
            .into_iter()
            .filter(|r| {
                !filter_on
                    || (row_matches(r, &profile.filters, comp_assets.as_ref())
                        && threat_shows(project, &scope, r.id))
            })
            .collect();
        b.push(risk_rows_block(&catalog, &top));
        summary_by_party(&mut b, ws, &scope, &catalog);
        summary_excluded(&mut b, project, &catalog);
    }

    // ---- item definition (ARC-02, job 074; description and scope ARC-05) ----
    let item_description = description_of(ws, ElementRef::ItemDescription, lang);
    let item_scope = description_of(ws, ElementRef::ItemScope, lang);
    let item_elements = project.component_count() > 0
        || project.interface_count() > 0
        || project.data_flow_count() > 0
        || project.trust_boundary_count() > 0
        || project.element_count(ElementKind::Function) > 0;
    let item_text = item_description.is_some() || item_scope.is_some();
    if sections.item_definition && (item_elements || item_text) {
        b.push(Heading(2, catalog.tr("section-item-definition")));
        for (key, text) in [
            ("item-description", &item_description),
            ("item-scope", &item_scope),
        ] {
            if let Some(text) = text {
                b.push(Heading(3, catalog.tr(key)));
                b.extend(markdown::blocks(text));
            }
        }
    }
    if sections.item_definition && item_elements {
        if let Some(diagram) = super::arch_figure::arch_figure(project, &scope, &catalog) {
            b.push(Block::Figure(diagram));
        }
        b.push(Heading(3, names.component.plural.to_string()));
        let mut comp_rows = pages::component_rows(ws);
        comp_rows.retain(|r| scope.shows(|u| Some(u.component(project.component_idx(&r.id)?))));
        b.push(table(
            &[
                names.component.singular.to_string(),
                catalog.tr("parent"),
                names.interface.plural.to_string(),
                names.asset.plural.to_string(),
            ],
            comp_rows
                .iter()
                .map(|c| {
                    vec![
                        format!("{} · {}", c.visual_id, c.name),
                        c.parent.clone(),
                        c.interfaces.to_string(),
                        c.assets.to_string(),
                    ]
                })
                .collect(),
        ));
        for c in &comp_rows {
            push_target_figures(&mut b, &profile.figures, ElementRef::Component(c.id));
        }

        b.push(Heading(3, names.interface.plural.to_string()));
        let mut iface_rows = pages::interface_rows(ws);
        iface_rows.retain(|r| scope.shows(|u| Some(u.interface(project.interface_idx(&r.id)?))));
        b.push(table(
            &[
                names.interface.singular.to_string(),
                names.component.singular.to_string(),
                catalog.tr("kind"),
                names.data_flow.plural.to_string(),
            ],
            iface_rows
                .iter()
                .map(|i| {
                    vec![
                        format!("{} · {}", i.visual_id, i.name),
                        i.component.clone(),
                        i.kind.clone(),
                        i.flows.to_string(),
                    ]
                })
                .collect(),
        ));
        for i in &iface_rows {
            push_target_figures(&mut b, &profile.figures, ElementRef::Interface(i.id));
        }

        b.push(Heading(3, names.data_flow.plural.to_string()));
        let mut df_rows = pages::data_flow_rows(ws);
        df_rows.retain(|r| scope.shows(|u| Some(u.data_flow(project.data_flow_idx(&r.id)?))));
        b.push(table(
            &[
                names.data_flow.singular.to_string(),
                catalog.tr("from-interface"),
                catalog.tr("to-interface"),
                names.interface.singular.to_string(),
            ],
            df_rows
                .iter()
                .map(|df| {
                    vec![
                        format!("{} · {}", df.visual_id, df.name),
                        df.from.clone(),
                        df.to.clone(),
                        df.interface.clone(),
                    ]
                })
                .collect(),
        ));
        for df in &df_rows {
            push_target_figures(&mut b, &profile.figures, ElementRef::DataFlow(df.id));
        }

        b.push(Heading(3, names.trust_boundary.plural.to_string()));
        let mut tb_rows = pages::trust_boundary_rows(ws);
        tb_rows.retain(|r| {
            scope.shows(|u| Some(u.trust_boundary(project.trust_boundary_idx(&r.id)?)))
        });
        b.push(table(
            &[
                names.trust_boundary.singular.to_string(),
                catalog.tr("members"),
            ],
            tb_rows
                .iter()
                .map(|tb| {
                    vec![
                        format!("{} · {}", tb.visual_id, tb.name),
                        tb.members.to_string(),
                    ]
                })
                .collect(),
        ));
        for tb in &tb_rows {
            push_target_figures(&mut b, &profile.figures, ElementRef::TrustBoundary(tb.id));
        }

        if project.element_count(ElementKind::Function) > 0 {
            let (heading, col_fn, col_impl) = if lang == Language::Ja {
                ("機能", "機能", "実装コンポーネント")
            } else {
                ("Functions", "Function", "Implemented by")
            };
            b.push(Heading(3, heading.to_owned()));
            let fn_rows: Vec<Vec<String>> = project
                .elements(ElementKind::Function)
                .map(|(id, f)| {
                    let vis = project.element_visual_id(id).unwrap_or_default();
                    let comps: Vec<&str> = f
                        .links()
                        .iter()
                        .filter_map(|t| match t {
                            aegis_model::LinkTarget::Component(cid) => project
                                .component_idx(cid)
                                .and_then(|i| project.component(i))
                                .map(|c| c.name()),
                            _ => None,
                        })
                        .collect();
                    vec![
                        format!("{vis} · {}", f.name()),
                        if comps.is_empty() {
                            "—".to_owned()
                        } else {
                            comps.join(", ")
                        },
                    ]
                })
                .collect();
            b.push(table(&[col_fn.to_owned(), col_impl.to_owned()], fn_rows));
        }
        let mut settings = pages::applied_settings(ws, lang.code());
        settings.retain(|s| {
            scope.shows(|u| match s.target {
                ItemRef::Component(id) => Some(u.component(project.component_idx(&id)?)),
                ItemRef::Interface(id) => Some(u.interface(project.interface_idx(&id)?)),
            })
        });
        if !settings.is_empty() {
            b.push(Heading(3, catalog.tr("security-settings")));
            b.push(Paragraph(
                catalog.tr("security-settings-note"),
                Style::Muted,
            ));
            b.push(table(
                &[
                    catalog.tr("applied-to"),
                    catalog.tr("setting"),
                    catalog.tr("rules"),
                ],
                settings
                    .into_iter()
                    .map(|s| {
                        vec![
                            format!("{} · {}", s.target_visual_id, s.target_label),
                            format!("{} · {}", s.control_visual_id, s.name),
                            s.rules,
                        ]
                    })
                    .collect(),
            ));
        }
        desc_list(
            &mut b,
            &section_descriptions(ws, Described::Item, lang),
            &catalog,
        );
    }

    // ---- assets ----
    if sections.assets {
        b.push(Heading(2, format!("2. {}", names.asset.plural)));
        let mut headers: Vec<String> = vec![names.asset.singular.to_string()];
        headers.extend(vocab.properties.iter().cloned());
        headers.push(catalog.tr("threats"));
        let asset_rows: Vec<_> = pages::asset_rows(ws)
            .into_iter()
            .filter(|a| {
                asset_matches(&a.name, &profile.filters, comp_assets.as_ref())
                    && scope.shows(|u| Some(u.asset(project.asset_idx(&a.id)?)))
            })
            .collect();
        b.push(table(
            &headers,
            asset_rows
                .iter()
                .map(|a| {
                    let mut row = vec![format!("{} · {}", a.visual_id, a.name)];
                    row.extend(
                        a.properties
                            .iter()
                            .map(|p| if *p { catalog.tr("yes") } else { String::new() }),
                    );
                    row.push(a.threats.to_string());
                    row
                })
                .collect(),
        ));
        for a in &asset_rows {
            push_target_figures(&mut b, &profile.figures, ElementRef::Asset(a.id));
        }
        desc_list(
            &mut b,
            &section_descriptions(ws, Described::Assets, lang),
            &catalog,
        );
    }

    // ---- damage ----
    if sections.damage {
        b.push(Heading(2, format!("3. {}", names.damage_scenario.plural)));
        let mut headers: Vec<String> = vec![names.damage_scenario.singular.to_string()];
        headers.extend(vocab.impact_categories.iter().map(|c| c.label.clone()));
        headers.push(catalog.tr("rationale"));
        headers.push(catalog.tr("threats"));
        b.push(table(
            &headers,
            pages::damage_rows(ws)
                .into_iter()
                .filter(|d| scope.shows(|u| Some(u.damage(project.damage_scenario_idx(&d.id)?))))
                .map(|d| {
                    let rationale = project
                        .damage_scenario_idx(&d.id)
                        .and_then(|i| project.damage_scenario(i))
                        .map_or_else(String::new, |x| x.impact_rationale().to_owned());
                    let mut row = vec![format!("{} · {}", d.visual_id, d.name)];
                    for (i, level) in d.impacts.iter().enumerate() {
                        row.push(
                            level
                                .and_then(|l| {
                                    vocab.impact_categories.get(i).and_then(|c| c.levels.get(l))
                                })
                                .cloned()
                                .unwrap_or_default(),
                        );
                    }
                    row.push(rationale);
                    row.push(d.threats.to_string());
                    row
                })
                .collect(),
        ));
        desc_list(
            &mut b,
            &section_descriptions(ws, Described::Damage, lang),
            &catalog,
        );
    }

    // ---- threats ----
    if sections.threats {
        b.push(Heading(2, format!("4. {}", names.threat_scenario.plural)));
        for (_, id, _) in project.threat_scenarios() {
            if filter_on && !filtered.contains(&id) {
                continue;
            }
            let Some(t) = pages::threat_detail_in(ws, id, &catalog) else {
                continue;
            };
            b.push(Heading(3, format!("{} · {}", t.visual_id, t.name)));
            if let Some(text) = description_of(ws, ElementRef::Threat(id), lang) {
                b.extend(markdown::blocks(&text));
            }
            let damages: Vec<String> = t
                .damages
                .iter()
                .filter(|d| d.linked)
                .map(|d| format!("{} · {}", d.visual_id, d.name))
                .collect();
            let asset_cell = if t.asset_visual_id.is_empty() {
                t.asset_name.clone()
            } else {
                format!("{} · {}", t.asset_visual_id, t.asset_name)
            };
            b.push(table(
                &[catalog.tr("field"), catalog.tr("value")],
                vec![
                    vec![names.asset.singular.to_string(), asset_cell],
                    vec![
                        catalog.tr("category"),
                        vocab
                            .threat_categories
                            .get(t.category)
                            .cloned()
                            .unwrap_or_default(),
                    ],
                    vec![catalog.tr("catalog-references"), t.catalog_refs.join(", ")],
                    vec![names.damage_scenario.plural.to_string(), damages.join(", ")],
                    vec![
                        names.feasibility.to_string(),
                        t.feasibility
                            .clone()
                            .unwrap_or_else(|| catalog.tr("not-rated")),
                    ],
                    vec![
                        catalog.tr("feasibility-rationale"),
                        t.feasibility_rationale.clone(),
                    ],
                    vec![
                        catalog.tr("scales"),
                        match t.scales {
                            Some(true) => catalog.tr("yes"),
                            Some(false) => catalog.tr("no"),
                            None => catalog.tr("not-rated"),
                        },
                    ],
                    vec![catalog.tr("scaling-reason"), t.scaling_reason.clone()],
                    vec![
                        catalog.tr("risk-before-controls"),
                        risk_cell_text(&catalog, t.inherent.as_ref()),
                    ],
                    vec![
                        catalog.tr("risk-after-controls"),
                        risk_cell_text(&catalog, t.residual.as_ref()),
                    ],
                    vec![
                        catalog.tr("treatment"),
                        t.treatment
                            .and_then(|i| TREATMENTS.get(i))
                            .map(|x| treatment_label(*x, &catalog))
                            .unwrap_or_default(),
                    ],
                ],
            ));
            for line in &t.why {
                b.push(Paragraph(line.clone(), Style::Muted));
            }
            push_target_figures(&mut b, &profile.figures, ElementRef::Threat(id));
        }
        // Misuse cases (FND-13); in a system view, those of its threats.
        let misuse: Vec<Vec<String>> = pages::misuse_rows(ws)
            .into_iter()
            .filter(|(_, threats)| {
                !scope.is_on() || threats.iter().any(|&t| threat_shows(project, &scope, t))
            })
            .map(|(name, mut threats)| {
                threats.retain(|&t| threat_shows(project, &scope, t));
                vec![name, pages::threat_ids_text(project, &threats)]
            })
            .collect();
        if !misuse.is_empty() {
            b.push(Heading(3, catalog.tr("misuse-cases")));
            b.push(table(
                &[
                    catalog.tr("misuse-case"),
                    names.threat_scenario.plural.to_string(),
                ],
                misuse,
            ));
        }
    }

    // ---- attack trees ----
    if sections.attack_trees {
        b.push(Heading(2, format!("5. {}", names.attack_tree.plural)));
        let mut trees = pages::tree_rows(ws);
        trees.retain(|r| scope.shows(|u| Some(u.tree(project.attack_tree_idx(&r.id)?))));
        if trees.is_empty() {
            b.push(Paragraph(catalog.tr("none"), Style::Muted));
        }
        for row in trees {
            b.push(Heading(3, format!("{} · {}", row.visual_id, row.title)));
            if let Some(text) = description_of(ws, ElementRef::Tree(row.id), lang) {
                b.extend(markdown::blocks(&text));
            }
            let nodes = row.nodes.to_string();
            let threats_name = if row.threats.is_empty() {
                catalog.tr("none-lowercase")
            } else {
                row.threats.clone()
            };
            b.push(Paragraph(
                catalog.tr_with(
                    "tree-summary",
                    &[
                        ("nodes", nodes.as_str()),
                        ("feasibility", row.feasibility.as_str()),
                        ("threats_plural", names.threat_scenario.plural.as_ref()),
                        ("threats", threats_name.as_str()),
                    ],
                ),
                Style::Muted,
            ));
            if let Some(figure) = tree_figure(ws, row.id, &catalog) {
                b.push(Block::Figure(figure));
            }
            if let Some(outline) = project
                .attack_tree_idx(&row.id)
                .and_then(|i| to_outline_referenced(project, i))
            {
                b.push(Block::Preformatted(outline));
            }
            // The steps that name what they go through or an attack type
            // (job 122c), so a client reads which ratings depend on which
            // part of the item.
            let linked: Vec<Vec<String>> = project
                .attack_tree_idx(&row.id)
                .map(|i| crate::view::tree_steps(project, i))
                .unwrap_or_default()
                .into_iter()
                .filter(|s| s.through.is_some() || s.attack_type.is_some())
                .map(|s| {
                    vec![
                        s.step,
                        s.through.unwrap_or_default(),
                        s.attack_type.unwrap_or_default(),
                    ]
                })
                .collect();
            if !linked.is_empty() {
                b.push(table(
                    &[
                        catalog.tr("attack-step"),
                        catalog.tr("through"),
                        catalog.tr("attack-type"),
                    ],
                    linked,
                ));
            }
            push_target_figures(&mut b, &profile.figures, ElementRef::Tree(row.id));
        }

        // Shared building blocks and where each is used (BLK-05).
        let feasibility = |level: Option<aegis_model::FeasibilityLevel>| {
            level
                .and_then(|level| m.feasibility_levels().position(|(l, _, _)| l == level))
                .and_then(|i| vocab.feasibility.get(i))
                .cloned()
                .unwrap_or_else(|| "—".to_owned())
        };
        let block_row = |id: &str, name: &str, level, used_in: &str| {
            let used_in = if used_in.is_empty() {
                catalog.tr("none-lowercase")
            } else {
                used_in.to_owned()
            };
            vec![format!("{id} · {name}"), feasibility(level), used_in]
        };
        let shared: Vec<Vec<String>> = pages::shared_step_blocks(ws)
            .iter()
            .filter(|s| scope.shows(|u| Some(u.shared_step(s.idx))))
            .map(|s| block_row(&s.visual_id, &s.name, s.feasibility, &s.used_in))
            .collect();
        let fragments: Vec<Vec<String>> = pages::fragment_blocks(ws)
            .iter()
            .filter(|f| scope.shows(|u| Some(u.tree(f.idx))))
            .map(|f| block_row(&f.visual_id, &f.name, f.feasibility, &f.used_in))
            .collect();
        for (title, column, rows) in [
            ("folder-shared-steps", "shared-step", shared),
            ("folder-fragments", "fragment", fragments),
        ] {
            if !rows.is_empty() {
                b.push(Heading(3, catalog.tr(title)));
                b.push(table(
                    &[
                        catalog.tr(column),
                        catalog.tr("feasibility"),
                        catalog.tr("inspector-used-in"),
                    ],
                    rows,
                ));
            }
        }
    }

    // ---- risks ----
    if sections.risks {
        b.push(Heading(2, catalog.tr("section-risks")));
        let rows: Vec<RiskRow> = pages::risk_rows_in(ws, &catalog)
            .into_iter()
            .filter(|r| {
                !filter_on
                    || (row_matches(r, &profile.filters, comp_assets.as_ref())
                        && threat_shows(project, &scope, r.id))
            })
            .collect();
        b.push(risk_rows_block(&catalog, &rows));
    }

    // ---- controls ----
    if sections.controls {
        b.push(Heading(2, format!("7. {}", names.security_control.plural)));
        b.push(table(
            &[
                catalog.tr("control"),
                catalog.tr("property-status"),
                catalog.tr("attack-steps"),
                catalog.tr("goals"),
                catalog.tr("risks-lowered"),
            ],
            pages::control_rows(ws)
                .into_iter()
                .filter(|c| scope.shows(|u| Some(u.control(project.security_control_idx(&c.id)?))))
                .map(|c| {
                    vec![
                        format!("{} · {}", c.visual_id, c.name),
                        control_status_label(c.status, &catalog),
                        c.steps.to_string(),
                        c.goals.to_string(),
                        c.lowers.to_string(),
                    ]
                })
                .collect(),
        ));
        desc_list(
            &mut b,
            &section_descriptions(ws, Described::Controls, lang),
            &catalog,
        );
    }

    // ---- goals and claims ----
    if sections.goals_claims {
        b.push(Heading(2, section_8_heading_lang(names, lang)));
        b.push(Heading(3, catalog.tr("goals")));
        b.push(table(
            &[
                names.cybersecurity_goal.singular.to_string(),
                catalog.tr("control"),
                names.threat_scenario.plural.to_string(),
                catalog.tr("responsible"),
            ],
            pages::goal_rows(ws)
                .into_iter()
                .filter(|g| scope.shows(|u| Some(u.goal(project.cybersecurity_goal_idx(&g.id)?))))
                .map(|g| {
                    vec![
                        format!("{} · {}", g.visual_id, g.name),
                        g.controls.to_string(),
                        g.threats.to_string(),
                        g.responsible.join(", "),
                    ]
                })
                .collect(),
        ));
        desc_list(
            &mut b,
            &section_descriptions(ws, Described::Goals, lang),
            &catalog,
        );
        b.push(Heading(3, catalog.tr("claims")));
        b.push(table(
            &[
                names.cybersecurity_claim.singular.to_string(),
                names.threat_scenario.plural.to_string(),
                catalog.tr("responsible"),
            ],
            pages::claim_rows(ws)
                .into_iter()
                .filter(|c| scope.shows(|u| Some(u.claim(project.cybersecurity_claim_idx(&c.id)?))))
                .map(|c| {
                    vec![
                        format!("{} · {}", c.visual_id, c.name),
                        c.threats.to_string(),
                        c.responsible.join(", "),
                    ]
                })
                .collect(),
        ));
        desc_list(
            &mut b,
            &section_descriptions(ws, Described::Claims, lang),
            &catalog,
        );
    }

    // ---- requirements (TRC-03) ----
    if sections.goals_claims {
        let rows = crate::traceability::requirement_rows(
            ws,
            !scope.is_on(),
            &|s| scope.shows(|u| crate::systems::selection_systems(project, u, s)),
            &catalog,
            lang,
        );
        if !rows.is_empty() {
            b.push(Heading(2, catalog.tr("requirements")));
            b.push(table(
                &crate::traceability::requirement_headers(names, &catalog),
                rows,
            ));
        }
    }

    // ---- security tests (ADR 0080) ----
    if sections.goals_claims {
        let rows = crate::traceability::security_test_rows(
            ws,
            !scope.is_on(),
            &|s| scope.shows(|u| crate::systems::selection_systems(project, u, s)),
            &catalog,
        );
        if !rows.is_empty() {
            b.push(Heading(2, catalog.tr("security-tests")));
            b.push(table(
                &crate::traceability::security_test_headers(&catalog),
                rows,
            ));
        }
    }

    // ---- traceability (TRC-04) ----
    if sections.goals_claims && project.threat_scenario_count() > 0 {
        let trace = crate::traceability::traceability(ws, &|s| {
            scope.shows(|u| crate::systems::selection_systems(project, u, s))
        });
        b.push(Heading(2, catalog.tr("section-traceability")));
        let shows = |s| scope.shows(|u| crate::systems::selection_systems(project, u, s));
        if let Some(graph) = super::trace_figure::trace_figure(ws, &shows, names, &catalog) {
            b.push(Block::Figure(graph));
        }
        let column = (project.element_count(ElementKind::Requirement) > 0)
            .then(|| catalog.tr("requirements"));
        for (headers, rows) in [
            trace.coverage_table(&catalog),
            trace.matrix_table(names, column),
        ] {
            b.push(table(&headers, rows));
        }
    }

    // ---- trace links (TRC-02) ----
    if sections.goals_claims {
        let rows = crate::traceability::trace_link_rows(
            ws,
            !scope.is_on(),
            &|s| scope.shows(|u| crate::systems::selection_systems(project, u, s)),
            &catalog,
            lang,
        );
        if !rows.is_empty() {
            b.push(Heading(2, catalog.tr("section-trace-links")));
            b.push(table(
                &crate::traceability::trace_link_headers(&catalog),
                rows,
            ));
        }
    }

    // ---- external references (TRC-01) ----
    if sections.goals_claims {
        let rows = crate::traceability::external_ref_rows(
            ws,
            !scope.is_on(),
            &|s| scope.shows(|u| crate::systems::selection_systems(project, u, s)),
            &catalog,
        );
        if !rows.is_empty() {
            b.push(Heading(2, catalog.tr("section-external-refs")));
            b.push(table(
                &crate::traceability::external_ref_headers(&catalog),
                rows,
            ));
        }
    }

    // ---- open review notes (REV-03) ----
    if profile.review_notes {
        let rows = crate::traceability::open_note_rows(
            ws,
            &profile.review,
            !scope.is_on(),
            &|s| scope.shows(|u| crate::systems::selection_systems(project, u, s)),
            &catalog,
            lang,
        );
        b.push(Heading(2, catalog.tr("section-review-notes")));
        b.push(table(
            &[
                catalog.tr("external-element"),
                catalog.tr("review-author"),
                catalog.tr("date"),
                catalog.tr("review-note"),
            ],
            rows,
        ));
    }

    // ---- problems ----
    if sections.problems {
        b.push(Heading(2, catalog.tr("section-problems")));
        b.push(table(
            &[catalog.tr("severity"), catalog.tr("problem")],
            pages::problems_in(ws, &catalog)
                .into_iter()
                .filter(|p| {
                    p.target.is_none_or(|t| {
                        scope.shows(|u| crate::systems::selection_systems(project, u, t))
                    })
                })
                .map(|p| {
                    vec![
                        if p.error {
                            catalog.tr("blocking")
                        } else {
                            catalog.tr("warning")
                        },
                        p.text,
                    ]
                })
                .collect(),
        ));
    }

    // ---- configuration and assumptions ----
    let has_conditions = project.conditions().next().is_some();
    let has_assumptions = project.assumptions().next().is_some();
    if has_conditions || has_assumptions {
        b.push(Heading(2, catalog.tr("section-configuration")));
        if has_conditions {
            b.push(Heading(3, catalog.tr("conditions")));
            b.push(table(
                &[
                    catalog.tr("id"),
                    catalog.tr("condition"),
                    catalog.tr("condition-present"),
                ],
                project
                    .conditions()
                    .map(|(idx, _, c)| {
                        vec![
                            project.condition_visual_id(idx).unwrap_or_default(),
                            c.name().to_owned(),
                            catalog.tr(if c.present() { "yes" } else { "no" }),
                        ]
                    })
                    .collect(),
            ));
        }
        b.push(Heading(3, catalog.tr("report-excluded")));
        b.push(table(
            &[
                catalog.tr("report-excluded-item"),
                catalog.tr("report-excluded-reason"),
            ],
            crate::exclusion::excluded_entries_in(project, &catalog)
                .into_iter()
                .map(|(item, reason)| vec![item, reason])
                .collect(),
        ));
        if has_assumptions {
            b.push(Heading(3, catalog.tr("assumptions")));
            let rows = assumption_report_rows(project, &catalog)
                .into_iter()
                .map(|r| vec![r.visual_id, r.name, r.holds, r.claims, r.excludes])
                .collect();
            b.push(table(
                &[
                    catalog.tr("id"),
                    catalog.tr("assumption"),
                    catalog.tr("assumption-holds"),
                    catalog.tr("claims"),
                    catalog.tr("relation-assumption-excludes"),
                ],
                rows,
            ));
            desc_list(
                &mut b,
                &section_descriptions(ws, Described::Assumptions, lang),
                &catalog,
            );
        }
    }

    // ---- method and attacker profile (137c) ----
    if !project.attack_filter().is_default() {
        b.push(Heading(2, catalog.tr("section-method")));
        b.push(Paragraph(
            methodology_line(project, &catalog),
            Style::Normal,
        ));
        b.push(Heading(3, catalog.tr("report-attacker-profile")));
        let (headers, rows) = attacker_profile_table(project, &catalog);
        b.push(table(&headers, rows));
        if !has_conditions && !has_assumptions {
            let excluded = crate::exclusion::excluded_entries_in(project, &catalog);
            if !excluded.is_empty() {
                b.push(Heading(3, catalog.tr("report-excluded")));
                b.push(table(
                    &[
                        catalog.tr("report-excluded-item"),
                        catalog.tr("report-excluded-reason"),
                    ],
                    excluded
                        .into_iter()
                        .map(|(item, reason)| vec![item, reason])
                        .collect(),
                ));
            }
        }
    }

    // ---- comparison with a baseline (RPT-02 filter) ----
    if let Some(baseline) = &opts.baseline_project
        && profile.filters.baseline.is_some()
    {
        b.push(Heading(2, catalog.tr("section-comparison")));
        if let Ok(cmp) = pages::comparison_words(
            baseline,
            profile.filters.baseline.as_deref().unwrap_or("baseline"),
            project,
            &view,
            &catalog,
        ) {
            b.push(Paragraph(cmp.summary, Style::Normal));
            b.push(table(
                &[catalog.tr("field"), catalog.tr("value")],
                cmp.lines
                    .into_iter()
                    .map(|l| vec![l.kind, l.text])
                    .collect(),
            ));
        }
    }

    let inheritance =
        base_inheritance_rows(
            project,
            &scope,
            &catalog,
            |selection, name| match selection {
                Selection::Component(_) | Selection::Interface(_) => sections.item_definition,
                Selection::Asset(_) => {
                    sections.assets && asset_matches(name, &profile.filters, comp_assets.as_ref())
                }
                Selection::Threat(id) => sections.threats && (!filter_on || filtered.contains(&id)),
                Selection::Tree(_) | Selection::TreeNode(..) => sections.attack_trees,
                _ => false,
            },
        );
    if !inheritance.is_empty() {
        b.push(Heading(2, catalog.tr("report-base-inheritance")));
        b.push(table(
            &[
                catalog.tr("id"),
                catalog.tr("report-base-name"),
                catalog.tr("report-base-status"),
            ],
            inheritance,
        ));
    }

    b
}

fn logo_media_type(bytes: &[u8]) -> String {
    if bytes.starts_with(b"\x89PNG") {
        "image/png".to_owned()
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        "image/jpeg".to_owned()
    } else if bytes.iter().take(64).any(|b| *b == b'<') {
        "image/svg+xml".to_owned()
    } else {
        "application/octet-stream".to_owned()
    }
}

/// The report as blocks for the profile's language. Time O(project size).
#[must_use]
pub fn report_doc_with_options(
    ws: &Workspace,
    ctx: &ReportContext,
    opts: &ReportOptions,
) -> ReportDoc {
    build_document(ws, ctx, opts, Vec::new())
}

/// The options for the report in `lang`: a profile names risk levels by the
/// methodology's default labels, so the filter is translated with the rows,
/// and the baseline compared with speaks the same language.
fn localized_options(ws: &Workspace, opts: &ReportOptions, lang: Language) -> ReportOptions {
    let m = ws.project().methodology();
    let mut opts = opts.clone();
    for wanted in &mut opts.profile.filters.risk_levels {
        let level = m
            .risk_levels()
            .map(|(l, _, _)| l)
            .find(|l| m.risk_level_label(*l) == Some(wanted.as_str()));
        if let Some(label) = level.and_then(|l| m.risk_level_label_for_lang(l, lang.code())) {
            label.clone_into(wanted);
        }
    }
    opts.baseline_project = opts
        .baseline_project
        .map(|b| b.in_language(lang.code()).map_or(b, Arc::new));
    opts
}

pub(super) fn evidence_doc(
    ws: &Workspace,
    ctx: &ReportContext,
    opts: &ReportOptions,
    rows: Vec<Vec<String>>,
    catalog: &Catalog,
) -> ReportDoc {
    build_document(
        ws,
        ctx,
        opts,
        vec![
            Block::Heading(2, catalog.tr("evidence-identity")),
            Block::Table {
                headers: vec![catalog.tr("field"), catalog.tr("value")],
                rows,
            },
        ],
    )
}

fn build_document(
    ws: &Workspace,
    ctx: &ReportContext,
    opts: &ReportOptions,
    mut blocks: Vec<Block>,
) -> ReportDoc {
    let languages = opts.languages();
    for (i, lang) in languages.iter().enumerate() {
        if i > 0 && !opts.profile.sections.cover {
            // A bilingual report writes the second language after the first;
            // when the cover section is disabled, add a title heading for the
            // second language (`sections.cover` already starts with a Heading(1)).
            blocks.push(Block::Heading(
                1,
                format!("{} — {}", ctx.project, lang.display_name()),
            ));
        }
        // Every label the rows below ask the methodology for is then in the
        // report's language.
        match ws.in_language(lang.code()) {
            Some(local) => {
                let opts = localized_options(ws, opts, *lang);
                blocks.extend(build(&local, ctx, &opts, *lang));
            }
            None => blocks.extend(build(ws, ctx, opts, *lang)),
        }
    }
    let first = Catalog::load(languages[0]);
    ReportDoc {
        title: first.tr_with("report-title", &[("project", &ctx.project)]),
        watermark: report_watermark(
            ctx,
            opts.profile.branding.classification,
            &first,
            languages[0],
        ),
        language: languages[0].code().to_owned(),
        blocks,
    }
}

/// The report as blocks, with every section and no filters (the default
/// profile). The sections and their order are those of
/// [`report_html`](super::report_html); a test keeps them equal.
#[must_use]
pub fn report_doc(ws: &Workspace, ctx: &ReportContext) -> ReportDoc {
    report_doc_with_options(ws, ctx, &ReportOptions::default())
}

#[cfg(test)]
mod tests {
    use super::*;
    use aegis_model::{AssumptionId, Methodology, Op, Provenance};

    #[test]
    fn assumption_only_doc_renders_across_en_ja_and_pseudo() {
        let mut ws = Workspace::empty(Arc::new(Methodology::iso21434_r155().expect("builtin")));
        let p = Provenance::human("tester", 1);
        let (a0, a1) = (AssumptionId::new_v7(), AssumptionId::new_v7());
        let ops = vec![
            Op::AddAssumption {
                id: a0,
                name: "No JTAG".into(),
                holds: true,
                provenance: p.clone(),
            },
            Op::AddAssumption {
                id: a1,
                name: "Sealed".into(),
                holds: false,
                provenance: p.clone(),
            },
            Op::SetDescription {
                target: ElementRef::Assumption(a0),
                text: "Fuses blown".into(),
                provenance: p,
            },
        ];
        ws.apply(ops, crate::workspace::Origin::Edit)
            .expect("setup");
        let ctx = ReportContext {
            project: "Brake".into(),
            user: "tester".into(),
            now_ms: 1_792_956_600_000,
            seq: 1,
            unsaved: false,
            community: false,
        };
        for lang in [Language::En, Language::Ja, Language::Pseudo] {
            let cat = Catalog::load(lang);
            let blocks = build(&ws, &ctx, &ReportOptions::default(), lang);
            let expected = cat.tr_with(
                "report-assumptions-value",
                &[("holding", "1"), ("total", "2")],
            );
            assert!(blocks.iter().any(|b| matches!(b, Block::Table { rows, .. } if rows.contains(&vec![cat.tr("report-assumptions"), expected.clone()]))));
            assert!(
                blocks
                    .iter()
                    .any(|b| matches!(b, Block::Heading(3, t) if t == &cat.tr("assumptions")))
            );
            assert!(
                !blocks
                    .iter()
                    .any(|b| matches!(b, Block::Heading(3, t) if t == &cat.tr("conditions")))
            );
            assert!(
                blocks
                    .iter()
                    .any(|b| matches!(b, Block::Paragraph(t, Style::Normal) if t == "Fuses blown"))
            );
        }
    }
}
