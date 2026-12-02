# Build 231c

Commit: 6409acd Apply the Excel import as one undo step from a new Import from Excel command (231c)

Files:
- crates/aegis-workbench/src/local.rs (`apply_ops`)
- crates/aegis-workbench/src/app/excel_import.rs (`apply_excel_import`, `prompt_excel_import`, "Import N changes" button)
- crates/aegis-workbench/src/app/workbench.rs (`"import-excel"` in `run`)
- crates/aegis-workbench/src/app/commands.rs (`ImportExcel` action, File menu)
- crates/aegis-client/src/command_table.rs (47 rows, `import-excel`)
- crates/aegis-client/tests/command_table.rs (47)
- crates/aegis-client/locales/{en,ja,pseudo}/main.ftl
- crates/aegis-workbench/tests/excel_import_view.rs (3 new tests)
- crates/aegis-workbench/tests/hosted_edit.rs (`an_excel_import_reaches_the_server_as_one_undo_step`)

Done when:
1. `cargo test --locked -p aegis-workbench --test excel_import_view`: 9 passed (new: `an_import_is_one_undo_step`, `a_read_only_project_refuses_the_import`, `nothing_to_import_is_refused_with_a_note`).
2. `cargo test --locked -p aegis-workbench --test hosted_edit`: 6 passed (new: `an_excel_import_reaches_the_server_as_one_undo_step`).
3. `cargo test --locked -p aegis-client --test command_table --test palette`: 5 + 8 passed; `cargo test --locked -p aegis-workbench --test command_wiring`: 4 passed.
4. `cargo test --locked -p aegis-workbench --test palette_view`: 1 passed.
5. `cargo fmt --all && scripts/ci.sh`: all steps passed (fmt, clippy, test) in 8 crates.

Notes:
- The `import-excel` row is a `File` row placed last in the table, after `Edit` rows (as the prompt says). No test checks group order, and the File menu is built from an explicit id list (`["open-folder", "save", "save-as", "import-excel"]`), so the position does not matter.
- The tab's Import button defers the call with `window.defer` (like Close). A direct call would update the tab twice at once, because `changed` refreshes the tab's preview and `close_excel_import` removes it.
- Hosted: one `PreviewExcelImport` then one `ApplyExcelImport` through `hosted_command`, then one `hosted_changed`. The session's preview posts an Info notice, and `new_problem` only counts Warning and Error, so a good preview is not treated as a refusal. A failed preview posts a Warning, which becomes the Err.
- The read-only refusal happens before the session is asked, so nothing is sent. The hosted test checks the note equals the read-only reason and the project still has 0 threats.
- `prompt_excel_import` reads the file on the foreground task after the picker returns, as `prompt_open` does. A read error leaves `excel-import-read-failed` with the file name and the error.
- Changed source lines (excluding tests): about 155, well within normal slice size (the prompt gives no cap).
- Owner check (needs a real window, not tested): run "Import from Excel…" from the File menu or palette, pick a `.xlsx`, change a column mapping, click "Import N changes", check the elements appear, then press Undo once and check they are all gone.

NEXT: reviewer
