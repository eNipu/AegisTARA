VERDICT: PASS
## For the owner
What changed: a system element can now link the project-level damage scenarios, controls, goals and claims it uses.
These links are saved in the snapshot, the op log and the workspace files, and `system_use` counts them. A linked goal also passes its system on to its controls.
The client has two new edits, `LinkToSystem` and `UnlinkFromSystem`. Removing a linked element, or a system that has links, clears the links in the same undo step.
Look at:
- crates/aegis-model/src/element.rs:72-103: the new `TargetKind` / `LinkTarget` variants come after `Requirement`. The derived sort order sets the order links are stored in, so this placement keeps existing files byte-identical. The `systems` and `elements_store` tests pass.
- crates/aegis-client/src/commands.rs:1827-1847: `unlink_requirement_links_ops` now also unlinks damage scenarios and claims. Every removal edit goes through it (wrapped at commands.rs:4157). This is what lets a linked damage or claim be deleted from the UI. Without it, the model refuses the removal.
- crates/aegis-model/src/system.rs:371, 422-448: `add_system_links` runs before the goal-to-control step, so a linked goal's system reaches its controls.
Risk: low. Links are checked at load the same way as at edit time (snapshot load replays `Op::LinkElement`). They are capped at `MAX_ELEMENT_LINKS` and a duplicate is refused. No risk number reads `system_use`. The tests would fail if the feature were removed:
- the model refuses to remove an element that still has links, and refuses to remove a linked damage or claim, so the client removal tests fail without the new unlink code;
- `control(K1) == {A}` fails if the new loop is missing or placed after the goal loop;
- byte equality after one undo shows the removal and its unlinks are one undo step.
The `tests/elements.rs` change (two asserts) is owner-approved.
View: git -C factory/worktrees/210-system-folders diff 694a1658ca1ad8b7f4871163b23f7af3c6e03e16..HEAD
## Findings
- none
## Lesson
[planner] When a slice changes a kind-table row (`targets`, `max_links`), list `crates/aegis-model/tests/elements.rs` (the `*_row` tests) in the allowed files. Otherwise the slice needs an owner round-trip just to update asserts that contradict the change.
NEXT: human
