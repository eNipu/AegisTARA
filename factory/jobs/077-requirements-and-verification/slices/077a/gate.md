GATE: PASS
Slice: 077a  Base: f54063ecabe7f8fedf9081d47705828b83780332


Diff: 210 counted lines, 4 files
ok   scripts/ci.sh crates/aegis-client crates/aegis-workbench
ok   cargo test --locked -p aegis-client --test requirements
ok   cargo test --locked -p aegis-workbench --test inspector_view component_inspector_lists_allocated_requirements
