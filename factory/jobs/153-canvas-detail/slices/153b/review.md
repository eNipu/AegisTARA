VERDICT: PASS
## For the owner
What changed: Added `detailed_tree_scene_with_ghosts` in `aegis-client` to populate `NodeDetail` (methodology factor rows, initial/residual feasibility, and root worst initial/residual risk across linked threats) using `detail_layout`, while sharing scene construction with `tree_scene_with_ghosts` via `build_tree_scene`. Added English, Japanese, and pseudo Fluent templates for the detail rows and extended `combined` and `excluded_canvas` integration tests.
Look at:
- `crates/aegis-client/src/view.rs:1782-1860` — `detailed_tree_scene_with_ghosts` projects per-step factors, both feasibility phases, and root-only risks while suppressing details on ghost, excluded, and control-off nodes.
- `crates/aegis-client/src/view.rs:1862-1897` — `linked_tree_risk_detail` computes the independent worst initial and residual risks across directly linked threats using cached evaluations and `risk_view`.
- `crates/aegis-client/tests/combined.rs:476-691` — verifies populated/unset factors, gate vs step rows, distinct before/after ratings against uncached `Project` evaluations, multi-threat max selection without cross-tree leakage, unrated/unlinked cases, and legacy default layout preservation.
Risk: none — read-only projection from existing validated model/cache APIs with no new dependencies or state; all "Done when" criteria are proven by tests that would fail if any projection, suppression, or aggregation logic were removed.
View: git -C factory/worktrees/153-canvas-detail diff d22c3192b926d3f1a51f43824bd9ef95b087028f..HEAD
## Findings
None.
## Lesson
none
NEXT: human
