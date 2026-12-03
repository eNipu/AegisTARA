# Build 153-canvas-detail / 153c

153c pending NEXT: planner


```
crates/aegis-client/locales/en/main.ftl          |   5 +
 crates/aegis-client/locales/ja/main.ftl          |   5 +
 crates/aegis-client/locales/pseudo/main.ftl      |   5 +
 crates/aegis-workbench/src/app/tree_tab.rs       | 187 +++++++++++++++-------
 crates/aegis-workbench/tests/suggestions_view.rs |  20 +++
 crates/aegis-workbench/tests/v3_workbench_ui.rs  | 193 ++++++++++++++++++++++-
 6 files changed, 358 insertions(+), 57 deletions(-)
```

## Rework 1
- Fixed `status_bar_tree_zoom_reset_restores_100_percent` in `crates/aegis-workbench/tests/v3_workbench_ui.rs`: detail cards from `detailed_tree_scene_with_ghosts` (`420px` wide) cause `fit_to_view()` to open the sample tree below 100% zoom, so a single `zoom_in` step did not exceed 100%. The test now zooms in until `zoom_percent() > 100` before asserting `reset_active_tree_zoom` restores `100`.

NEXT: reviewer

## Rework (1.2)

153c pending NEXT: reviewer
[12 tool calls]
