GATE: PASS
Slice: 213b  Base: 9c400a9737a1b69a356f7bb98a20bf3990c05036


Diff: 537 counted lines, 11 files
ok   scripts/ci.sh crates/aegis-client crates/aegis-workbench
ok   cargo test --locked -p aegis-workbench --test app_settings_view --test command_wiring
ok   cargo test --locked -p aegis-client --test command_table
