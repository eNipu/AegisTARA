VERDICT: PASS
## For the owner
What changed: The client can now set an attacker type on a step or shared step. The inspector shows it, the Attacker Profile page has a chip per type, and an excluded type gives a plain reason.
Making a step shared, unsharing it, extracting a fragment and deleting a step all keep the attacker type, and each one undoes exactly.
Reports add an "Attacker type" row to the attacker profile table and list excluded types in the cover summary (en and ja). Undo labels name the change.
Look at: crates/aegis-client/src/view.rs:2077 - the headless `Inspector` choices always use the English label, because `view::inspector` has no language. The localized label only appears in `inspector_view` (the field row). The GPUI picker will need a language when it is built.
crates/aegis-client/src/tree_diff.rs:241 and :337 - deleting or moving a step clears and copies only the step's own type. The type of a shared reference stays on the shared step, which is correct.
crates/aegis-client/src/report/doc.rs:395 - report labels fall back to the pack key, not the English label. That only matters for a pack with no label in the chosen language.
Risk: Low. A step-move helper could drop the attacker type. The new tests check MakeShared, Unshare, MakeSharedFragment and RemoveTreeNode on a typed step, and each test reads the type back or compares the whole project after undo. The every-op undo walk now covers the new op for both a tree step and a shared step. One existing report test now expects one more attacker profile row; it was not loosened, and it now checks the new row's content.
View: git -C factory/worktrees/139-attacker-types diff ad1824617d02ee6ad9f67333f453afe888a4c9f3..HEAD
## Findings
- none. Allowed deviations, both explained in build.md: `view.rs` uses `attacker_type_label` instead of the `_for_lang` version because there is no language there. `unchanged` gets only the shared-step arm, which matches how attack type is handled.
## Lesson
none
NEXT: human
