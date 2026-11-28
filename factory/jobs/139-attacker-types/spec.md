## Title

139 Attacker types (`APL-07`)

## Design Reference

- `docs/requirements.md` line 207 (`APL-07`), lines 205-206 (`APL-05`, `APL-06`)
- `docs/design/workbench-breakdown.md` line 56 (`G50`, jobs 133 to 139)
- `docs/design/reference-ui-review.md` section 3.4 *Attack filter* (lines 281-305) and 3.15 *Attack leaves* (lines 460-470: `SharedStep { .., attack_type, attacker_type }`)
- `docs/decisions.md` `D27` (attacker profile "later attacker types"; an unrated value never excludes), `D29` (shared steps)
- Job 137 (`factory/jobs/137-attacker-profile/spec.md`): `AttackFilter`, `Op::SetAttackFilter`, `Reason::OutsideProfile`, `AttackerProfileView`, report Method section
- Pattern to copy: the pack attack types of CFG-02 (`AttackType`, `Op::SetStepAttackType`) in `crates/aegis-model/src/methodology/mod.rs`, `methodology/pack.rs`, `project.rs`, `blocks.rs`, `store/*`
- `docs/engineering-standards.md` sections 1 and 2

## Problem & Goal

A consultant scopes a TARA to who attacks: "no insiders" for a supplier-hardened ECU, or
"remote hackers only" for a connectivity review. Today the attacker profile filters only by
attack potential factor levels and scalability, so the consultant has to delete or copy
steps to answer "what if insiders are out of scope?". This job lets a pack name attacker
types, lets each step say who would carry it out, and lets the attacker profile leave some
types out, with the reason shown wherever exclusions are shown (P7, value per part):

- **Pack list `attacker_types` with `ja` labels**: packs stay pure data (D34); each
  methodology names its own attackers in the customer's language. The built-in
  ISO/SAE 21434 pack ships four.
- **One attacker type per step and per shared step** (`Op::SetStepAttackerType`, exact
  inverse): the analyst records it once, a shared step is rated once for all its trees
  (D29), and undo, history, snapshots, op logs and workspace files keep it.
- **Excluded attacker types in `AttackFilter`** and `Reason::AttackerType`: one switch
  takes every step of that attacker out with a reason the reviewer can read; a step
  without an attacker type is never excluded (D27, we do not guess).
- **Client edits, inspector choice, attacker profile chips, undo labels, report rows**:
  the analyst can set and see all of it, and a filtered report says which attackers
  were left out.

## Acceptance Criteria

1. A pack may declare a top-level `attacker_types` list (0 to `MAX_ATTACKER_TYPES = 32`
   `{key, label}` entries) and `translations.<lang>.attacker_types` labels; decoding rejects
   duplicates (`MethodologyError::DuplicateAttackerType`), more than 32
   (`Limit::ATTACKER_TYPES`), and unknown fields. A pack without the list decodes as
   before and its `pack_digest()` is unchanged. Check: `cargo test --locked -p aegis-model --test attacker_types --test pack --test builtin_pack`.
2. `Methodology` offers `attacker_types()`, `attacker_type_count()`, `attacker_type(key)`,
   `attacker_type_key(t)`, `attacker_type_label(t)`, `attacker_type_label_for_lang(t, lang)`;
   the built-in `iso21434_r155()` pack has `insider`, `vehicle-owner`, `remote-hacker`,
   `organised-crime` with Japanese labels, and `packs/iso21434-r155.json` still equals the
   `write_pack` output byte for byte. Check: `cargo test --locked -p aegis-model --test builtin_pack`.
3. `Op::SetStepAttackerType { target: StepTarget, attacker_type: Option<AttackerType>, provenance }`
   sets or clears the attacker type of a tree step or a shared step, rejects gates, shared-linked
   nodes and unknown indices, and returns the old value as its exact inverse.
   `Project::step_attacker_type(tree, node)` resolves a shared-step link. Check: `cargo test --locked -p aegis-model --test attacker_types --test ops_properties`.
