VERDICT: PASS
## For the owner
What changed: Added `TableId::MisuseCases` (project-only ID/name/editable description grid, `systems/main/misuse.json` source envelope, `Folder::MisuseCases`, and workbench title/toolbar/add-row wiring) and appended the visible `misuse-cases` link column to `TableId::Threats` using a single-pass reverse index by threat. Connected misuse-case add, delete, rename, description cell edit, TSV paste (including append with description via `Edit::Batch`), and fill-down to the 148a edits. Added client table/grid tests (`misuse_tables.rs`) and a headless workbench live-picker test (`table_edit_view.rs`), and updated existing table registry tests.
Look at:
- `crates/aegis-client/src/table.rs:788-814` — single-pass `misuse_by_threat` reverse grouping in `table_rows_for_owner`, preserving registry order without rescanning per threat row.
- `crates/aegis-client/src/commands.rs:2385-2405` — `Edit::Batch` fast path allowing `SetMisuseCaseDescription` to follow `AddMisuseCase` in the same batch (used by TSV row-append paste).
- `crates/aegis-workbench/tests/table_edit_view.rs:348-405` — headless verification that the Threats `misuse-cases` picker links, unlinks, updates chips live on the same open picker entity, and undoes to exact initial project bytes.
Risk: Low — `Edit::Batch` skips emitting `SetElementAttribute` when a `SetMisuseCaseDescription` following `AddMisuseCase` in the same batch is blank (safe for TSV append, which only pushes non-blank descriptions, but would ignore a second blank description edit for the same newly added ID in one batch). Checked against all client and workbench test suites in `gate.md`.
View: git -C factory/worktrees/148-misuse-cases diff eb7726a1996a12a90dad5cac1b9265b5640985d0..HEAD
## Findings
- none
## Lesson
none
NEXT: human
