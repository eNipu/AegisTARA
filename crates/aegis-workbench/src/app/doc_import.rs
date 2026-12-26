//! Document import command (242): a PDF, DOCX or Markdown file becomes the
//! selected element's description Markdown, via `aegis_client::doc_import`
//! (D45, job 237), as one undoable edit.

use std::path::Path;

use aegis_client::doc_import::{
    ImportFormat, build_description_import_edit, import_document_bytes,
};
use aegis_client::phrase::Explain as _;
use aegis_client::properties::element_of;
use gpui::{Context, PathPromptOptions, Window};
use gpui_component::notification::Notification;

use super::widgets;
use super::workbench::Workbench;

/// The import format of `path` by its extension, if supported.
fn format_of(path: &Path) -> Option<ImportFormat> {
    match path
        .extension()
        .and_then(|e| e.to_str())?
        .to_ascii_lowercase()
        .as_str()
    {
        "pdf" => Some(ImportFormat::Pdf),
        "docx" => Some(ImportFormat::Docx),
        "md" | "markdown" => Some(ImportFormat::Markdown),
        _ => None,
    }
}

impl Workbench {
    /// Asks the OS for a PDF, DOCX or Markdown file and imports it into the
    /// selected element's description as one undoable edit. The conversion
    /// runs on the blocking pool (R5); nothing is applied on failure.
    pub(super) fn prompt_document_import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.hosted_leaving() {
            return;
        }
        if self.refuse_read_only(cx) {
            return;
        }
        let Some(target) = self.inspector().read(cx).selection().and_then(element_of) else {
            self.set_note(Some(self.catalog.tr("doc-import-no-selection")), cx);
            return;
        };
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(self.catalog.tr("cmd-import-document").into()),
        });
        let executor = cx.background_executor().clone();
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let Some(path) = paths.first().cloned() else {
                return;
            };
            let name = path.file_name().map_or_else(
                || path.to_string_lossy().into_owned(),
                |n| n.to_string_lossy().into_owned(),
            );
            let Some(format) = format_of(&path) else {
                let _ = this.update_in(cx, |w, _, cx| {
                    let note = w
                        .catalog
                        .tr_with("doc-import-unsupported", &[("file", &name)]);
                    w.set_note(Some(note), cx);
                });
                return;
            };
            let read = executor.spawn(async move { std::fs::read(&path) }).await;
            let Ok(bytes) = read else {
                let _ = this.update_in(cx, |w, _, cx| {
                    let err = read
                        .err()
                        .map_or_else(String::new, |e| e.text_in(&w.catalog));
                    let note = w.catalog.tr_with(
                        "doc-import-read-failed",
                        &[("file", &name), ("error", &err)],
                    );
                    w.set_note(Some(note), cx);
                });
                return;
            };
            let imported = executor
                .spawn(async move { import_document_bytes(format, &bytes) })
                .await;
            let _ = this.update_in(cx, |w, window, cx| match imported {
                Ok(doc) => {
                    let chars = doc.markdown.chars().count().to_string();
                    let scanned = doc.scanned_pages.to_string();
                    let edit = build_description_import_edit(target, &doc);
                    if w.apply_edit(&edit, cx) {
                        let note = w
                            .catalog
                            .tr_with("doc-import-done", &[("file", &name), ("chars", &chars)]);
                        w.set_note(Some(note.clone()), cx);
                        widgets::toast(window, Notification::success(note), cx);
                        if doc.scanned_pages > 0 {
                            let extra = w
                                .catalog
                                .tr_with("doc-import-scanned", &[("count", &scanned)]);
                            w.set_note(Some(extra.clone()), cx);
                            widgets::toast(window, Notification::warning(extra), cx);
                        }
                    }
                }
                Err(err) => {
                    let note = w.catalog.tr_with(
                        "doc-import-failed",
                        &[("file", &name), ("error", &err.text_in(&w.catalog))],
                    );
                    w.set_note(Some(note.clone()), cx);
                    widgets::toast(window, Notification::error(note), cx);
                }
            });
        })
        .detach();
    }
}
