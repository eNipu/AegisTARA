VERDICT: PASS
## For the owner
What changed: The Base changed review now also lists parts that are new in a newer base version: new interfaces, components, assets and attack steps.
New parts that can be placed are "Added" rows, ticked by default, and applying the review creates them with their base links and the conditions they need.
Parts that cannot be placed (new threats, a step whose parent was removed here, a step needing an unanswered property) are "Blocked" rows and change nothing.
Look at: crates/aegis-client/src/base.rs `extras` (~line 190): it must walk the template in exactly the same order as `base_parts`/`push_nodes`, because the two lists are zipped by index. I checked: both use components then interfaces, assets, threats, then a pre-order walk of each tree with the same `@`, `@0`, `@0.1` paths.
crates/aegis-client/src/base.rs `added_rows` (~line 262): decides Added and Blocked. A part removed here keeps its link, so it counts as matched and is never offered again.
crates/aegis-client/src/base.rs `node_ops` (~line 1360) and library.rs `subtree_ops` (~line 583): these graft a new branch into a live tree. The tree size cap and the parent-exists check are there. The position is clamped to the local child count.
Risk: (1) Two new branches in the same tree in one version (common in practice) each compute their arena index and label set from the tree as it was before the apply. The arena indexes stay valid under the AddTreeNode rule ("after parent, at most node count"). Labels are not de-duplicated between the two branches, and only a single-branch pack is tested. (2) Once applied, the version is pinned, so Blocked rows (a new threat, the Wi-Fi step) are never shown again, even if the user answers the property later. The prompt asks for this, but the owner should know a blocked step is then lost. (3) If an asset's new component row is unticked, the whole apply fails with "tick its new component too". This is untested, and the GUI (212g) must prevent or explain it. (4) The path where an interface on a new component gets its own Blocked row is not tested, because the specified pack has no such interface.
View: git -C factory/worktrees/212-base-inheritance diff 90ec35de2c151d235a0fd22d230a6a35b00365a3..HEAD
## Findings
- none blocking. Every "Done when" item is met. `added_and_blocked_rows` compares every row, written by hand. `apply_adds_ticked_parts` checks the position, the component binding, `base_marks`, `node_reasons == [ConditionOff(obd)]`, which proves the inherited NeedStepCondition and not just exclusion through the gate, `Ok(None)` after the apply, and a byte-exact undo. `parent_removed_here_blocks` covers the gone-target case. All of these would fail if the feature were removed.
## Lesson
[planner] When a slice adds several tree branches in one batch, specify a test pack with two new branches in the same tree, so a stale arena index or label set from the live tree is caught.
NEXT: human
