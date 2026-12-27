//! XLSX export (RPT-05): a risk-register sheet and a full workbook with one
//! sheet per element type. Written by this crate's own minimal XLSX writer
//! (a ZIP of XML parts) so no spreadsheet library joins the shipped
//! graph; `scripts/deny.sh` already covers the tree, and the writer adds no
//! dependency.
//!
//! Every cell is written as an inline string and text that would be read as
//! a formula by a spreadsheet (`=`, `+`, `-`, `@`, and leading tab/CR) gets a
//! leading `'`, the same guard the CSV exporter uses (OWASP CSV/formula
//! injection). Cell text is XML-escaped and control characters are dropped,
//! so a hostile project name cannot break the file.

use std::fmt::Write as _;
use std::io::Read as _;

use crate::i18n::{Catalog, Language};
use crate::pages;
use crate::workspace::Workspace;

use aegis_model::{Applicability, ElementRef, Project, SystemSet, SystemUse, ThreatId};

use super::ReportContext;

/// A sheet: its name and rows; the first row is the header (bold).
struct Sheet {
    name: String,
    rows: Vec<Vec<String>>,
}

/// Prefixes a spreadsheet formula marker so it stays text (formula
/// injection). O(len).
fn guard(text: &str) -> String {
    if text.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        format!("'{text}")
    } else {
        text.to_owned()
    }
}

/// Whether XML 1.0 can hold `c`. Excel and Word call a file with any other
/// character damaged and refuse it.
pub(super) fn xml_allows(c: char) -> bool {
    match c {
        '\n' | '\r' | '\t' => true,
        '\u{FFFE}' | '\u{FFFF}' => false,
        c => !c.is_control(),
    }
}

/// Escapes XML text and drops what XML 1.0 forbids. O(len).
pub(super) fn xml_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c if xml_allows(c) => out.push(c),
            _ => {}
        }
    }
    out
}

fn cell_text(text: &str) -> String {
    xml_escape(&guard(text))
}

/// The Excel column name for a 0-based index: 0 -> `A`, 25 -> `Z`, 26 -> `AA`.
fn col_name(mut n: usize) -> String {
    let mut s = String::new();
    loop {
        s.push(char::from(b'A' + u8::try_from(n % 26).unwrap_or(0)));
        if n < 26 {
            break;
        }
        n = n / 26 - 1;
    }
    s.chars().rev().collect()
}

/// A sheet name is at most 31 characters and cannot hold `[]:*?/\`.
fn sheet_name(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| match c {
            '[' | ']' | ':' | '*' | '?' | '/' | '\\' => ' ',
            c => c,
        })
        .collect();
    let trimmed = cleaned.trim();
    let mut out: String = trimmed.chars().take(31).collect();
    if out.is_empty() {
        out = "Sheet".to_owned();
    }
    out
}

/// Makes sheet names unique by appending ` (2)`, ` (3)`, ... when a name
/// repeats.
fn unique_names(sheets: &mut [Sheet], reserved: &[String]) {
    use std::collections::HashSet;
    let mut seen: HashSet<String> = HashSet::new();
    for sheet in sheets {
        let base = sheet.name.clone();
        let mut candidate = base.clone();
        let mut i = 2usize;
        while reserved
            .iter()
            .any(|name| candidate.eq_ignore_ascii_case(name))
            || !seen.insert(candidate.clone())
        {
            candidate = format!("{base} ({i})");
            i += 1;
        }
        sheet.name = candidate;
    }
}

/// The width of each column in characters, from its longest line; a Japanese
/// character is twice as wide. Long text wraps.
fn column_widths(rows: &[Vec<String>]) -> Vec<usize> {
    let wide = |c: char| if c >= '\u{1100}' { 2 } else { 1 };
    let mut widths = Vec::new();
    for row in rows {
        widths.resize(widths.len().max(row.len()), 8);
        for (width, cell) in widths.iter_mut().zip(row) {
            let longest = cell.lines().map(|l| l.chars().map(wide).sum::<usize>());
            *width = longest.max().unwrap_or(0).clamp(*width, 60);
        }
    }
    widths
}

/// The words a cell of one column offers as a list; others can be typed.
struct Choices {
    column: usize,
    words: String,
}

fn worksheet_xml(rows: &[Vec<String>], choices: Option<&Choices>) -> String {
    let mut out = String::new();
    // The header row stays in view.
    out.push_str(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
         <worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\">\
         <sheetViews><sheetView workbookViewId=\"0\"><pane ySplit=\"1\" topLeftCell=\"A2\" \
         activePane=\"bottomLeft\" state=\"frozen\"/></sheetView></sheetViews>",
    );
    let widths = column_widths(rows);
    if !widths.is_empty() {
        out.push_str("<cols>");
        for (n, width) in (1..).zip(widths) {
            let width = width + 2;
            let _ = write!(
                out,
                "<col min=\"{n}\" max=\"{n}\" width=\"{width}\" customWidth=\"1\"/>"
            );
        }
        out.push_str("</cols>");
    }
    out.push_str("<sheetData>\n");
    for (r, row) in rows.iter().enumerate() {
        let _ = write!(out, "<row r=\"{}\">", r + 1);
        for (c, cell) in row.iter().enumerate() {
            let style = if r == 0 { 1 } else { 0 };
            let _ = write!(
                out,
                "<c r=\"{}{}\" s=\"{style}\" t=\"inlineStr\"><is><t>{}</t></is></c>",
                col_name(c),
                r + 1,
                cell_text(cell)
            );
        }
        out.push_str("</row>\n");
    }
    out.push_str("</sheetData>");
    if let Some(Choices { column, words }) = choices {
        let (column, last) = (col_name(*column), rows.len().max(2));
        let _ = write!(
            out,
            "<dataValidations count=\"1\"><dataValidation type=\"list\" allowBlank=\"1\" \
             sqref=\"{column}2:{column}{last}\"><formula1>\"{}\"</formula1>\
             </dataValidation></dataValidations>",
            xml_escape(words)
        );
    }
    out.push_str("</worksheet>\n");
    out
}

