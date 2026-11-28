VERDICT: PASS
## For the owner
What changed: every attack tree step and every shared step can now hold one attacker type (insider, organised crime and so on, from the pack), set and cleared by a new undoable edit.
The value is saved in snapshots, op logs and workspace files. A project without attacker types writes the same bytes as before.
A step with an attacker type counts as "has settings", so removing it, linking it, or turning it into a gate is refused until the type is cleared. No feasibility number changes yet.
Look at: crates/aegis-model/src/project.rs:15494-15565 (the invariant check: length, gate, shared-link and fragment rules now include the attacker type); crates/aegis-model/src/store/snapshot.rs:1510-1522 (shared step load now applies attack type and attacker type with one provenance cloned); crates/aegis-model/tests/common/mod.rs:364-375 (the `wide` test pack gained 8 attacker types so the generator can produce out-of-range values).
Risk: low. A stored attacker type could be lost if some "step has settings" check were missed. Checked: every place that guards `attack_type` also guards `attacker_type` (has_node_metadata, check_use_fragment, check_use_shared_step, linked_steps for RemoveAttackTree, SharedStep::is_rated, check_step_links, same_tree, same_shared_step). The tests try each guarded op with only an attacker type set, check the exact error, and check the op works again once the type is cleared. Unknown keys in files are rejected with VocabKind::AttackerType, and the key length is capped by check_key_len.
View: git -C factory/worktrees/139-attacker-types diff 349899c5f581ab3d419f0fa1dabbe972c0c76aba..HEAD
## Findings
- none. build.md says the commit was not made, but HEAD 6ecd3b9 is the 139b commit (owner as author, no agent trailer). This does not affect the code.
## Lesson
none
NEXT: human
