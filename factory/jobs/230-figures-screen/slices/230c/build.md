# Build 230c

Commit: 407dd4c Add, save and delete figures from the Figures tab and a show-figures command (230c)

Files:
- crates/aegis-workbench/src/app/figures_tab.rs
- crates/aegis-workbench/src/app/workbench.rs
- crates/aegis-workbench/src/app/commands.rs
- crates/aegis-client/src/command_table.rs
- crates/aegis-client/tests/command_table.rs
- crates/aegis-workbench/tests/figures_view.rs

Done when:
1. `cargo test --locked -p aegis-workbench --test figures_view`: 3 passed (new `figures_are_added_captioned_and_deleted`, plus the two 230b tests).
2. `cargo test --locked -p aegis-client --test command_table --test palette`: 5 + 8 passed. `cargo test --locked -p aegis-workbench --test command_wiring --test palette_view`: 4 + 1 passed.
3. `scripts/ci.sh`: exit 0 (workspace fmt, clippy and test ok, 8 crates).

Notes:
- `impl Workbench` in figures_tab.rs adds `add_figure`, `save_figure`, `delete_figure`, `ask_delete_figure`, `prompt_add_figure`, and a private helper `send_figure_command`. The helper sends through `hosted_command` and puts any Err in the note with `set_note`.
- `save_figure` checks leaving and read-only first, then compares the trimmed caption and the target with the selected `FigureRow`. That row is normalized, so a project target is `"project"`. If both match, it returns false.
- `add_figure` uses the tab's `target()`, or `PROJECT_TARGET` when the tab is closed.
- Bottom bar: Add figure… (primary), Save and Delete…, each in a `debug_selector` div. All three are disabled when read-only, and Save and Delete also when no row is selected. A small `FiguresTab::defer_workbench` helper runs the workbench call through `window.defer` (the pattern from `excel_import.rs`). The `#[expect(dead_code)]` on `workbench` is removed because the buttons now use it.
- The test file gains helpers copied from `hosted_edit.rs`: `project_id`, `reopen`, `back_to_start`. It also adds small wrappers: `note`, `select_row`, `add`, `save`, `ask_delete`, `answer`.
- Source lines without tests: 222 (cap 310).
- Owner check (needs a real window): in a server project press Edit and run Figures. Use Add figure… with a PNG, change the caption, attach it to a selected asset, and Save. Export the PDF and check that the picture appears under the asset. Then use Delete… and confirm.

NEXT: reviewer
