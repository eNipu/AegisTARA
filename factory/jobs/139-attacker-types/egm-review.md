## Codebase details

Checked against master at 81f4785. Every named symbol, file and allow glob exists and the line
anchors are within a few lines of the target. The copy and clear helpers that carry `attack_type`
are all covered: `transfer_step_fields_ops` (make shared and unshare), `tree_diff::clear_step_ops`
(its callers are commands.rs 1408, 1488 and 3145, library.rs 422, and tree_diff 411/540), `transfer_step_ops`,
`fragments.rs` `NodeMeta`, snapshot and op-log encode and decode, `same_tree` and
`same_shared_step`. `store/workspace.rs` writes no step fields of its own; it reuses the snapshot
views. `Op` and `Reason` are `#[non_exhaustive]` and the client matches end in `_ =>`, so adding a
variant breaks no other crate. No fixture pins the ISO pack digest: `methodology_pins.rs`,
`engine_compatibility.rs` and `aegis-server/src/methodologies.rs` compute it at run time. The only
other `PackTranslationDef` literal (`tests/control_kinds.rs:298`) ends in `..Default::default()`.
`ok_kinds` is 83/80 today, so 84/81 is right.

- minor (139b): the generator's bare-step filters in `crates/aegis-model/tests/common/mod.rs`
  at lines ~932-940 and ~966-974 (they pick targets for link and fragment ops) check
  `step_attack_type(*t, *n).is_none()` but are not in the prompt. Only op 91 at ~2446 is named.
  Fix: in Do step 9, also add `&& p.step_attacker_type(*t, *n).is_none()` next to
  `step_attack_type` in those two filters, so generated `UseSharedStep`/`UseFragment` ops do not
  fail more often on typed steps.
- minor (139b): `check_step_links` also checks the length of every links vector
  (`project.rs` ~15362-15366: `links.attack_type.len() != entry.tree.len()`). Do step 3 lists
  only the gate, fragment, shared-link and vocab checks. Fix: add "and
  `|| links.attacker_type.len() != entry.tree.len()` to the length check" to Do step 3.
- minor (139b): in `ProjectEvalCache::update`, `SetStepAttackType` is not in the `=> ()` group.
  It shares a ceiling-recompute arm with `SetStepVia` at `project.rs` ~16341. So "copy line for
  line" would be wrong here. Fix: in Do step 5, add "do not add it to the
  `SetStepVia | SetStepAttackType` arm at ~16341; an attacker type changes no ceiling". Also widen
  the Read-first range for `update` to 16179-16350.
- minor (139a): both pack wire `attack_types` fields carry `#[serde(default)]` (`pack.rs` ~156
  and ~244). Do step 6 does not say this for the new fields. Fix: say "each with
  `#[serde(default)]` like `attack_types`". Without it, packs that lack the list stop decoding
  (AC1 "decodes as before").
- minor (spec, Out of scope): the scope list leaves out several readers of the step attack
  type. They will not show the attacker type, and none of them loses it: the step summary views
  in `aegis-client/src/view.rs` (~1334, ~1350, ~1371, ~1456), the report step rows
  (`report/doc.rs` ~1386, `report/xlsx.rs` ~908), the `attack-type` table column
  (`table.rs` ~511), library insert (`aegis-client/src/library.rs` ~223), and the Slint
  `aegis-shell/src/controller.rs` attack type picker. Fix: add "report step tables, table
  columns, step summary views and the Slint shell" to the second Out-of-scope bullet.

## Implementation readiness

Read only `spec.md`, `plan.json` and `prompts/`. The four prompts are self-contained (goal,
exact read-first ranges, numbered steps, allow list, falsifiable `cargo test` checks). The
main risk is size: three of the four slices are likely to go over their `max_lines` cap once
the tests they ask for are written.

- blocking (139b, plan.json): `max_lines: 440` is too tight. The source side is about 260 lines:
  op.rs ~15, blocks.rs ~10, project.rs ~120 (StepLinks vector, accessors, check and commit arms,
  invariants), wire.rs ~40, snapshot.rs ~30, op_log.rs ~30, plus tests/common and ops_properties
  ~30. Do step 10 then asks for set/clear/undo on two targets, three refusals, six step-setting
  refusals each followed by a success, three round trips and two rejections. That is about 200
  more lines, so ~490 in all. Fix: raise 139b `max_lines` to 520 in plan.json.
- blocking (139c, plan.json): `max_lines: 260` is too tight. Source is about 125 lines (seven
  `AttackFilter` methods with docs ~45, Reason 3, tree_exclusions ~8, check_attack_filter ~6,
  may_change_applicability 1, the new list deserializer ~45, serializer ~15). Do step 7's tests
  need a multi-step tree with a shared step and two gates, a second-way expected set, a 32-type
  `MethodologyDef`, an aegis.json round trip, three decode rejections and a cache comparison,
  which comes to ~150-170 lines, so ~290 in all. Fix: raise 139c `max_lines` to 340.
- blocking (139d, plan.json): `max_lines: 400` is too tight. Source and locales are about 210
  lines: commands ~40, tree_diff/fragments ~16, undo_label ~8, exclusion ~4, view ~25,
  inspector ~15, attacker_profile ~50, report/doc ~30, and 4 ids x 3 locales = 12 plus spacing.
  Do step 9 adds the undo_every_op walk (~20), eight test cases (a)-(h) in a new file (~230), and
  fixes to existing report tests, so ~470 in all. Fix: raise 139d `max_lines` to 500.
- minor (139b): Do step 9 says "add a shared-step `SetStepAttackerType` next to the fixture at
  lines 540-560 if that list is meant to cover every step op". The builder has to guess. Fix:
  make it definite: "add a shared-step `Op::SetStepAttackerType` with a valid type next to the
  shared-step `SetStepAttackType` entry at lines 540-560".
- minor (139a): no test covers a `translations.ja.attacker_types` entry whose key is not in the
  pack's `attacker_types`. Fix: in Do step 10 add "reject a translation that labels an
  undeclared attacker type key, with the same error the attack type translation check returns".
- minor (139c): AC7 says the cache "skips the applicability recheck for `SetStepAttackerType`
  while no attacker type is excluded", but no step in the prompt tests it, so a wrong
  `may_change_applicability` arm (for example always `true`) would pass. Fix: in Do step 7 add
  "with no attacker type excluded, `SetStepAttackerType` leaves `applicability()` unchanged and
  the updated `ProjectEvalCache` equals `ProjectEvalCache::new`; with `insider` excluded,
  setting `insider` on an included step excludes it in the updated cache".
- minor (139c): AC6 says op logs store `excluded_attacker_types`, but Do step 7 tests only
  aegis.json. Fix: add "an op log `append`/`replay` of the `SetAttackFilter` op keeps the
  excluded attacker types, and a log line with an unknown key is rejected".
- minor (139d): Do step 9 says "fix any existing test whose expected attacker profile table rows
  change", but `scripts/ci.sh` covers the whole workspace and only `crates/aegis-client/tests/*`
  is allowed. If a test outside aegis-client (for example in aegis-server or aegis-workbench)
  pins the ISO pack's report or attacker profile output, the builder has no way to fix it. Fix:
  add "if a test outside `crates/aegis-client/tests/*` fails because of the new row, stop with
  `NEXT: planner` and name the file".
- minor (139d): test (g) checks the report row and cover summary only in `en`, and the report
  labels are said to be "localized". Fix: in (g) add "in `Language::Ja` the excluded cell reads
  `内部関係者` and the cover summary contains `除外した攻撃者タイプ: 内部関係者`".
