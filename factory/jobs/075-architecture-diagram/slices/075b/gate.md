GATE: PASS
Slice: 075b  Base: cdf2ddf80d987ea0fc6624119bce009e5e801b07


Diff: 291 counted lines, 4 files
Warning: diff is 291 counted lines (soft target 215, hard ceiling 1200); readability and standard formatting take priority over line-count compression.
ok   scripts/ci.sh crates/aegis-canvas crates/aegis-client
ok   cargo test --locked -p aegis-canvas diagram::tests
ok   cargo test --locked -p aegis-client --test item_diagram
