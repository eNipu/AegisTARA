## Title

Complete the workbench traceability graph

## Design Reference

- `docs/requirements.md:243` (TRC-05).
- `docs/engineering-standards.md:27–70` (P7 and interaction budgets).
- `crates/aegis-workbench/src/app/trace_tab.rs`, `crates/aegis-workbench/src/app/workbench.rs`, `crates/aegis-workbench/src/app/versions_tab.rs`.
- `crates/aegis-client/src/systems.rs`, `crates/aegis-client/src/report/trace_figure.rs`, `crates/aegis-canvas/src/trace_graph.rs`.

## Problem & Goal

Reviewers can inspect chains beside the matrix. The remaining work lets them find chains for the systems under review, see which current elements moved since a baseline, and share the scoped drawing in a review document. Under P7, column counts make omitted material visible, the existing Versions comparison supplies baseline context, and one reproducible measurement shows whether a 2,000-link view stays within the interaction budget.

## Acceptance Criteria

1. The Graph toolbar offers All systems and a selectable subset of current systems. Every graph column displays `n/N` with the full graph as denominator and the visible boxes, or highlighted visible boxes when selected, as numerator. Scope changes and project edits refresh the drawing and clear a selection that disappears. Matrix and Enter navigation still work. Check `cargo test --locked -p aegis-workbench --test v3_workbench_ui traceability_` on macOS or Windows.
2. Starting, changing or stopping the existing Versions comparison updates the graph's baseline name and visible-box change markers. Current added and changed elements are marked by stable identity, and risk-change markers use the existing comparison's risk rows. Local comparison refreshes after edits and undo, and hosted comparison follows session updates. Check `cargo test --locked -p aegis-workbench --test versions_view traceability_` and `cargo test --locked -p aegis-workbench --test versions_hosted a_server_baseline_is_confirmed_and_compared` on macOS or Windows.
3. Export SVG saves the full scoped drawing and current chain highlight from Graph mode. Save cancellation and opening another workspace before confirming leave no file. Save errors reach the status bar. Hosted sessions cannot write SVG through a direct local path. Check `cargo test --locked -p aegis-workbench --test v3_workbench_ui traceability_graph_svg` on macOS or Windows.
4. A deterministic 2,000-link fixture times GPUI scroll redraws in release mode, both with and without selection. Record p50 and p95 against the 16 ms panning-frame budget, with machine, OS, sample count and measurement boundary. Check `cargo test --release --locked -p aegis-workbench --lib traceability_frame_2000 -- --nocapture` on macOS or Windows.

## Decisions

- The Graph picker owns its system view while the tab is open because the workbench has no shared system picker. It uses the client's `SystemView` and `Scope`, which already define shared and unassigned membership.
- Keep the current graph during comparison and mark current boxes. Versions remains the place to inspect removed items.
- SVG is a local diagram export of the visible project data. Column counters and comparison controls remain on screen. Hosted evidence exports require the session's audited export path, which has no graph SVG format.
- Change estimates before headroom are 210, 240 and 216 lines, including catalog edits and excluding tests.
- Measure CPU work through the test window's draw call. Native compositor and GPU presentation are outside that measurement.

## Out of scope

Matrix and report-figure changes, risk recalculation, workspace-wide system controls or persisted filter preferences, baseline storage or restore changes, and hosted SVG delivery.
