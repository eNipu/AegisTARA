//! Open Folder, Save and Save As: the workbench over a project folder on
//! disk. Reading and writing go through `WorkspaceFolder` and `convert`.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use aegis_client::demo::{demo_name, demo_workspace};
use aegis_client::examples::example_workspace;
use aegis_client::explorer::ExplorerState;
use aegis_client::folder::{FolderError, WorkspaceFolder};
use aegis_client::license_file::LocalLicense;
use aegis_client::phrase::Explain as _;
use aegis_client::review_folder::FolderReviews;
use aegis_client::settings::default_export_dir;
use aegis_client::workspace::Workspace;
use aegis_model::Project;
use gpui::{Context, PathPromptOptions, PromptButton, PromptLevel, Window};

use super::status_bar::StatusSnapshot;
use super::workbench::{
    Body, OVERVIEW, Workbench, WorkbenchEvent, now_ms, remove, translated_labels,
};
use crate::convert::{Conversion, ConvertBy, convert_legacy, converted_copy, is_legacy};

/// What happens once the project may be left.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Leave {
    /// Close the window.
    Close,
    /// Quit the app.
    Quit,
    /// Open the project folder at the path.
    Open(PathBuf),
    /// Go back to the start screen.
    Start,
}

impl Workbench {
    /// Makes the project unchangeable for `reason`, shown in the status
    /// bar, or changeable again with `None`.
    pub fn set_read_only(&mut self, reason: Option<String>, cx: &mut Context<Self>) {
        self.read_only = reason;
        self.refresh_glossary_documents_permission(None, cx);
        self.refresh_bottom(cx);
        cx.notify();
    }

    /// Why the project cannot be changed, if it cannot.
    pub fn read_only(&self) -> Option<&str> {
        self.read_only.as_deref()
    }

    /// The license checked on the start screen; Open Folder needs one.
    pub fn set_license(&mut self, license: Option<LocalLicense>) {
        self.license = license;
    }

    /// The license checked on the start screen, if any.
    pub fn license(&self) -> Option<&LocalLicense> {
        self.license.as_ref()
    }

    /// When read-only, puts the reason in the status bar and returns `true`.
    pub(super) fn refuse_read_only(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(reason) = self.read_only.clone() else {
            return false;
        };
        self.note = Some(reason);
        cx.notify();
        true
    }

    /// Shows a project that is not a folder (a server project's downloaded
    /// version).
    pub fn show_project(
        &mut self,
        project: Project,
        name: &str,
        read_only: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.replace(project, name.to_owned(), None, window, cx);
        self.read_only = read_only;
        self.refresh_bottom(cx);
        cx.notify();
    }

    /// The open project folder; `None` for the in-memory sample.
    pub fn folder(&self) -> Option<&Path> {
        self.folder.as_ref().map(WorkspaceFolder::root)
    }

    /// The project name: the folder's name, or the sample's.
    pub fn project_name(&self) -> &str {
        &self.name
    }

    /// The message shown in the status bar instead of the status, if any.
    pub fn note(&self) -> Option<&str> {
        self.note.as_deref()
    }

    /// Whether the project changed since it was opened or saved, including
    /// any uncommitted inline cell-editor draft. Undoing back to the saved
    /// state still counts; the next save then writes nothing.
    pub fn has_unsaved_changes(&self) -> bool {
        match &self.hosted {
            Some(link) => link.status.pending > 0 || self.editor_dirty,
            None => self.workspace.confirmed_seq() != self.saved_seq || self.editor_dirty,
        }
    }

    /// Updates `editor_dirty` when a table tab's inline cell draft changes.
    pub(super) fn set_tab_editor_dirty(
        &mut self,
        changed_tab: gpui::EntityId,
        tab_dirty: bool,
        cx: &mut Context<Self>,
    ) {
        let dirty = tab_dirty
            || self.tabs.values().any(|tab| match &tab.body {
                Body::Table(e) if e.entity_id() != changed_tab => e.read(cx).has_pending_edit(cx),
                Body::Tree(e) if e.entity_id() != changed_tab => e.read(cx).has_pending_edit(cx),
                _ => false,
            });
        if self.editor_dirty != dirty {
            self.editor_dirty = dirty;
            self.refresh_bottom(cx);
            cx.notify();
        }
    }

