GATE: PASS
Slice: 154e  Base: 12e58b9596a16031b10da51965aeba8996ec6c19


Diff: 840 counted lines, 16 files
Warning: diff is 840 counted lines (soft target 540, hard ceiling 1200); readability and standard formatting take priority over line-count compression.
ok   scripts/ci.sh
ok   cargo test --locked -p aegis-workbench --test review_views reviews_tab
ok   cargo test --locked -p aegis-workbench --test review_views reports
ok   cargo test --locked -p aegis-client --test cli_report
