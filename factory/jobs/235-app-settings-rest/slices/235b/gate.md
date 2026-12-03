GATE: PASS
Slice: 235b  Base: 0ee1e84f940ccec64e17d6c935b7d3565de70e0f


Diff: 508 counted lines, 18 files
ok   scripts/ci.sh crates/aegis-client crates/aegis-workbench
ok   cargo test --locked -p aegis-client --test command_table --test app_settings
ok   cargo test --locked -p aegis-workbench --test command_wiring --test palette_view
ok   cargo test --locked -p aegis-workbench --test app_settings_view --test update_view