/// Builds the XLSX parts, with `choices` on the first sheet, and zips them (stored, no compression: the cells
/// are small and this keeps the writer dependency-free and deterministic).
fn workbook_bytes(sheets: &[Sheet], choices: Option<&Choices>) -> Vec<u8> {
    let mut parts: Vec<(String, Vec<u8>)> = Vec::new();

    let mut content_types = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
         <Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\n\
         <Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\n\
         <Default Extension=\"xml\" ContentType=\"application/xml\"/>\n\
         <Override PartName=\"/xl/workbook.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml\"/>\n\
         <Override PartName=\"/xl/styles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml\"/>\n",
    );
    let mut workbook_rels = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
         <Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\n",
    );
    let mut sheets_xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
         <workbook xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><bookViews><workbookView/></bookViews><sheets>\n",
    );

    for (i, sheet) in sheets.iter().enumerate() {
        let n = i + 1;
        content_types.push_str(&format!(
            "<Override PartName=\"/xl/worksheets/sheet{n}.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\"/>\n"
        ));
        let _ = writeln!(
            sheets_xml,
            "<sheet name=\"{}\" sheetId=\"{n}\" r:id=\"rId{n}\"/>",
            xml_escape(&sheet.name)
        );
        let _ = writeln!(
            workbook_rels,
            "<Relationship Id=\"rId{n}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet{n}.xml\"/>"
        );
        parts.push((
            format!("xl/worksheets/sheet{n}.xml"),
            worksheet_xml(&sheet.rows, choices.filter(|_| i == 0)).into_bytes(),
        ));
    }
    content_types.push_str("</Types>\n");
    sheets_xml.push_str("</sheets></workbook>\n");
    let _ = writeln!(
        workbook_rels,
        "<Relationship Id=\"rId{}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles\" Target=\"styles.xml\"/></Relationships>",
        sheets.len() + 1
    );

    parts.push(("_rels/.rels".to_owned(), b"<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"xl/workbook.xml\"/></Relationships>\n".to_vec()));
    parts.push(("xl/workbook.xml".to_owned(), sheets_xml.into_bytes()));
    parts.push((
        "xl/_rels/workbook.xml.rels".to_owned(),
        workbook_rels.into_bytes(),
    ));
    parts.push((
        "xl/styles.xml".to_owned(),
        include_bytes!("../../assets/xlsx/styles.xml").to_vec(),
    ));
    parts.push(("[Content_Types].xml".to_owned(), content_types.into_bytes()));

    // Deterministic order: the XML parts, then the relationship parts, then
    // content types, matching how readers expect the archive laid out.
    zip(&parts)
}

// ---- the ZIP writer --------------------------------------------------------

fn deflate(data: &[u8]) -> Vec<u8> {
    let mut packed = Vec::new();
    // Reading from memory cannot fail.
    let _ = flate2::read::DeflateEncoder::new(data, flate2::Compression::default())
        .read_to_end(&mut packed);
    packed
}

/// A minimal ZIP, enough for XLSX and DOCX. The names are ASCII, the sizes
/// are small, and the output is deterministic.
pub(super) fn zip(files: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in files {
        let mut crc = flate2::Crc::new();
        crc.update(data);
        let packed = deflate(data);
        let size = |bytes: &[u8]| u32::try_from(bytes.len()).unwrap_or(u32::MAX).to_le_bytes();
        // The fields both headers share: version needed, flags, method 8
        // (deflate), time and date, checksum, sizes, name and extra length.
        let mut head = vec![20, 0, 0, 0, 8, 0, 0, 0, 0, 0];
        head.extend_from_slice(&crc.sum().to_le_bytes());
        head.extend_from_slice(&size(&packed));
        head.extend_from_slice(&size(data));
        head.extend_from_slice(&u16::try_from(name.len()).unwrap_or(u16::MAX).to_le_bytes());
        head.extend_from_slice(&[0, 0]);

        central.extend_from_slice(b"PK\x01\x02\x14\x00");
        central.extend_from_slice(&head);
        // Comment length, disk, internal and external attributes.
        central.extend_from_slice(&[0; 10]);
        central.extend_from_slice(&size(&out)); // where the file starts
        central.extend_from_slice(name.as_bytes());

        out.extend_from_slice(b"PK\x03\x04");
        out.extend_from_slice(&head);
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(&packed);
    }
    let offset = u32::try_from(out.len()).unwrap_or(u32::MAX);
    let central_len = u32::try_from(central.len()).unwrap_or(u32::MAX);
    let count = u16::try_from(files.len()).unwrap_or(u16::MAX);
    out.extend_from_slice(&central);
    out.extend_from_slice(&[0x50, 0x4B, 0x05, 0x06]); // end of central directory
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&central_len.to_le_bytes());
    out.extend_from_slice(&offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // comment length
    out
}

// ---- the exports ----------------------------------------------------------

/// What reduces a risk, or why nothing does. O(steps).
fn reduced_by_cell(r: &pages::RiskRow, words: &Catalog) -> String {
    if let Some(text) = pages::reduced_by_text(r, words) {
        text
    } else if let Some(step) = &r.deciding_step {
        words.tr_with("reduced-by-none", &[("step", &step.label)])
    } else {
        String::new()
    }
}

/// Which rows the workbook keeps and their last "Systems" cell (121b).
struct Rows<'a> {
    p: &'a aegis_model::Project,
    has_systems: bool,
    usage: SystemUse,
    scope: crate::systems::Scope,
    words: &'a Catalog,
}

impl<'a> Rows<'a> {
    /// Time O(project) when the project has systems, O(1) otherwise.
    fn new(
        p: &'a aegis_model::Project,
        view: &crate::systems::SystemView,
        words: &'a Catalog,
    ) -> Self {
        let has_systems = p
            .elements(aegis_model::ElementKind::System)
            .next()
            .is_some();
        let usage = if has_systems {
            p.system_use()
        } else {
            SystemUse::default()
        };
        let scope = crate::systems::Scope::new(p, view);
        Self {
            p,
            has_systems,
            usage,
            scope,
            words,
        }
    }

    /// Puts "Systems" last in the header row when the project has systems. Time O(1).
    fn head(&self, rows: &mut [Vec<String>]) {
        match rows.first_mut() {
            Some(h) if self.has_systems => h.push(self.words.tr("report-systems")),
            _ => {}
        }
    }

    /// Whether an element shows in the scope. Time O(1) plus `set`.
    fn shows(&self, set: impl Fn(&SystemUse) -> Option<SystemSet>) -> bool {
        self.scope.shows(set)
    }

    /// `None` when the element does not show; otherwise its Systems cell,
    /// or no cell when the project has no systems. Time O(s log n) plus `set`.
    fn cell(&self, set: impl Fn(&SystemUse) -> Option<SystemSet>) -> Option<Vec<String>> {
        if !self.scope.shows(&set) {
            return None;
        }
        Some(if self.has_systems {
            let s = set(&self.usage);
            vec![s.map_or_else(String::new, |s| {
                crate::systems::systems_text(self.p, &self.usage, s)
            })]
        } else {
            Vec::new()
        })
    }
}