    /// Validates and commits every open inline cell-editor and tree rename
    /// draft into the workspace before saving or leaving. On validation error, the editor
    /// stays open and its error message is shown in the status bar.
    pub(super) fn commit_active_editors(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        let pending: Vec<_> = self
            .tabs
            .values()
            .filter_map(|tab| match &tab.body {
                Body::Table(e) => e
                    .read(cx)
                    .pending_edit_input(cx)
                    .map(|draft| (e.clone(), draft)),
                _ => None,
            })
            .collect();
        for (tab, (table, targets, spec, input)) in pending {
            let edit = aegis_client::grid::edit_cells(
                self.workspace.project(),
                table,
                &targets,
                spec,
                &input,
            )
            .map_err(|err| {
                let msg = err.text_in(&self.catalog);
                self.note = Some(msg.clone());
                cx.notify();
                msg
            })?;
            if !self.apply_edit(&edit, cx) {
                let msg = self
                    .note
                    .clone()
                    .unwrap_or_else(|| self.catalog.tr("edit-failed"));
                return Err(msg);
            }
            tab.update(cx, |t, cx| t.clear_editor(cx));
        }
        let renames: Vec<_> = self
            .tabs
            .values()
            .filter_map(|tab| match &tab.body {
                Body::Tree(e) => {
                    let t = e.read(cx);
                    let (node, label) = t.rename_draft(cx)?;
                    let tree = t.tree_id();
                    let edit = aegis_client::commands::Edit::RenameTreeNode { tree, node, label };
                    Some((e.clone(), edit))
                }
                _ => None,
            })
            .collect();
        for (tab, edit) in renames {
            if !self.apply_edit(&edit, cx) {
                return Err(self
                    .note
                    .clone()
                    .unwrap_or_else(|| self.catalog.tr("edit-failed")));
            }
            tab.update(cx, |t, cx| t.clear_rename(cx));
        }
        self.editor_dirty = false;
        Ok(())
    }

    /// Opens the project folder `path`, converting an old project folder
    /// first. Unsaved changes of the open folder are saved before. Opening
    /// the folder that is already open does nothing.
    ///
    /// # Errors
    ///
    /// The text of the failed save, or why `path` cannot be opened; the
    /// project shown stays as it was.
    pub fn open_folder(
        &mut self,
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        self.open_inner(path, true, window, cx)
    }

    /// `open_folder`, saving the unsaved changes of the open folder first
    /// only when `save_first`.
    fn open_inner(
        &mut self,
        path: &Path,
        save_first: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        if self.folder.as_ref().is_some_and(|f| f.holds(path)) {
            return Ok(());
        }
        let legacy = is_legacy(path);
        let held = |p: PathBuf| self.folder.as_ref().is_some_and(|f| f.holds(&p));
        if legacy && converted_copy(path).is_some_and(held) {
            return Ok(());
        }
        if save_first && self.folder.is_some() && self.has_unsaved_changes() {
            self.save(cx)?;
        }
        let methodology = Arc::clone(&self.methodology);
        let (folder, project, note) = if legacy {
            let name = self.catalog.tr("convert-version-name");
            let by = ConvertBy {
                actor: &self.actor,
                now_ms: now_ms(),
                version_name: &name,
            };
            let c = convert_legacy(path, methodology, &by).map_err(|e| e.text_in(&self.catalog))?;
            let note = self.converted_note(&c);
            (c.folder, c.project, Some(note))
        } else {
            let (folder, project) =
                WorkspaceFolder::open(path, methodology).map_err(|e| e.text_in(&self.catalog))?;
            (folder, project, None)
        };
        let name = folder.name();
        self.replace(project, name, Some(folder), window, cx);
        self.read_only = self.license.as_ref().filter(|l| !l.editing).map(|l| {
            self.catalog.tr_with(
                "workbench-read-only-expired",
                &[("customer", l.customer.as_str())],
            )
        });
        self.refresh_bottom(cx);
        if note.is_some() {
            self.note = note;
        }
        Ok(())
    }

