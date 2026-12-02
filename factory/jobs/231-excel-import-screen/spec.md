## Title

231-excel-import-screen: Excel TARA import in GPUI: choose a file, sheet and columns, see a dry-run preview, apply it as one undo step (D44)

## Design Reference

- `docs/decisions.md` D44: "Excel TARA import (231)" is listed as missing from the GPUI app until this job lands. ADR `docs/adr/0077-gpui-replaces-slint.md`.
- `docs/requirements.md` INT-02 (Excel TARA import with a column mapping step and a dry-run preview), SYS-06 (a System column maps to memberships, with the dry-run preview), gap G35 (no migration path from Excel TARAs is the main sales objection).
- `docs/engineering-standards.md` section 11: the import adds data and Undo takes it back, so Apply asks no question; the OS owns the file picker.
- Importer already on `master`, reused unchanged: `crates/aegis-client/src/excel.rs` (`read_workbook` line 801, hardened against hostile files with the `MAX_XLSX_*` caps at lines 18-31; `ExcelMapping` lines 79-113 with `auto_detect` and `is_empty`; `ExcelPreview` lines 251-288; `preview_import` line 982, which picks the sheet, falls back to detected columns when no main column is mapped, and returns validated ops with `Provenance::import`).
- Session commands already on `master` (job 080): `crates/aegis-client/src/commands.rs` lines 4906-4914 `Command::PreviewExcelImport { bytes, mapping }`, `Command::ApplyExcelImport`; handled in `crates/aegis-client/src/session.rs` lines 2936-3003 (apply is one edit, `Origin::Edit`, one undo step).
- What the Slint app did (branch `slint-shell`, `crates/aegis-shell/ui/app.slint` lines 3307-3334): a path field, Preview, Apply and Clear buttons, a summary line and an unmapped-rows table; columns were auto-detected only, no mapping step.
- GPUI homes: the workbench (`crates/aegis-workbench/src/app/workbench.rs`), a tab like the Reports tab (`crates/aegis-workbench/src/app/reports_tab.rs`), local edits (`crates/aegis-workbench/src/local.rs`), server edits (`crates/aegis-workbench/src/app/hosted.rs` `hosted_command`), the command table (`crates/aegis-client/src/command_table.rs`).

## Problem & Goal

Since D44 the GPUI app cannot import an Excel TARA. Most prospects keep their TARA in Excel today; without an import they must retype hundreds of rows before they can try the product, which is the main sales objection (G35) and the first task of every consultancy engagement.

After this job:
- **Choose a file**: the command "Import from Excel…" (File menu and palette) opens the OS file picker for a `.xlsx` workbook. A file that is too large or not a workbook leaves a note in the status bar and opens nothing.
- **Choose a sheet and columns**: an "Excel import" tab shows the workbook's sheets as chips and one row per TARA field (component, system, asset, properties, damage, impact, threat, category, feasibility, treatment, control, goal, claim, scales, scaling reason, responsible). Each row shows the column it reads, detected from the headings first; clicking the row lists the sheet's headings and "Not mapped" to choose another.
- **Preview**: the tab shows, for the current project, how many rows map and how many new elements of each kind and links the import adds, and the rows it cannot import with the reason. The preview follows every change of sheet, column or project.
- **Apply**: "Import N changes" adds everything as one edit: one Undo takes it all back. It works in a local project and in a server project the user is editing; read-only, it is refused with the read-only reason. After it, the tab closes and the status bar says what was imported.

Business value (P7): a prospect's existing TARA shows up in the product in minutes, which removes the main sales objection and shortens every consultancy onboarding. Each moving part earns its place: the screen state lives in the toolkit-free `aegis_client::excel_import` module so it is tested without a window and reused by any future front end; the mapping step is there because customer sheets use their own headings, which auto-detection alone misses; the live preview stops a wrong mapping before it changes the project; one undo step makes a wrong import harmless, so no confirmation dialog is needed.

## Acceptance Criteria

1. `aegis_client::excel_import::ExcelField::ALL` lists the 16 mapped fields of `ExcelMapping` once each; for every field, `set_column(&mut m, Some(c))` on a default mapping gives exactly the mapping literal with only that field set, and `column` reads it back. Check: `cargo test --locked -p aegis-client --test excel_import_screen`.
2. `ImportScreen::open` on the workbook exported from the sample TARA (`report_workbook_xlsx`) against an empty ISO/SAE 21434 project gives a preview with threats to add and `can_apply()`; garbage bytes give an `ExcelError`; `choose_sheet` of an unknown name gives a preview error and `!can_apply()`. Check: `excel_import_screen`.
3. On the components sheet of that workbook, mapping Component to the `ID` column and Asset to "Not mapped" makes `components_to_add` equal the number of distinct non-empty values of the `ID` column, counted by the test straight from `read_workbook`. Check: `excel_import_screen`.
4. `refresh` against a project that already holds the imported ops reports zero assets and zero threats to add. Check: `excel_import_screen`.
5. `read_file` returns the bytes of a small file and refuses a file larger than `MAX_XLSX_BYTES` without reading past the cap. Check: `excel_import_screen`.
6. Every field label and count label has text in `en`, `ja` and `pseudo` (methodology names for element kinds, Fluent for the rest). Check: `excel_import_screen`.
7. In the workbench, `open_excel_import` opens the Excel import tab with the preview; garbage bytes leave the note naming the file and open no tab; choosing a sheet and a column updates the tab's preview; an edit to the project updates it (adding an asset the workbook names lowers `assets_to_add` by one); `close-tab` and opening another project close it. Check: `cargo test --locked -p aegis-workbench --test excel_import_view`.
8. Apply in a local project: the project gains the previewed assets and threats, every imported threat name exists in the sample, the tab closes and a note says what was imported; one `undo` returns the project to zero assets and threats, `redo` brings them back. Read-only, Apply changes nothing and the note is the read-only reason. Check: `excel_import_view`.
9. Apply in a server project while editing: another user reopening the project sees the previewed number of threats; one `undo` removes them on the server. Check: `cargo test --locked -p aegis-workbench --test hosted_edit`.
10. The command table has 47 commands; `import-excel` has a label, tooltip, icon and handler in every language and is in the File menu. Check: `cargo test --locked -p aegis-client --test command_table` and `cargo test --locked -p aegis-workbench --test command_wiring`.
11. `scripts/ci.sh` passes for the whole workspace after the last slice.

