GATE: PASS
Slice: 151c  Base: 2dcee3b119da2dc77ba662c0109e606a5b45976d


Diff: 120 counted lines, 7 files
ok   scripts/ci.sh
ok   cargo test --locked -p aegis-workbench --test v3_workbench_ui traceability_graph_svg
ok   cargo test --release --locked -p aegis-workbench --lib traceability_frame_2000 -- --nocapture
