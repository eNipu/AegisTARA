## Title
Management summary: show open review notes on the Summary tab

## Design Reference
- `docs/requirements.md` — `RPT-09` (line 143) and gap `G55` (line 61)
- `docs/design/workbench-breakdown.md` — `DOC-05` (line 158) and `197-management-summary` (line 166)
- `crates/aegis-client/src/report/preview.rs` (`management_summary`)
- `crates/aegis-client/src/report/doc.rs` (executive summary and open review notes sections)
- `crates/aegis-workbench/src/app/summary_tab.rs`, `workbench.rs`, `hosted.rs`, `review_state.rs`

## Problem & Goal
The GPUI workbench already has a Summary tab (`show-summary`) that displays the report's executive summary (risk bars table, highest residual risks, goals and claims by party, exclusions by reason), but it omits open review notes (`RPT-09`). Managers and customer reviewers reading a TARA's management summary on screen need to see the open review notes alongside the risk summary—especially on server projects where review threads are fetched asynchronously—without having to export a full report or switch to the Reviews tab (engineering standard P7).

This job wires open review notes from the project's review record (both server-hosted projects and saved local folders) into `aegis_client::report::preview::management_summary` and keeps the open `SummaryTab` synchronized as reviews load, change, resolve, or fail to read.

## Decisions
- **Include both server and saved local folder review records via `ReviewReportState`.** `Workbench::review_report_state()` already unifies hosted and local folder reviews (`Ready`, `Loading`, `Unavailable`); unsaved in-memory projects (neither hosted nor folder) pass `SummaryReviews::None` and omit the review notes subsection.
- **Reuse `report_doc_with_options` for the open review notes table.** Passing `opts.profile.review_notes = true` and `opts.profile.review = threads.to_vec()` into `report_doc_with_options` guarantees the Summary tab's open review notes headers, rows, ordering, and localization match the report byte-for-byte without duplicating `open_note_rows`.
- **Render empty, loading, and error states with existing localized strings.** Under `Heading(3, catalog.tr("section-review-notes"))`, show the table when open rows exist, or a `Style::Muted` paragraph using `review-empty`, `review-loading`, or `review-read-error` + error text so managers never mistake loading or a broken review record for zero open notes.

## Acceptance Criteria
1. `aegis_client::report::preview::management_summary` accepts `SummaryReviews<'_>` (`None`, `Loading`, `Ready(&[ReviewThread])`, `Unavailable(&str)`) and produces:
   - no review-notes subsection for `None`;
   - `Heading(3, section-review-notes)` + muted `review-loading` paragraph for `Loading`;
   - `Heading(3, section-review-notes)` + muted `review-read-error` paragraph (containing the error text) for `Unavailable(err)`;
   - `Heading(3, section-review-notes)` + muted `review-empty` paragraph for `Ready` when there are no open notes;
   - `Heading(3, section-review-notes)` + the exact `Block::Table` produced by `report_doc_with_options` with `review_notes = true` (in both English and Japanese) when open notes exist, excluding resolved threads.
   Check: `cargo test --locked -p aegis-client --test management_summary`
2. On a server-hosted project in `aegis-workbench`, opening `SummaryTab` (`show-summary`) displays open review notes once loaded, updates automatically without reopening the tab when review notes are added or resolved on the server, and returns to the localized empty state when all threads are resolved.
   Check: `cargo test --locked -p aegis-workbench --test hosted_edit summary_tab_shows_and_updates_hosted_open_review_notes`
3. On a saved local folder project in `aegis-workbench`, `SummaryTab` displays open review notes (excluding resolved threads), updates immediately when a thread is resolved, and displays the localized read-error message if the review record becomes corrupt and is refreshed.
   Check: `cargo test --locked -p aegis-workbench --test review_views summary_tab_shows_open_local_review_notes_and_read_errors`
4. Unsaved in-memory projects omit the review-notes subsection and existing Summary tab edit tracking continues to pass.
   Check: `cargo test --locked -p aegis-workbench --test v3_workbench_ui summary_tab_shows_the_report_summary_and_follows_edits`
5. Full workspace CI passes cleanly.
   Check: `scripts/ci.sh`

## Out of scope
- Adding interactive review actions (reply/resolve/navigate) inside `SummaryTab` (those live in `ReviewsTab` and the inspector).
- Changing the PDF/HTML report layout, snapshot format, op log, or workspace file format.
- Adding new locale keys (all required keys already exist in `en`, `ja`, and `pseudo`).
