GATE: PASS
Slice: 156b  Base: a0c0206c36cc3e5e5ed76f413b28ba3d0f34d280


Diff: 668 counted lines, 14 files
Warning: diff is 668 counted lines (soft target 540, hard ceiling 1200); readability and standard formatting take priority over line-count compression.
ok   scripts/ci.sh
ok   cargo test --locked -p aegis-workbench --test v3_workbench_ui glossary_documents
ok   cargo test --locked -p aegis-workbench --test hosted_edit glossary_documents
ok   cargo test --locked -p aegis-workbench --test command_wiring
