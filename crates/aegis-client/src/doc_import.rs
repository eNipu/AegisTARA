//! Document import (DOCX, born-digital PDF, and Markdown → canonical Markdown +
//! RAG chunks) powered by `weavon` (D45, job 237).
//!
//! All inputs are treated as untrusted and bounded by [`MAX_DOC_IMPORT_BYTES`]
//! (standard R3) on top of Weavon's internal work limits.

use aegis_model::ElementRef;
use weavon::ast::walk::{walk_blocks_mut, walk_inlines_mut};
use weavon::ast::{Block, Cell, ColSpec, Inline, Pandoc, Row, Table};

use crate::commands::Edit;
use crate::explain::too_many_bytes;
use crate::item_text::{format_markdown_text, lint_markdown_text};
use crate::phrase::Phrase;

/// Hard size cap on imported document bytes (16 MiB, standard R3).
pub const MAX_DOC_IMPORT_BYTES: usize = 16 * 1024 * 1024;

/// Supported input document formats for [`import_document_bytes`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImportFormat {
    /// Microsoft Word OOXML (`.docx`).
    Docx,
    /// Born-digital PDF (`.pdf`, text-fidelity extraction; scanned pages flagged).
    Pdf,
    /// Markdown (`.md`) normalized and linted via Weavon.
    Markdown,
}

/// Result of converting an external document into Markdown and RAG chunks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportedDocument {
    /// Clean canonical Markdown ready for element descriptions or item definition.
    pub markdown: String,
    /// Heading-aware RAG chunks extracted via `weavon::rag::chunk_document`.
    pub chunks: Vec<String>,
    /// Non-fatal diagnostics (e.g. scanned PDF pages or structural lint warnings).
    pub diagnostics: Vec<String>,
    /// Count of PDF pages that contained no extractable text (`SCANNED_PAGE`).
    pub scanned_pages: usize,
}

/// This build has no converter for the format; a packaging mistake.
const NO_CONVERTER: Phrase = Phrase::Fixed("this build cannot convert this kind of document");

/// The converter refused the document; `error` is its own reason.
fn invalid(format: &'static str, error: &dyn std::fmt::Display) -> Phrase {
    Phrase::new("doc-import-invalid")
        .with("format", format)
        .with("detail", error)
}

/// The text of a table cell on one line; ` / ` stands between paragraphs,
/// lines and list items.
fn one_line(blocks: &[Block], out: &mut Vec<Inline>) {
    let mut part = |inlines: &[Inline]| {
        if !out.is_empty() && !inlines.is_empty() {
            out.extend([Inline::Space, Inline::Str("/".into()), Inline::Space]);
        }
        out.extend_from_slice(inlines);
    };
    for block in blocks {
        match block {
            Block::Plain(text) | Block::Para(text) => {
                text.split(|i| *i == Inline::LineBreak).for_each(&mut part);
            }
            Block::LineBlock(lines) => lines.iter().for_each(|line| part(line)),
            Block::Header(header) => part(&header.2),
            Block::CodeBlock(code) => {
                let text = code.1.replace(['\r', '\n'], " ");
                part(&[Inline::code(code.0.clone(), text.into())]);
            }
            Block::RawBlock(_) | Block::HorizontalRule => {}
            nested => {
                let mut inner = Vec::new();
                match nested {
                    Block::BlockQuote(blocks) => one_line(blocks, &mut inner),
                    Block::Div(div) => one_line(&div.1, &mut inner),
                    Block::Figure(figure) => one_line(&figure.2, &mut inner),
                    Block::BulletList(items) => {
                        items.iter().for_each(|item| one_line(item, &mut inner));
                    }
                    Block::OrderedList(list) => {
                        list.1.iter().for_each(|item| one_line(item, &mut inner));
                    }
                    Block::DefinitionList(items) => {
                        for (term, meanings) in items {
                            one_line(&[Block::Plain(term.clone())], &mut inner);
                            meanings.iter().for_each(|m| one_line(m, &mut inner));
                        }
                    }
                    Block::Table(table) => rows_of(table).for_each(|row| {
                        row.cells
                            .iter()
                            .for_each(|c| one_line(&c.content, &mut inner));
                    }),
                    _ => {}
                }
                part(&inner);
            }
        }
    }
}

