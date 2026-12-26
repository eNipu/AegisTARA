//! ReqIF exchange: reading a file a foreign requirements tool exported into
//! the local project, and writing the project back out as a ReqIF file. The
//! codec lives in `aegis_client::reqif`; this module picks the file, keeps
//! every completion on the workspace that opened the picker, and reports.

use std::io::Read as _;
use std::path::{Path, PathBuf};

use aegis_client::phrase::{Explain as _, Phrase};
use aegis_client::reqif::{Import, MAX_REQIF_BYTES, export_reqif, import_reqif};
use aegis_client::settings::{default_export_dir, write_private_file};
use aegis_model::Project;
use gpui::{Context, PathPromptOptions, Window};

use super::workbench::{Workbench, now_ms};
use crate::local;

impl Workbench {
    /// File > Import ReqIF: reads a ReqIF file into the local project.
    pub(super) fn prompt_reqif_import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.hosted.is_some() {
            self.set_note(Some(self.catalog.tr("workbench-reqif-hosted")), cx);
            return;
        }
        if self.refuse_read_only(cx) {
            return;
        }
        let generation = self.workspace_generation;
        let revision = self.workspace.revision();
        let project = self.workspace.project().clone();
        let actor = self.actor.clone();
        let now = now_ms();
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(self.catalog.tr("cmd-import-reqif").into()),
        });
        let executor = cx.background_executor().clone();
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let name = path.file_name().map_or_else(
                || path.to_string_lossy().into_owned(),
                |n| n.to_string_lossy().into_owned(),
            );
            let read = executor.spawn(async move { read_reqif_file(&path) }).await;
            let text = match read {
                Ok(text) => text,
                Err(error) => {
                    let _ = this.update_in(cx, |w, _, cx| {
                        if !can_land_reqif_import(w, generation, revision, cx) {
                            return;
                        }
                        let note = w.catalog.tr_with(
                            "workbench-reqif-import-read",
                            &[("file", &name), ("error", &error.text_in(&w.catalog))],
                        );
                        w.set_note(Some(note), cx);
                    });
                    return;
                }
            };
            let parsed = executor
                .spawn(async move { import_reqif(&project, &text, &actor, now) })
                .await
                .map_err(|error| error.phrase());
            let _ = this.update_in(cx, |w, _, cx| {
                land_reqif_import(w, generation, revision, parsed, cx)
            });
        })
        .detach();
    }

    /// File > Export ReqIF: writes the local project to a ReqIF file.
    pub(super) fn prompt_reqif_export(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.hosted.is_some() {
            self.set_note(Some(self.catalog.tr("workbench-reqif-hosted")), cx);
            return;
        }
        let generation = self.workspace_generation;
        let dir = self
            .folder()
            .map(Path::to_path_buf)
            .unwrap_or_else(default_export_dir);
        let rx = cx.prompt_for_new_path(&dir, Some("project.reqif"));
        let executor = cx.background_executor().clone();
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(path))) = rx.await else {
                return;
            };
            let pick = this.update_in(cx, |w, _, cx| {
                let pick = export_pick(w, generation, Some(&path));
                if let ExportPick::Invalid(note) = &pick {
                    w.set_note(Some(note.clone()), cx);
                }
                pick
            });
            let Ok(ExportPick::Write {
                project,
                name,
                path,
            }) = pick
            else {
                return;
            };
            let result = executor
                .spawn(async move { write_reqif(&project, &name, &path) })
                .await;
            let _ = this.update_in(cx, |w, _, cx| {
                if w.workspace_generation != generation {
                    return;
                }
                let note = match result {
                    Ok(()) => w.catalog.tr("workbench-reqif-export-saved"),
                    Err(error) => w.catalog.tr_with(
                        "workbench-reqif-export-error",
                        &[("error", &error.text_in(&w.catalog))],
                    ),
                };
                w.set_note(Some(note), cx);
            });
        })
        .detach();
    }
}

