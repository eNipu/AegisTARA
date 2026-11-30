# Build 212c

Commit: 289bd23 Read base links as inherited or overridden marks and add Reset to base (212c)
Files:
- crates/aegis-client/src/base.rs (+457/-3)
- crates/aegis-client/src/commands.rs (+10)
- crates/aegis-client/tests/base_status.rs (new)

Done when:
1. `cargo test --locked -p aegis-client --test base_status`: 6 passed.
2. `cargo test --locked -p aegis-client --test base_links`: 5 passed.
Also: `cargo fmt --all` clean; `scripts/ci.sh crates/aegis-client`: fmt, clippy and test all passed.

Notes:
- `base_links` reads each link with a private `parse_link`, which keeps only the base values of the part's own fields. `reset_ops` looks up its one link element directly, without scanning every link.
- `target_live` is `local_value(.., Name).is_some()`, because every part kind has a Name. `local_value` gives `Some(None)` for a field the part kind lacks. `set_field_ops` checks that the target is live (Missing), then that the field belongs to the part (Library), then whether the value already matches (empty list).
- In `base_info` and `base_marks`, a tree's `removed` and `own` count only live node links. A node whose link target is gone counts as removed and is not counted as linked, so a new node with the same ID cannot occur. The tree's system is the system of its first node link. If `template_of` finds nothing, `template` and `version` are empty strings. Under the current invariants this cannot happen, since links need a live system.
- In `base_marks`, if two links point at the same target, any override wins.
- Test `reset_each_field`: each case changes the field, checks Overridden, resets, checks Inherited and the base value, undoes the reset (Overridden), then also undoes the change. That way the next case on the same part (threat name, then category) starts from Inherited. The asset-properties case uses "ECU control functions" (base "integrity,availability") because no threat targets it. The threat on "ECU firmware" would refuse dropping a property it targets. The attack-type case uses the JTAG step: its base has no attack type, so Reset sets it to none.
- `Edit::SetStepAttackType` in commands goes through `step_op_target`. `set_field_ops` uses `StepTarget::Step(tree, node)` as the prompt says.

## Rework 1
Gate: diff was 470 counted lines, cap 460. The behaviour is unchanged. Changes:
- `parse_link`: the system check is now one line.
- `local_value`: model lookups now use `?` instead of `and_then` chains, and the component Name match is now `then`.
- `base_info`: the removed-name push is one line.
- `base_marks`: the target mark is set with one `insert`. Any override still wins.
The counted diff is now 455 lines (base.rs +442/-3, commands.rs +10).
- `cargo fmt --all`: clean. `scripts/ci.sh crates/aegis-client`: all passed.
- `cargo test --locked -p aegis-client --test base_status --test base_links`: 6 and 5 passed.

NEXT: reviewer