fn rows_of(table: &Table) -> impl Iterator<Item = &Row> {
    let bodies = table
        .bodies
        .iter()
        .flat_map(|b| b.head.iter().chain(&b.body));
    table.head.rows.iter().chain(bodies).chain(&table.foot.rows)
}

/// One line of text for each cell of `rows`. A cell merged over several rows
/// is written in each of them, so every row can be read alone; over several
/// columns it is written in the first.
fn plain_rows(rows: &mut [Row], columns: usize) {
    // For each column: the rows still covered from above, and the text.
    let mut above: Vec<(i64, Vec<Inline>)> = vec![(0, Vec::new()); columns];
    for row in rows {
        let mut cells = std::mem::take(&mut row.cells).into_iter();
        let mut line: Vec<Vec<Inline>> = Vec::with_capacity(columns);
        while line.len() < columns {
            let column = line.len();
            if above[column].0 > 0 {
                above[column].0 -= 1;
                line.push(above[column].1.clone());
                continue;
            }
            let mut text = Vec::new();
            let cell = cells.next().unwrap_or_default();
            one_line(&cell.content, &mut text);
            walk_inlines_mut(&mut text, |i| {
                if matches!(i, Inline::LineBreak | Inline::SoftBreak) {
                    *i = Inline::Space;
                }
            });
            let width = usize::try_from(cell.col_span).unwrap_or(1).max(1);
            for covered in &mut above[column..columns.min(column.saturating_add(width))] {
                covered.0 = cell.row_span - 1;
                covered.1 = std::mem::take(&mut text);
                line.push(covered.1.clone());
            }
        }
        row.cells = line
            .into_iter()
            .map(|text| Cell {
                content: vec![Block::Plain(text)],
                ..Cell::default()
            })
            .collect();
    }
}

/// Markdown tables have one line per row and no merged cells. The writer puts
/// `[TABLE]` in place of any other table, and nearly every table made in Word
/// is such a table, so they are made plain first.
pub(crate) fn plain_tables(doc: &mut Pandoc) {
    walk_blocks_mut(doc, |block| {
        let Block::Table(table) = block else {
            return;
        };
        let columns = table.col_specs.len();
        // Few tables say which row is their heading; it is the first one.
        if table.head.rows.is_empty()
            && let Some(body) = table.bodies.first_mut()
            && !body.body.is_empty()
        {
            table.head.rows.push(body.body.remove(0));
        }
        for spec in &mut table.col_specs {
            spec.width = ColSpec::default().width;
        }
        plain_rows(&mut table.head.rows, columns);
        for body in &mut table.bodies {
            plain_rows(&mut body.head, columns);
            plain_rows(&mut body.body, columns);
        }
        plain_rows(&mut table.foot.rows, columns);
    });
}

fn write_markdown(doc: &Pandoc, ctx: &mut weavon::Context) -> Result<String, Phrase> {
    let writer = weavon::formats::writer("gfm")
        .or_else(|| weavon::formats::writer("markdown"))
        .ok_or(NO_CONVERTER)?;
    let mut opts = weavon::WriterOptions::default();
    // Without these the writer has no tables, no strikethrough and no task
    // lists. HTML stays off: the text view shows tags as text.
    opts.extensions = weavon::default_extensions("gfm");
    opts.extensions.disable(weavon::Extension::RawHtml);
    let out = match writer {
        weavon::Writer::Text(w) => w
            .write(doc, &opts, ctx)
            .map(|s| s.to_string())
            .map_err(|e| invalid("Markdown", &e))?,
        weavon::Writer::Binary(w) => {
            let bytes = w
                .write(doc, &opts, ctx)
                .map_err(|e| invalid("Markdown", &e))?;
            String::from_utf8(bytes).map_err(|e| invalid("Markdown", &e))?
        }
    };
    Ok(out)
}

fn extract_chunks(doc: &Pandoc, ctx: &mut weavon::Context) -> Vec<String> {
    let mut cleaned = doc.clone();
    weavon::rag::clean_ast_for_llm(&mut cleaned, None);
    match weavon::rag::chunk_document(&cleaned, &weavon::rag::ChunkOptions::default(), ctx) {
        Ok(chunks) => chunks.into_iter().map(|c| c.markdown).collect(),
        Err(_) => Vec::new(),
    }
}