    /// The note after opening an old folder: converted, converted again, or
    /// an earlier copy opened, then what was kept as versions, what is only
    /// in the archive and what stayed in the old folder.
    fn converted_note(&self, c: &Conversion) -> String {
        let name = |p: &Path| p.file_name().unwrap_or_default().display().to_string();
        let folder = name(&c.destination);
        let catalog = &self.catalog;
        if c.reopened {
            return catalog.tr_with("workbench-converted-again", &[("folder", folder.as_str())]);
        }
        let mut parts = Vec::new();
        if let Some(earlier) = &c.earlier {
            let earlier = name(earlier);
            parts.push(catalog.tr_with(
                "workbench-converted-stale",
                &[("folder", folder.as_str()), ("earlier", earlier.as_str())],
            ));
        } else {
            parts.push(catalog.tr_with("workbench-converted", &[("folder", folder.as_str())]));
        }
        if c.baselines_kept > 0 {
            let versions = c.baselines_kept.to_string();
            parts.push(catalog.tr_with(
                "workbench-converted-kept",
                &[("versions", versions.as_str())],
            ));
        }
        let a = &c.archived;
        if a.changes > 0
            || a.figures > 0
            || a.reviews > 0
            || a.memberships > 0
            || !c.not_imported.is_empty()
        {
            let changes = a.changes.to_string();
            let figures = a.figures.to_string();
            let reviews = a.reviews.to_string();
            let members = a.memberships.to_string();
            let baselines = c.not_imported.len().to_string();
            parts.push(catalog.tr_with(
                "workbench-converted-archived",
                &[
                    ("changes", changes.as_str()),
                    ("figures", figures.as_str()),
                    ("reviews", reviews.as_str()),
                    ("members", members.as_str()),
                    ("baselines", baselines.as_str()),
                ],
            ));
        }
        if a.left_behind > 0 {
            let other = a.left_behind.to_string();
            parts.push(catalog.tr_with("workbench-converted-left", &[("other", other.as_str())]));
        }
        parts.join(" ")
    }

