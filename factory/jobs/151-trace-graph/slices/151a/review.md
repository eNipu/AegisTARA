VERDICT: PASS
## For the owner
What changed: Added a Graph-only system filter picker to `TraceTab` using `SystemView` and `system_choices`, backed by `Workbench::trace_graph_view`. Updated `column_counts` and column headers to show visible/lit counts over all-project totals (`n/N`) with truncating localized titles. Added a headless GPUI regression test covering toggling, lit-box retention/clearing, project edits, and removed-system normalization.
Look at:
- `crates/aegis-workbench/src/app/trace_tab.rs:245-278` — Graph-only system picker buttons (`selected` + `toggled`) and `on_key` focus check at `trace_tab.rs:403-409` keeping picker keyboard focus independent of graph arrow/Enter navigation.
- `crates/aegis-workbench/src/app/workbench.rs:2586-2612` — `trace_graph_view` normalizing `SystemView`, computing all-project `totals` once, and reusing the unrestricted graph for All systems.
- `crates/aegis-workbench/tests/v3_workbench_ui.rs:1977-2136` — fixture-driven `traceability_graph_filters_systems_and_refreshes_counts` verifying graph IDs, matrix invariance, `column_counts`, lit-box clearing, and removed-system normalization.
Risk: none — changes are confined to the traceability tab UI, workbench graph view builder, three locale files, and a workbench UI test; `scripts/ci.sh crates/aegis-workbench` and `traceability_` tests passed in gate.
View: git -C factory/worktrees/151-trace-graph diff bafdf9911b87c1effe6a6cd75ec81ac778fe0cea..HEAD
## Findings
None.
## Lesson
none
NEXT: human