/// Reads a ReqIF file of at most [`MAX_REQIF_BYTES`] bytes: a longer file,
/// or bytes that are not UTF-8, is refused.
fn read_reqif_file(path: &Path) -> std::io::Result<String> {
    let file = std::fs::File::open(path)?;
    let mut bytes = Vec::new();
    file.take(MAX_REQIF_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MAX_REQIF_BYTES {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            Phrase::Fixed("the file is larger than 16 MiB"),
        ));
    }
    String::from_utf8(bytes).map_err(|_| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            Phrase::Fixed("the file is not UTF-8 text"),
        )
    })
}

/// What a completed export picker decided: nothing (a cancelled picker or a
/// stale workspace), the refusal of a destination without a `.reqif`
/// extension, or the project to write and where.
enum ExportPick {
    Nothing,
    Invalid(String),
    Write {
        project: Box<Project>,
        name: String,
        path: PathBuf,
    },
}

/// Checks a chosen export destination against the current workspace.
fn export_pick(w: &Workbench, generation: u64, picked: Option<&Path>) -> ExportPick {
    if w.workspace_generation != generation || w.hosted.is_some() {
        return ExportPick::Nothing;
    }
    let Some(path) = picked else {
        return ExportPick::Nothing;
    };
    if !is_reqif_path(path) {
        return ExportPick::Invalid(w.catalog.tr("workbench-reqif-export-invalid"));
    }
    ExportPick::Write {
        project: Box::new(w.workspace.project().clone()),
        name: w.name.clone(),
        path: path.to_path_buf(),
    }
}

/// Whether `path` ends in `.reqif`, in any case.
fn is_reqif_path(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("reqif"))
}

/// Exports `project` under the name `name` and writes it to `path`.
fn write_reqif(project: &Project, name: &str, path: &Path) -> std::io::Result<()> {
    let xml = export_reqif(project, name, now_ms());
    write_private_file(path, xml.as_bytes())
}

/// Applies a finished import, or reports why it cannot land: a departed
/// workspace is ignored, a project that changed meanwhile asks for a retry,
/// and a read-only project refuses. The counts are shown even when the file
/// changed nothing. Shared with the tests.
fn land_reqif_import(
    w: &mut Workbench,
    generation: u64,
    revision: u64,
    parsed: Result<Import, Phrase>,
    cx: &mut Context<Workbench>,
) {
    if !can_land_reqif_import(w, generation, revision, cx) {
        return;
    }
    let import = match parsed {
        Ok(import) => import,
        Err(error) => {
            let note = w.catalog.tr_with(
                "workbench-reqif-import-parse",
                &[("error", &error.text_in(&w.catalog))],
            );
            w.set_note(Some(note), cx);
            return;
        }
    };
    let counts = reqif_counts(w, &import);
    if import.ops.is_empty() {
        w.set_note(Some(counts), cx);
        return;
    }
    w.capture_prev_risks();
    let res = local::apply_ops(&mut w.workspace, import.ops).map_err(|e| e.text_in(&w.catalog));
    w.changed(res, cx);
    if w.note.is_none() {
        w.set_note(Some(counts), cx);
    }
}

fn can_land_reqif_import(
    w: &mut Workbench,
    generation: u64,
    revision: u64,
    cx: &mut Context<Workbench>,
) -> bool {
    if w.workspace_generation != generation || w.hosted.is_some() {
        return false;
    }
    if w.workspace.revision() != revision {
        let note = w.catalog.tr("workbench-reqif-import-retry");
        w.set_note(Some(note), cx);
        return false;
    }
    !w.refuse_read_only(cx)
}

/// The note that reports an import's counts.
fn reqif_counts(w: &Workbench, import: &Import) -> String {
    w.catalog.tr_with(
        "workbench-reqif-import-done",
        &[
            ("added", &import.added.to_string()),
            ("updated", &import.updated.to_string()),
            ("skipped", &import.skipped.to_string()),
            ("shortened", &import.shortened.to_string()),
        ],
    )
}

#[cfg(all(test, any(target_os = "macos", target_os = "windows")))]
mod tests {
    use std::rc::Rc;

    use aegis_client::i18n::{Catalog, Language};
    use aegis_client::settings::Appearance;
    use aegis_model::{ElementKind, ElementRef, ExternalSystem};
    use gpui::{AppContext as _, TestAppContext, VisualTestContext};

    use super::*;

