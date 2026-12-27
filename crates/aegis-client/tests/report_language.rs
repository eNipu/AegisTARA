//! A Japanese report is Japanese (backlog 241): the built-in sample exists in
//! full Japanese, so an English word in its report comes from the program.

use std::collections::BTreeMap;

use aegis_client::demo::demo_workspace;
use aegis_client::excel::{ExcelMapping, WorkbookData, preview_import, read_workbook};
use aegis_client::i18n::Language;
use aegis_client::report::doc::{Block, report_doc_with_options};
use aegis_client::report::profile::{ReportLanguage, ReportOptions};
use aegis_client::report::{ExportKind, ReportContext, export_report_bytes};
use aegis_client::workspace::Workspace;
use aegis_model::Project;

/// English the reader expects: names of products and technologies in the
/// sample, the gate names of a tree, and identifiers.
const EXPECTED: [&str; 12] = [
    "AegisTARA",
    "Bluetooth",
    "Community",
    "Ethernet",
    "Nocturne",
    "One",
    "Cases",
    "SEQ",
    "Web API",
    "sha256",
    "eu-cra",
    "AND",
];

fn ctx() -> ReportContext {
    ReportContext {
        project: "P".into(),
        user: "U".into(),
        now_ms: 1_792_956_600_000,
        seq: 1,
        unsaved: false,
        community: true,
    }
}

fn japanese() -> ReportOptions {
    let mut opts = ReportOptions::default();
    opts.profile.language = ReportLanguage::Japanese;
    opts
}

/// The English words of `text`: runs of three or more letters with a lower
/// case one after the first, without the expected names.
fn english(text: &str) -> Vec<String> {
    // A drawing may cut a name short: "Bluetoo…".
    let mut text = text.replace("Bluetoo…", " ");
    for name in EXPECTED {
        text = text.replace(name, " ");
    }
    text.split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| w.len() > 2 && w.chars().all(|c| c.is_ascii_alphabetic()))
        .filter(|w| w.chars().skip(1).any(|c| c.is_ascii_lowercase()))
        .map(str::to_owned)
        .collect()
}

/// Every English word with the first text it was found in.
fn leaks<'a>(texts: impl IntoIterator<Item = &'a str>) -> BTreeMap<String, String> {
    let mut found = BTreeMap::new();
    for text in texts {
        for word in english(text) {
            found
                .entry(word)
                .or_insert_with(|| text.chars().take(120).collect());
        }
    }
    found
}

fn report_texts(ws: &Workspace, opts: &ReportOptions) -> Vec<String> {
    let mut texts = Vec::new();
    collect(report_doc_with_options(ws, &ctx(), opts).blocks, &mut texts);
    texts
}

fn collect(blocks: Vec<Block>, texts: &mut Vec<String>) {
    for block in blocks {
        match block {
            Block::Heading(_, t) | Block::Paragraph(t, _) | Block::Preformatted(t) => {
                texts.push(t);
            }
            Block::Text(runs) => texts.push(runs.into_iter().map(|r| r.text).collect()),
            Block::List { items, .. } => {
                items.into_iter().for_each(|item| collect(item, texts));
            }
            Block::Table { headers, rows } => {
                texts.extend(headers);
                texts.extend(rows.into_iter().flatten());
            }
            Block::Figure(figure) => {
                for panel in figure.panels {
                    texts.push(panel.caption);
                    // The quoted parts of the drawing are its texts.
                    let list = format!("{:?}", panel.list);
                    texts.extend(list.split('"').skip(1).step_by(2).map(str::to_owned));
                }
            }
            Block::Image(_) => {}
        }
    }
}

/// The sample as a draft: no goals and no decisions, so it has problems.
fn draft(base: &Project) -> Project {
    let mut project = base.clone();
    let threats: Vec<_> = project.threat_scenarios().map(|(_, id, _)| id).collect();
    for threat in threats {
        project
            .apply(aegis_model::Op::SetRiskTreatment {
                threat,
                treatment: None,
                provenance: aegis_model::Provenance::new(
                    "u",
                    1,
                    aegis_model::ProvenanceSource::Human,
                ),
            })
            .expect("applies");
    }
    project
}

#[test]
fn a_japanese_report_has_no_english_of_its_own() {
    let ws = demo_workspace(Language::Ja);
    let texts = report_texts(&ws, &japanese());
    assert!(texts.len() > 500, "the sample fills the report");
    let found = leaks(texts.iter().map(String::as_str));
    assert!(found.is_empty(), "English in the report: {found:#?}");
}

