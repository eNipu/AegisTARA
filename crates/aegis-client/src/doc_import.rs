//! Document import (DOCX, born-digital PDF, and Markdown → canonical Markdown +
//! RAG chunks) powered by `weavon` (D45, job 237).
//!
//! All inputs are treated as untrusted and bounded by [`MAX_DOC_IMPORT_BYTES`]
//! (standard R3) on top of Weavon's internal work limits.

use aegis_model::ElementRef;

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

fn write_markdown(doc: &weavon::ast::Pandoc, ctx: &mut weavon::Context) -> Result<String, Phrase> {
    let writer = weavon::formats::writer("gfm")
        .or_else(|| weavon::formats::writer("markdown"))
        .ok_or(NO_CONVERTER)?;
    let opts = weavon::WriterOptions::default();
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

fn extract_chunks(doc: &weavon::ast::Pandoc, ctx: &mut weavon::Context) -> Vec<String> {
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
    let reader_opts = weavon::ReaderOptions::default();

    let (doc, markdown, mut diagnostics, scanned_pages) = match format {
        ImportFormat::Docx => {
            let reader = weavon::formats::reader("docx").ok_or(NO_CONVERTER)?;
            let doc = match reader {
                weavon::Reader::Binary(r) => r
                    .read(bytes, &reader_opts, &mut ctx)
                    .map_err(|e| invalid("DOCX", &e))?,
                weavon::Reader::Text(r) => {
                    let s = std::str::from_utf8(bytes).map_err(|e| invalid("DOCX", &e))?;
                    r.read(&weavon::Sources::from_text(s), &reader_opts, &mut ctx)
                        .map_err(|e| invalid("DOCX", &e))?
                }
            };
            let md = write_markdown(&doc, &mut ctx)?;
            let diags = ctx
                .diagnostics()
                .iter()
                .map(|d| format!("{}: {}", d.code, d.message))
                .collect();
            (doc, md, diags, 0usize)
        }
        ImportFormat::Pdf => {
            let doc =
                weavon::read_pdf(bytes, &reader_opts, &mut ctx).map_err(|e| invalid("PDF", &e))?;
            let mut scanned = 0usize;
            let mut diags = Vec::new();
            for d in ctx.diagnostics() {
                if d.code == weavon::SCANNED_PAGE_DIAGNOSTIC_CODE {
                    scanned += 1;
                }
                diags.push(format!("{}: {}", d.code, d.message));
            }
            let md = write_markdown(&doc, &mut ctx)?;
            (doc, md, diags, scanned)
        }
        ImportFormat::Markdown => {
            let text = std::str::from_utf8(bytes).map_err(|e| invalid("Markdown", &e))?;
            let formatted = format_markdown_text(text).map_err(|e| invalid("Markdown", &e))?;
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