/// Appends `cell` to the last row. Time O(1).
fn end_row(rows: &mut [Vec<String>], cell: Vec<String>) {
    if let Some(r) = rows.last_mut() {
        r.extend(cell);
    }
}

fn excluded_cell(
    p: &Project,
    app: Option<&Applicability>,
    eref: ElementRef,
    words: &Catalog,
) -> Option<String> {
    let app = app?;
    Some(if app.is_excluded(eref) {
        crate::exclusion::reasons_text_in(p, app.reasons(eref), words)
    } else {
        String::new()
    })
}

fn risk_cell(
    ws: &Workspace,
    has_applicability: bool,
    threat: ThreatId,
    residual: bool,
    view: Option<&crate::view::RiskView>,
    words: &Catalog,
) -> String {
    if has_applicability && crate::exclusion::threat_risk_not_applicable(ws, threat, residual) {
        words.tr("risk-not-applicable")
    } else {
        view.map_or_else(|| words.tr("not-rated"), |x| x.label.clone())
    }
}

/// The goals or the claim of a threat, one per line, so that the import can
/// tell two goals from one whose name holds a comma. O(goals).
fn backing_cell(p: &Project, r: &pages::RiskRow, words: &Catalog) -> String {
    let goals: Vec<String> = p
        .threat_scenario_idx(&r.id)
        .and_then(|i| p.threat_scenario(i))
        .into_iter()
        .flat_map(|t| t.goals())
        .filter_map(|&g| p.cybersecurity_goal(g))
        .map(|g| words.tr_with("backing-goal", &[("names", g.name())]))
        .collect();
    if goals.len() < 2 {
        r.backing.clone()
    } else {
        goals.join("\n")
    }
}

fn risk_register_sheet(ws: &Workspace, sys: &Rows<'_>) -> Sheet {
    let words = sys.words;
    let p = ws.project();
    let has_conditions = p.conditions().next().is_some();
    let has_assumptions = p.assumptions().next().is_some();
    let has_applicability = has_conditions || has_assumptions || !p.attack_filter().is_default();
    let app = has_applicability.then(|| p.applicability());
    let names = p.methodology().element_names();
    // "Deciding damage scenario": the import reads this column by its name.
    let deciding = match words.language() {
        Language::Ja => format!("決定する{}", names.damage_scenario.singular),
        _ => format!("Deciding {}", names.damage_scenario.singular.to_lowercase()),
    };
    let mut header = vec![
        "ID".to_owned(),
        names.threat_scenario.singular.to_string(),
        names.asset.singular.to_string(),
        deciding,
        words.tr("impact"),
        names.feasibility.to_string(),
        words.tr("risk-before-controls"),
        words.tr("risk-after-controls"),
        words.tr("reduced-by"),
        words.tr("treatment"),
        words.tr("goal-or-claim"),
    ];
    if has_applicability {
        header.push(words.tr("excluded-other"));
    }
    let mut rows = vec![header];
    sys.head(&mut rows);
    for r in pages::risk_rows_in(ws, words) {
        let Some(cell) = sys.cell(|u| Some(u.threat(p.threat_scenario_idx(&r.id)?))) else {
            continue;
        };
        let reduced = reduced_by_cell(&r, words);
        let backing = backing_cell(p, &r, words);
        let mut row = vec![
            r.visual_id,
            r.threat,
            r.asset,
            r.damage,
            r.impact,
            r.feasibility,
            risk_cell(
                ws,
                has_applicability,
                r.id,
                false,
                r.inherent.as_ref(),
                words,
            ),
            risk_cell(
                ws,
                has_applicability,
                r.id,
                true,
                r.residual.as_ref(),
                words,
            ),
            reduced,
            r.treatment,
            backing,
        ];
        if let Some(ex) = excluded_cell(p, app.as_ref(), ElementRef::Threat(r.id), words) {
            row.push(ex);
        }
        rows.push(row);
        end_row(&mut rows, cell);
    }
    Sheet {
        name: sheet_name(&words.tr("sheet-risk-register")),
        rows,
    }
}

/// A workbook with a risk-register sheet and one sheet per element type
/// (RPT-05). Time O(project size).
#[must_use]
pub fn report_workbook_xlsx(ws: &Workspace) -> Vec<u8> {
    report_workbook_xlsx_with_figures(ws, &[])
}

/// A workbook with a risk-register sheet, one sheet per element type, and an
/// optional `Figures` sheet when figure attachments are present (RPT-05,
/// RPT-06, ARC-01, ARC-02).
#[must_use]
pub fn report_workbook_xlsx_with_figures(
    ws: &Workspace,
    figures: &[super::profile::FigureAttachment],
) -> Vec<u8> {
    report_workbook_xlsx_in(ws, figures, &crate::systems::SystemView::all())
}

/// The workbook of what `view` shows (121b). When the project has systems,
/// every element sheet ends with a "Systems" column; with a view of some
/// systems, rows of other systems are left out and the Overview counts the
/// rows of each sheet. A project with no systems gives the same bytes as
/// `report_workbook_xlsx_with_figures`. Time O(project size).
#[must_use]
pub fn report_workbook_xlsx_in(
    ws: &Workspace,
    figures: &[super::profile::FigureAttachment],
    view: &crate::systems::SystemView,
) -> Vec<u8> {
    workbook_xlsx(ws, figures, view, &crate::i18n::english(), None, None)
}

fn party_kind(kind: aegis_model::PartyKind, words: &Catalog) -> String {
    use aegis_model::PartyKind as K;
    // The English workbook has always written the plain key.
    if words.language() == Language::En {
        return kind.as_str().to_owned();
    }
    words.tr(match kind {
        K::Us => "party-us",
        K::Customer => "party-customer",
        K::Supplier => "party-supplier",
        K::Other => "party-other",
    })
}

