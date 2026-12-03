VERDICT: PASS
## For the owner
What changed: Registered the localized `show-reviews` View command and added `ReviewsTab` to list open project-wide threads, navigate live targets, inspect orphan/nonselectable threads inline (with a collapsed resolved fallback disclosure), and start threads via a bounded fallback picker. Wired the `ReportsTab` open-notes toggle to inject checked review groups into report previews and local exports (refusing opted-in export on unreadable records while allowing disabled exports), updated `traceability::open_note_rows` for typed targets, and canonicalized `ReviewFingerprint` JSON keys so workspace tests stay deterministic under `serde_json/preserve_order`.
Look at:
- `crates/aegis-workbench/src/app/reviews_tab.rs:84-260` — queue grouping, orphan/resolved-fallback handling, and bounded picker target list.
- `crates/aegis-workbench/src/app/workbench.rs:2160-2206` — `report_preview` and `local_report_options` gating and fresh local reads.
- `crates/aegis-client/src/traceability.rs:341-412` — `open_note_rows` handling of typed selections (`TreeNode`, `Party`, `Condition`), scope checks, and localized labels.
- `crates/aegis-model/src/store/snapshot.rs:59-88` — `CanonicalJson` key sorting in `ReviewFingerprint::add` (added after planner scope update to fix determinism under `preserve_order`).
Risk: none. Local opted-in exports re-read `reviews/notes.json` at write time and fail closed on corrupt records while disabled exports remain unblocked; picker size is capped at 200 targets; `CanonicalJson` uses `BTreeMap` over model records for deterministic hashing; GPUI tests verify command dispatch, navigation, orphan/fallback flows, project switching, scoped HTML output, and corrupt-record refusal.
View: git -C factory/worktrees/154-review-notes diff 12e58b9596a16031b10da51965aeba8996ec6c19..HEAD
## Findings
none
## Lesson
[planner] Adding a command to `command_table.rs` always changes the expected count in `crates/aegis-client/tests/command_table.rs`; include it in the slice allow list up front.
NEXT: human
