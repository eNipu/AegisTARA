VERDICT: PASS
## For the owner
What changed: Extended `management_summary` with `SummaryReviews` (`None`, `Loading`, `Ready`, `Unavailable`) to append the localized "Open review notes" section by reusing the table from `report_doc_with_options` or rendering a muted status paragraph.
Wired `Workbench` to pass the current review state into `summary_blocks` (omitting reviews on unsaved projects) and to refresh an open `SummaryTab` whenever local or hosted reviews load or change.
Added unit/integration tests for all review states in English and Japanese, local folder live updates and read errors, and hosted server review synchronization.
Look at:
- `crates/aegis-client/src/report/preview.rs:101-151` — `management_summary` extracts the executive summary and appends the localized review table or muted status paragraph without duplicating `open_note_rows`.
- `crates/aegis-workbench/src/app/hosted.rs:368-375` — `apply_hosted` refreshes `SummaryTab` when `!new_rev` (since `new_rev` already calls `changed_skipping` -> `refresh_summary`), avoiding redundant rebuilds while still updating on review-only snapshots.
- `crates/aegis-workbench/src/app/workbench.rs:3043-3076` — `summary_reviews` gates the section on saved/hosted projects and maps `ReviewReportState` into `SummaryReviews`.
Risk: none — reuses existing `report_doc_with_options` and `review_report_state` paths with no new dependencies or untrusted parsing; verified by `scripts/ci.sh` and dedicated English/Japanese, local-folder, and hosted-server tests.
View: git -C factory/worktrees/155-management-summary diff 5a3d5e6e039c184e9477e9e92b7b9e16166a6b2c..HEAD
## Findings
none
## Lesson
none
NEXT: human
