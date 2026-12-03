GATE: PASS
Slice: 235e  Base: 13fc80b4f1b61db28ece3c5439d3d71e46ff5500


Diff: 160 counted lines, 13 files
ok   scripts/ci.sh
ok   cargo test --locked -p aegis-client --test app_settings
ok   cargo test --locked -p aegis-workbench --test app_settings_view --test update_view
ok   cargo test --locked -p aegis-workbench --test command_wiring
