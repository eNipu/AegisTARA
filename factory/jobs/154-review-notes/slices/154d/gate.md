GATE: PASS
Slice: 154d  Base: 8ee10a35b19e53fa2cc592442568ed7d620c20a1


Diff: 605 counted lines, 13 files
Warning: diff is 605 counted lines (soft target 504, hard ceiling 1200); readability and standard formatting take priority over line-count compression.
ok   scripts/ci.sh crates/aegis-client crates/aegis-workbench
ok   cargo test --locked -p aegis-workbench --test review_views inspector
ok   cargo test --locked -p aegis-workbench --test review_views filters
