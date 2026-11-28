GATE: PASS
Slice: 139b  Base: 349899c5f581ab3d419f0fa1dabbe972c0c76aba


Diff: 337 counted lines, 9 files
ok   scripts/ci.sh crates/aegis-model
ok   cargo test --locked -p aegis-model --test attacker_types --test ops_properties --test store_properties --test workspace_properties --test store --test workspace --test shared_steps
