VERDICT: CHANGES

# EGM Spec Audit: 211-system-templates

Synthesis of `egm-codebase-details.md` (PASS) and `egm-implementation-readiness.md` (CHANGES).
Symbols, paths, `allow` lists and the reuse plan match the code at `730ebb0`. No architectural
contradiction with `docs/decisions.md` (D14, D27, D39 are followed), so the owner does not need
to decide anything. The planner fixes the defects below once, then 211a builds.

## Blocking defects (planner fixes once)

1. **Unrealistic `max_lines` in `plan.json`.** The estimates, tests included, are about 430, 555
   and 345 lines against caps of 460, 520 and 340. Set 211a to 560, 211b to 680 and 211c to 440.
2. **211b `template_tree_ops` and the not-yet-existing threat.** The threat, system, component
   and interface are created in the same op batch, so the shared tree builder must not look the
   threat up in `project`. State in step 1 that the existence check stays in `insert_ops` only,
   and that all new IDs come from `new_v7()` inside `derive_ops`.
3. **211b condition description length.** Only the name is checked against 256 characters. The
   description repeats the system name, so a name of about 195 to 250 characters fails as a
   model error instead of `EditError::Library`. Check the description too, or drop the system
   name from it. Add a test for a 220-character name.
4. **211b `integration_rows` fallback is untested.** Add a test where the `template` attribute
   names no item of the pack. The rows should then come from the `ip-` conditions in attribute
   order, with full condition names.

## Non-blocking (take if cheap)

- `ecu-base` facets: use `debug-port` instead of `debug` (and drop `wireless` if no other item
  uses it), so the facet filter does not show two debug entries (codebase details, note 1).
- 211b: check that `origin_note` names the item id `ecu-base` before asserting it. Otherwise
  assert the item name.
- 211b: grep the `AddComponent`, `AddInterface`, `AddAsset` and `AddThreatScenario` fields for
  `name` before writing ops.
- `Edit::created` could return the new system for `DeriveSystem`. This is optional, because 211c
  selects the system itself.
- 211c: spot-check the `PaletteEntry` field names and the item tab's workbench handle (neither
  auditor opened them).

## Verified (no action)

- The line ranges, op fields, methodology keys, applicability API, `RemoveSystem` and
  `RemoveCondition` behaviour, attribute key rules and the L24 and L30 coverage all match the
  code.
- The expected exclusion sets, the 10-node tree, the 7-of-32 attribute budget and the
  collision-free `ip-` key scheme are consistent across the spec, the plan and the prompts.
