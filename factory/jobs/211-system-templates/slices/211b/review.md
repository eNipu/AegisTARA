VERDICT: PASS
## For the owner
What changed: a new edit, "make a system from a template", builds the system, one on/off condition per integration question, and the template's component, interfaces, assets, threat and base attack tree, all in one batch.
Interfaces and tree steps are linked to the conditions they need, so switching an answer off greys out those branches with the reason "condition off". One undo takes the whole thing back.
Removing a condition now also clears the system's answer attribute that points at it, so undo restores it exactly. A helper lists a system's answers for the form in 211c.
Look at: crates/aegis-client/src/library.rs `Builder::add` (around line 270-310): it now passes a gate's conditions down to the steps below it. This decides which branches an answer switches off.
crates/aegis-client/src/library.rs `new_tree` (around line 392): the old "new tree" code moved here so library insert and template derive share it. Library insert passes no condition map, so it adds no links; `library_insert_ignores_needs` and the 13 existing library_insert tests check this.
crates/aegis-client/src/commands.rs `RemoveCondition` arm (around line 3805): the new attribute clearing, checked byte for byte by `remove_condition_clears_its_attribute_and_links`.
Risk: low. A template with many switches could go over the model's limit of 256 conditions per project or 16 per element. In that case the model refuses the whole batch with its own error, so nothing is left half-built. Every length check counts characters, the same way the model's 256-character name limit does. Error text cuts any pack key it names to 64 characters. There is no new dependency and no change to any file format. The tests check the round trip through snapshot, workspace files and op log, byte-exact undo, and the exact excluded sets before and after switching OBD off and back on.
View: git -C factory/worktrees/211-system-templates diff f360268208a8af77c0069e50c3d81e8aa2740c45..HEAD
## Findings
- none. Two departures from the prompt, both acceptable:
  1. The fallback part of `integration_rows_list_the_answers` applies `Op::SetElementAttribute` directly, because there is no `Edit::SetElementAttribute`.
  2. `insert_ops` never had a threat lookup to move, so none was added. Library insert behaviour is unchanged.
- Each test would fail without the feature. `answers_switch_branches` expects exact excluded sets, and those sets would be empty without the step links. The undo and removal tests compare saved bytes. `library_insert_ignores_needs` fails if a library insert adds condition links.
## Lesson
- [planner] Before naming an `Edit` variant in a test plan, grep that it exists. Here `Edit::SetElementAttribute` does not, and the builder had to fall back to a raw op.
NEXT: human
