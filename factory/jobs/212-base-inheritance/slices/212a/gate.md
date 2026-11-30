GATE: PASS
Slice: 212a  Base: d05c2a69c4852805f716f79452eb8ba528a1b447


Diff: 297 counted lines, 9 files
ok   scripts/ci.sh crates/aegis-model crates/aegis-client
ok   cargo test --locked -p aegis-model --test elements --test library --test library_templates
ok   cargo test --locked -p aegis-client --test base_parts --test system_templates
