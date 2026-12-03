VERDICT: PASS
## For the owner
What changed: Added `DetailLevel`, `DetailMode`, `NodeDetail`, and `detail_layout` in `crates/aegis-canvas/src/detail.rs`, plus lazy per-node detail storage on `Scene` (`set_node_detail`/`node_detail`). Added `render_detail` sharing the spatial-indexed rendering pass with `render`, supporting automatic zoom thresholds (0.8 / 1.2) and pinned modes without minimum-size cutoffs. Added integration tests and three named Insta SVG snapshots (`compact`, `factors`, `full`) verifying mode boundaries, 16-factor capacity with long labels, projected geometry, and hit targets.
Look at:
- `crates/aegis-canvas/src/render.rs:323-373` — `push_detail_rows` vertical/horizontal budget, pair-height reservation, and wrapping; verify the card spacing matches design intent.
- `crates/aegis-canvas/src/detail.rs:27-62` — `DetailMode::resolve` thresholds and `detail_layout` height formula (`128 + 18 * ceil(factor_count / 2)`).
- `crates/aegis-canvas/tests/snapshots/detail__full.snap:1-25` — full-detail SVG output showing layout of title, 2-column factors, feasibility/risk pairs, and status chrome.
Risk: Low — `Scene::details` uses a `HashMap<usize, NodeDetail>` keyed by bounded node index and is only looked up in the deterministic `scene.nodes_in(&visible)` loop (never iterated), preserving deterministic output (P4). Legacy `render`, `LayoutConfig::default()`, `NodeStyle`, and `RenderOptions` are unchanged and covered by `scene` and `minimap` regression tests; cards shorter than `detail_layout` safely break out of row loops without overlapping title/status or panicking.
View: git -C factory/worktrees/153-canvas-detail diff e769bc00b258ab7d43b6f90ec9fe104e37c9492b..HEAD
## Findings
none
## Lesson
none
NEXT: human
