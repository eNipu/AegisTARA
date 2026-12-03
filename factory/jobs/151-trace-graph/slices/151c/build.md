# Build 151-trace-graph / 151c

Commit: 31a79dafc76164a479c56cd7c4f33fa97ead8f74 Fix the trace graph export borrow and notice-bar check (151c)

Files (full slice, from base 2dcee3b plus this rework):
- crates/aegis-workbench/src/app/trace_tab.rs
- crates/aegis-workbench/src/app/workbench.rs
- crates/aegis-workbench/tests/v3_workbench_ui.rs
- crates/aegis-workbench/tests/support/trace_graph_frame.rs
- crates/aegis-client/locales/en/main.ftl
- crates/aegis-client/locales/ja/main.ftl
- crates/aegis-client/locales/pseudo/main.ftl

Done when:
1. Graph save action writes the scoped highlighted SVG and handles cancellation, project replacement and errors — `cargo test --locked -p aegis-workbench --test v3_workbench_ui traceability_graph_svg` → ok (1 passed)
2. 2,000-link scroll-redraw measurement prints both frame distributions and the budget comparison — `cargo test --release --locked -p aegis-workbench --lib traceability_frame_2000 -- --nocapture` → ok (1 passed), prints unlit and lit distributions and the 16 ms comparison

Before you commit (all pass):
- `cargo fmt --all` → ok (no changes)
- `scripts/ci.sh` → all steps passed in 8 crate(s) (fmt, clippy, test)
- `cargo test --locked -p aegis-workbench --test v3_workbench_ui traceability_graph_svg` → ok
- `cargo test --release --locked -p aegis-workbench --lib traceability_frame_2000 -- --nocapture` → ok

Notes:
- Release measurement (headless window, CPU draw time, excludes GPU presentation): Apple M2 Max, 32 GB, macOS 27.2.1 (Darwin 27.2.0, arm64).
  - unlit: window 1920×1080, graph 1320×611, 100 samples, p50 11.912 ms, p95 12.892 ms, meets 16 ms: true
  - lit:   window 1920×1080, graph 1320×611, 100 samples, p50 11.979 ms, p95 12.328 ms, meets 16 ms: true
- Elapsed times are informational across machines; the fixture (2,500 boxes / exactly 2,000 forward links) is excluded from the measurement and only the 100 complete `window.draw(cx).clear(cx)` draws are timed, after a warm-up, with a changing valid vertical scroll offset each sample.

## Rework 1
Base commit `1c9e3d9` (151c: Export the graph and measure redraws) did not compile: the Graph export button was built inside the `modes` `h_flex` with `.when(self.graph_mode, |d| d.child(self.export_button(cx)))`, which borrows `cx` while the lazily-evaluated `rows` iterator (line 603 `cx.listener`) still holds its borrow until `children(rows)` (E0500). This is the `builder-error`/gate failure: `scripts/ci.sh` clippy+test, the graph-SVG test, and the release frame test all failed on the same E0500.

Fixes in `31a79da`:
- `trace_tab.rs`: moved the export button out of the `modes` `h_flex` and attached it in the top-level `v_flex` chain (`.child(modes.when(self.graph_mode, |d| d.child(self.export_button(cx))))`) after `rows` is consumed, resolving the borrow conflict.
- `v3_workbench_ui.rs`: the write-failure assertion used `vcx.debug_bounds("workbench-notice-bar")`, which can never find the notice bar because `render_notice_bar` sets only `.id(...)` and not `.debug_selector(...)` (and `status_bar.rs` is out of scope). Replaced it with the codebase-standard check that the note reaches the workbench (`note(vcx)` is `Some` and starts with "Could not export traceability SVG:"), which is what drives the notice bar.

NEXT: reviewer

## Rework (1.2)

151c 31a79dafc76164a479c56cd7c4f33fa97ead8f74 NEXT: reviewer
[25 tool calls]
