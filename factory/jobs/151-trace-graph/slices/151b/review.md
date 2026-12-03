VERDICT: PASS
## For the owner
What changed: Added `target: Option<Selection>` to `DiffLine` so the Traceability graph can map active baseline comparison rows onto scoped graph boxes. Wired `Workbench::refresh_trace_comparison` across Traceability open and local/hosted Versions lifecycle hooks so baseline banners and localized Added/Changed/Risk-changed box labels track compare, edits, undo, stop, and tab close without rebuilding graph geometry. Added local and hosted GPUI tests verifying marks, precedence, scoping, and lifecycle transitions.
Look at:
- `crates/aegis-workbench/src/app/trace_tab.rs:113-168` — `TraceTab::set_comparison`, `baseline_name`, and `baseline_mark`: maps entity and risk rows to columns, enforces Added precedence over Risk on column 2, and scopes marks to drawn boxes.
- `crates/aegis-workbench/src/app/versions_tab.rs:584-590,740-745,778-782,797-800,929-933` — every local and hosted comparison transition refreshes the trace overlay, and closing Versions clears markers immediately.
- `crates/aegis-client/src/pages.rs:3855-4073` — `DiffLine::target` population across entity, component-move, system, control, risk, and attacker-profile rows.
Risk: Low — `versions.update` nests `trace.update` in `Workbench::refresh_trace_comparison` (`workbench.rs:2624-2628`), which is safe because `VersionsTab` and `TraceTab` are distinct entity types and exercised by both local and hosted GPUI tests.
View: git -C factory/worktrees/151-trace-graph diff 4d572cbc96684c2192a444d6ae8bff0cfe4b854f..HEAD
## Findings
None.
## Lesson
none
NEXT: human
