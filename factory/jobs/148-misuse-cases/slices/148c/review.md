VERDICT: PASS
## For the owner
What changed: Added the `show-misuse-cases` View command (table entry, GPUI dispatch, `Workbench::run`, EN/JA/pseudo strings), exposed the project-only Misuse Cases folder and its children in both explorer modes and the palette only when `Page::MisuseCases.is_visible`, and routed folder/command/chip navigation to the single project grid tab with row focus, guarded by `can_open` in `open`, `open_beside` and `open_target_skipping` so a hiding pack blocks every open path while threat chips and saved data stay intact.
Look at: crates/aegis-workbench/src/app/workbench.rs:1092 (`can_open` gate — the one predicate every open path consults), crates/aegis-workbench/src/app/workbench.rs:1283-1293 (row focus via `visible_row_count`/`displayed_row`/`set_selection`), crates/aegis-workbench/tests/misuse_cases_view.rs:229-247 (hidden pack: all four open paths invoked, no tab appears, threat picker still edits the link).
Risk: Low — the hidden-pack test asserts `!has_tab(CASES)` after directly invoking `open`, `open_beside`, `run("show-misuse-cases")` and `open_target`, so it fails if any guard is removed; the visible test asserts the focused row's target, so it fails if the row-focus code is removed. Workspace round-trip in misuse_navigation.rs proves case description and threat link survive a save/load under a hiding pack.
View: git -C factory/worktrees/148-misuse-cases diff 8433b986dbb165386521608a96e57056e282fa45..HEAD
## Findings
- none
## Lesson
none
NEXT: human
