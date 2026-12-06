GATE: PASS
Slice: 079a  Base: 20f0f7c187e320c2b955b92657f438e59c07550a


Diff: 623 counted lines, 17 files
Warning: diff is 623 counted lines (soft target 440, hard ceiling 1200); readability and standard formatting take priority over line-count compression.
ok   scripts/ci.sh
ok   cargo test --locked -p aegis-client --test reqif --test command_table --test palette
ok   cargo test --locked -p aegis-workbench --test command_wiring --lib
