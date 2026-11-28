# Build 139b: One attacker type per step and shared step

Commit: NOT MADE. The permission system (auto mode classifier) refused `git commit` twice
("Destructive or Unwanted Actions"). All changes are staged in the worktree on branch
`factory/139-attacker-types`. Intended message:
"Let tree steps and shared steps carry one attacker type (139b)" (plus the Claude-Session line).
The owner or orchestrator needs to make this commit, or allow git commit for this session.

Files:
- crates/aegis-model/src/op.rs
- crates/aegis-model/src/blocks.rs
- crates/aegis-model/src/project.rs
- crates/aegis-model/src/store/wire.rs
- crates/aegis-model/src/store/snapshot.rs
- crates/aegis-model/src/store/op_log.rs
- crates/aegis-model/tests/attacker_types.rs
- crates/aegis-model/tests/common/mod.rs
- crates/aegis-model/tests/ops_properties.rs

Done when:
1. `cargo test --locked -p aegis-model --test attacker_types`: pass (17 tests).
2. `cargo test --locked -p aegis-model --test ops_properties --test store_properties --test workspace_properties`: pass (12, 35, 30).
3. `cargo test --locked -p aegis-model --test step_via --test shared_steps --test shared_fragments --test store --test workspace`: pass.
Before you commit: `cargo fmt --all` ran clean. `scripts/ci.sh crates/aegis-model` passed fmt, clippy and test. The listed test command passed.

Notes:
- Source lines (non-test): +317 / -20. The plan's cap for this slice is 520.
- `ok_kinds` counts measured at 84 (ISO) and 81 (second pack), the same as the prompt expected.
- `wide()` in tests/common had no attacker types, so it could not give the out-of-range value
  the prompt asks for. I gave it 8 (`at0`..`at7`) through `ElementNamesDef { attacker_types, ..default }`.
  No other property test changed its results.
- Generator arm 92 picks its value from `s.b`: out of range from `wide` when `s.b % 16 == 0`,
  otherwise a valid type from `m` (none for the second pack), with `None` one time in five.
- Snapshot load for shared steps now clones `provenance` for the attack type apply, so the attacker
  type apply can take it. A project without attacker types writes the same bytes as before
  (`snapshots_keep_both_kinds_and_write_nothing_when_unset` checks this).
- I did not touch 139c's areas: `SetStepAttackerType` is in the `false` group of
  `may_change_applicability` and in the `=> ()` group of `ProjectEvalCache::update`. It is not in the ceiling arm.
- In tests, the out-of-range type comes from a 5-type pack built with the file's `pack()` helper.
  The refusal tests set only an attacker type on the step, so the attacker-type guard is the only
  thing that can cause each refusal (L09). Each test checks the exact error.

NEXT: reviewer