/// The workbook in the language of `words`; `ws` must speak it too (see
/// [`Workspace::in_language`]). `note` is written under the Overview.
#[allow(clippy::too_many_lines)]
pub(super) fn workbook_xlsx(
    ws: &Workspace,
    figures: &[super::profile::FigureAttachment],
    view: &crate::systems::SystemView,
    words: &Catalog,
    note: Option<&str>,
    evidence: Option<Vec<Vec<String>>>,
) -> Vec<u8> {
    let p = ws.project();
    let has_conditions = p.conditions().next().is_some();
    let has_assumptions = p.assumptions().next().is_some();
    let has_applicability = has_conditions || has_assumptions || !p.attack_filter().is_default();
    let app = has_applicability.then(|| p.applicability());
    let sys = Rows::new(p, view, words);
    let names = p.methodology().element_names();
    let vocab = pages::vocabulary_for_lang(p.methodology(), words.language().code());
    let mut sheets = Vec::new();
    // Data rows of each element sheet, in Overview order (121b).
    let mut counts: Vec<usize> = Vec::new();
    let has_item = p.component_count() > 0
        || p.interface_count() > 0
        || p.data_flow_count() > 0
        || p.trust_boundary_count() > 0;

    // Overview: entity counts.
    let mut overview = vec![vec![
        words.tr("external-element"),
        words.tr("report-excluded-count"),
    ]];
    if has_item {
        for (label, count) in [
            (names.component.plural.to_string(), p.component_count()),
            (names.interface.plural.to_string(), p.interface_count()),
            (names.data_flow.plural.to_string(), p.data_flow_count()),
            (
                names.trust_boundary.plural.to_string(),
                p.trust_boundary_count(),
            ),
        ] {
            overview.push(vec![label, count.to_string()]);
        }
    }
    for (label, count) in [
        (names.asset.plural.to_string(), p.asset_count()),
        (
            names.damage_scenario.plural.to_string(),
            p.damage_scenario_count(),
        ),
        (
            names.threat_scenario.plural.to_string(),
            p.threat_scenario_count(),
        ),
        (names.attack_tree.plural.to_string(), p.attack_tree_count()),
        (
            names.security_control.plural.to_string(),
            p.security_control_count(),
        ),
        (
            names.cybersecurity_goal.plural.to_string(),
            p.cybersecurity_goal_count(),
        ),
        (
            names.cybersecurity_claim.plural.to_string(),
            p.cybersecurity_claim_count(),
        ),
    ] {
        overview.push(vec![label, count.to_string()]);
    }
    sheets.push(Sheet {
        name: sheet_name(&words.tr("sheet-overview")),
        rows: overview,
    });

    sheets.push(risk_register_sheet(ws, &sys));

    if has_item {
        let mut comps = vec![vec![
            "ID".to_owned(),
            names.component.singular.to_string(),
            words.tr("parent"),
            names.interface.plural.to_string(),
            names.asset.plural.to_string(),
        ]];
        if has_applicability {
            comps[0].push(words.tr("excluded-other"));
        }
        sys.head(&mut comps);
        for c in pages::component_rows(ws) {
            let Some(cell) = sys.cell(|u| Some(u.component(p.component_idx(&c.id)?))) else {
                continue;
            };
            let mut row = vec![
                c.visual_id,
                c.name,
                c.parent,
                c.interfaces.to_string(),
                c.assets.to_string(),
            ];
            if let Some(ex) = excluded_cell(p, app.as_ref(), ElementRef::Component(c.id), words) {
                row.push(ex);
            }
            comps.push(row);
            end_row(&mut comps, cell);
        }
        counts.push(comps.len().saturating_sub(1));
        sheets.push(Sheet {
            name: sheet_name(&names.component.plural),
            rows: comps,
        });

        let mut ifaces = vec![vec![
            "ID".to_owned(),
            names.interface.singular.to_string(),
            names.component.singular.to_string(),
            words.tr("kind"),
            names.data_flow.plural.to_string(),
        ]];
        if has_applicability {
            ifaces[0].push(words.tr("excluded-other"));
        }
        sys.head(&mut ifaces);
        for i in pages::interface_rows(ws) {
            let Some(cell) = sys.cell(|u| Some(u.interface(p.interface_idx(&i.id)?))) else {
                continue;
            };
            let mut row = vec![
                i.visual_id,
                i.name,
                i.component,
                i.kind,
                i.flows.to_string(),
            ];
            if let Some(ex) = excluded_cell(p, app.as_ref(), ElementRef::Interface(i.id), words) {
                row.push(ex);
            }
            ifaces.push(row);
            end_row(&mut ifaces, cell);
        }
        counts.push(ifaces.len().saturating_sub(1));
        sheets.push(Sheet {
            name: sheet_name(&names.interface.plural),
            rows: ifaces,
        });

        let mut flows = vec![vec![
            "ID".to_owned(),
            names.data_flow.singular.to_string(),
            words.tr("xlsx-from-component"),
            words.tr("xlsx-to-component"),
            names.interface.singular.to_string(),
        ]];
        sys.head(&mut flows);
        for df in pages::data_flow_rows(ws) {
            let Some(cell) = sys.cell(|u| Some(u.data_flow(p.data_flow_idx(&df.id)?))) else {
                continue;
            };
            flows.push(vec![df.visual_id, df.name, df.from, df.to, df.interface]);
            end_row(&mut flows, cell);
        }
        counts.push(flows.len().saturating_sub(1));
        sheets.push(Sheet {
            name: sheet_name(&names.data_flow.plural),
            rows: flows,
        });

        let mut bounds = vec![vec![
            "ID".to_owned(),
            names.trust_boundary.singular.to_string(),
            words.tr("members"),
        ]];
        sys.head(&mut bounds);
        for tb in pages::trust_boundary_rows(ws) {
            let Some(cell) = sys.cell(|u| Some(u.trust_boundary(p.trust_boundary_idx(&tb.id)?)))
            else {
                continue;
            };
            bounds.push(vec![tb.visual_id, tb.name, tb.members.to_string()]);
            end_row(&mut bounds, cell);
        }
        counts.push(bounds.len().saturating_sub(1));
        sheets.push(Sheet {
            name: sheet_name(&names.trust_boundary.plural),
            rows: bounds,
        });

        let mut settings = vec![vec![
            "ID".to_owned(),
            words.tr("applied-to"),
            words.tr("xlsx-setting-id"),
            words.tr("setting"),
            words.tr("rules"),
        ]];
        for a in pages::applied_settings(ws, words.language().code()) {
            if !sys.shows(|u| match &a.target {
                aegis_model::ItemRef::Component(id) => Some(u.component(p.component_idx(id)?)),
                aegis_model::ItemRef::Interface(id) => Some(u.interface(p.interface_idx(id)?)),
            }) {
                continue;
            }
            settings.push(vec![
                a.target_visual_id,
                a.target_label,
                a.control_visual_id,
                a.name,
                a.rules,
            ]);
        }
        sheets.push(Sheet {
            name: sheet_name(&words.tr("security-settings")),
            rows: settings,
        });
    }

    // Assets.
    let mut assets = vec![vec!["ID".to_owned(), names.asset.singular.to_string()]];
    assets[0].extend(vocab.properties.iter().cloned());
    assets[0].push(words.tr("threats"));
    if has_applicability {
        assets[0].push(words.tr("excluded-other"));
    }
    sys.head(&mut assets);
    for a in pages::asset_rows(ws) {
        let Some(cell) = sys.cell(|u| Some(u.asset(p.asset_idx(&a.id)?))) else {
            continue;
        };
        let mut row = vec![a.visual_id, a.name];
        row.extend(
            a.properties
                .iter()
                .map(|p| if *p { words.tr("yes") } else { String::new() }),
        );
        row.push(a.threats.to_string());
        if let Some(ex) = excluded_cell(p, app.as_ref(), ElementRef::Asset(a.id), words) {
            row.push(ex);
        }
        assets.push(row);
        end_row(&mut assets, cell);
    }
    counts.push(assets.len().saturating_sub(1));
    sheets.push(Sheet {
        name: sheet_name(&names.asset.plural),
        rows: assets,
    });

    // Damage scenarios.
    let mut damage = vec![vec![
        "ID".to_owned(),
        names.damage_scenario.singular.to_string(),
    ]];
    damage[0].extend(vocab.impact_categories.iter().map(|c| c.label.clone()));
    damage[0].push(words.tr("xlsx-impact-rationale"));
    damage[0].push(words.tr("threats"));
    sys.head(&mut damage);
    for d in pages::damage_rows(ws) {
        let Some(cell) = sys.cell(|u| Some(u.damage(p.damage_scenario_idx(&d.id)?))) else {
            continue;
        };
        let rationale = ws
            .project()
            .damage_scenario_idx(&d.id)
            .and_then(|i| ws.project().damage_scenario(i))
            .map_or_else(String::new, |x| x.impact_rationale().to_owned());
        let mut row = vec![d.visual_id, d.name];
        for (i, level) in d.impacts.iter().enumerate() {
            row.push(
                level
                    .and_then(|l| vocab.impact_categories.get(i).and_then(|c| c.levels.get(l)))
                    .cloned()
                    .unwrap_or_default(),
            );
        }
        row.push(rationale);
        row.push(d.threats.to_string());
        damage.push(row);
        end_row(&mut damage, cell);
    }
    counts.push(damage.len().saturating_sub(1));
    sheets.push(Sheet {
        name: sheet_name(&names.damage_scenario.plural),
        rows: damage,
    });

    // Threats.
    let mut threats = vec![vec![
        "ID".to_owned(),
        names.threat_scenario.singular.to_string(),
        names.asset.singular.to_string(),
        words.tr("category"),
        words.tr("catalog-references"),
        names.damage_scenario.plural.to_string(),
        names.feasibility.to_string(),
        words.tr("feasibility-rationale"),
        words.tr("pair-rationale"),
        words.tr("scales"),
        words.tr("scaling-reason"),
        words.tr("risk-before-controls"),
        words.tr("risk-after-controls"),
        words.tr("reduced-by"),
        words.tr("treatment"),
    ]];
    if has_applicability {
        threats[0].push(words.tr("excluded-other"));
    }
    sys.head(&mut threats);
    for r in pages::risk_rows_in(ws, words) {
        let Some(cell) = sys.cell(|u| Some(u.threat(p.threat_scenario_idx(&r.id)?))) else {
            continue;
        };
        let t = pages::threat_detail_in(ws, r.id, words);
        let category = t
            .as_ref()
            .and_then(|t| vocab.threat_categories.get(t.category))
            .cloned()
            .unwrap_or_default();
        let refs = t
            .as_ref()
            .map_or(String::new(), |t| t.catalog_refs.join(", "));
        let reduced = reduced_by_cell(&r, words);
        let mut row = vec![
            r.visual_id,
            r.threat,
            r.asset,
            category,
            refs,
            r.damage,
            r.feasibility,
            t.as_ref()
                .map_or_else(String::new, |t| t.feasibility_rationale.clone()),
            r.rationale,
            match t.as_ref().and_then(|t| t.scales) {
                Some(true) => words.tr("yes"),
                Some(false) => words.tr("no"),
                None => String::new(),
            },
            t.as_ref()
                .map_or_else(String::new, |t| t.scaling_reason.clone()),
            risk_cell(
                ws,
                has_applicability,
                r.id,
                false,
                r.inherent.as_ref(),
                words,
            ),
            risk_cell(
                ws,
                has_applicability,
                r.id,
                true,
                r.residual.as_ref(),
                words,
            ),
            reduced,
            r.treatment,
        ];
        if let Some(ex) = excluded_cell(p, app.as_ref(), ElementRef::Threat(r.id), words) {
            row.push(ex);
        }
        threats.push(row);
        end_row(&mut threats, cell);
    }
    counts.push(threats.len().saturating_sub(1));
    sheets.push(Sheet {
        name: sheet_name(&names.threat_scenario.plural),
        rows: threats,
    });

    // Attack trees.
    let mut trees = vec![vec![
        "ID".to_owned(),
        words.tr("tree-caption"),
        words.tr("xlsx-nodes"),
        names.threat_scenario.plural.to_string(),
        names.feasibility.to_string(),
    ]];
    sys.head(&mut trees);
    for t in pages::tree_rows(ws) {
        let Some(cell) = sys.cell(|u| Some(u.tree(p.attack_tree_idx(&t.id)?))) else {
            continue;
        };
        trees.push(vec![
            t.visual_id,
            t.title,
            t.nodes.to_string(),
            t.threats,
            t.feasibility,
        ]);
        end_row(&mut trees, cell);
    }
    counts.push(trees.len().saturating_sub(1));
    sheets.push(Sheet {
        name: sheet_name(&names.attack_tree.plural),
        rows: trees,
    });
    // Shared building blocks and where each is used (BLK-05).
    let head = |name: &str| {
        let mut rows = vec![vec![
            "ID".to_owned(),
            name.to_owned(),
            words.tr("feasibility"),
            words.tr("xlsx-used-in"),
        ]];
        sys.head(&mut rows);
        rows
    };
    let level = |level: Option<aegis_model::FeasibilityLevel>| {
        level
            .and_then(|level| {
                let m = p.methodology();
                m.feasibility_levels().position(|(l, _, _)| l == level)
            })
            .and_then(|i| vocab.feasibility.get(i))
            .cloned()
            .unwrap_or_default()
    };
    let shared = pages::shared_step_blocks(ws);
    if !shared.is_empty() {
        let mut rows = head(&words.tr("shared-step"));
        for s in shared {
            let Some(cell) = sys.cell(|u| Some(u.shared_step(s.idx))) else {
                continue;
            };
            rows.push(vec![s.visual_id, s.name, level(s.feasibility), s.used_in]);
            end_row(&mut rows, cell);
        }
        sheets.push(Sheet {
            name: sheet_name(&words.tr("folder-shared-steps")),
            rows,
        });
    }
    let fragments = pages::fragment_blocks(ws);
    if !fragments.is_empty() {
        let mut rows = head(&words.tr("fragment"));
        for f in fragments {
            let Some(cell) = sys.cell(|u| Some(u.tree(f.idx))) else {
                continue;
            };
            rows.push(vec![f.visual_id, f.name, level(f.feasibility), f.used_in]);
            end_row(&mut rows, cell);
        }
        sheets.push(Sheet {
            name: sheet_name(&words.tr("folder-fragments")),
            rows,
        });
    }

    // Attack steps, with what each goes through and its attack type (122c).
    let mut steps = vec![vec![
        words.tr("xlsx-tree-id"),
        words.tr("tree-caption"),
        words.tr("attack-step"),
        names.feasibility.to_string(),
        words.tr("through"),
        words.tr("attack-type"),
    ]];
    let project = ws.project();
    for t in pages::tree_rows(ws) {
        let Some(idx) = project.attack_tree_idx(&t.id) else {
            continue;
        };
        if !sys.shows(|u| Some(u.tree(idx))) {
            continue;
        }
        for s in crate::view::tree_steps(project, idx) {
            steps.push(vec![
                t.visual_id.clone(),
                t.title.clone(),
                s.step,
                s.feasibility.unwrap_or_default(),
                s.through.unwrap_or_default(),
                s.attack_type.unwrap_or_default(),
            ]);
        }
    }
    sheets.push(Sheet {
        name: sheet_name(&words.tr("attack-steps")),
        rows: steps,
    });

    // Controls.
    let mut controls = vec![vec![
        "ID".to_owned(),
        names.security_control.singular.to_string(),
        words.tr("property-status"),
        words.tr("attack-steps"),
        words.tr("goals"),
        words.tr("risks-lowered"),
    ]];
    sys.head(&mut controls);
    for c in pages::control_rows(ws) {
        let Some(cell) = sys.cell(|u| Some(u.control(p.security_control_idx(&c.id)?))) else {
            continue;
        };
        controls.push(vec![
            c.visual_id,
            c.name,
            pages::control_status_label(c.status, words),
            c.steps.to_string(),
            c.goals.to_string(),
            c.lowers.to_string(),
        ]);
        end_row(&mut controls, cell);
    }
    counts.push(controls.len().saturating_sub(1));
    sheets.push(Sheet {
        name: sheet_name(&names.security_control.plural),
        rows: controls,
    });

    // Goals and claims.
    let mut goals = vec![vec![
        "ID".to_owned(),
        names.cybersecurity_goal.singular.to_string(),
        words.tr("controls"),
        names.threat_scenario.plural.to_string(),
        words.tr("responsible"),
    ]];
    sys.head(&mut goals);
    for g in pages::goal_rows(ws) {
        let Some(cell) = sys.cell(|u| Some(u.goal(p.cybersecurity_goal_idx(&g.id)?))) else {
            continue;
        };
        goals.push(vec![
            g.visual_id,
            g.name,
            g.controls.to_string(),
            g.threats.to_string(),
            g.responsible.join(", "),
        ]);
        end_row(&mut goals, cell);
    }
    counts.push(goals.len().saturating_sub(1));
    sheets.push(Sheet {
        name: sheet_name(&names.cybersecurity_goal.plural),
        rows: goals,
    });

    let mut claims = vec![vec![
        "ID".to_owned(),
        names.cybersecurity_claim.singular.to_string(),
        names.threat_scenario.plural.to_string(),
        words.tr("responsible"),
    ]];
    sys.head(&mut claims);
    for c in pages::claim_rows(ws) {
        let Some(cell) = sys.cell(|u| Some(u.claim(p.cybersecurity_claim_idx(&c.id)?))) else {
            continue;
        };
        claims.push(vec![
            c.visual_id,
            c.name,
            c.threats.to_string(),
            c.responsible.join(", "),
        ]);
        end_row(&mut claims, cell);
    }
    counts.push(claims.len().saturating_sub(1));
    sheets.push(Sheet {
        name: sheet_name(&names.cybersecurity_claim.plural),
        rows: claims,
    });

    // Parties (FND-08). Built from the whole project, not a system view, so
    // the count equals the rows of this sheet (L22).
    let mut parties = vec![vec![
        "ID".to_owned(),
        words.tr("property-name"),
        words.tr("kind"),
    ]];
    for (idx, _, party) in p.parties() {
        parties.push(vec![
            p.party_visual_id(idx).unwrap_or_default(),
            party.name().to_owned(),
            party_kind(party.kind(), words),
        ]);
    }
    counts.push(parties.len().saturating_sub(1));
    sheets.push(Sheet {
        name: sheet_name(&words.tr("xlsx-parties")),
        rows: parties,
    });

    // Problems.
    let mut problems = vec![vec![words.tr("severity"), words.tr("problem")]];
    for p in pages::problems_in(ws, words) {
        if !sys.shows(|u| crate::systems::selection_systems(ws.project(), u, p.target?)) {
            continue;
        }
        problems.push(vec![
            words.tr(if p.error { "blocking" } else { "warning" }),
            p.text,
        ]);
    }
    sheets.push(Sheet {
        name: sheet_name(&words.tr("sheet-problems")),
        rows: problems,
    });

    if has_conditions {
        let mut cond_rows = vec![vec![
            "ID".to_owned(),
            words.tr("property-name"),
            words.tr("condition-present"),
            words.tr("xlsx-needed-by"),
        ]];
        for row in crate::configuration::configuration_view(ws, words).rows {
            cond_rows.push(vec![
                row.visual_id,
                row.name,
                words.tr(if row.present { "yes" } else { "no" }),
                (row.needed_by_elements + row.needed_by_steps).to_string(),
            ]);
        }
        sheets.push(Sheet {
            name: sheet_name(&words.tr("conditions")),
            rows: cond_rows,
        });
    }
    if has_assumptions {
        let mut rows = vec![vec![
            words.tr("id"),
            words.tr("assumption"),
            words.tr("assumption-holds"),
            words.tr("claims"),
            words.tr("conditions"),
            words.tr("relation-assumption-excludes"),
        ]];
        for r in super::doc::assumption_report_rows(p, words) {
            rows.push(vec![
                r.visual_id,
                r.name,
                r.holds,
                r.claims,
                r.conditions,
                r.excludes,
            ]);
        }
        sheets.push(Sheet {
            name: sheet_name(&words.tr("assumptions")),
            rows,
        });
    }
    if !p.attack_filter().is_default() {
        let (headers, body) = super::doc::attacker_profile_table(p, words);
        let mut rows = Vec::with_capacity(1 + body.len());
        rows.push(headers);
        rows.extend(body);
        sheets.push(Sheet {
            name: sheet_name(&words.tr("report-attacker-profile")),
            rows,
        });
    }

    if p.threat_scenario_count() > 0 {
        let trace = crate::traceability::traceability(ws, &|s| {
            sys.shows(|u| crate::systems::selection_systems(p, u, s))
        });
        for (name, (headers, body)) in [
            (
                "section-traceability",
                trace.matrix_table(
                    names,
                    (p.element_count(aegis_model::ElementKind::Requirement) > 0)
                        .then(|| words.tr("requirements")),
                ),
            ),
            ("trace-coverage", trace.coverage_table(words)),
        ] {
            let mut rows = vec![headers];
            rows.extend(body);
            sheets.push(Sheet {
                name: sheet_name(&words.tr(name)),
                rows,
            });
        }
    }

    let external = crate::traceability::external_ref_rows(
        ws,
        !sys.scope.is_on(),
        &|s| sys.shows(|u| crate::systems::selection_systems(p, u, s)),
        words,
    );
    if !external.is_empty() {
        let mut rows = vec![crate::traceability::external_ref_headers(words)];
        rows.extend(external);
        sheets.push(Sheet {
            name: sheet_name(&words.tr("section-external-refs")),
            rows,
        });
    }

    {
        let body = crate::traceability::requirement_rows(
            ws,
            !sys.scope.is_on(),
            &|s| sys.shows(|u| crate::systems::selection_systems(p, u, s)),
            words,
            words.language(),
        );
        if !body.is_empty() {
            let mut rows = vec![crate::traceability::requirement_headers(names, words)];
            rows.extend(body);
            sheets.push(Sheet {
                name: sheet_name(&words.tr("requirements")),
                rows,
            });
        }
    }

    let tests = crate::traceability::security_test_rows(
        ws,
        !sys.scope.is_on(),
        &|s| sys.shows(|u| crate::systems::selection_systems(p, u, s)),
        words,
    );
    if !tests.is_empty() {
        let mut rows = vec![crate::traceability::security_test_headers(words)];
        rows.extend(tests);
        sheets.push(Sheet {
            name: sheet_name(&words.tr("security-tests")),
            rows,
        });
    }

    {
        let body = crate::traceability::trace_link_rows(
            ws,
            !sys.scope.is_on(),
            &|s| sys.shows(|u| crate::systems::selection_systems(p, u, s)),
            words,
            words.language(),
        );
        if !body.is_empty() {
            let mut rows = vec![crate::traceability::trace_link_headers(words)];
            rows.extend(body);
            sheets.push(Sheet {
                name: sheet_name(&words.tr("section-trace-links")),
                rows,
            });
        }
    }

    // The glossary and related documents belong to the whole project.
    for (kind, name) in [
        (aegis_model::ElementKind::Term, "section-glossary"),
        (aegis_model::ElementKind::Document, "section-documents"),
    ] {
        let (headers, body) = pages::project_list(ws, kind);
        if !body.is_empty() {
            let mut rows = vec![headers.map(|id| words.tr(id)).to_vec()];
            rows.extend(body);
            sheets.push(Sheet {
                name: words.tr(name),
                rows,
            });
        }
    }

    let shows =
        |t: aegis_model::ThreatId| sys.shows(|u| Some(u.threat(p.threat_scenario_idx(&t)?)));
    let mut misuse = vec![vec![
        words.tr("misuse-case"),
        names.threat_scenario.plural.to_string(),
    ]];
    for (name, mut threats) in pages::misuse_rows(ws) {
        let linked_here = threats.iter().any(|&t| shows(t));
        if !sys.scope.is_on() || linked_here {
            threats.retain(|&t| shows(t));
            misuse.push(vec![name, pages::threat_ids_text(p, &threats)]);
        }
    }
    if misuse.len() > 1 {
        sheets.push(Sheet {
            name: sheet_name(&words.tr("misuse-cases")),
            rows: misuse,
        });
    }

    let figures: Vec<&super::profile::FigureAttachment> = figures
        .iter()
        .filter(|f| crate::systems::figure_shows(p, &sys.scope, &f.target))
        .collect();
    if !figures.is_empty() {
        let mut fig_rows = vec![vec![
            words.tr("xlsx-figure-id"),
            words.tr("caption"),
            words.tr("target"),
            words.tr("format"),
            words.tr("dimensions"),
            words.tr("size-bytes"),
            words.tr("xlsx-updated-by"),
        ]];
        for f in figures {
            fig_rows.push(vec![
                f.figure_id.clone(),
                f.caption.clone(),
                if f.target.is_empty() {
                    words.tr("xlsx-project")
                } else {
                    f.target.clone()
                },
                f.media_type.clone(),
                format!("{}x{}", f.width_px, f.height_px),
                f.size_bytes.to_string(),
                f.updated_by.clone(),
            ]);
        }
        sheets.push(Sheet {
            name: sheet_name(&words.tr("sheet-figures")),
            rows: fig_rows,
        });
    }

    // Each Overview row (after the header) takes the data-row count of its
    // own sheet, by position, so repeated methodology names cannot mix them.
    if sys.scope.is_on()
        && let Some(overview) = sheets.first_mut()
    {
        for (row, count) in overview.rows.iter_mut().skip(1).zip(&counts) {
            if let Some(cell) = row.get_mut(1) {
                *cell = count.to_string();
            }
        }
    }
    if let (Some(note), Some(overview)) = (note, sheets.first_mut()) {
        overview.rows.push(Vec::new());
        overview.rows.push(vec![note.to_owned()]);
    }
    let mut inheritance = super::doc::base_inheritance_rows(p, &sys.scope, words, |_, _| true);
    let mut reserved = Vec::new();
    if !inheritance.is_empty() {
        reserved.push(words.tr("report-base-inheritance"));
    }
    if evidence.is_some() {
        reserved.push(words.tr("evidence"));
    }
    unique_names(&mut sheets, &reserved);
    if !inheritance.is_empty() {
        inheritance.insert(
            0,
            vec![
                "ID".to_owned(),
                words.tr("property-name"),
                words.tr("property-status"),
            ],
        );
        sheets.push(Sheet {
            name: sheet_name(&words.tr("report-base-inheritance")),
            rows: inheritance,
        });
    }
    sheets.extend(evidence.map(|rows| evidence_sheet(rows, words)));
    workbook_bytes(&sheets, None)
}

