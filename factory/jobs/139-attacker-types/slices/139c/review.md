VERDICT: PASS
## For the owner
What changed: The attacker profile can now leave out some attacker types, for example "insider".
Every attack step marked with a left-out type is excluded from the analysis, and its gates and threats follow. Steps with no attacker type are never excluded.
The choice is saved in aegis.json, snapshots and op logs as a sorted list of keys. Unknown, repeated or too many keys are refused.
Look at: crates/aegis-model/src/applicability.rs:861 (the exclusion check in `tree_exclusions`; it reads the step's own type or, for a linked step, the shared step's type);
crates/aegis-model/src/store/wire.rs:1286 (the list decoder: the cap is checked before a pending unknown-key fault, and a repeated key is refused);
crates/aegis-model/src/store/wire.rs:4006 (the writer refuses to write if a set bit has no key in the methodology, and omits the field when nothing is excluded, so existing files keep the same bytes).
Risk: low. A stale cache after an attacker type edit is the main risk. `may_change_applicability` now returns true for `SetStepAttackerType` whenever a type is excluded. `ProjectEvalCache` equality compares the stored applicability, so `the_cache_follows_attacker_type_and_filter_changes` would fail if that arm stayed false. The property generator (op 82) now also produces filters with excluded attacker types, and the ops/workspace property tests pass.
View: git -C factory/worktrees/139-attacker-types diff 6ecd3b9368924335873ad24bc2b169222d96255a..HEAD
## Findings
none
## Lesson
none
NEXT: human
