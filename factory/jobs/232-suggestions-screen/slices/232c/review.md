VERDICT: PASS
## For the owner
What changed: Added `tree_scene_with_ghosts` in `aegis-client` to return scene indices for pending proposals alongside the layout scene, and wired `TreeTab` to render ghost cards with accent styling and a localized "Proposed" badge. Clicking or navigating to a ghost focuses `focused_ghost` to highlight the matching review row and open the review panel while keeping committed selection, inspector state, and all edit/menu/library paths protected. Extended `suggestions_view.rs` to test ghost clicking, row highlighting, edit refusal, accept/reject transitions, and multi-tab ghost scoping.
Look at:
- `crates/aegis-workbench/src/app/tree_tab.rs:455-489` — `select_node` and `run_edit` enforce the boundary between ghost focus and committed selection/mutations so ghosts never reach the inspector or edit handlers.
- `crates/aegis-workbench/src/app/tree_tab.rs:424-445` — `measured` fits the viewport once when proposals first appear if any ghost falls outside the visible world rect, without resetting the viewport on subsequent review actions.
- `crates/aegis-client/src/view.rs:1661-1703` — `tree_scene_with_ghosts` maps ghost `NodeIdx` directly from the single `preview_tree` passed to `Scene::from_tree`, preserving committed-tree evaluation and critical-path calculation.
Risk: Low. The main risk was a ghost leaking into committed selection, inspector, or edit/keyboard/menu paths, or rendering on another tree tab; this is checked by headless GPUI tests in `crates/aegis-workbench/tests/suggestions_view.rs` covering ghost clicks, `f2`/`shift-f10`/`delete` keystrokes, direct edit/menu/library calls, accept/reject cleanup, and switching to a second tree tab.
View: git -C factory/worktrees/232-suggestions-screen diff 82bdd58185bd81b838bbbcae86957261e294793b..HEAD
## Findings
none
## Lesson
none
NEXT: human
