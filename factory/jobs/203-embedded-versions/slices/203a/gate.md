GATE: PASS
Slice: 203a  Base: 6cf6a6fe16dacf6bb3ef9a9728fd5ce767a21155


Diff: 596 counted lines, 6 files
ok   scripts/ci.sh crates/aegis-client
ok   cargo test --locked -p aegis-client --test versions
ok   cargo test --locked -p aegis-client --test folder
ok   scripts/deny.sh licenses bans sources
ok   ! grep -q "std::process" crates/aegis-client/src/versions.rs
