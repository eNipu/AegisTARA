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
    assert!(!imported.chunks.is_empty(), "RAG chunks extracted");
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
