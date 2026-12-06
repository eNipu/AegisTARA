GATE: PASS
Slice: 087a  Base: 20f0f7c187e320c2b955b92657f438e59c07550a


Diff: 550 counted lines, 10 files
ok   scripts/ci.sh crates/aegis-model crates/aegis-server
ok   cargo test --locked -p aegis-model --test company_library
ok   cargo test --locked -p aegis-server --test company_library_store
ok   cargo test --locked -p aegis-server --test postgres company_library
