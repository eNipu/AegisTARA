GATE: PASS
Slice: 155a  Base: 5a3d5e6e039c184e9477e9e92b7b9e16166a6b2c


Diff: 96 counted lines, 7 files
ok   scripts/ci.sh
ok   cargo test --locked -p aegis-client --test management_summary
ok   cargo test --locked -p aegis-workbench --test review_views summary_tab_shows_open_local_review_notes_and_read_errors
ok   cargo test --locked -p aegis-workbench --test hosted_edit summary_tab_shows_and_updates_hosted_open_review_notes
ok   cargo test --locked -p aegis-workbench --test v3_workbench_ui summary_tab_shows_the_report_summary_and_follows_edits
