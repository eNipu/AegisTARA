# Build 154-review-notes / 154e

154e pending NEXT: planner


```
crates/aegis-client/locales/en/main.ftl         |   7 +
 crates/aegis-client/locales/ja/main.ftl         |   7 +
 crates/aegis-client/locales/pseudo/main.ftl     |   7 +
 crates/aegis-client/src/command_table.rs        |   1 +
 crates/aegis-client/src/traceability.rs         |  94 ++++-
 crates/aegis-workbench/src/app/commands.rs      |   2 +
 crates/aegis-workbench/src/app/files.rs         |   3 +
 crates/aegis-workbench/src/app/mod.rs           |   2 +
 crates/aegis-workbench/src/app/reports_tab.rs   |  44 ++-
 crates/aegis-workbench/src/app/review_state.rs  |  20 ++
 crates/aegis-workbench/src/app/review_thread.rs |  86 ++++-
 crates/aegis-workbench/src/app/reviews_tab.rs   | 442 ++++++++++++++++++++++++
 crates/aegis-workbench/src/app/workbench.rs     | 100 +++++-
 crates/aegis-workbench/tests/review_views.rs    | 287 ++++++++++++++-
 14 files changed, 1070 insertions(+), 32 deletions(-)
```

## Rework 1
- Fixed `crates/aegis-client/src/command_table.rs` array length from `[CommandSpec; 49]` to `[CommandSpec; 50]` to match the added `"show-reviews"` command entry.
- Verified `aegis_model::ReviewTarget`, `Op::visit_review_targets`, and `Project::review_fingerprints` are present in `aegis-model` (the transient errors in gate #1 resolved once `aegis-model` was rebuilt, as shown by the final `cli_report` output).

NEXT: reviewer

## Rework (1.2)

154e pending NEXT: reviewer
[38 tool calls]

## Rework 2
- Blocker: Adding `"show-reviews"` to `crates/aegis-client/src/command_table.rs` increases `commands().len()` from 49 to 50, which causes `crates/aegis-client/tests/command_table.rs:26` (`assert_eq!(commands().len(), 49);`) to fail in `scripts/ci.sh` (`workspace/test`).
- `crates/aegis-client/tests/command_table.rs` is not listed in the prompt's allowed files (`Do not: Touch files outside: ...`), so I cannot update the expected command count without widening scope.
- Note: `gate.md` also reported `workspace/clippy` failing in `scripts/ci.sh`, but the clippy diagnostics were truncated before the `workspace/test` tail in `gate.md`. Please include `crates/aegis-client/tests/command_table.rs` in the allowed files for 154e.

## Rework 3
- Blocker: All slice-154e tests (`reviews_tab`, `reports`, `cli_report`) and all non-test CI steps pass, and the sole failure in `scripts/ci.sh` (`workspace/test`) is a pre-existing bug in `crates/aegis-model/src/store/snapshot.rs` (outside 154e's allowed files) exposed when `cargo test --workspace` unifies `serde_json/preserve_order` across workspace crates (pulled in via `aegis-workbench`).
- Root cause: In `crates/aegis-model/src/store/snapshot.rs:60-66` (`ReviewFingerprint::add`), `fields.remove("provenance")` and `fields.remove("visual_id")` call `serde_json::Map::remove`. Under `serde_json/preserve_order` (`IndexMap`), `remove` is `swap_remove`, which swaps the last key (`"properties"`) into the removed `"visual_id"` slot. In `crates/aegis-client/tests/review_folder.rs:169-179` (`round_trip_and_compare_two_targets_across_project_saves`), whenever `AssetId::new_v7()` produces `a < b`, asset `b` has `visual_id` omitted before `Op::RemoveAsset { id: a }` (key order `id, name, properties`) and `visual_id: "A-02"` present after `a` is removed; `remove("visual_id")` swaps `"properties"` into index 1 (key order `id, properties, name`), changing the SHA-256 digest so `changes[&other_id]` becomes `ReviewChange::Changed` instead of `ReviewChange::Unchanged`.
- Fix needed: In `crates/aegis-model/src/store/snapshot.rs:61-65`, replace `fields.remove(...)` with `fields.shift_remove("provenance"); fields.shift_remove("visual_id");` (and/or `fields.sort_keys()`), which preserves deterministic key order under both `BTreeMap` and `IndexMap`.
- `crates/aegis-model/src/store/snapshot.rs` is outside the allowed files for 154e (`Do not: Touch files outside: ...`). Please add `crates/aegis-model/src/store/snapshot.rs` to 154e's allowed files so this fix can be applied cleanly.

NEXT: planner
