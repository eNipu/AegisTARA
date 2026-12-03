Commit: (created by Taktfab harness) Open and edit glossary and related documents from Outputs (156b)
Files:
- crates/aegis-client/src/command_table.rs
- crates/aegis-client/locales/en/main.ftl
- crates/aegis-client/locales/ja/main.ftl
- crates/aegis-client/locales/pseudo/main.ftl
- crates/aegis-workbench/src/app/commands.rs
- crates/aegis-workbench/src/app/files.rs
- crates/aegis-workbench/src/app/glossary_documents_tab.rs
- crates/aegis-workbench/src/app/hosted.rs
- crates/aegis-workbench/src/app/mod.rs
- crates/aegis-workbench/src/app/overview_tab.rs
- crates/aegis-workbench/src/app/workbench.rs
- crates/aegis-workbench/tests/v3_workbench_ui.rs
- crates/aegis-workbench/tests/hosted_edit.rs
Done when:
1. The Outputs action and palette reach one two-tab page, and both lists support local edits, history and read-only viewing — check: `cargo test --locked -p aegis-workbench --test v3_workbench_ui glossary_documents` — ok, 1 passed
2. Hosted lock transitions affect the open page and a submitted edit appears through a second session — check: `cargo test --locked -p aegis-workbench --test hosted_edit glossary_documents` — ok, 1 passed
3. The added command has an existing icon and a GPUI handler — check: `cargo test --locked -p aegis-workbench --test command_wiring` — ok, 6 passed
Notes:
- Implemented `GlossaryDocumentsTab` with `dock_panel!`, defaulting to Glossary, switching between Glossary and Related documents, showing localized column headers, inert link text, empty state, and a single inline `InputState` draft with Apply/Enter and Cancel/Escape.
- Routed all mutations (`AddProjectListRow`, `SetProjectListField`, `RemoveProjectListRow`) through `Workbench::apply_edit_skipping(&edit, Some(cx.entity_id()), cx)` and reloaded directly on success; external revisions invalidate open drafts while preserving the active tab.
- Wired `show-glossary-documents` into `command_table.rs`, `app/commands.rs`, `overview_tab.rs` (`overview-glossary-documents` with propagation stopped so the Outputs card still opens Goals), `workbench.rs`, `files.rs` (`set_read_only`, `replace_workspace`), and `hosted.rs` (`sync_hosted` lock-only refresh).
- Added headless UI tests in `v3_workbench_ui.rs` and hosted lease/second-session test in `hosted_edit.rs`.
NEXT: reviewer

## Rework (1.2)

156b pending NEXT: reviewer

## Rework (2.1)

156b pending NEXT: planner

## Rework 3

Gate fix for the E0521 compile error: the `click` helper closure in `v3_workbench_ui.rs` (line 2499) took `selector: &str`, but `VisualTestContext::debug_bounds` requires `&'static str`, so the borrow escaped the closure. Changed the parameter to `&'static str`; every call site passes a string literal, so no other change was needed. One line changed in `crates/aegis-workbench/tests/v3_workbench_ui.rs`.

Verified in this worktree with `CARGO_TARGET_DIR` pointed at the main checkout's `target/`:
- `cargo fmt --all --check` — ok
- `cargo clippy --locked --workspace --all-targets -- -D warnings` — ok (this is the clippy step `scripts/ci.sh` runs for the workspace)
- `cargo test --locked -p aegis-workbench --test v3_workbench_ui glossary_documents` — ok, 1 passed
- `cargo test --locked -p aegis-workbench --test hosted_edit glossary_documents` — ok, 1 passed
- `cargo test --locked -p aegis-workbench --test command_wiring` — ok, 6 passed
- `cargo test --locked -p aegis-workbench` (full crate, all targets) — ok, 0 failed

NEXT: reviewer

## Rework (2.2)

I'm on a rework round for slice 156b. The gate failed with a compile error in the new test file: a closure taking `&str` where `debug_bounds` requires `'static`. Let me look at the failing code and the surrounding test patterns.Cargo is available. I'll verify the fix by building and running the failing test target, using the shared target dir as required.The test passes now. Running the remaining gate commands: fmt check, the other two test targets, and clippy for the touched crate.Workbench clippy is clean. Let me run the workspace-wide clippy (as `scripts/ci.sh` does) to confirm nothing else regressed.Full suite needs more time; running it as a background process.The background process didn't survive the shell exit. Using `tools.process.start` instead.156b 39c7913 NEXT: reviewer
[34 tool
