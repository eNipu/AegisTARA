GATE: PASS
Slice: 227c  Base: 0c29bc54c31da26e76fbbfbe3c7865e7d2ca92a7


Diff: 210 counted lines, 9 files
ok   scripts/ci.sh
ok   cargo test --locked -p aegis-workbench --test convert --test convert_versions --test convert_fixtures
ok   cargo test --locked -p aegis-workbench --test folder_view
ok   grep -q "aegis-legacy" docs/architecture.md
