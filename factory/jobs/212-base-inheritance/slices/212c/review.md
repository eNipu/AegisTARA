VERDICT: PASS
## For the owner
What changed: the client now reads the base links made by 212a/212b and tells, for every part made from a template, whether it still matches the template (Inherited) or was changed (Overridden).
For a single part it lists each changed field with the template value and the local value; for an attack tree it also lists nodes removed here and counts nodes added here.
A new edit, Reset to base, puts one field back to the template value; it is a normal edit, so undo works.
Look at: crates/aegis-client/src/base.rs `set_field_ops` / `gate_op` (about lines 640-760 of the file): the only code that writes to the project; the gate-to-step refusal and the "already equal, no op" path live here.
crates/aegis-client/src/base.rs `base_marks` (about line 600): the per-frame mark map for 212d; one pass over links plus one pass per linked tree, and "any override wins" when two links point at one part.
crates/aegis-client/tests/base_status.rs `reset_case`: each of the 10 fields is changed, checked Overridden, reset, checked Inherited with the hand-written base value, then undone.
Risk: low. Reset only issues existing model ops (rename, set kind/category/properties/gate/attack type), which keep their own validation. Two edge paths are not exercised by tests: resetting a step back to a gate when the base is a gate and the local node is a childless step (SetTreeNodeKind with a gate), and an asset whose base has no properties attribute (Reset then refuses with "this field has no base value here" instead of clearing the set). Neither occurs with the built-in demo template. All 6 new tests and the 5 base_links tests pass per the gate.
View: git -C factory/worktrees/212-base-inheritance diff cdae774539b5da83c00fe8714760ad794b95c307..HEAD
## Findings
- none. Every "Done when" item has a test that would fail without the change: the marks count (20) and kinds, the rename override with exact base/local, removed/own on the tree, per-field reset with value check and undo, the gate-with-children refusal with the exact error text, and Missing on a gone target. The client applies no untrusted input beyond existing link attributes, which are parsed and skipped on failure; no panics in library code; HashMap output is a lookup map, not ordered output.
## Lesson
none
NEXT: human
