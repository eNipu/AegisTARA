VERDICT: PASS

# EGM Spec Audit (Tier 2): 210-system-folders

Synthesis of `egm-codebase-details.md` (PASS) and `egm-implementation-readiness.md` (PASS).

## Blocking defects

None. Every symbol, path, signature and allow glob was confirmed against master 694a165. Both prompts are self-contained and have falsifiable tests. Both `max_lines` caps (320 and 300) have wide headroom: about 110-150 changed lines each, without tests. There is no contradiction with `docs/decisions.md`: links reuse `Op::LinkElement`, and the kind is an element attribute with no format change.

## Non-blocking notes for builders

210a:
- Add `DamageId` and `ClaimId` to the `element.rs` import (line 14).
- `check_remove_control` is at 11343, not 11335.
- The arms for the new edits go in the label match at `commands.rs` 4361.
- The test "second `to_ops` is empty" assumes `to_ops` short-circuits on `unchanged`. Confirm this, or assert that no op is sent.
- The `system_use` test must use the real index-based accessors, keeping every expected set written by hand.
- A `LinkTarget` match in a model file outside the allow list means stop and report.

210b:
- `explorer_view.rs` needs a small local `row(key)` helper.
- Locale line numbers are off by 1-2.
- `tests/palette.rs` holds no count and needs no change.
- AC6 names Goals and Claims, but the test covers only Damage and Controls. Add Batch-shape asserts for `TableId::Goals` and `TableId::Claims`.
- An External folder is hidden only when `count == Some(0)`. If `GoalsAndClaims`, `Risks`, `SharedSteps` or `Trees` report `None`, stop and report rather than widening the rule.
- An existing `grid_edit.rs` assertion of a bare `AddDamage` or `AddControl` for `Owner::System` should be updated to the Batch shape (the file is on the allow list).
- Optionally assert the `workbench-system-kind-pick` note in the no-selection case (AC9).

## Outcome

There are no planner fixes to make. Slice 210a can build.
