# Build 231a

Commit:
- 2ec264d Add the Excel import screen state with sheet, column choice and live preview (231a)
- 08cacc6 Test a column moved on the components sheet with a fixture that has components (231a)

Files:
- crates/aegis-client/src/excel_import.rs (new, 346 lines with docs)
- crates/aegis-client/src/lib.rs (`pub mod excel_import;` after `pub mod excel;`)
- crates/aegis-client/locales/en/main.ftl, ja/main.ftl, pseudo/main.ftl (block `# Excel import (job 231)`, 11 messages each)
- crates/aegis-client/tests/excel_import_screen.rs (new, 7 tests; fixture adds two components in 08cacc6)

Done when:
1. 16 fields vs hand-written literals: `cargo test --locked -p aegis-client --test excel_import_screen` -> ok (7 passed). Also checks that `set_column(.., None)` restores the default and that `ALL` is in the listed order.
2. Open, sheet choice, column choice, refresh, `read_file`: same command -> ok. Includes the components-sheet test (`a_column_moved_on_the_components_sheet_keeps_the_sheet`): detected `component_col == Some(1)`, `ID` at 0, after `set_column(Asset, None)` and `set_column(Component, Some(0))` the sheet stays `Components`, `component_col == Some(0)`, `asset_col == None`, `components_to_add == 2` (distinct IDs counted from `read_workbook`).
3. Labels translated in en, ja, pseudo: same command -> ok.
4. Importer round-trip: `cargo test --locked -p aegis-client --test report_builder` -> ok (16 passed).
Also: `cargo fmt --all` clean; `scripts/ci.sh crates/aegis-client` -> all steps passed (fmt, clippy, test).

Notes:
- Rework after NEXT: planner: only the test file changed in 08cacc6. The fixture applies a second batch of two `Op::AddComponent` ("Gateway ECU", "Brake ECU") before exporting; the existing tests pass unchanged (the first sheet with detected columns is still Risk register). No change to `excel_import.rs` was needed; `set_column` already pins the active sheet.
- `ImportScreen::preview` has no `#[must_use]`: it returns a `Result`, which is already must_use, and clippy's `double_must_use` (denied by ci.sh) rejects the attribute. All other readers have it.
- `active_sheet()` returns the preview's `active_sheet` (the workbook's spelling, since the importer matches sheet names case-insensitively), so `headers()` matches by exact name.
- For 231b: "Not mapped" on the only mapped column makes the importer fall back to the detected columns (excel.rs line 1009), so the column snaps back (seen on the Assets sheet, which detects only `asset_col`).
- Japanese texts: システム, セキュリティ特性, 影響, 脅威カテゴリー, リスク対応, スケーリング, スケーリングの理由, 責任者, 対応付けた行, システム, リンクと更新. Pseudo lines follow the existing style (accented vowels, `⟦…␣⟧`).
- Changed source lines (without tests and locales): 347.

NEXT: reviewer
