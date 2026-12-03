VERDICT: PASS
## For the owner
What changed: the Attack Trees folder (`ExplorerKey::Folder(_, Folder::Trees)`) now opens as a new `TreeFolderTab` with a reversible Tree list / Table toggle; Table mode projects threat trees through 152a's `tree_table_columns`/`tree_table_rows` with a column chooser (ID locked visible) and reset; mode and visible columns persist in the user settings file under `tree-table:<methodology>` via `tree_table_mode` + the existing `table_columns` map, with unrelated disk values preserved on save.
Look at:
- `crates/aegis-workbench/src/app/workbench.rs` `tree_column_visible` / `set_tree_table_column_visible` — saved-key resolution keeps ID visible, ignores unknown/repeated keys, and preserves declared column order; the setter rejects unknown keys and the ID before mutating anything.
- `crates/aegis-workbench/src/app/workbench.rs` `edit_tree_table_preferences` — applies the edit to in-memory settings, then to a fresh `Settings::load_for_edit` + `save` so concurrent disk edits survive (asserted in the test via `export_dir`), and errors go to `set_note`.
- `crates/aegis-workbench/tests/table_view.rs` `tree_folder_preferences_restore_and_protect_id` / `tree_folder_refreshes_comment_and_opens_canvas` — both Done-when items are proven by tests that fail without the change: hiding "id" is refused (assertion would fail if the `ColumnKind::Id` guard were dropped), mode/column restore from the same path and defaults on a separate path are asserted, a `SetDescription` edit refreshes the projected comment cell, and `open_row_target` yields an `active_tree_tab`.
Risk: none. Projection is built outside `Render` (only in `open`/`changed_skipping`/preference edits), the child defers workbench updates via `cx.defer` so no entity is refreshed under a held borrow, and cells zip 1:1 with visible columns because rows are projected with exactly those columns. The settings key is validated against known column keys before use; the settings path is the app's own, so no untrusted-input boundary is crossed. Diff touches exactly the 10 allowed files and no new dependency.
View: git -C factory/worktrees/152-tree-table diff cbc359462f83e7d84ff94ff9ead481b46c703077..HEAD
## Findings
- none
## Lesson
none
NEXT: human
