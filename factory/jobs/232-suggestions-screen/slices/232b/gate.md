GATE: PASS
Slice: 232b  Base: e1c3410023d034b5acc6b5e4ee61d250621f6c33


Diff: 358 counted lines, 11 files
ok   scripts/ci.sh crates/aegis-client crates/aegis-workbench
ok   cargo test --locked -p aegis-workbench --test suggestions_view
ok   cargo test --locked -p aegis-workbench --test hosted_edit hosted_tree_review
