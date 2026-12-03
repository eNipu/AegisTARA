VERDICT: PASS
## For the owner
What changed: A Graph-only "Export SVG" button serializes the scoped, highlighted traceability graph to a standalone SVG at click time and routes it through a new `Workbench::export_trace_svg` that rejects hosted mode, prompts for a path, revalidates workspace generation / trace entity / hosted state after selection, writes atomically in the background, and reports localized success or error. Three locale catalogs gain the four new strings. A new `traceability_graph_svg` integration test covers the save flow, and a synthetic 2,500-box / 2,000-link fixture (via a `#[cfg(test)]` module and an explicit `graph_scroll` handle) measures CPU scroll-redraw p50/p95 against the 16 ms budget.
Look at:
- `crates/aegis-workbench/src/app/trace_tab.rs:306` — `export_svg` captures the SVG synchronously at click time, then defers to the workbench; the "pending SVG keeps original scope/highlight" claim rests on this ordering.
- `crates/aegis-workbench/src/app/workbench.rs:2040` — `export_trace_svg` revalidates generation/hosted/trace-entity before the background write and only sets the note for the same generation; matches the `export_report` pattern.
- `crates/aegis-workbench/tests/v3_workbench_ui.rs:1976` — the end-to-end assertions (escaping, scope exclusion, accent path, cancellation, replacement, error note).
Risk: low. SVG serialization runs on the UI thread at click (prompt requires capture-at-click; fine for real graphs, could stutter only on very large ones). The error note carries the io error string, which can include the user-chosen save path, but it is a local, OS-bounded path selected by the user — not untrusted input. Escape/scope/accent/revalidation are each proven by an assertion that would fail if the feature were removed or broken.
View: git -C factory/worktrees/151-trace-graph diff 2dcee3b119da2dc77ba662c0109e606a5b45976d..HEAD
## Findings
## Lesson
none
NEXT: human
