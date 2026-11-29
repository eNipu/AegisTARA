# 210a build

Commit: 4a1b40f06d3bd0103ccf2e572ab5fe1025eb5c3d Let a system link the damage scenarios, controls, goals and claims it uses (210a)

Files:
- crates/aegis-model/src/element.rs
- crates/aegis-model/src/project.rs
- crates/aegis-model/src/store/wire.rs
- crates/aegis-model/src/store/op_log.rs
- crates/aegis-model/src/system.rs
- crates/aegis-model/tests/system_links.rs (new)
- crates/aegis-model/tests/elements.rs (not in the prompt's list, see Notes)
- crates/aegis-client/src/commands.rs
- crates/aegis-client/tests/system_folders.rs (new)

Done when:
1. Links allowed and refused: `cargo test --locked -p aegis-model --test system_links` passed, 5 tests.
2. Round trip, bytes kept: `system_links` passed; `--test systems` passed, 23 tests; `--test elements_store` passed, 13 tests. No fixture bytes changed.
3. A linked damage or claim cannot be removed: `system_links` (`a_linked_damage_or_claim_cannot_be_removed`) passed.
4. `system_use` counts explicit links and passes a linked goal's system to its controls: `system_links` (`system_use_counts_explicit_links`) passed.
5. Client edits: `cargo test --locked -p aegis-client --test system_folders` passed, 3 tests.
6. GUI crates: `cargo build --locked -p aegis-shell -p aegis-workbench` built.
7. Size: `git diff --numstat master -- crates ':!crates/*/tests/*'` gives 143 added and 23 removed lines, under 320.
Also: `cargo fmt --all` and `scripts/ci.sh crates/aegis-model crates/aegis-client` passed ("all steps passed in 2 crate(s)").

Notes:
- `crates/aegis-model/tests/elements.rs::system_row` checked the old system row (`targets.is_empty()`, `max_links == 0`), which this slice changes on purpose. I changed only those two asserts, to the new targets list and `MAX_ELEMENT_LINKS`. That file is outside the prompt's file list, but `scripts/ci.sh` fails without the change.
- Clippy `too_many_lines` refused `system_use` once the new loop was in it (119 lines, limit 100). I moved the loop into a private helper `Project::add_system_links(&self, &mut SystemUse)`. `system_use` calls it after the threat loop and before the goal-to-control loop, as step 4 asks.
- Snapshot load sends element links through `Op::LinkElement` (`store/snapshot.rs` around line 2015), so loading goes through `check_link_element`. There is no second check to update.
- No other exhaustive `match` on `Edit` needed a new arm: the client built with only the `to_ops` and `unchanged` arms. Client matches on `LinkTarget` already end in `_` arms because the enum is `#[non_exhaustive]`.
- `system_use_counts_explicit_links` gets the expected sets from `SystemUse::set_of` on literal system IDs. That is a lookup from ID to rank, not a result of `system_use`.

## Rework 1

Gate item: `crates/aegis-model/tests/elements.rs` is out of scope.

Not fixed. I disagree that it can be fixed inside the slice's file list:

- Step 1 of the prompt requires `SYSTEM.targets = &[Damage, Control, Goal, Claim]` and `SYSTEM.max_links = MAX_ELEMENT_LINKS`.
- The existing test `crates/aegis-model/tests/elements.rs::system_row` asserts `d.targets.is_empty()` and `d.max_links == 0`. Those asserts contradict step 1 directly.
- Reverting the elements.rs change makes `system_row` fail, so `scripts/ci.sh crates/aegis-model crates/aegis-client` (a "Before you commit" command) fails. Keeping it breaks the file list. The prompt says "Do not widen the scope", so I cannot pick either one myself.
- Commit `4a1b40f` is unchanged. The only edit to `tests/elements.rs` is those two asserts (+11 -2), and they now check the new system row.

What the planner needs to do: add `crates/aegis-model/tests/elements.rs` to the slice's allowed files (only the two asserts in `system_row` change), then send the slice back to the gate. No code change is needed.

NEXT: planner

## Rework 2

Owner approved `crates/aegis-model/tests/elements.rs` for this slice (rework.md, 2026-11-29). The updated prompt allows only the two `system_row` asserts to change.

Checked commit `4a1b40f` against the updated prompt. It already meets it, so I made no new commit:
- `git diff --stat master...HEAD` lists only files on the allowed list.
- The `tests/elements.rs` diff is a single hunk in `system_row` (+11 -2). It changes only the `targets` assert and the `max_links` assert, plus one comment line. `TargetKind` was already imported, so no other line changed.
- The worktree is clean. The test and CI results from the first round still stand, since the code has not changed.

Commit: 4a1b40f Let a system link the damage scenarios, controls, goals and claims it uses (210a)

NEXT: reviewer
