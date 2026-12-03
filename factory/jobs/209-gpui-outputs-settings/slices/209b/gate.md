GATE: PASS
Slice: 209b  Base: d90dcd7f81a8f1378ef5cf070f9397ed26b6b976


Diff: 354 counted lines, 12 files
ok   scripts/ci.sh crates/aegis-client crates/aegis-workbench
ok   cargo test --locked -p aegis-client --test session
ok   cargo test --locked -p aegis-workbench --test hosted_edit --test v3_workbench_ui
