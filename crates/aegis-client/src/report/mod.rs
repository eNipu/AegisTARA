//! Reports and exports (jobs 041, 050, 070 to 072; ADRs 0037, 0044, 0056).
//!
//! One document model, [`ReportDoc`], feeds every export so HTML, PDF and
//! XLSX cannot drift apart (RPT-01). [`doc::report_doc`] turns the analysis
//! into blocks once; the renderers in this module turn the blocks into a
//! file. The risk register CSV and the attack-tree SVG stay beside them.
//!
//! A [`ReportProfile`](profile::ReportProfile) selects sections, filters
//! (risk level, asset, baseline), language and branding (logo, document ID,
//! revision history, approvers, classification), and is recorded in the
//! export audit event (RPT-02 to RPT-04).
//!
//! Output is deterministic (P4): the same project, profile, user and time
//! give the same bytes. Building a report is O(project size); it runs on the
//! blocking pool (R5).

mod arch_figure;
mod csv;
pub mod doc;
mod docx;
pub mod headless;
mod html;
pub(crate) mod markdown;
pub mod pdf;
mod picture;
pub mod preview;
pub mod profile;
mod test_plan;
mod trace_figure;
pub mod xlsx;

pub use csv::{risk_register_csv, tree_svg};
pub use doc::{Block, Figure, Image, Panel, ReportDoc, Style, report_doc, report_doc_with_options};
pub use docx::report_docx;
pub use html::{report_html, report_html_with_options};
pub use pdf::{MAX_PAGES, PdfError, report_pdf, report_pdf_with_options};
pub use profile::{
    Classification, FigureAttachment, ReportBranding, ReportFilters, ReportLanguage, ReportOptions,
    ReportProfile, ReportSections, RevisionEntry,
};
pub use trace_figure::{ScreenGraph, screen_graph};
pub use xlsx::{
    report_workbook_xlsx, report_workbook_xlsx_in, report_workbook_xlsx_with_figures,
    risk_register_xlsx,
};

use crate::phrase::{Explain, Phrase};
use crate::time::format_ms;
use crate::versions::VersionIdentity;
use crate::workspace::Workspace;

/// What to export.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ExportKind {
    /// The HTML TARA report.
    Report,
    /// The TARA report as a PDF file.
    ReportPdf,
    /// The TARA report as a DOCX document.
    ReportDocx,
    /// The TARA report as an XLSX workbook.
    ReportXlsx,
    /// The CSV risk register.
    RiskRegister,
    /// What a tester should try, as an XLSX workbook the import of findings
    /// reads again.
    TestPlan,
    /// The SVG of the tree on the canvas.
    TreeSvg,
}

impl ExportKind {
    /// The name the server's event log records.
    #[must_use]
    pub fn audit_name(self) -> &'static str {
        match self {
            ExportKind::Report => "html-report",
            ExportKind::ReportPdf => "pdf-report",
            ExportKind::ReportDocx => "docx-report",
            ExportKind::ReportXlsx => "xlsx-report",
            ExportKind::RiskRegister => "csv-risk-register",
            ExportKind::TestPlan => "xlsx-test-plan",
            ExportKind::TreeSvg => "svg-attack-tree",
        }
    }

    /// The file extension.
    #[must_use]
    pub fn extension(self) -> &'static str {
        match self {
            ExportKind::Report => "html",
            ExportKind::ReportPdf => "pdf",
            ExportKind::ReportDocx => "docx",
            ExportKind::ReportXlsx | ExportKind::TestPlan => "xlsx",
            ExportKind::RiskRegister => "csv",
            ExportKind::TreeSvg => "svg",
        }
    }
}

/// The saved or confirmed revision the caller is exporting as evidence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EvidenceRevision {
    /// A locally saved project snapshot.
    LocalSaved,
    /// A server-confirmed sequence number.
    ServerConfirmed(u64),
}

