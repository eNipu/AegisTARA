GATE: PASS
Slice: 235a  Base: 48f96b093a487bdc2db50a71e2a125f2968f209c


Diff: 512 counted lines, 14 files
ok   scripts/ci.sh crates/aegis-client crates/aegis-workbench
ok   cargo test --locked -p aegis-client --lib settings::tests
ok   cargo test --locked -p aegis-client --test app_settings
ok   cargo test --locked -p aegis-workbench --test app_settings_view --test update_view
