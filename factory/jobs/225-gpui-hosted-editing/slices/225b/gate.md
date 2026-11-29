GATE: PASS
Slice: 225b  Base: 50f142a420069ac7142058e1178b8906280a7852


Diff: 435 counted lines, 14 files
ok   scripts/ci.sh crates/aegis-client crates/aegis-workbench
ok   cargo test --locked -p aegis-workbench --test hosted_edit
ok   cargo test --locked -p aegis-workbench --test start_server --test command_wiring --test read_only
