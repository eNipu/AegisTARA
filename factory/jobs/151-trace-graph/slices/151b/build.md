# Build 151-trace-graph / 151b

Commit: 55ad1f2e847bed667550946782202dab762af03b 151b: Show baseline changes on the graph
Files: crates/aegis-client/src/pages.rs, crates/aegis-workbench/src/app/trace_tab.rs,
crates/aegis-workbench/src/app/workbench.rs, crates/aegis-workbench/src/app/versions_tab.rs,
crates/aegis-workbench/tests/versions_view.rs, crates/aegis-workbench/tests/versions_hosted.rs,
crates/aegis-client/locales/en/main.ftl, crates/aegis-client/locales/ja/main.ftl,
crates/aegis-client/locales/pseudo/main.ftl

Done when:
1. Local comparison marks and names follow compare, edits, undo and stop on the scoped graph —
   `cargo test --locked -p aegis-workbench --test versions_view traceability_` — ok (1 passed) after Rework 1.
2. Starting and stopping a confirmed server baseline comparison updates the graph —
   `cargo test --locked -p aegis-workbench --test versions_hosted a_server_baseline_is_confirmed_and_compared` — ok (1 passed).

Notes:
- `DiffLine` gained `pub target: Option<Selection>`, set through the existing push closure;
  system rows and attacker-profile rows keep `None`. Comparison text, order and calculation unchanged.
- `TraceTab::set_comparison` caches the baseline name and marks keyed by `(column, Selection)`;
  Added/Changed entity rows mark column 1, Risk rows mark column 2 for `Selection::Threat`,
  a new threat's risk box is Added with precedence over Risk rows. Removed and target-less rows ignored.
  Marks only apply to boxes drawn by the selected system view; accessors return Fluent keys
  (`trace-baseline-added`, `trace-baseline-changed`, `trace-baseline-risk`) added to all three catalogs.
- `Workbench::refresh_trace_comparison` reads the open Versions tab's in-memory comparison;
  called on first Traceability open, after local compare/stop/edit-refresh/close and after hosted
  `set_hosted_state` changes inside `refresh_versions`. Closing Versions clears markers immediately.
  Graph geometry is not rebuilt by comparison refresh.

## Rework 1

Commit: 2dcee3b119da2dc77ba662c0109e606a5b45976d Give the trace comparison fixture asset every property (151b)
Files: crates/aegis-workbench/tests/versions_view.rs

Gate failure: `traceability_graph_follows_baseline_comparison` panicked at the first
`AddThreat` (`apply_edit` returned false). Root cause: the fixture asset carried only
`properties: vec![0]` (confidentiality), while the threats use `category: 0` (Spoofing),
which the ISO 21434 pack defines as violating authenticity; `Project::check_add_threat`
rejects a threat whose category violates a property the asset does not carry
(`PropertyNotOnAsset`). Test-only bug; no library change needed.

Fix: the fixture asset now carries `properties: (0..6).collect()`, the same pattern the
151a graph fixture in `v3_workbench_ui.rs` uses with `category: 0`. All assertions unchanged.

Before-you-commit results (worktree root, CARGO_TARGET_DIR shared with the main checkout):
- `cargo fmt --all` — ok
- `scripts/ci.sh crates/aegis-client crates/aegis-workbench` — all steps passed in 2 crate(s)
- `cargo test --locked -p aegis-workbench --test versions_view traceability_` — ok, 1 passed
- `cargo test --locked -p aegis-workbench --test versions_hosted a_server_baseline_is_confirmed_and_compared` — ok, 1 passed

NEXT: reviewer

## Rework (1.2)

Root cause found: the test adds threats with `category: 0` (Spoofing, which violates **authenticity**), but the fixture asset only has `properties: vec![0]` (confidentiality), so the model rejects every `AddThreat`. Let me check the rest of the test and how other tests add threats.
The 151a fixture pattern uses `properties: (0..6).collect()` with `category: 0`. My 151b test used `properties: vec![0]`, so the model rejects Spoofing threats (which require authenticity). Fix: give the fixture asset all six properties.
All checks pass. Committing the fix and updating build.md.
151b 2dcee3b119da2dc77ba662c0109e606a5b45976d NEXT: reviewer

