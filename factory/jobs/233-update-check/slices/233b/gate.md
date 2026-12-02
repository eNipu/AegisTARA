GATE: PASS
Slice: 233b  Base: a8780b99e37848f1901afc8c9558f672b21a6d77


Diff: 327 counted lines, 23 files
ok   scripts/ci.sh
ok   cargo test --locked -p aegis-workbench --test update_view
ok   cargo test --locked -p aegis-workbench --test app_settings_view
ok   cargo test --locked -p aegis-client --test app_settings --test command_table
ok   sh scripts/check-security-pack.sh --complete
