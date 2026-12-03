GATE: PASS
Slice: 209c  Base: 53764747cc478e5b451e661fb4e2e069f29f7827


Diff: 325 counted lines, 13 files
ok   scripts/ci.sh crates/aegis-client crates/aegis-workbench
ok   cargo test --locked -p aegis-client --test explorer
ok   cargo test --locked -p aegis-workbench --test explorer_view --test v3_workbench_ui
