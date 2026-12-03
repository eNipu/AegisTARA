GATE: PASS
Slice: 235d  Base: 6c55aa1914fd16922adcb5996999751bb8d2c9d8


Diff: 432 counted lines, 16 files
ok   scripts/ci.sh crates/aegis-client crates/aegis-workbench
ok   cargo test --locked -p aegis-client --lib spell_check
ok   cargo test --locked -p aegis-client --test app_settings
ok   cargo test --locked -p aegis-workbench --test markdown_editor_view --test app_settings_view
