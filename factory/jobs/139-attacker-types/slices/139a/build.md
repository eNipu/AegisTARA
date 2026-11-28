# Build 139a

Commit: 349899c Let methodology packs declare attacker types and ship four in the ISO pack (139a)

Files:
- crates/aegis-model/src/methodology/mod.rs (MAX_ATTACKER_TYPES, AttackerType index, ElementNamesDef/PackTranslationDef fields, Methodology fields, build_attacker_types, accessors, check_attacker_type, digest sort, translation check, size test)
- crates/aegis-model/src/methodology/pack.rs (AttackerTypesCap, wire fields, From impls, both write_pack serializers)
- crates/aegis-model/src/error.rs (UnknownAttackerType, TooManyAttackerTypes, DuplicateAttackerType)
- crates/aegis-model/src/store/mod.rs (Limit::AttackerTypes, Limit::ATTACKER_TYPES, VocabKind::AttackerType)
- crates/aegis-model/src/lib.rs (re-exports)
- crates/aegis-model/packs/iso21434-r155.json (4 attacker types + ja labels)
- crates/aegis-model/tests/builtin_pack.rs (expected(), ja_translation)
- crates/aegis-model/tests/attacker_types.rs (new, 8 tests)

Done when:
1. `cargo test --locked -p aegis-model --test attacker_types` -> ok, 8 passed
2. `cargo test --locked -p aegis-model --test builtin_pack` -> ok, 15 passed (incl. builtin_pack_is_canonical)
3. `cargo test --locked -p aegis-model --test pack --test pack_limits --test pack_properties --test control_kinds` -> all ok
Before you commit: `cargo fmt --all` ok; `scripts/ci.sh crates/aegis-model` -> fmt, clippy, test all ok.

Notes:
- EU CRA digest printed on the unchanged code before the first edit:
  `sha256:edc7c3167a254744362c472cf1c367b7c1e2f13d3e7edb9d80b94f76e57f03e9`; the test pins it and it
  still passes, so packs with no attacker types write the same bytes.
- The ISO pack digest changes as intended (old `sha256:20bd34a5...87df`); nothing in the repo pins it.
- Deviation, step 10 "reject a translation that labels an undeclared attacker type key (same error as
  attack types)": the existing code has no such check for attack types. `check_translations` only checks
  key syntax and label length, so a translation for an undeclared attack type key loads without error.
  I did not add a new check because that would change behaviour for every vocabulary (out of scope).
  Instead the test `a_translation_of_an_undeclared_key_matches_attack_types` checks that attacker types
  give the same result as attack types (both load today), and that a badly formed translation key is
  refused by both with the same error. If the planner wants undeclared keys refused, that needs its own
  slice covering all translation maps.
- `check_attacker_type` has `#[allow(dead_code)]` until slice 139b uses it on steps.
- Source lines changed (without tests or the pack): about 195 added and 15 removed. The prompt gives no max_lines.
- The commit has no session trailer. The project CLAUDE.md forbids agent signature lines, and the first
  commit attempt with the trailer was refused.

NEXT: reviewer
