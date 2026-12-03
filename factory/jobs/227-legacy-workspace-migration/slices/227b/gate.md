GATE: PASS
Slice: 227b  Base: 687c4e1da3ada58b7368a28ae0643af7369faec3


Diff: 291 counted lines, 9 files
ok   scripts/ci.sh crates/aegis-client crates/aegis-workbench
ok   cargo test --locked -p aegis-client --test versions
ok   cargo test --locked -p aegis-workbench --test convert --test convert_versions
ok   cargo test --locked -p aegis-workbench --test folder_view --test versions_view
