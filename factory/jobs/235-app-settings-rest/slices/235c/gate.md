GATE: PASS
Slice: 235c  Base: ccfb367a9fd82ef603fa22400a10fb6a969cfeea


Diff: 179 counted lines, 17 files
ok   scripts/ci.sh crates/aegis-client crates/aegis-workbench
ok   cargo test --locked -p aegis-client --test app_settings
ok   cargo test --locked -p aegis-workbench --test markdown_editor_view --test app_settings_view
ok   cargo test --locked -p aegis-workbench --test app_settings_view --test update_view