Owner check (needs a real window, L11): run "Import from Excel…", pick a `.xlsx` in the OS picker, change a column, Apply, Undo.

## Decisions

- The screen state (`ImportScreen`) lives in `aegis-client`, toolkit-free, like `app_settings`: it is the part with rules, and it can be tested without a window.
- The preview is computed locally against the project the workbench shows, in local and server projects alike; it needs no server round trip. On a server project, Apply sends `PreviewExcelImport` with the same bytes and mapping, then `ApplyExcelImport`, so the session applies the same ops through its normal edit path.
- The preview re-runs on every project change while the tab is open, so Apply always matches what the tab shows; the cost only exists while the tab is open.
- Changing the sheet resets the columns to what the headings of that sheet detect; changing one column keeps the other shown columns.
- When no main column is mapped, the existing importer rule falls back to the detected columns; the tab shows the columns actually used, so the user sees it.
- Field labels for element kinds use the methodology's element names (as the explorer and the exported sheets do); the other fields use Fluent texts. The reasons for unmapped rows stay in the English the importer writes (existing behaviour).
- The tab lists at most 100 unmapped rows and then "…and N more rows".
- After a successful Apply the tab closes; the import is in the history like any edit.
- The file is read on the UI thread with a hard cap of `MAX_XLSX_BYTES` (16 MiB), which takes milliseconds; a larger file is refused before parsing.
- Preview works in a read-only project (it changes nothing); only Apply is refused.

EGM review fixes (2026-12-02, `egm-review.md`):
- Blocking 1: `ImportScreen::set_column` now pins `m.sheet = active_sheet()` before changing the column, and the components-sheet test asserts the sheet stays chosen. The importer already writes the sheet into the effective mapping in both paths (`excel.rs` 1009-1019); the pin makes the screen independent of that.
- 231a prompt: states that `ExcelMapping` derives `PartialEq, Eq, Debug` (the literal comparison compiles), names `Catalog::load(Language)` and that there is no English fallback, so the `[id]` check catches a missing `ja` or `pseudo` message.
- 231b prompt: corrected the stale `workbench.rs` line numbers; `open_excel_import` copies `show_reports` and calls `show_tab` on both paths (it adds a panel only once); the live-refresh test asserts `a > 0`, gives the exact `Edit::AddAsset` value (no component needed) and notes that the importer matches assets by name alone.
- 231b `max_lines` raised from 520 to 600: render code for 16 field rows, chips and the unmapped list plus three locale files is estimated at 430-470 counted lines.
- 231c prompt: corrected the `commands.rs` and File-menu line numbers; the hosted Apply defines `res` with `and_then` and calls `hosted_changed` once (as add-sample does; `hosted_command` refreshes only through `sync_hosted`); the session enum is written `SessionCommand` to avoid the gpui `Command`; the hosted test gets the entity from `w.workbench()`, asserts the read-only note before editing, and opens the import again after `begin_edit`; the new `File` row after `add-sample` is noted for the reviewer.
- Kept `"ci": []` for 231c: in this factory an empty list is the convention for the last slice and runs the whole workspace (criterion 11).

231a blocker fix (2026-12-02, builder stopped with NEXT: planner):
- The sample TARA has no components, so its export has no components sheet and criterion 3 could not be tested. Fix (option a): the 231a test fixture adds two components (`Op::AddComponent`, "Gateway ECU" and "Brake ECU") to the sample before exporting; criterion 3 then applies unchanged and also asserts the count is 2. Reason: it tests the real case (a sheet the user picks, a column moved off its detected heading) with a test-only change; a stand-in sheet such as Assets behaves differently (the builder found it maps only `asset_col`, so unmapping it falls back to auto-detection). No `allow` or `max_lines` change: the fix is in `tests/excel_import_screen.rs`.
- For 231b: choosing "Not mapped" on the only mapped column makes the importer fall back to the detected columns (existing rule, `excel.rs` line 1009), so the column snaps back; the tab shows the columns actually used (see the decision above), which is enough.

## Out of scope

- Changes to the importer rules, the xlsx reader, the session, the server, the proto, the snapshot or the op log.
- Importing CSV or ReqIF, mapping several sheets in one go, saving a mapping for reuse.
- Translating the importer's unmapped-row reasons.
- Updating D44 and the requirement table (documentation after the code).
