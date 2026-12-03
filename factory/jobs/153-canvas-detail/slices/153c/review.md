VERDICT: PASS
## For the owner
What changed: `TreeTab` gained a private `detail_mode` (Auto by default) that is threaded into `render_detail` in `display_list` and into the detailed scene built in `rebuild`; a localized toolbar button `tree-detail-mode` cycles Auto → pinned Compact → Factors → Full → Auto and stays enabled in read-only/proposal states; node cards now use the exact projected `Item::Rect` size, anchor the context menu to `rect.bottom()`, and render `Scene::node_detail` (two-column factors, full-width feasibility/risk pairs at Full) with zoom-scaled cells while keeping Compact's simplified chrome.
Look at: crates/aegis-workbench/src/app/tree_tab.rs:883-897 (the cycle handler and always-enabled button), tree_tab.rs:1086-1130 (detail rows keyed `tree-detail-{group}-{node}-{index}`), and tests/v3_workbench_ui.rs `tree_detail_pins_keep_card_bounds_and_auto_follows_zoom` (bounds-vs-projection at 1px tolerance, pin across refresh and read-only, auto thresholds).
Risk: none. The auto thresholds in the test (82%, 122%) match `DetailMode::resolve` (0.8/1.2) in aegis-canvas detail.rs:30-35; the pin survives refresh because `detail_mode` is a plain field never reset by `refresh`. Without the change the new test fails at `debug_bounds("tree-detail-mode").expect(...)`, so it cannot pass in name only.
View: git -C factory/worktrees/153-canvas-detail diff a17b968fb80215ebc8c5b885edfce7116b2fc474..HEAD
## Findings
- none
## Lesson
none
NEXT: human
