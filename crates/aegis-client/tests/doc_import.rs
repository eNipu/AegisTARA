//! Integration tests for Weavon Markdown fmt/lint, DOCX/PDF import, and DOCX report export (D45, 237).

use aegis_client::doc_import::{ImportFormat, MAX_DOC_IMPORT_BYTES, import_document_bytes};
use aegis_client::item_text::{format_markdown_text, lint_markdown_text};
use aegis_client::report::{Block, ReportDoc, Style, report_docx};

#[test]
fn weavon_markdown_format_and_lint_work() {
    let messy = "# Heading 1\r\n\r\n### Skipped Heading\r\n\r\n* item 1\r\n* item 2\r\n\r\n[](https://example.com)\r\n";
    let formatted = format_markdown_text(messy).expect("format markdown");
    assert!(!formatted.contains('\r'), "CRLF normalized to LF");
    assert!(formatted.contains("- item 1"), "bullets canonicalized");

    let lints = lint_markdown_text(&formatted);
    let codes: Vec<&str> = lints.iter().map(|d| d.code.as_str()).collect();
    assert!(
        codes.contains(&"W001"),
        "expected W001 skipped heading level, got {codes:?}"
    );
    assert!(
        codes.contains(&"W003"),
        "expected W003 empty link text, got {codes:?}"
    );
    let at = lints[0].range.clone().expect("a place");
    assert!(formatted[at].contains("Skipped Heading"));
    let contents = "[1. Größe](#1-größe)\n\n# 1. Größe\n";
    assert_eq!(lint_markdown_text(contents), [], "numbered headings");
}

/// The formatter would turn `0012)` into a numbered list, so it refuses.
#[test]
fn a_text_that_cannot_be_tidied_is_imported_as_it_is() {
    let text = "- Kept with (ADR\n  0012) together.\n";
    assert!(format_markdown_text(text).is_err(), "still refused");
    let imported = import_document_bytes(ImportFormat::Markdown, text.as_bytes()).expect("imports");
    assert_eq!(imported.markdown, text);
}

#[test]
fn docx_export_and_import_roundtrip_preserves_en_and_ja_content() {
    let doc = ReportDoc {
        title: "Brake ECU TARA / ブレーキECU".into(),
        watermark: "CONFIDENTIAL".into(),
        language: "en".into(),
        blocks: vec![
            Block::Heading(1, "Brake ECU TARA / ブレーキECU".into()),
            Block::Paragraph(
                "CAN-FD braking command integrity and ファームウェア改ざん防止.".into(),
                Style::Normal,
            ),
            Block::Table {
                headers: vec!["ID".into(), "Threat".into(), "Risk".into()],
                rows: vec![vec![
                    "T01".into(),
                    "CAN-FD Spoofing / なりすまし".into(),
                    "High".into(),
                ]],
            },
        ],
    };

    let docx_bytes = report_docx(&doc).expect("export DOCX");
    assert!(
        docx_bytes.starts_with(b"PK\x03\x04"),
        "DOCX must be a valid OOXML ZIP container"
    );

    let imported =
        import_document_bytes(ImportFormat::Docx, &docx_bytes).expect("import DOCX back");
    assert!(imported.markdown.contains("Brake ECU TARA"));
    assert!(imported.markdown.contains("ブレーキECU"));
    assert!(imported.markdown.contains("ファームウェア改ざん防止"));
    assert!(imported.markdown.contains("CAN-FD Spoofing"));
}

/// Twice the brackets took four times as long: minutes for a text like this.
#[test]
fn many_open_brackets_do_not_stall_an_import() {
    let start = std::time::Instant::now();
    for open in ["[", "![", "[^", "[a]("] {
        let text = open.repeat(400_000 / open.len());
        let _ = import_document_bytes(ImportFormat::Markdown, text.as_bytes());
        let _ = lint_markdown_text(&text);
    }
    assert!(start.elapsed().as_secs() < 20, "{:?}", start.elapsed());
}

