GATE: PASS
Slice: 087c  Base: dbb4e04a1f41d0dc9b64458a811a96afc21771ce


Diff: 470 counted lines, 12 files
Warning: diff is 470 counted lines (soft target 416, hard ceiling 1200); readability and standard formatting take priority over line-count compression.
ok   scripts/ci.sh crates/aegis-proto crates/aegis-server crates/aegis-client
ok   cargo test --locked -p aegis-server --test company_library_rpc usage
ok   cargo test --locked -p aegis-server --test postgres company_library