/// Exports evidence for a saved or confirmed project and an explicit system scope.
///
/// # Errors
/// Refuses draft content, unconfirmed server revisions, unknown system selections,
/// and tree SVG. Also returns snapshot or PDF rendering errors.
pub fn export_evidence_bytes(
    ws: &Workspace,
    kind: ExportKind,
    ctx: &ReportContext,
    opts: &ReportOptions,
    revision: EvidenceRevision,
) -> Result<Vec<u8>, Phrase> {
    use crate::systems::{missing_system_names, view_names, view_of_names};

    if ctx.unsaved {
        return Err("Evidence requires a saved or confirmed revision".into());
    }
    if kind == ExportKind::TreeSvg {
        return Err("Tree SVG does not support evidence exports".into());
    }
    if let EvidenceRevision::ServerConfirmed(seq) = revision
        && (seq != ws.confirmed_seq() || seq != ctx.seq || ws.pending_batches() != 0)
    {
        return Err("Evidence requires the workspace's confirmed server sequence".into());
    }

    let project = ws.project();
    let requested = &opts.profile.filters.systems;
    let view = view_of_names(project, requested);
    let missing = missing_system_names(project, requested);
    if !requested.is_empty() && (view.is_all() || !missing.is_empty()) {
        // The names themselves stay out of the error (rule R6).
        return Err("The project has no system with a name the evidence asks for".into());
    }

    // The register is a data file and stays English.
    let lang = match kind {
        ExportKind::RiskRegister => crate::i18n::Language::En,
        _ => opts.languages().first().copied().unwrap_or_default(),
    };
    let words = crate::i18n::shared(lang);
    let (label, value) = match revision {
        EvidenceRevision::LocalSaved => (
            "evidence-saved",
            project.snapshot_digest().map_err(|e| e.phrase())?,
        ),
        EvidenceRevision::ServerConfirmed(seq) => ("evidence-confirmed", seq.to_string()),
    };
    let identity = VersionIdentity::of(project.methodology());
    let mut rows = vec![
        vec![words.tr(label), value],
        vec![
            words.tr("evidence-methodology-key"),
            identity.methodology_key,
        ],
        vec![
            words.tr("evidence-methodology-version"),
            identity.methodology_version,
        ],
        vec![
            words.tr("evidence-methodology-digest"),
            identity.methodology_digest,
        ],
        vec![
            words.tr("evidence-methodology-pin"),
            project
                .methodology_pin()
                .map_or_else(|| words.tr("report-pack-unpinned"), str::to_owned),
        ],
        vec![words.tr("evidence-engine-version"), identity.engine_version],
        vec![
            words.tr("evidence-engine-semantics"),
            identity.engine_semantics.to_string(),
        ],
    ];
    if view.is_all() {
        rows.push(vec![
            words.tr("evidence-scope"),
            words.tr("evidence-whole-project"),
        ]);
    } else {
        rows.extend(
            view_names(project, &view)
                .into_iter()
                .map(|name| vec![words.tr("evidence-system"), name]),
        );
    }

    match kind {
        ExportKind::Report => {
            Ok(html::render_html(&doc::evidence_doc(ws, ctx, opts, rows, &words)).into_bytes())
        }
        ExportKind::ReportPdf => {
            pdf::render_pdf(&doc::evidence_doc(ws, ctx, opts, rows, &words), ctx)
                .map_err(|e| e.phrase())
        }
        ExportKind::ReportDocx => Ok(docx::report_docx(&doc::evidence_doc(
            ws, ctx, opts, rows, &words,
        ))?),
        ExportKind::ReportXlsx => Ok(workbook(ws, ctx, opts, &view, Some(rows))),
        ExportKind::TestPlan => Ok(test_plan(ws, opts, &view, Some(rows))),
        ExportKind::RiskRegister => Ok(csv::evidence_csv(ws, ctx, &view, &rows).into_bytes()),
        ExportKind::TreeSvg => Err("Tree SVG does not support evidence exports".into()),
    }
}

/// The workbook in the profile's language. A bilingual profile gets the
/// English one: a workbook has one header row, and the import reads both.
fn workbook(
    ws: &Workspace,
    ctx: &ReportContext,
    opts: &ReportOptions,
    view: &crate::systems::SystemView,
    evidence: Option<Vec<Vec<String>>>,
) -> Vec<u8> {
    let lang = opts.languages().first().copied().unwrap_or_default();
    let words = crate::i18n::shared(lang);
    let note = ctx.community.then(|| words.tr("report-community"));
    let local = ws.in_language(lang.code());
    xlsx::workbook_xlsx(
        local.as_ref().unwrap_or(ws),
        &opts.profile.figures,
        view,
        &words,
        note.as_deref(),
        evidence,
    )
}

