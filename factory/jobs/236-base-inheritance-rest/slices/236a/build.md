# Build 236-base-inheritance-rest / 236a

236a pending NEXT: planner


```
crates/aegis-client/src/base.rs                | 365 ++++++++++++++++++-------
 crates/aegis-client/src/library.rs             |  72 +++--
 crates/aegis-client/src/templates.rs           |  83 +++---
 crates/aegis-client/tests/base_review_added.rs | 306 +++++++++++++++------
 4 files changed, 591 insertions(+), 235 deletions(-)
```

## Rework 1

Commit: 2a10017 Give the new demo asset the availability its DoS threat violates (236a)
Files: crates/aegis-client/tests/base_review_added.rs

Gate failure: `added_round_trip`, `apply_adds_ticked_parts` and
`parent_removed_here_blocks` all panicked at apply with
`Model(PropertyNotOnAsset { property: Property(2) })`.

Root cause: the round-1 test fixture, not the production code. The model's
`check_category_fits` (aegis-model project.rs) refuses a threat whose category
violates a property the asset does not carry. `denial-of-service` violates
`availability` (Property(2)), but the fixture's new asset "Diagnostic keys"
listed only `confidentiality`, so `Op::AddThreatScenario` was refused in every
test that adds the threat. The three passing tests never add it (skipped
prerequisite or stale-answer block).

Fix: the fixture asset now carries `confidentiality` and `availability`, and
`apply_adds_ticked_parts` asserts the stored property keys
(`confidentiality,availability`) so the binding is checked, not just applied.
No production code changed; blocked/removed/conflict behavior untouched.

Done when:
- Two branches, new interface, threat tree and switch resolve to expected live
  objects and undo restores the prior project —
  `cargo test --locked -p aegis-client --test base_review_added --test base_review`:
  ok, 6 + 6 passed, 0 failed.

Before you commit (all pass, run from the worktree root with
CARGO_TARGET_DIR pointed at the main checkout's target):
- `cargo fmt --all`: ok
- `scripts/ci.sh crates/aegis-client`: ok (fmt, clippy, test)
- `cargo test --locked -p aegis-client --test base_review_added --test base_review`: ok

NEXT: reviewer

## Rework (1.2)

The cause of the failure is clear: `check_category_fits` (project.rs:10621) requires that the asset holds all the properties that the threat category violates. `denial-of-service` violates `availability` (Property(2)), but the fixture asset "Diagnostic keys" only has `confidentiality` — so all three tests that add threats fail at `AddThreatScenario`. The fixture is invalid, and the fix is to give the asset the availability property.
I've fixed the fixture. Next, I'll add assertions to verify that the new asset retains both properties (so that the fix is covered by the assertions). After that, I'll run the full gate chain.
All green. Committing and updating build.md.
236a 2a10017 NEXT: reviewer