/// Converts untrusted `bytes` of `format` into clean canonical Markdown and
/// heading-aware RAG chunks using Weavon (D45).
///
/// # Errors
///
/// Refuses empty payloads, payloads larger than [`MAX_DOC_IMPORT_BYTES`], and
/// malformed/corrupt DOCX or PDF files.
pub fn import_document_bytes(
    format: ImportFormat,
    bytes: &[u8],
) -> Result<ImportedDocument, Phrase> {
    if bytes.is_empty() {
        return Err("the document is empty".into());
    }
    if bytes.len() > MAX_DOC_IMPORT_BYTES {
        return Err(too_many_bytes("size-document", MAX_DOC_IMPORT_BYTES));
    }

    let mut ctx = weavon::Context::pure();
    let mut reader_opts = weavon::ReaderOptions::default();
    reader_opts.extensions = weavon::default_extensions(match format {
        ImportFormat::Docx => "docx",
        ImportFormat::Pdf => "pdf",
        ImportFormat::Markdown => "markdown",
    });

    let (doc, markdown, mut diagnostics, scanned_pages) = match format {
        ImportFormat::Docx => {
            let reader = weavon::formats::reader("docx").ok_or(NO_CONVERTER)?;
            let mut doc = match reader {
                weavon::Reader::Binary(r) => r
                    .read(bytes, &reader_opts, &mut ctx)
                    .map_err(|e| invalid("DOCX", &e))?,
                weavon::Reader::Text(r) => {
                    let s = std::str::from_utf8(bytes).map_err(|e| invalid("DOCX", &e))?;
                    r.read(&weavon::Sources::from_text(s), &reader_opts, &mut ctx)
                        .map_err(|e| invalid("DOCX", &e))?
                }
            };
            plain_tables(&mut doc);
            let md = write_markdown(&doc, &mut ctx)?;
            let diags = ctx
                .diagnostics()
                .iter()
                .map(|d| format!("{}: {}", d.code, d.message))
                .collect();
            (doc, md, diags, 0usize)
        }
        ImportFormat::Pdf => {
            let mut doc =
                weavon::read_pdf(bytes, &reader_opts, &mut ctx).map_err(|e| invalid("PDF", &e))?;
            let mut scanned = 0usize;
            let mut diags = Vec::new();
            for d in ctx.diagnostics() {
                if d.code == weavon::SCANNED_PAGE_DIAGNOSTIC_CODE {
                    scanned += 1;
                }
                diags.push(format!("{}: {}", d.code, d.message));
            }
            plain_tables(&mut doc);
            let md = write_markdown(&doc, &mut ctx)?;
            (doc, md, diags, scanned)
        }
        ImportFormat::Markdown => {
            let text = std::str::from_utf8(bytes).map_err(|e| invalid("Markdown", &e))?;
            // Tidying is a courtesy: where it could change the meaning, the
            // text comes in as it is.
            let formatted = format_markdown_text(text).unwrap_or_else(|_| text.to_owned());
            let reader = weavon::formats::text_reader("markdown").ok_or(NO_CONVERTER)?;
            let doc = reader
                .read(
                    &weavon::Sources::from_text(&formatted),
                    &reader_opts,
                    &mut ctx,
                )
                .map_err(|e| invalid("Markdown", &e))?;
            let diags = lint_markdown_text(&formatted)
                .into_iter()
                .map(|d| format!("{}: {}", d.code, d.message))
                .collect();
            (doc, formatted, diags, 0usize)
        }
    };

    let chunks = extract_chunks(&doc, &mut ctx);
    if scanned_pages > 0 {
        diagnostics.push(format!(
            "{scanned_pages} scanned PDF page(s) had no extractable text"
        ));
    }

    Ok(ImportedDocument {
        markdown,
        chunks,
        diagnostics,
        scanned_pages,
    })
}

/// Builds a single undoable [`Edit::SetDescription`] applying an imported
/// document's Markdown to `target` (used with provenance `Import`).
#[must_use]
pub fn build_description_import_edit(target: ElementRef, imported: &ImportedDocument) -> Edit {
    Edit::SetDescription {
        target,
        text: imported.markdown.clone(),
    }
}
