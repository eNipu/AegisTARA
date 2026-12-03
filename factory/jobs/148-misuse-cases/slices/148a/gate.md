GATE: PASS
Slice: 148a  Base: cc32523e5d743c4853eeb33e0e04422e16840a3a


Diff: 348 counted lines, 31 files
ok   scripts/ci.sh crates/aegis-model crates/aegis-client crates/aegis-workbench
ok   cargo test --locked -p aegis-model --test misuse_pack --test builtin_pack
ok   cargo test --locked -p aegis-client --test configuration --test process_map
ok   cargo test --locked -p aegis-client --test misuse_cases --test relations --test report_configuration