#[test]
fn the_frame_of_a_japanese_html_report_is_japanese() {
    let ws = demo_workspace(Language::Ja);
    let bytes = export_report_bytes(&ws, ExportKind::Report, &ctx(), &japanese(), None, false)
        .expect("exports");
    let html = String::from_utf8(bytes).expect("UTF-8");
    assert!(html.contains("<html lang=\"ja\">"), "marked as Japanese");
    let (_, body) = html.split_once("</style>").expect("a style sheet");
    // The text between the tags; the drawings have their own checks.
    let mut texts = Vec::new();
    for part in body.split('<').skip(1) {
        texts.extend(part.split_once('>').map(|(_, text)| text));
    }
    assert!(
        texts.contains(&"目次"),
        "the table of contents has its title"
    );
    let found = leaks(texts);
    assert!(found.is_empty(), "English in the page: {found:#?}");
}

#[test]
fn problems_and_the_comparison_are_japanese_too() {
    let base = demo_workspace(Language::Ja).project().clone();
    let ws = Workspace::new(draft(&base), 0);
    let mut opts = japanese();
    opts.profile.filters.baseline = Some("基準".to_owned());
    opts.baseline_project = Some(std::sync::Arc::new(base));
    let texts = report_texts(&ws, &opts);
    assert!(
        texts
            .iter()
            .any(|t| t.contains("リスク対応が決まっていません")),
        "the draft has problems"
    );
    assert!(texts.iter().any(|t| t == "変更"), "the comparison is there");
    let found = leaks(texts.iter().map(String::as_str));
    assert!(found.is_empty(), "English in the report: {found:#?}");
}

#[test]
fn a_japanese_workbook_is_japanese_marked_and_can_be_imported_again() {
    let ws = demo_workspace(Language::Ja);
    let export = |opts: &ReportOptions| {
        let bytes = export_report_bytes(&ws, ExportKind::ReportXlsx, &ctx(), opts, None, false)
            .expect("exports");
        read_workbook(&bytes).expect("reads")
    };
    let book = export(&japanese());
    let mut texts: Vec<&str> = Vec::new();
    for sheet in &book.sheets {
        texts.push(&sheet.name);
        texts.extend(sheet.headers.iter().map(String::as_str));
        texts.extend(sheet.rows.iter().flat_map(|(_, r)| r).map(String::as_str));
    }
    let found = leaks(texts.iter().copied());
    assert!(found.is_empty(), "English in the workbook: {found:#?}");
    let mark = "AegisTARA Community版で作成。非商用利用に限ります。";
    assert!(texts.contains(&mark), "the workbook says how it was made");

    // Read back into an empty project, the Japanese register gives what the
    // English one gives.
    let back = |book: &WorkbookData, name: &str| {
        let sheet = book.sheets.iter().find(|s| s.name == name).expect(name);
        let mut mapping = ExcelMapping::auto_detect(&sheet.headers);
        mapping.sheet = Some(name.to_owned());
        let mut project = Project::new(std::sync::Arc::clone(ws.project().methodology()));
        let preview = preview_import(&project, book, &mapping, "u", 1).expect("reads");
        for op in preview.ops {
            project.apply(op).expect("applies");
        }
        let mut threats: Vec<_> = project
            .threat_scenarios()
            .map(|(_, _, t)| {
                let goals = t.goals().len();
                format!("{} {:?} {goals}", t.name(), t.treatment())
            })
            .collect();
        threats.sort();
        // Importing the same file again changes nothing and refuses nothing.
        let again = preview_import(&project, book, &mapping, "u", 2).expect("reads");
        assert_eq!(again.goals_to_add, 0);
        assert_eq!(again.unmapped_rows, vec![], "the second import");
        let mut names: Vec<_> = project
            .cybersecurity_goals()
            .map(|(_, _, g)| g.name().to_owned())
            .chain(
                project
                    .damage_scenarios()
                    .map(|(_, _, d)| d.name().to_owned()),
            )
            .chain(
                project
                    .cybersecurity_claims()
                    .map(|(_, _, c)| c.name().to_owned()),
            )
            .collect();
        names.sort();
        (threats, names, preview.unmapped_rows.len())
    };
    let english_book = export(&ReportOptions::default());
    let from_english = back(&english_book, "Risk register");
    assert_eq!(back(&book, "リスクレジスタ"), from_english);
    let mut expected: Vec<_> = ws
        .project()
        .threat_scenarios()
        .map(|(_, _, t)| format!("{} {:?} {}", t.name(), t.treatment(), t.goals().len()))
        .collect();
    expected.sort();
    assert_eq!(from_english.0, expected, "every threat with all its goals");
    assert_eq!(from_english.2, 0, "no row is left over");
}