    /// A small foreign file: one requirement, one goal and a link between
    /// them, the shape the prompts' completions handle.
    const REQIF: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
<REQ-IF xmlns=\"http://www.omg.org/spec/ReqIF/20110401/reqif.xsd\" xmlns:x=\"http://www.w3.org/1999/xhtml\">\
<CORE-CONTENT><REQ-IF-CONTENT><SPEC-TYPES>\
<SPEC-OBJECT-TYPE IDENTIFIER=\"t1\" LONG-NAME=\"Requirement\"><SPEC-ATTRIBUTES>\
<ATTRIBUTE-DEFINITION-STRING IDENTIFIER=\"a-name\" LONG-NAME=\"ReqIF.Name\"/>\
</SPEC-ATTRIBUTES></SPEC-OBJECT-TYPE>\
<SPEC-OBJECT-TYPE IDENTIFIER=\"t2\" LONG-NAME=\"Cybersecurity Goal\"><SPEC-ATTRIBUTES>\
<ATTRIBUTE-DEFINITION-XHTML IDENTIFIER=\"a-text\" LONG-NAME=\"ReqIF.Text\"/>\
</SPEC-ATTRIBUTES></SPEC-OBJECT-TYPE>\
</SPEC-TYPES><SPEC-OBJECTS>\
<SPEC-OBJECT IDENTIFIER=\"REQ-1\"><TYPE><SPEC-OBJECT-TYPE-REF>t1</SPEC-OBJECT-TYPE-REF></TYPE><VALUES>\
<ATTRIBUTE-VALUE-STRING THE-VALUE=\"Brake pedal\"><DEFINITION>\
<ATTRIBUTE-DEFINITION-STRING-REF>a-name</ATTRIBUTE-DEFINITION-STRING-REF></DEFINITION>\
</ATTRIBUTE-VALUE-STRING></VALUES></SPEC-OBJECT>\
<SPEC-OBJECT IDENTIFIER=\"GOAL-1\"><TYPE><SPEC-OBJECT-TYPE-REF>t2</SPEC-OBJECT-TYPE-REF></TYPE><VALUES>\
<ATTRIBUTE-VALUE-XHTML><DEFINITION>\
<ATTRIBUTE-DEFINITION-XHTML-REF>a-text</ATTRIBUTE-DEFINITION-XHTML-REF></DEFINITION>\
<THE-VALUE><x:div>Brake requests are authentic.</x:div></THE-VALUE>\
</ATTRIBUTE-VALUE-XHTML></VALUES></SPEC-OBJECT>\
</SPEC-OBJECTS><SPEC-RELATIONS>\
<SPEC-RELATION IDENTIFIER=\"r1\"><SOURCE><SPEC-OBJECT-REF>REQ-1</SPEC-OBJECT-REF></SOURCE>\
<TARGET><SPEC-OBJECT-REF>GOAL-1</SPEC-OBJECT-REF></TARGET></SPEC-RELATION>\
</SPEC-RELATIONS></REQ-IF-CONTENT></CORE-CONTENT></REQ-IF>";

    /// The workbench over the sample project.
    fn open(cx: &mut TestAppContext) -> (gpui::Entity<Workbench>, &mut VisualTestContext) {
        cx.add_window_view(|window, cx| {
            Workbench::new(
                Rc::new(Catalog::load(Language::En)),
                Appearance::Light,
                None,
                window,
                cx,
            )
        })
    }

    /// Parses the sample file against the workbench's project, as the
    /// prompt's background task does.
    fn parse(w: &Workbench, now: u64) -> Result<Import, Phrase> {
        import_reqif(w.workspace.project(), REQIF, "tester", now).map_err(|e| e.phrase())
    }

    /// The project's requirement and goal counts, and the workspace's
    /// revision.
    fn counts(w: &Workbench) -> (usize, usize, u64) {
        (
            w.workspace
                .project()
                .elements(ElementKind::Requirement)
                .count(),
            w.workspace.project().cybersecurity_goals().count(),
            w.workspace.revision(),
        )
    }

