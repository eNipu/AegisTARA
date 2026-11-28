GATE: PASS
Slice: 139c  Base: 6ecd3b9368924335873ad24bc2b169222d96255a


Diff: 178 counted lines, 6 files
ok   scripts/ci.sh crates/aegis-model
ok   cargo test --locked -p aegis-model --test attacker_types --test attacker_profile --test applicability_cache --test ops_properties
ok   cargo bench --locked -p aegis-model --bench applicability -- --test
