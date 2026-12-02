# Build 231b

Commit: 8f39e44 Show an Excel import tab with sheet, column choices and a live preview (231b)

Files:
- crates/aegis-workbench/src/app/excel_import.rs (new: `ExcelImportTab`, render, `impl Workbench` with `excel_import_tab`, `open_excel_import`, `refresh_excel_import`, `close_excel_import`)
- crates/aegis-workbench/src/app/mod.rs (`mod excel_import;`, `pub use excel_import::ExcelImportTab;`)
- crates/aegis-workbench/src/app/workbench.rs (field `excel_import`, `show_tab` made `pub(super)`, refresh in `changed_skipping`, branch in `close_tab`)
- crates/aegis-workbench/src/app/files.rs (`replace_workspace` closes the import tab)
- crates/aegis-client/locales/{en,ja,pseudo}/main.ftl (12 messages each)
- crates/aegis-workbench/tests/excel_import_view.rs (new, 6 tests)

Done when:
1. `cargo test --locked -p aegis-workbench --test excel_import_view`: 6 passed (opens with threats_to_add > 0; bad.xlsx returns false, note names the file, no tab).
2. Same command: toggle/set_column/choose_sheet, live refresh after `Edit::AddAsset` (assets_to_add == a - 1), close-tab and `show_project` both leave `excel_import_tab()` None.
3. `cargo test --locked -p aegis-workbench --test v3_workbench_ui`: 30 passed.
Also: `cargo fmt --all` clean; `scripts/ci.sh crates/aegis-client crates/aegis-workbench`: all steps passed.

Notes:
- Source lines changed (without tests): 481 (cap 600).
- The close button's listener defers the workbench call with `window.defer` from the start, instead of first trying the direct call: removing the panel from inside its own listener is the double-lease case the prompt warns about, and the deferral costs nothing.
- The close button is wrapped in a `div` with `debug_selector("excel-import-close")` so the extra test `the_close_button_closes_the_drawn_tab` can draw the tab (with a field expanded, so the column picker renders too) and click the real button. That covers the render path and the deferred close, which the prompt's five tests do not reach.
- The "preview failed" line uses the normal ink colour. The tokens used here have no error colour I could confirm without exploring further.
- Japanese: `excel-import-row = { $row } 行目`, `excel-import-more-rows = …ほか { $count } 行`; every placeholder is kept.

NEXT: reviewer