    /// Shows the demo project, in the app's language. It is in no folder;
    /// Save As keeps it.
    pub fn show_demo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let language = self.catalog.language();
        let project = demo_workspace(language).project().clone();
        self.replace(project, demo_name(language).to_owned(), None, window, cx);
    }

    /// Shows the industry example `key`, in the app's language. Like the
    /// demo it is in no folder; Save As keeps it.
    ///
    /// # Errors
    ///
    /// When there is no such example or it does not build; every built-in
    /// example is built by `aegis-client/tests/examples.rs`.
    pub fn show_example(
        &mut self,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let (ws, name) = example_workspace(key, self.catalog.language())?;
        self.replace(ws.project().clone(), name, None, window, cx);
        Ok(())
    }

    /// Shows `project` named `name` from `folder` (`None`: not a folder),
    /// with no undo history, no open tabs but the overview.
    fn replace(
        &mut self,
        project: Project,
        name: String,
        folder: Option<WorkspaceFolder>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.hosted = None;
        self.replace_workspace(Workspace::new(project, 0), name, folder, window, cx);
    }

    /// Shows `ws` named `name` from `folder` (`None`: not a folder), with no
    /// open tabs but the overview; the workspace's history is kept.
    pub(super) fn replace_workspace(
        &mut self,
        ws: Workspace,
        name: String,
        folder: Option<WorkspaceFolder>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.workspace_generation += 1;
        if let Some(reports) = self.reports.take() {
            remove(&self.area, &reports, window, cx);
        }
        if let Some(reviews) = self.reviews.take() {
            remove(&self.area, &reviews, window, cx);
        }
        if let Some(glossary_documents) = self.glossary_documents.take() {
            remove(&self.area, &glossary_documents, window, cx);
        }
        let project = ws.project();
        self.methodology = Arc::clone(project.methodology());
        self.catalog.speak(&self.methodology);
        self.names = project
            .methodology()
            .element_names_for_lang(self.catalog.language().code())
            .clone();
        self.labels = translated_labels(&self.methodology, &self.catalog);
        self.saved_seq = ws.confirmed_seq();
        self.workspace = ws;
        self.relabel();
        self.editor_dirty = false;
        self.prev_risks = StatusSnapshot::build(
            self.workspace(),
            &self.catalog,
            None,
            false,
            None,
            None,
            None,
            None,
            &[],
        )
        .risk_pills;
        self.name = name;
        self.folder = folder;
        self.hosted_reviews = Default::default();
        self.local_reviews = Default::default();
        self.load_local_reviews();
        self.picked = None;
        self.last_tree_selection = None;
        self.close_excel_import(window, cx);
        self.close_findings(window, cx);
        self.close_figures(window, cx);
        self.close_versions(window, cx);
        self.state = ExplorerState {
            filter: std::mem::take(&mut self.state.filter),
            ..ExplorerState::default()
        };
        for (key, tab) in std::mem::take(&mut self.tabs) {
            match &tab.body {
                Body::Overview(_) if key == OVERVIEW => {
                    self.tabs.insert(key, tab);
                }
                Body::Overview(e) => remove(&self.area, e, window, cx),
                Body::List(e) => remove(&self.area, e, window, cx),
                Body::TreeFolder(e) => remove(&self.area, e, window, cx),
                Body::Table(e) => remove(&self.area, e, window, cx),
                Body::Tree(e) => remove(&self.area, e, window, cx),
                Body::Item(e) => remove(&self.area, e, window, cx),
                Body::Analysis(e) => remove(&self.area, e, window, cx),
                Body::ProjectSettings(e) => remove(&self.area, e, window, cx),
                Body::Element(e) => remove(&self.area, e, window, cx),
            }
        }
        self.places = super::places::Places::default();
        self.select_element(None, cx);
        self.renamed(window, cx);
    }

    /// Saves the changes to the open folder.
    ///
    /// # Errors
    ///
    /// The read-only reason, when no folder is open (use Save As), or the
    /// text of the failed save.
    pub fn save(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        if let Some(reason) = &self.read_only {
            return Err(reason.clone());
        }
        self.commit_active_editors(cx)?;
        self.save_committed_folder(cx)
    }

    pub(super) fn autosave_markdown(&mut self, cx: &mut Context<Self>) {
        if self.settings.editor_autosave.unwrap_or_default()
            && self.folder.is_some()
            && self.read_only.is_none()
            && self.hosted.is_none()
            && let Err(error) = self.save_committed_folder(cx)
        {
            self.set_note(Some(error), cx);
        }
    }

    fn save_committed_folder(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        let Some(folder) = &mut self.folder else {
            return Err(self.catalog.tr("no-folder-open"));
        };
        folder
            .save(self.workspace.project())
            .map_err(|e| e.text_in(&self.catalog))?;
        self.saved_seq = self.workspace.confirmed_seq();
        self.update_local_review_cache();
        self.refresh_bottom(cx);
        cx.notify();
        Ok(())
    }

    /// Writes the project into the new folder `path` and goes on in it.
    /// The changes and their undo history stay. Save As into the open
    /// folder is a plain Save.
    ///
    /// # Errors
    ///
    /// The read-only reason, or why the folder cannot be created or
    /// written.
    pub fn save_as(
        &mut self,
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        self.save_as_with(path, window, cx, WorkspaceFolder::save_reviews)
    }

    fn save_as_with(
        &mut self,
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
        copy_reviews: impl FnOnce(&WorkspaceFolder, &FolderReviews) -> Result<(), FolderError>,
    ) -> Result<(), String> {
        if let Some(reason) = self.read_only.clone() {
            self.note = Some(reason.clone());
            cx.notify();
            return Err(reason);
        }
        if self.folder.as_ref().is_some_and(|f| f.holds(path)) {
            return self.save(cx);
        }
        self.commit_active_editors(cx)?;
        let folder = self
            .folder
            .as_ref()
            .map(WorkspaceFolder::load_reviews)
            .transpose()
            .map_err(|error| error.text_in(&self.catalog))
            .and_then(|reviews| {
                let project = self.workspace.project();
                let Some(reviews) = reviews else {
                    return WorkspaceFolder::create(path, project)
                        .map_err(|e| e.text_in(&self.catalog));
                };
                let files = project
                    .to_workspace_files()
                    .map_err(|e| e.text_in(&self.catalog))?;
                let folder =
                    WorkspaceFolder::create(path, project).map_err(|e| e.text_in(&self.catalog))?;
                if let Err(error) = copy_reviews(&folder, &reviews) {
                    let error = error.text_in(&self.catalog);
                    // The lock is still held. Withdraw the manifest first, then
                    // remove only the model files this copy created.
                    let mut failures = Vec::new();
                    let paths = std::iter::once("aegis.json").chain(
                        files
                            .iter()
                            .map(|file| file.path.as_str())
                            .filter(|p| *p != "aegis.json"),
                    );
                    for relative in paths {
                        let file = path.join(relative);
                        if let Err(e) = fs::remove_file(&file)
                            && e.kind() != std::io::ErrorKind::NotFound
                        {
                            failures.push(format!("{relative}: {}", e.text_in(&self.catalog)));
                        }
                        for dir in file.ancestors().skip(1).take_while(|dir| *dir != path) {
                            let _ = fs::remove_dir(dir);
                        }
                    }
                    // The review writer leaves at most an empty directory on
                    // failure. Preserve anything else present in the folder.
                    let _ = fs::remove_dir(path.join("reviews"));
                    return if failures.is_empty() {
                        Err(error)
                    } else {
                        Err(self.catalog.tr_with(
                            "workbench-copy-not-cleaned",
                            &[("error", &error), ("files", &failures.join(", "))],
                        ))
                    };
                }
                Ok(folder)
            })
            .inspect_err(|error| {
                self.set_note(Some(error.clone()), cx);
            })?;
        self.name = folder.name();
        self.folder = Some(folder);
        self.saved_seq = self.workspace.confirmed_seq();
        self.local_reviews = Default::default();
        self.load_local_reviews();
        self.renamed(window, cx);
        self.refresh_versions(cx);
        Ok(())
    }

    /// Saves the layout and asks the window to close: `true` once leaving
    /// is decided, otherwise the project is left as `leave` says and the
    /// window closes later, or stays.
    pub fn request_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.save_layout(cx);
        if self.leaving {
            return true;
        }
        self.leave(Leave::Close, window, cx);
        false
    }

    /// Leaves the project, then does `then`. A folder that saves is saved
    /// silently; the sample with changes, or a failed save, asks Save (or
    /// Try again), Don't save or Cancel first. Does nothing while asking.
    pub fn leave(&mut self, then: Leave, window: &mut Window, cx: &mut Context<Self>) {
        if self.asking {
            return;
        }
        if self.hosted.is_some() {
            self.leave_hosted(then, window, cx);
            return;
        }
        if let Leave::Open(p) = &then
            && self.folder.as_ref().is_some_and(|f| f.holds(p))
        {
            return;
        }
        if !self.has_unsaved_changes() {
            self.finish(then, false, window, cx);
        } else if self.folder.is_some() {
            match self.save(cx) {
                Ok(()) => self.finish(then, false, window, cx),
                Err(e) => {
                    self.note = Some(e.clone());
                    cx.notify();
                    self.ask(then, Some(e), window, cx);
                }
            }
        } else {
            self.ask(then, None, window, cx);
        }
    }

    /// Shows the one dialog: Save As (sample) or Try again (failed save),
    /// Don't save, Cancel.
    fn ask(
        &mut self,
        then: Leave,
        error: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.asking = true;
        let name = [("name", self.name.as_str())];
        let (title, detail, first) = match &error {
            Some(e) => (
                self.catalog.tr_with("workbench-leave-failed-title", &name),
                self.catalog
                    .tr_with("workbench-leave-failed", &[("error", e.as_str())]),
                self.catalog.tr("workbench-leave-retry"),
            ),
            None => (
                self.catalog.tr_with("workbench-leave-title", &name),
                self.catalog.tr("workbench-leave-sample"),
                self.catalog.tr("workbench-leave-save-as"),
            ),
        };
        let answers = [
            PromptButton::ok(first),
            PromptButton::new(self.catalog.tr("workbench-leave-discard")),
            PromptButton::cancel(self.catalog.tr("workbench-leave-cancel")),
        ];
        let rx = window.prompt(PromptLevel::Warning, &title, Some(&detail), &answers, cx);
        let failed = error.is_some();
        cx.spawn_in(window, async move |this, cx| {
            let answer = rx.await.ok();
            let _ = this.update_in(cx, |w, window, cx| {
                w.asking = false;
                match answer {
                    Some(0) if failed => w.leave(then, window, cx),
                    Some(0) => w.prompt_save_as(Some(then), window, cx),
                    Some(1) => w.finish(then, true, window, cx),
                    _ => {}
                }
            });
        })
        .detach();
    }

    /// Does `then` now; `discard` opens another folder without saving the
    /// open one first. A refused folder goes to the status bar.
    pub(super) fn finish(
        &mut self,
        then: Leave,
        discard: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match then {
            Leave::Close => {
                self.leaving = true;
                window.remove_window();
            }
            Leave::Quit => {
                self.leaving = true;
                cx.quit();
            }
            Leave::Open(p) => {
                if let Err(e) = self.open_inner(&p, !discard, window, cx) {
                    self.note = Some(e);
                    cx.notify();
                }
            }
            Leave::Start => cx.emit(WorkbenchEvent::BackToStart),
        }
    }

    /// Shows the project name in the window title, the Overview and the
    /// explorer after the folder changed.
    pub(super) fn renamed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.set_window_title(&format!("{} — AegisTARA", self.name));
        self.refresh_overview(cx);
        self.changed(Ok(()), cx);
    }

    /// Asks the OS for a folder and opens it; without a checked license,
    /// only says to use the start screen.
    pub(super) fn prompt_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.license.is_none() {
            self.note = Some(self.catalog.tr("workbench-needs-license"));
            cx.notify();
            return;
        }
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(self.catalog.tr("cmd-open-folder").into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(p) = paths.first()
            {
                let _ = this.update_in(cx, |w, window, cx| {
                    w.leave(Leave::Open(p.clone()), window, cx);
                });
            }
        })
        .detach();
    }

    /// Asks the OS for a new folder and saves the project into it, then
    /// does `then` when given and the save worked.
    pub(super) fn prompt_save_as(
        &mut self,
        then: Option<Leave>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.refuse_read_only(cx) {
            return;
        }
        let rx = cx.prompt_for_new_path(&default_export_dir(), Some(&self.name));
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(path))) = rx.await {
                let _ = this.update_in(cx, |w, window, cx| match w.save_as(&path, window, cx) {
                    Ok(()) => {
                        if let Some(then) = then {
                            w.finish(then, false, window, cx);
                        }
                    }
                    Err(e) => {
                        w.note = Some(e);
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }
}

#[cfg(all(test, any(target_os = "macos", target_os = "windows")))]
mod tests {
    use std::rc::Rc;

    use aegis_client::i18n::{Catalog, Language};
    use aegis_client::review::ReviewAction;
    use aegis_client::settings::Appearance;
    use aegis_model::{ElementRef, Methodology, NodeId, ReviewTarget};
    use gpui::TestAppContext;

    use super::*;
    use crate::app::{apply_appearance, bind_all};

    #[gpui::test]
    fn failed_review_copy_leaves_source_active_and_can_be_retried(cx: &mut TestAppContext) {
        struct Scratch(PathBuf);
        impl Drop for Scratch {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }

        let scratch =
            Scratch(std::env::temp_dir().join(format!("aegis-copy-{}", NodeId::new_v7())));
        let source = scratch.0.join("source");
        let copy = scratch.0.join("copy");
        let project = Project::new(Arc::new(Methodology::iso21434_r155().expect("methodology")));
        let folder = WorkspaceFolder::create(&source, &project).expect("source");
        let mut reviews = folder.load_reviews().expect("record");
        folder
            .append_review(
                &project,
                &mut reviews,
                ReviewAction::Start {
                    target: ReviewTarget::Element(ElementRef::ItemDescription),
                    text: "Check scope".into(),
                },
                "Test",
                0,
                0,
            )
            .expect("seed note");
        drop(folder);
        fs::create_dir(&copy).expect("destination");
        fs::write(copy.join(".keep"), b"keep").expect("existing hidden file");

        cx.update(|cx| {
            gpui_component::init(cx);
            bind_all(cx);
        });
        let (view, cx) = cx.add_window_view(|window, cx| {
            apply_appearance(Appearance::Light, window, cx);
            let catalog = Rc::new(Catalog::load(Language::En));
            Workbench::new(catalog, Appearance::Light, None, window, cx)
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        view.update_in(cx, |w, window, cx| {
            w.open_folder(&source, window, cx).expect("open source");
            let error = w
                .save_as_with(&copy, window, cx, |dest, record| {
                    assert_eq!(record, &reviews);
                    let obstruction = dest.root().join("reviews");
                    fs::write(&obstruction, []).expect("obstruct review directory");
                    let result = dest.save_reviews(record);
                    fs::remove_file(obstruction).expect("remove test obstruction");
                    result
                })
                .expect_err("review copy must fail");
            assert!(error.contains("unexpected file type"), "{error}");
            assert_eq!(w.note(), Some(error.as_str()));
            assert_eq!(w.folder(), Some(source.as_path()));
            assert_eq!(w.review_threads().expect("source notes")[0].notes.len(), 1);
            assert!(!aegis_client::folder::is_workspace(&copy));
            let kept = fs::read(copy.join(".keep")).expect("hidden file");
            assert_eq!(kept.as_slice(), b"keep");
            w.save_as(&copy, window, cx)
                .expect("retry same destination");
            assert_eq!(w.folder(), Some(copy.as_path()));
            assert_eq!(
                w.review_threads().expect("copied notes")[0].notes[0].text,
                "Check scope"
            );
        });
    }
}
