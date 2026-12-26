//! DOCX report export (RPT-08, D45) rendered from [`ReportDoc`] via Weavon.
//!
//! Turns [`ReportDoc`] into canonical Markdown (`report_markdown`) and converts
//! it to OOXML `.docx` bytes with `weavon::formats::writer("docx")`, so HTML,
//! PDF, XLSX, and DOCX stay derived from the single [`ReportDoc`] model (RPT-01).

use super::doc::{Block, ReportDoc, Style};
use crate::phrase::Phrase;

fn escape_cell(cell: &str) -> String {
    cell.replace('|', "\\|").replace('\n', " ")
}

/// Renders a [`ReportDoc`] into clean GFM/Pandoc Markdown.
#[must_use]
pub fn report_markdown(doc: &ReportDoc) -> String {
    let words = doc.words();
    let mut out = String::new();
    for block in &doc.blocks {
        match block {
            Block::Heading(level, text) => {
                let hashes = "#".repeat(usize::from((*level).clamp(1, 6)));
                out.push_str(&format!("{hashes} {text}\n\n"));
            }
            Block::Paragraph(text, Style::Draft) => {
                out.push_str(&format!("> **{text}**\n\n"));
            }
            Block::Paragraph(text, Style::Muted) => {
                out.push_str(&format!("*{text}*\n\n"));
            }
            Block::Paragraph(text, Style::Normal) => {
                out.push_str(text);
                out.push_str("\n\n");
            }
            Block::Table { headers, rows } => {
                if headers.is_empty() {
                    continue;
                }
                out.push('|');
                for h in headers {
                    out.push(' ');
                    out.push_str(&escape_cell(h));
                    out.push_str(" |");
                }
                out.push('\n');
                out.push('|');
                for _ in headers {
                    out.push_str(" --- |");
                }
                out.push('\n');
                for row in rows {
                    out.push('|');
                    for i in 0..headers.len() {
                        let cell = row.get(i).map(String::as_str).unwrap_or("");
                        out.push(' ');
                        out.push_str(&escape_cell(cell));
                        out.push_str(" |");
                    }
                    out.push('\n');
                }
                out.push('\n');
            }
            Block::Preformatted(text) => {
                out.push_str("```text\n");
                out.push_str(text);
                if !text.ends_with('\n') {
                    out.push('\n');
                }
                out.push_str("```\n\n");
            }
            Block::Figure(fig) => {
                for panel in &fig.panels {
                    if !panel.caption.is_empty() {
                        let caption =
                            words.tr_with("report-figure-caption", &[("text", &panel.caption)]);
                        out.push_str(&format!("*{caption}*\n\n"));
                    }
                }
            }
            Block::Image { alt, .. } => {
                if !alt.is_empty() {
                    let caption = words.tr_with("report-image-caption", &[("text", alt)]);
                    out.push_str(&format!("*{caption}*\n\n"));
                }
            }
        }
    }
    if !doc.watermark.is_empty() {
        out.push_str("---\n\n");
        out.push_str(&format!("*{}*\n", doc.watermark));
    }
    out
}

/// Weavon was built without its Word format; a packaging mistake.
const NO_WRITER: Phrase = Phrase::Fixed("this build cannot write Word documents");

/// Renders a [`ReportDoc`] into a Microsoft Word `.docx` (OOXML) byte buffer
/// using Weavon (RPT-08, D45).
///
/// # Errors
///
/// Weavon's Markdown reader or DOCX writer failed.
pub fn report_docx(doc: &ReportDoc) -> Result<Vec<u8>, Phrase> {
    let md = report_markdown(doc);
    let failed = |e: &dyn std::fmt::Display| Phrase::new("docx-error-write").with("detail", e);
    let reader = weavon::formats::text_reader("markdown").ok_or(NO_WRITER)?;
    let writer = weavon::formats::writer("docx").ok_or(NO_WRITER)?;
    let mut ctx = weavon::Context::pure();
    let ast = reader
        .read(
            &weavon::Sources::from_text(&md),
            &weavon::ReaderOptions::default(),
            &mut ctx,
        )
        .map_err(|e| failed(&e))?;
    let opts = weavon::WriterOptions::default();
    match writer {
        weavon::Writer::Binary(w) => w.write(&ast, &opts, &mut ctx).map_err(|e| failed(&e)),
        weavon::Writer::Text(w) => w
            .write(&ast, &opts, &mut ctx)
            .map(|s| s.into_string().into_bytes())
            .map_err(|e| failed(&e)),
    }
}
