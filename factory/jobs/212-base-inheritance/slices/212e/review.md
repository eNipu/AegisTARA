VERDICT: PASS
## For the owner
What changed: a system made from a template can now be compared with a newer version of that template (the "Base changed review").
Values the user never touched are updated, values changed on both sides are listed so the user can keep theirs or take the base, and parts removed from the base stay as the user's own.
One new edit, ApplyBaseReview, applies the review as one undo step and records the new template version on the system.
Look at: crates/aegis-client/src/base.rs:960-990 (review_ops: the Update or take-base guard on the match arm decides which values get overwritten); base.rs:990-1015 (every matched link's stored base values are refreshed, including fields with no row, which is why a value the user changed to match the new base shows as Inherited again); base.rs:900-906 (parts are matched by kind, key and parent; if a pack has the same key twice, the first one wins).
Risk: low. A wrong match or a wrong guard could silently overwrite a user's edit. This is checked by hand-written expected rows (rows_for_each_case), by Keep mine and Take base runs with marks checked after each, by one undo giving back the exact saved bytes, and by a save/load round trip. Empty values are filtered out when the base parts are built (base.rs:170), so the code never writes "".
View: git -C factory/worktrees/212-base-inheritance diff 3841abe7ffbc29307f51df754d2f502fd151b029..HEAD
## Findings
- none. Done when 1 is met: 6 tests with every row written out by hand, and the property strings come from the methodology rather than from base.rs. The apply tests would fail without the change: the OBD and can-inject marks only read Inherited if the link base values were refreshed, the version pin is asserted, and undo is compared byte for byte. Done when 2 is met: the gate ran base_status and base_links and both pass. Removed rows hold None for field, old_base, new_base and local, which the prompt allows. The HashMaps are only used for lookups (row order comes from a stable sort by part index), so the output is deterministic. No reachable panic and no new dependency. Nothing outside the prompt's scope.
## Lesson
none
NEXT: human
