GATE: PASS
Slice: 229a  Base: b1f1cd6e8035ed90ad8d07c6ae9c402aa7292820


Diff: 255 counted lines, 11 files
ok   scripts/ci.sh crates/aegis-client crates/aegis-workbench
ok   cargo test --locked -p aegis-client --test app_settings
ok   cargo test --locked -p aegis-workbench --test server_projects
ok   cargo test --locked -p aegis-workbench --test app_settings_view
ok   cargo test --locked -p aegis-workbench --test hosted_edit
ok   cargo test --locked -p aegis-workbench --test hosted_leave
