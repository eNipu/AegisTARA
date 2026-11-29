GATE: PASS
Slice: 225a  Base: 2de5d2ec296ed845b992b7a2d31a92791f4bb2e5


Diff: 398 counted lines, 11 files
ok   scripts/ci.sh crates/aegis-client
ok   cargo test --locked -p aegis-client --test hosted_status
ok   cargo test --locked -p aegis-client --test session hosted_
ok   cargo build --locked -p aegis-shell -p aegis-workbench
