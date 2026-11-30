# EGM review: 212-base-inheritance

Combines `egm-codebase-details.md` (2 blocking, 12 non-blocking) and `egm-implementation-readiness.md` (3 blocking, 10 non-blocking).

Result: **5 blocking, 22 non-blocking.** Verdict: **not ready.** The planner must fix the 5 blocking defects below and then re-run the review.

## Blocking (planner must fix)

1. **212b step 6, nested inspector update (codebase B1).** `reset_to_base` through `apply_edit` re-enters the inspector entity and panics in GPUI. Instead, call `apply_edit_skipping(&edit, Some(me), cx)` the way `InspectorPanel::switch_off` does (`inspector.rs:123-147`), then recompute `base` with `base_info`.
2. **212d `added_and_blocked_rows` order contradiction (codebase B2).** Rewrite the expected list in base part order: Added interface "Second CAN bus", Added component "Gateway MCU", Added asset "Diagnostic keys", Blocked threat "Deny service of the ECU", Added node "Sniff diagnostic traffic", Blocked node "Exploit the Wi-Fi stack".
3. **212a over its cap (readiness R-B1).** The estimate is ~620 lines against 500. Split the pack node `key` work into its own slice, or raise the cap to about 700.
4. **212b over its cap (readiness R-B2).** The estimate is ~780 lines against 600. Split it into a client slice (links, marks, base_info, Reset to base, `base_status.rs`) and a GPUI slice (explorer mark, inspector, locales, view test).
5. **212d over its cap (readiness R-B3).** The estimate is ~470 lines against 420. Raise the cap to about 550, or split the Added rows for components, interfaces and assets from the Added rows for nodes.

## Non-blocking (fix while editing the prompts)

From `egm-codebase-details.md`:
- N1: wrong count of `ItemNode` literals in 212a step 2. The real count is 3 in `tests/library.rs` and 1 in `tests/library_templates.rs`.
- N2: reuse `rehash_the_demo_pack` (`tests/library.rs:490-500`, run with `--ignored`).
- N3: in 212c `rows_for_each_case`, state the order: asset, OBD, diag-auth, Removed JTAG.
- N4: in 212d, `Builder::add` needs a starting `inherited` set (and path), and the callers must pass an empty set.
- N5: in 212b, add `Workbench::explorer()` or an `explorer_base_mark` helper for the test.
- N6: in 212b step 7, "13 messages" should say 14.
- N7: in 212b, resetting a gate that has children to a step is undefined.
- N8: in 212a step 6, move `TreeId::new_v7()` into a variable.
- N9: the spec shows the gate display as `OR`; the stored value is `or`.
- N10: in 212a, assert the path `systems/main/base-links.json`.
- N11: in 212d Read first, use `system_templates.rs` lines 67-93 and 246-294.
- N12: state that a derive which exceeds the `BaseLink` cap of `MAX_ELEMENTS_PER_KIND` fails, and that this is intended.

From `egm-implementation-readiness.md`:
- R-N1: 212c is at its cap (~450 against 440). Raise it to about 520.
- R-N2: an empty base value (for example an asset with no properties) must be absent, not `""`, because attribute text cannot be blank.
- R-N3: add the `op.rs` element ops and the element attribute accessor to 212a Read first.
- R-N4: in 212b, name the workbench selection call the view test uses.
- R-N5: in 212e, the row texts in step 2 disagree with the English messages in step 3. Say which wins, and the variables of each message.
- R-N6: in 212d, define the row for an added component whose interface is Blocked.
- R-N7: a part kept from a Removed row counts as "added here" on its tree. State that this is intended, or reword the message.
- R-N8: rename the 212c test `removed_then_undo_roundtrip`, or add the undo check.
- R-N9: spec criterion 3 ("base values written by hand" for all 19 links) is wider than the 212a test. Align them.
- R-N10: the inspector "From template" wording differs between the spec and 212b.
