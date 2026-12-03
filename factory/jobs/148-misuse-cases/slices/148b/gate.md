GATE: PASS
Slice: 148b  Base: eb7726a1996a12a90dad5cac1b9265b5640985d0


Diff: 235 counted lines, 18 files
ok   scripts/ci.sh crates/aegis-client crates/aegis-workbench
ok   cargo test --locked -p aegis-client --test misuse_tables --test table_conventions --test table_features
ok   cargo test --locked -p aegis-workbench --test table_edit_view