/// The test plan of what `view` shows; `evidence` is the revision it was
/// made from. Time O(project).
pub(super) fn test_plan_xlsx(
    ws: &Workspace,
    view: &crate::systems::SystemView,
    words: &Catalog,
    evidence: Option<Vec<Vec<String>>>,
) -> Vec<u8> {
    let mut sheets = vec![Sheet {
        name: sheet_name(&words.tr("report-export-test-plan")),
        rows: super::test_plan::rows(ws, view, words),
    }];
    sheets.extend(evidence.map(|rows| evidence_sheet(rows, words)));
    let choices = Choices {
        column: super::test_plan::STATUS,
        words: words.tr("test-plan-status-words"),
    };
    workbook_bytes(&sheets, Some(&choices))
}

fn evidence_sheet(mut rows: Vec<Vec<String>>, words: &Catalog) -> Sheet {
    rows.insert(0, vec![words.tr("field"), words.tr("value")]);
    Sheet {
        name: sheet_name(&words.tr("evidence")),
        rows,
    }
}

/// The risk register alone, one sheet. Time O(threats log threats).
#[must_use]
pub fn risk_register_xlsx(ws: &Workspace, _ctx: &ReportContext) -> Vec<u8> {
    let words = crate::i18n::english();
    let all = Rows::new(ws.project(), &crate::systems::SystemView::all(), &words);
    workbook_bytes(&[risk_register_sheet(ws, &all)], None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn column_names_cover_a_to_zz() {
        assert_eq!(col_name(0), "A");
        assert_eq!(col_name(25), "Z");
        assert_eq!(col_name(26), "AA");
        assert_eq!(col_name(27), "AB");
        assert_eq!(col_name(701), "ZZ");
    }

    #[test]
    fn the_zip_has_the_expected_frame() {
        let bytes = zip(&[
            ("a.txt".to_owned(), b"hello".to_vec()),
            ("b.txt".to_owned(), b"world".to_vec()),
        ]);
        assert_eq!(&bytes[0..4], b"PK\x03\x04");
        assert_eq!(&bytes[bytes.len() - 22..bytes.len() - 18], b"PK\x05\x06");
        // The end-of-central-directory record counts two entries.
        let count = u16::from_le_bytes([bytes[bytes.len() - 12], bytes[bytes.len() - 11]]);
        assert_eq!(count, 2);
    }

    #[test]
    fn formula_guards_and_xml_escaping_are_applied() {
        assert_eq!(guard("=SUM(A1)"), "'=SUM(A1)");
        assert_eq!(guard("+1"), "'+1");
        assert_eq!(guard("-2"), "'-2");
        assert_eq!(guard("@x"), "'@x");
        assert_eq!(guard("plain"), "plain");
        assert_eq!(xml_escape("<a & b>"), "&lt;a &amp; b&gt;");
        assert_eq!(xml_escape("a\u{0000}\u{FFFF}b"), "ab");
        assert_eq!(cell_text("=cmd()"), "'=cmd()");
        assert_eq!(cell_text("<x>"), "&lt;x&gt;");
    }

    #[test]
    fn parties_sheet_and_responsible_columns_are_exported_and_guarded() {
        use aegis_model::{ClaimId, GoalId, Methodology, Op, PartyId, PartyKind, Provenance};

        use crate::excel::read_workbook;
        use crate::workspace::Origin;

        let m = std::sync::Arc::new(Methodology::iso21434_r155().expect("builtin"));
        let mut ws = Workspace::empty(std::sync::Arc::clone(&m));
        let party = PartyId::new_v7();
        let goal = GoalId::new_v7();
        let claim = ClaimId::new_v7();
        let prov = Provenance::human("mira", 1_792_956_600_000);
        ws.apply(
            vec![
                Op::AddParty {
                    id: party,
                    name: "=Bosch Corp".into(),
                    kind: PartyKind::Supplier,
                    provenance: prov.clone(),
                },
                Op::AddCybersecurityGoal {
                    id: goal,
                    name: "Firmware authenticity".into(),
                    controls: vec![],
                    provenance: prov.clone(),
                },
                Op::AddCybersecurityClaim {
                    id: claim,
                    name: "Secure boot enforced".into(),
                    provenance: prov.clone(),
                },
                Op::LinkGoalParty {
                    goal,
                    party,
                    provenance: prov.clone(),
                },
                Op::LinkClaimParty {
                    claim,
                    party,
                    provenance: prov,
                },
            ],
            Origin::Edit,
        )
        .expect("applies");

        let wb = read_workbook(&report_workbook_xlsx(&ws)).expect("reads workbook");

        let parties = wb
            .sheets
            .iter()
            .find(|s| s.name == "Parties")
            .expect("Parties sheet");
        assert_eq!(parties.headers, vec!["ID", "Name", "Kind"]);
        assert_eq!(parties.rows.len(), 1);
        assert_eq!(parties.rows[0].1[0], "P00");
        assert_eq!(parties.rows[0].1[1], "'=Bosch Corp", "formula guarded");
        assert_eq!(parties.rows[0].1[2], "supplier");

        let goals = wb
            .sheets
            .iter()
            .find(|s| s.name == "Cybersecurity goals")
            .expect("goals sheet");
        assert_eq!(
            goals.headers.last().map(String::as_str),
            Some("Responsible")
        );
        let grow = goals
            .rows
            .iter()
            .find(|(_, r)| r[1] == "Firmware authenticity")
            .expect("goal row");
        assert!(grow.1.last().is_some_and(|c| c.contains("Bosch Corp")));

        let claims = wb
            .sheets
            .iter()
            .find(|s| s.name == "Cybersecurity claims")
            .expect("claims sheet");
        assert_eq!(
            claims.headers.last().map(String::as_str),
            Some("Responsible")
        );
        let crow = claims
            .rows
            .iter()
            .find(|(_, r)| r[1] == "Secure boot enforced")
            .expect("claim row");
        assert!(crow.1.last().is_some_and(|c| c.contains("Bosch Corp")));
    }
}
