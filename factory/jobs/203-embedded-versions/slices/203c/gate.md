GATE: PASS
Slice: 203c  Base: 73f20583619bcc7f04ed1fa6a87db020919da906


Diff: 497 counted lines, 11 files
ok   scripts/ci.sh crates/aegis-client crates/aegis-workbench
ok   cargo test --locked -p aegis-workbench --test versions_view
ok   cargo test --locked -p aegis-workbench --test folder_view
ok   cargo test --locked -p aegis-client --test command_table --test palette
ok   cargo test --locked -p aegis-workbench --test command_wiring --test palette_view
