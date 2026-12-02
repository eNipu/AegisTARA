VERDICT: PASS
## For the owner
What changed: a new "Import from Excel…" command (File menu and palette) opens the file picker and then the Excel import tab.
The tab's new "Import N changes" button adds everything in the preview as a single edit, so one Undo removes all of it. This works in a local project and in a server project.
In a read-only project the import is refused with the read-only reason. With nothing new to import, it is refused with "Nothing new to import."
Look at: crates/aegis-workbench/src/app/excel_import.rs:459-468. This is the server path: the session first previews the import, then applies that preview, and the workbench refreshes once. The server applies its own preview, so the count in the "Imported N changes" note comes from the local preview. It would differ from what was applied only if the local copy were behind the server.
crates/aegis-workbench/src/app/excel_import.rs:489-522 (`prompt_excel_import`). The file is read on the UI thread after the picker closes, the same way Open does it. `read_file` stops at 16 MiB, so at worst there is a short pause. This needs a real window, so it is not covered by tests (see the owner check in build.md).
crates/aegis-client/src/command_table.rs:162. `import-excel` is a File command placed after the Edit rows. The prompt asked for this, and the File menu takes its commands from an explicit list, so the order has no effect.
Risk: low. A wrong import would write many elements in one edit. Tests check that one Undo removes the whole import and Redo brings it back, in a local project and on the server (another user sees the threats; after Undo and reopening the project there are 0). The import is refused before anything is sent in a read-only project, and before begin-edit on the server. The file size cap at 16 MiB is unchanged.
View: git -C factory/worktrees/231-excel-import-screen diff 8f39e44526c26d3fcbcb79629faa3759a6df916a..HEAD
## Findings
- none. Every "Done when" item has a test that would fail if the change were removed:
  - `an_import_is_one_undo_step`: one undo takes the counts back to (0, 0). This fails if the ops were applied one at a time or not at all.
  - `a_read_only_project_refuses_the_import` and `nothing_to_import_is_refused_with_a_note` check the exact note text and that the counts stay 0.
  - The hosted test checks that the server copy and a second user's session both see the import, and that a reopened project has 0 threats after Undo.
  - The table length is 47, and command_wiring covers the handler and the icon.
- Note, not a defect: no test clicks the Apply button itself. Its handler only defers a call to `apply_excel_import`, and the tests call that function directly.
## Lesson
none
NEXT: human
