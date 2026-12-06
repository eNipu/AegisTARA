GATE: PASS
Slice: 075a  Base: 20f0f7c187e320c2b955b92657f438e59c07550a


Diff: 216 counted lines, 16 files
ok   scripts/ci.sh crates/aegis-model crates/aegis-client
ok   cargo test --locked -p aegis-model --test store --test workspace
ok   cargo test --locked -p aegis-client --test remove_loaded --test component_positions --test undo_every_op