    /// A file over the byte cap, or one that is not UTF-8, is refused; a
    /// small text file reads back exactly.
    #[test]
    fn reqif_file_reading_caps_and_decodes() {
        let dir = std::env::temp_dir().join(format!("aegis-079a-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap_or(());
        let broken = dir.join("broken.reqif");
        std::fs::write(&broken, [0xff, 0xfe, b'<', b'>']).unwrap_or(());
        assert!(read_reqif_file(&broken).is_err());
        let big = dir.join("big.reqif");
        std::fs::write(&big, vec![b'x'; MAX_REQIF_BYTES + 1]).unwrap_or(());
        assert!(read_reqif_file(&big).is_err());
        let small = dir.join("small.reqif");
        std::fs::write(&small, REQIF.as_bytes()).unwrap_or(());
        assert!(matches!(read_reqif_file(&small), Ok(text) if text == REQIF));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// An import lands as one edit: the objects, the link and the external
    /// references appear, the note reports the counts, and one undo
    /// restores everything.
    #[gpui::test]
    fn reqif_import_lands_and_one_undo_restores_it(cx: &mut TestAppContext) {
        cx.update(gpui_component::init);
        let (wb, vcx) = open(cx);
        let before = vcx.read_entity(&wb, |w, _| counts(w));
        wb.update_in(vcx, |w, _, cx| {
            let (generation, revision) = (w.workspace_generation, w.workspace.revision());
            land_reqif_import(w, generation, revision, parse(w, 1), cx);
        });
        let after = vcx.read_entity(&wb, |w, _| counts(w));
        assert_eq!((after.0, after.1), (before.0 + 1, before.1 + 1));
        assert!(after.2 > before.2, "one edit landed");

        // The requirement carries the tool's identifier and the link, and
        // the note reports the counts.
        let carried = vcx.read_entity(&wb, |w, _| {
            let p = w.workspace.project();
            let Some((id, requirement)) = p
                .elements(ElementKind::Requirement)
                .find(|(_, e)| e.name() == "Brake pedal")
            else {
                return (false, false, false);
            };
            let refs = p.external_refs(ElementRef::Element(id));
            (
                requirement.links().len() == 1,
                refs.iter()
                    .any(|r| r.system == ExternalSystem::ReqIf && &*r.key == "REQ-1"),
                w.note().is_some(),
            )
        });
        assert_eq!(carried, (true, true, true));

        // One undo restores the pre-import objects, links and external
        // references.
        wb.update_in(vcx, |w, _, cx| {
            let res = local::undo(&mut w.workspace).map_err(|e| e.text_in(&w.catalog));
            w.changed(res, cx);
        });
        let restored = vcx.read_entity(&wb, |w, _| counts(w));
        assert_eq!((restored.0, restored.1), (before.0, before.1));
        let gone = vcx.read_entity(&wb, |w, _| {
            !w.workspace()
                .project()
                .all_external_refs()
                .any(|(_, refs, _)| {
                    refs.iter()
                        .any(|r| r.system == ExternalSystem::ReqIf && &*r.key == "REQ-1")
                })
        });
        assert!(gone, "the tool's identifier left with the objects");
    }

    /// Completions that cannot land — a departed workspace, a project that
    /// changed meanwhile, a read-only project or a broken file — change
    /// nothing, and an empty batch leaves undo and redo alone.
    #[gpui::test]
    fn stale_or_refused_reqif_imports_change_nothing(cx: &mut TestAppContext) {
        cx.update(gpui_component::init);
        let (wb, vcx) = open(cx);
        let before = vcx.read_entity(&wb, |w, _| w.workspace().revision());

        // A completion for a workspace that departed is ignored.
        wb.update_in(vcx, |w, _, cx| {
            let revision = w.workspace.revision();
            land_reqif_import(w, w.workspace_generation + 1, revision, parse(w, 1), cx);
        });
        assert_eq!(
            vcx.read_entity(&wb, |w, _| w.workspace().revision()),
            before
        );

        // A project that changed meanwhile asks for a retry.
        wb.update_in(vcx, |w, _, cx| {
            land_reqif_import(
                w,
                w.workspace_generation,
                w.workspace.revision() + 1,
                parse(w, 1),
                cx,
            );
        });
        assert!(vcx.read_entity(&wb, |w, _| w.note().is_some()));
        assert_eq!(
            vcx.read_entity(&wb, |w, _| w.workspace().revision()),
            before
        );

        // A read-only project refuses the import and keeps its reason.
        wb.update_in(vcx, |w, _, cx| {
            w.set_read_only(Some("locked".into()), cx);
        });
        wb.update_in(vcx, |w, _, cx| {
            land_reqif_import(
                w,
                w.workspace_generation,
                w.workspace.revision(),
                parse(w, 1),
                cx,
            );
        });
        assert!(vcx.read_entity(&wb, |w, _| w.note() == Some("locked")));
        assert_eq!(
            vcx.read_entity(&wb, |w, _| w.workspace().revision()),
            before
        );

        // A file that cannot be parsed reports the failure.
        wb.update_in(vcx, |w, _, cx| {
            w.set_read_only(None, cx);
            land_reqif_import(
                w,
                w.workspace_generation,
                w.workspace.revision(),
                Err("not a ReqIF document".into()),
                cx,
            );
        });
        assert!(vcx.read_entity(&wb, |w, _| {
            w.note()
                .is_some_and(|note| note.contains("not a ReqIF document"))
        }));
        assert_eq!(
            vcx.read_entity(&wb, |w, _| w.workspace().revision()),
            before
        );

        // An empty batch reports its counts and leaves undo and redo alone.
        let marks = vcx.read_entity(&wb, |w, _| {
            (w.workspace().can_undo(), w.workspace().can_redo())
        });
        wb.update_in(vcx, |w, _, cx| {
            land_reqif_import(
                w,
                w.workspace_generation,
                w.workspace.revision(),
                Ok(Import {
                    ops: Vec::new(),
                    added: 0,
                    updated: 0,
                    skipped: 0,
                    shortened: 0,
                }),
                cx,
            );
        });
        assert!(vcx.read_entity(&wb, |w, _| w.note().is_some()));
        assert_eq!(
            vcx.read_entity(&wb, |w, _| {
                (w.workspace().can_undo(), w.workspace().can_redo())
            }),
            marks
        );
        assert_eq!(
            vcx.read_entity(&wb, |w, _| w.workspace().revision()),
            before
        );
    }

    /// An export writes only a `.reqif` destination: an invalid name or a
    /// cancelled picker touches nothing, and the written file carries a
    /// known object identifier from the project.
    #[gpui::test]
    fn reqif_export_writes_only_a_reqif_destination(cx: &mut TestAppContext) {
        cx.update(gpui_component::init);
        let (wb, vcx) = open(cx);
        // One imported requirement gives the export a known identifier.
        wb.update_in(vcx, |w, _, cx| {
            let (generation, revision) = (w.workspace_generation, w.workspace.revision());
            land_reqif_import(w, generation, revision, parse(w, 1), cx);
        });

        let dir = std::env::temp_dir().join(format!("aegis-079a-out-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap_or(());
        let sentinel = dir.join("sentinel.txt");
        std::fs::write(&sentinel, "keep").unwrap_or(());
        let destination = dir.join("project.reqif");

        // A destination without the extension is refused and not touched.
        let pick = wb.update(vcx, |w, _| {
            export_pick(w, w.workspace_generation, Some(&sentinel))
        });
        assert!(matches!(pick, ExportPick::Invalid(_)));
        assert!(matches!(std::fs::read_to_string(&sentinel), Ok(text) if text == "keep"));

        // A cancelled picker and a stale workspace write nothing.
        assert!(matches!(
            wb.update(vcx, |w, _| export_pick(w, w.workspace_generation, None)),
            ExportPick::Nothing
        ));
        assert!(matches!(
            wb.update(vcx, |w, _| {
                export_pick(w, w.workspace_generation + 1, Some(&destination))
            }),
            ExportPick::Nothing
        ));
        assert!(!destination.exists());

        // A current workspace exports the project with its identifier.
        let pick = wb.update(vcx, |w, _| {
            export_pick(w, w.workspace_generation, Some(&destination))
        });
        let ExportPick::Write {
            project,
            name,
            path,
        } = pick
        else {
            panic!("the export should write");
        };
        write_reqif(&project, &name, &path).unwrap_or_else(|error| panic!("write: {error}"));
        let written =
            std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("read: {error}"));
        assert!(written.contains("IDENTIFIER=\"REQ-1\""));
        assert!(matches!(std::fs::read_to_string(&sentinel), Ok(text) if text == "keep"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