/// The test plan in the profile's (first) language.
fn test_plan(
    ws: &Workspace,
    opts: &ReportOptions,
    view: &crate::systems::SystemView,
    evidence: Option<Vec<Vec<String>>>,
) -> Vec<u8> {
    let lang = opts.languages().first().copied().unwrap_or_default();
    let local = ws.in_language(lang.code());
    let words = crate::i18n::shared(lang);
    xlsx::test_plan_xlsx(local.as_ref().unwrap_or(ws), view, &words, evidence)
}

/// Builds the file of one export. `tree` and `residual` pick what
/// [`ExportKind::TreeSvg`] draws; the other kinds ignore them.
///
/// Time O(project size); run it on the blocking pool (R5).
///
/// # Errors
///
/// The PDF builder's message, or that there is nothing to export.
pub fn export_report_bytes(
    ws: &Workspace,
    kind: ExportKind,
    ctx: &ReportContext,
    opts: &ReportOptions,
    tree: Option<aegis_model::TreeId>,
    residual: bool,
) -> Result<Vec<u8>, Phrase> {
    export_bytes(ws, kind, ctx, opts, tree, residual)
}

/// Builds the file of one export. `tree` and `residual` pick what
/// [`ExportKind::TreeSvg`] draws; the other kinds ignore them.
///
/// Time O(project size); run it on the blocking pool (R5).
///
/// # Errors
///
/// The PDF builder's message, or that there is nothing to export.
pub(crate) fn export_bytes(
    ws: &Workspace,
    kind: ExportKind,
    ctx: &ReportContext,
    opts: &ReportOptions,
    tree: Option<aegis_model::TreeId>,
    residual: bool,
) -> Result<Vec<u8>, Phrase> {
    match kind {
        ExportKind::Report => Some(report_html_with_options(ws, ctx, opts).into_bytes()),
        ExportKind::ReportPdf => {
            Some(report_pdf_with_options(ws, ctx, opts).map_err(|e| e.phrase())?)
        }
        ExportKind::ReportDocx => Some(report_docx(&doc::report_doc_with_options(ws, ctx, opts))?),
        ExportKind::ReportXlsx => {
            let systems = &opts.profile.filters.systems;
            let view = crate::systems::view_of_names(ws.project(), systems);
            Some(workbook(ws, ctx, opts, &view, None))
        }
        ExportKind::TestPlan => {
            let systems = &opts.profile.filters.systems;
            let view = crate::systems::view_of_names(ws.project(), systems);
            Some(test_plan(ws, opts, &view, None))
        }
        ExportKind::RiskRegister => Some(risk_register_csv(ws, ctx).into_bytes()),
        ExportKind::TreeSvg => tree
            .and_then(|t| tree_svg(ws, t, residual))
            .map(String::into_bytes),
    }
    .ok_or(Phrase::Fixed("there is nothing to export"))
}

/// Who exports what, for the watermark and the title page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportContext {
    /// Project name.
    pub project: String,
    /// The user.
    pub user: String,
    /// Export time, milliseconds since the Unix epoch.
    pub now_ms: u64,
    /// The server sequence number the content reflects.
    pub seq: u64,
    /// Whether unsaved edits are included (marked "Draft").
    pub unsaved: bool,
    /// Whether the app runs without a license file (ADR 0079): every report
    /// then says it was made for noncommercial use.
    pub community: bool,
}

impl ReportContext {
    /// The watermark for exports without branding (CSV, SVG): the user and
    /// the time, marked confidential as the reports always were (job 050).
    #[must_use]
    pub fn watermark(&self) -> String {
        let note = if self.community {
            " Made with AegisTARA Community, for noncommercial use only."
        } else {
            ""
        };
        format!(
            "Confidential. Exported by {} on {}.{note}",
            self.user,
            format_ms(self.now_ms)
        )
    }
}

/// HTML-escapes text for element content and attribute values.
#[must_use]
pub fn esc(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

/// One CSV field (RFC 4180): quoted when it holds a comma, quote or line
/// break; a leading `=`, `+`, `-` or `@` gets a `'` so spreadsheets do not
/// run it as a formula (CSV injection, OWASP). The same guard is applied to
/// XLSX cell values (RPT-05).
#[must_use]
pub fn csv_field(text: &str) -> String {
    let guarded = if text.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        format!("'{text}")
    } else {
        text.to_owned()
    };
    if guarded.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", guarded.replace('"', "\"\""))
    } else {
        guarded
    }
}
