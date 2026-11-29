VERDICT: CHANGES

# EGM implementation readiness: 211-system-templates

Fresh-context check of `spec.md`, `plan.json` and `prompts/211{a,b,c}.md` only (no code opened).
The three prompts are self-contained, name every file, every expected value is hand-written,
and each acceptance criterion maps to a named test. Every slice's `allow` list covers its
`Do` steps and its `Done when` commands. Four defects should be fixed before 211a builds. All
four are cheap fixes to `plan.json` or a prompt line.

## Blocking

1. **`max_lines` caps do not fit comfortably (all three slices).** Estimates below, with tests
   counted (only `*.md` is exempt):
   - 211a (cap 460): 7 new types plus `switches` and doc test (about 70 lines), caps and module doc
     (about 25), `check_tree`/`check_items`/`check_templates` with about 15 rules (about 110),
     `item_by_id` and client changes (about 20), `library_templates.rs` with a valid template plus
     about 15 one-rule tests (about 180), edits to the existing tests (about 25). Total about 430.
     Raise the cap to **560**.
   - 211b (cap 520): `Builder` needs-stack and `template_tree_ops` (about 70), `templates.rs` with
     `derive_ops`, `integration_rows`, `template_of`, the key helper and docs (about 200),
     `commands.rs` (about 25), and nine integration tests with hand-written sets and three
     round trips (about 260). Total about 555, which is over the cap. Raise it to **680**.
   - 211c (cap 340): palette (about 25), workbench field, `derive_system`, `integration_strip`
     and the refresh hooks (about 80), GPUI strip render with chips plus `toggle_integration`
     (about 100), three locale files (15), tests (about 125). Total about 345. Raise it to
     **440**.
2. **211b step 1: the threat does not exist in `project` yet.** `derive_ops` creates the
   threat (`AddThreatScenario`) in the same op batch and then calls `template_tree_ops(project,
   .., threat, ..)`, which must build "exactly what `insert_ops` builds for `NewTree { threat:
   Some(threat) }`". If `insert_ops` checks the threat (or its asset) against `project` before
   it builds anything, a correct builder gets `EditError::Missing` and stops. The same applies
   to any lookup of the new system, component or interface. The prompt must say that
   `template_tree_ops` does no existence check on `threat`. That check belongs to `insert_ops`
   only, so the shared code takes the threat as already checked. The prompt should also note
   that the system, component, interface, asset and threat IDs come from `new_v7()` inside
   `derive_ops`, without lookups.
3. **211b step 2.3: the condition description length is unchecked.** The step checks only the
   condition *name* against 256 characters. The description repeats the system name plus about
   60 characters, so a system name of about 195 to 250 characters makes the model refuse the
   op with a model error rather than `EditError::Library`. That is an edge case with the wrong
   variant. Either check the description with the same cap and the same `Library` message, or
   drop `<name>` from the description, for example "Integration property from template <item
   name> (<pack id> <pack_version>)." Then add one test for a 220-character name.
4. **211b: the `integration_rows` fallback branch is untested.** The branch where
   `<pack id>/<item id>` does not name a system item of the pack, and one row is made per live
   `ip-` condition in attribute order, has no test. Add one test to
   `integration_rows_list_the_answers`: derive, then set `template` to
   `"other/missing"` with `SetElementAttribute`, and assert five rows labelled with the full
   condition names ("Gateway: ...") in attribute order.

## Non-blocking (spot-checks for the builder)

- 211b `derive_makes_the_template_parts` asserts that the tree description "names `ecu-base`".
  That holds only if `origin_note` includes the item id. The existing test checks only the
  version. If the note names the item *name* instead, assert that.
- 211b: nothing here shows whether `AddComponent`, `AddInterface`, `AddAsset` and
  `AddThreatScenario` carry a `name` field (the codebase report lists abbreviated fields). If a
  separate rename op is needed, it must also use `Provenance::catalog`. Builder: grep the
  structs before writing the ops.
- 211c: `PaletteEntry` field names (`title`, `detail`, `visual_id`, `catalog`, `keys`) and the
  item-tab weak workbench handle were not verified by either auditor. Builder: read
  `palette.rs` 14-130 and `item_tab.rs` 1-128 first, as the prompt says.
- 211c test (a) types "New system from template" and presses enter. That relies on the template
  entry ranking first, which is true while the pack has one template. Fine for now.
- 211c's `changed_skipping` step ("look up the key of each item tab in `self.tabs`") is loose,
  but it can be built with the given line ranges.
- Codebase-details note 1: use the facet `debug-port` instead of `debug` in `ecu-base`. Free fix
  in 211a.

## Checked and fine

- Demo tree node count is 10. Default exclusions: Bluetooth and JTAG steps and interfaces. OBD
  off adds the gate (through all paths excluded), its two steps (`ConditionOff`) and the
  "Diagnostic port" interface. Spec AC5 and the 211b test agree.
- Attribute budget: 2 template attributes plus 5 `ip-` attributes, well under 32. The key format
  cannot collide.
- Undo, remove and round-trip tests cover AC6 and AC7 (lesson L30). Old-pack hash stability is
  tested (AC1).
- Commit-signature rule restated in every prompt. No new dependencies. No format change.
