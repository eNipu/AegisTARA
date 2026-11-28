Commit: ad1824617d02ee6ad9f67333f453afe888a4c9f3 Let the attacker profile leave attacker types out of the analysis (139c)

Files:
- crates/aegis-model/src/applicability.rs (AttackFilter field `excluded_attacker_types: u32` + 7 methods, `is_default`, `Reason::AttackerType` after `OutsideProfile`, `tree_exclusions` check)
- crates/aegis-model/src/methodology/mod.rs (`check_attack_filter` rejects set bits >= `attacker_type_count()` with `UnknownAttackerType`; dropped the now-stale `#[allow(dead_code)]` on `check_attacker_type`)
- crates/aegis-model/src/project.rs (`may_change_applicability`: `SetStepAttackerType => filter.has_excluded_attacker_types()`)
- crates/aegis-model/src/store/wire.rs (`ExcludedAttackerTypesWire` deserializer; `AttackFilterRaw.excluded_attacker_types`; `AttackFilterView` writes `"excluded_attacker_types"` after `"scalability"`, sorted keys, omitted when mask is 0, errors on a bit with no key)
- crates/aegis-model/tests/attacker_types.rs (7 new tests)
- crates/aegis-model/tests/common/mod.rs (op 82 also excludes attacker type `s.c % count` when `s.a % 4 == 0`)

Done when:
1. `cargo test --locked -p aegis-model --test attacker_types`: ok, 24 passed
2. `cargo test --locked -p aegis-model --test attacker_profile --test applicability --test applicability_cache --test threat_scaling`: ok (5, 8, 9, 3 passed)
3. `cargo test --locked -p aegis-model --test ops_properties --test workspace_properties`: ok (12, 2 passed)
4. `cargo bench --locked -p aegis-model --bench applicability -- --test`: exit 0
Before you commit: `cargo fmt --all` and `scripts/ci.sh crates/aegis-model` all passed (fmt, clippy, test).

Notes:
- Source lines changed (without tests): about 168 added and 10 removed, under the 340 cap.
- `tree_exclusions` uses a let chain (`if check_attackers && let Some(a) = .. && ..`) because clippy `collapsible_if` refuses the nested form on edition 2024.
- The 32-type methodology is built with `Methodology::new(MethodologyDef::read_pack(..))` from the test file's existing `pack()` helper. Index 31 is taken from it to check that `SetAttackFilter` on the ISO pack is refused with `UnknownAttackerType`, and that the project is left unchanged.
- Cap test (L09): on the 32-type pack, 32 distinct keys decode, and adding a 33rd key `a32` gives `LimitExceeded(AttackerTypes{max:32})`. Without the cap check that input would fail as `UnknownKey` instead, so the test only passes because of the cap. In the deserializer the count check runs before the pending unknown-key fault is raised.
- Decode rejections go through `OpCodec::decode`. The op-log test also rejects a line whose key was swapped to `alien`. aegis.json round-trips through `to_workspace_files`/`from_workspace_files`, and a snapshot `save`/`load` keeps the filter. A project with no excluded attacker type writes no `excluded_attacker_types` key.
- `ProjectEvalCache` has no applicability accessor, so the cache tests check `project.applicability()` and also compare the cache with `ProjectEvalCache::new`.

NEXT: reviewer
