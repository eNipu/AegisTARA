# Build 154-review-notes / 154d

Commit: pending (auto-committed by Taktfab harness)
Files:
- `crates/aegis-client/locales/en/main.ftl`
- `crates/aegis-client/locales/ja/main.ftl`
- `crates/aegis-client/locales/pseudo/main.ftl`
- `crates/aegis-client/src/review.rs`
- `crates/aegis-workbench/src/app/inspector.rs`
- `crates/aegis-workbench/src/app/mod.rs`
- `crates/aegis-workbench/src/app/review_state.rs`
- `crates/aegis-workbench/src/app/review_thread.rs`
- `crates/aegis-workbench/src/app/table_chrome.rs`
- `crates/aegis-workbench/src/app/table_tab.rs`
- `crates/aegis-workbench/src/app/tree_folder_tab.rs`
- `crates/aegis-workbench/src/app/workbench.rs`
- `crates/aegis-workbench/tests/review_views.rs`

Done when:
1. Inspector state follows the selected element, appends or changes thread state, and displays per-note status — `cargo test --locked -p aegis-workbench --test review_views inspector`: passed in gate
2. Each workbench grid intersects Notes with existing filters and updates after the thread resolves — `cargo test --locked -p aegis-workbench --test review_views filters`: fixed fixture property requirement for `AddThreat` (to be verified by harness)

## Rework 1
- Fixed `filters_intersect_notes_in_all_grid_variants_and_update_after_resolution` in `crates/aegis-workbench/tests/review_views.rs`: added property index `3` (required by threat category `0` in `iso21434_r155`) to the `Main controller` fixture asset so `Edit::AddThreat` does not fail with `PropertyNotOnAsset`.

NEXT: reviewer

## Rework (1.2)

154d pending NEXT: reviewer
[15 tool calls]

## Rework (2.1)

154d pending NEXT: reviewer