4. A step attacker type counts as a step setting everywhere an attack type does: removing the
   node (`RemoveTreeNode`), the tree (`RemoveAttackTree`), or a shared step that has one
   (`RemoveSharedStep`), linking the node to a shared step (`UseSharedStep`) or a fragment
   (`UseFragment`), and turning it into a gate are refused until it is cleared. A test
   performs each refusal. Check: `cargo test --locked -p aegis-model --test attacker_types`.
5. Step and shared-step attacker types round-trip through snapshots (`step_attacker_type` on
   a tree, `attacker_type` on a shared step), op logs (`set_step_attacker_type`) and workspace
   files, and decoding rejects unknown attacker type keys (`VocabKind::AttackerType`).
   Check: `cargo test --locked -p aegis-model --test attacker_types --test store_properties --test workspace_properties`.
6. `AttackFilter` holds a set of excluded attacker types (`is_default()` false while any is
   excluded); `Methodology::check_attack_filter` rejects indices outside the pack;
   `aegis.json` and op logs store them as `"excluded_attacker_types": [keys sorted]`, omitted
   when empty, and decoding rejects unknown, duplicate and too many keys.
   Check: `cargo test --locked -p aegis-model --test attacker_types --test attacker_profile`.
7. `Project::applicability()` excludes a step (own or through its shared step) whose attacker
   type is excluded, with `Reason::AttackerType(t)`; a step without an attacker type is never
   excluded; gate and threat roll-up work as for `OutsideProfile`. The test computes the
   expected excluded step set a second way, by comparing each step's attacker type key with
   the excluded key strings. `ProjectEvalCache` matches `ProjectEvalCache::new` after
   `SetStepAttackerType` and `SetAttackFilter`, and skips the applicability recheck for
   `SetStepAttackerType` while no attacker type is excluded. Check: `cargo test --locked -p aegis-model --test attacker_types --test applicability_cache`.
8. `aegis-client`: `Edit::SetStepAttackerType` and `Edit::SetSharedStepAttackerType`, the
   inspector's attacker type choice and field row, attacker type chips on
   `AttackerProfileView` with toggle and select-all edits, undo labels, the exclusion reason
   text, and an "Attacker type" row in the report's attacker profile table (and so in XLSX)
   and cover summary, in `en`, `ja` and `pseudo`. Make shared, unshare, fragment extraction
   and step removal keep or clear the attacker type in the same undo step; a test removes a
   step that has one, undoes, and compares the project. Check: `cargo test --locked -p aegis-client --test attacker_types`.
9. `scripts/ci.sh` passes on the whole workspace.

## Out of scope

- GPUI or Slint screens (memory: no new Slint work; GPUI builds wait for owner sign-off).
  Headless view models and edits only.
- Attacker types in the outline text notes, grid columns, grid paste and fill, Excel
  import, the library item format, report step tables, table columns, step summary views,
  the Slint shell, and `aegis-workbench`. None of them loses a stored value:
  they do not read or write the field yet.
- Attacker types in the EU CRA and STRIDE packs (they can add a list later; it is data).
- Attacker types on threats, or a pack rule that ties a type to factor levels.

## Decisions

- **One attacker type per step, not a set**: the requirement says "at most one"; this
  copies the `attack_type` slot pattern exactly, so storage, undo and the shared-step rules
  are already proven.
- **Filter stores excluded types as a `u32` bit mask**: 32 is the pack cap; the default
  (0) means all allowed, keeping `AttackFilter` `Copy` and `is_default()` O(1), as in 137.
- **Wire name `excluded_attacker_types`** next to the existing `excluded` map: `excluded`
  is keyed by factor, so a separate list is clearer and old files still decode.
- **Reason name `Reason::AttackerType(AttackerType)`**, placed right after
  `OutsideProfile` in the enum so reason lists stay sorted the same way.
- **Built-in ISO pack gets four types** (insider, vehicle owner, remote hacker, organised
  crime; the first three come from design 3.4, the vehicle owner is the usual automotive
  "tuning" attacker). The pack digest changes, as it did for the 124c presets; no stored
  fixture pins it.
- **Unshare and make-shared copy the attacker type** like the other step fields
  (`transfer_step_fields_ops`), so the inverse is exact.
