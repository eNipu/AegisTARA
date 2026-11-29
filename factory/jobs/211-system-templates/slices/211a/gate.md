GATE: PASS
Slice: 211a  Base: 730ebb0c3635834ed57c3ccf119d4fd22c2e7291


Diff: 454 counted lines, 7 files
ok   scripts/ci.sh crates/aegis-model crates/aegis-client
ok   cargo test --locked -p aegis-model --test library --test library_templates
ok   cargo test --locked -p aegis-client --test library_view --test library_insert
