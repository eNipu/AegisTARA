GATE: PASS
Slice: 210a  Base: 694a1658ca1ad8b7f4871163b23f7af3c6e03e16


Diff: 160 counted lines, 9 files
ok   scripts/ci.sh crates/aegis-model crates/aegis-client
ok   cargo test --locked -p aegis-model --test system_links
ok   cargo test --locked -p aegis-model --test systems
ok   cargo test --locked -p aegis-model --test elements_store
ok   cargo test --locked -p aegis-client --test system_folders
ok   cargo build --locked -p aegis-shell -p aegis-workbench