#[test]
fn hostile_empty_and_oversized_imports_are_refused_safely() {
    assert!(import_document_bytes(ImportFormat::Docx, b"").is_err());
    assert!(import_document_bytes(ImportFormat::Pdf, b"not-a-pdf").is_err());
    assert!(import_document_bytes(ImportFormat::Docx, b"not-a-zip").is_err());

    let oversized = vec![b'a'; MAX_DOC_IMPORT_BYTES + 1];
    let err = import_document_bytes(ImportFormat::Markdown, &oversized)
        .expect_err("oversized document must be rejected");
    assert!(err.to_string().contains("larger than"), "{err}");
}
/// A Word file as Word writes it: column widths, a merged cell, two
/// paragraphs and a list in one cell.
#[test]
fn a_word_table_keeps_its_content() {
    const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
    let p = |text: &str| format!("<w:p><w:r><w:t>{text}</w:t></w:r></w:p>");
    let cell = |more: &str, body: &str| {
        format!("<w:tc><w:tcPr><w:tcW w:w=\"2000\" w:type=\"dxa\"/>{more}</w:tcPr>{body}</w:tc>")
    };
    let row = |cells: &[String]| format!("<w:tr>{}</w:tr>", cells.concat());
    let table = [
        row(&[
            cell("", &p("Asset")),
            cell("", &p("Threat")),
            cell("", &p("Notes")),
        ]),
        row(&[
            cell("<w:vMerge w:val=\"restart\"/>", &p("Gateway")),
            cell("", &p("Spoofing")),
            cell("", &(p("First line.") + &p("Second line."))),
        ]),
        row(&[
            cell("<w:vMerge/>", &p("")),
            cell("", &p("Tampering")),
            cell(
                "",
                "<w:p><w:r><w:t>a</w:t><w:br/><w:t>b | c</w:t></w:r></w:p>",
            ),
        ]),
        row(&[
            cell("<w:gridSpan w:val=\"2\"/>", &p("Wide")),
            cell("", &p("end")),
        ]),
    ]
    .concat();
    let document = format!(
        "<w:document xmlns:w=\"{W}\"><w:body>{}<w:tbl><w:tblPr><w:tblW w:w=\"5000\" w:type=\"pct\"/><w:tblLayout w:type=\"fixed\"/></w:tblPr><w:tblGrid><w:gridCol w:w=\"2000\"/><w:gridCol w:w=\"2000\"/><w:gridCol w:w=\"4000\"/></w:tblGrid>{table}</w:tbl>{}</w:body></w:document>",
        p("Before"),
        p("After")
    );
    let relations = "<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"word/document.xml\"/></Relationships>";
    let types = "<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Override PartName=\"/word/document.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml\"/></Types>";
    let file = crate::zip::zip(&[
        ("[Content_Types].xml".into(), types.into()),
        ("_rels/.rels".into(), relations.into()),
        ("word/document.xml".into(), document.into_bytes()),
    ]);
    let text = import_document_bytes(ImportFormat::Docx, &file)
        .expect("imports")
        .markdown;
    let rows: Vec<Vec<String>> = text
        .lines()
        .filter(|l| l.starts_with('|') && !l.contains("---"))
        .map(|l| {
            let l = l.trim_matches('|').replace("\\|", "¦");
            l.split('|').map(|c| c.trim().replace('¦', "|")).collect()
        })
        .collect();
    assert_eq!(
        rows,
        [
            ["Asset", "Threat", "Notes"],
            ["Gateway", "Spoofing", "First line. / Second line."],
            ["Gateway", "Tampering", "a / b | c"],
            ["Wide", "", "end"],
        ],
        "{text}"
    );
    assert!(text.contains("Before") && text.contains("After"));
}
#[test]
fn formatting_and_importing_text_changes_no_content() {
    let text = "CAN_RX_Buffer needs 5 V <br> now\n\n| a | b |\n| --- | --- |\n| 1 | 2 |\n";
    assert_eq!(format_markdown_text(text).expect("formats"), text, "HTML");
    let text = text.replace("<br> ", "");
    let imported = import_document_bytes(ImportFormat::Markdown, text.as_bytes()).expect("imports");
    let out = imported.markdown;
    assert!(out.contains("CAN_RX_Buffer needs 5 V now"), "{out}");
    assert!(out.contains("| 1   | 2   |"), "{out}");
}
