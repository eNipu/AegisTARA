## Title

Complete review notes in the workbench and standalone folders

## Design Reference

- `docs/requirements.md` REV-01 to REV-03 and NFR-10.
- `docs/design/workbench-breakdown.md` group 7 and section 3, including `reviews/`.
- `docs/decisions.md` D4, D23, D32, D37, D40 and D44.
- `docs/engineering-standards.md` sections 1 and 2.
- Existing entry points are `crates/aegis-server/src/service.rs`, `crates/aegis-client/src/review.rs`, `crates/aegis-client/src/folder.rs` and `crates/aegis-workbench/src/app/workbench.rs`.

## Problem & Goal

Customer reviewers and analysts need a reliable list of unanswered feedback on the shared deliverable. The inspector keeps discussion beside the evidence, the notes chip locates rows with open feedback, and Reviews gives a project-wide queue. Element-specific change indicators show which feedback needs another look. The optional report section carries open feedback into a handover, and a standalone side file preserves it when the project folder moves. That is the business value of each addition under P7. Reuse the shipped append-only record, thread grouping and report section.

## Acceptance Criteria

1. An authorized Reviewer can start a thread, reply, resolve and reopen from a saved hosted view without taking the edit lease. Viewers can read, and the server still refuses writes after license expiry. Exercise role, license, broken-record and lease cases with `cargo test --locked -p aegis-server --test review_rpc` and `cargo test --locked -p aegis-client --test review_session`.
2. Each note/reply has a change status. In a hosted view at the matching accepted sequence, edits to its own target after its recorded sequence count, including remove/re-add and inverse edits. Same-sequence, unrelated and unconfirmed edits do not count. Test reordered client timestamps, restart/compaction, and concurrent view refresh with `cargo test --locked -p aegis-server --test review_rpc` and `cargo test --locked -p aegis-client --test review_session`.
3. Standalone notes survive open, save, reopen and Save As with author, time, text, relationships and status. Reopening detects saved changes to the target, independent of changes to other targets. Missing side files yield an empty record. Invalid files or links report an error and remain untouched. Test round trip, bounds and write failure using `cargo test --locked -p aegis-client --test review_folder` and `cargo test --locked -p aegis-workbench --test review_views`.
4. The inspector shows the selected target's threads, with per-note change indicators and controls. The Notes chip intersects existing filters in each grid and filters the tree-folder table in table mode. Resolving the last open thread removes the row from the filtered view. Reviews lists open threads across the project and navigates to live selectable targets. An orphan stays visible with its discussion and without a jump. Test with `cargo test --locked -p aegis-workbench --test review_views`.
5. The Reports control sets `ReportProfile::review_notes` and refreshes the preview. With it on, the desktop preview and saved exports use the existing scoped open-notes section. Turning it off omits the section. Hosted export and CLI continue to fetch fresh, checked notes. Test with `cargo test --locked -p aegis-workbench --test review_views` and `cargo test --locked -p aegis-client --test cli_report`.
6. Appending notes and changing thread state leave model snapshot bytes, the accepted project sequence, computed numbers and baselines alone. Test independently captured project bytes and sequence before and after the review actions with the server and folder checks above.

## Decisions

- A review target is a stable public ID. Tree and tree-node targets are distinct. Party and condition have their own targets. Accept existing server target spellings and keep unknown targets readable without attaching them to a live row.
- A hosted change means an accepted op on the target's own stored fields or relationships, using the op sequence. A relationship counts for the element that owns it. A tree also counts changes to its own nodes. Derived ripple effects do not count.
- A standalone change means the target's saved content differs from its capture on the note. Folder mode has no persistent op sequence, so reverting to identical saved content clears that indicator. Hosted undo remains an accepted edit.
- The standalone note record is `reviews/notes.json`, with a version-1 JSON envelope and per-note saved-target digest. The separate optional file lets existing folders open with an empty record and keeps notes outside project snapshots and baseline payloads.
- Review writes refer to a saved view. Reading works during edits. Removed targets keep their threads and regain their attachment if the same ID is restored. The Reviews page can show discussions for targets the current build has no inspector navigation for.

## Out of scope

Server hash-chain, schema and migration changes. Snapshot or op-log format changes. Live observer or push subscriptions, editing or deleting existing entries, notifications, legacy archive migration, and changes to bundle or baseline formats.
