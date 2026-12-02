Commit: c9623f9 Add item editor edits, per-system diagram, item text lists and mention labels in reports (195b)
Files:
- crates/aegis-client/src/commands.rs
- crates/aegis-client/src/item_diagram.rs
- crates/aegis-client/src/item_text.rs
- crates/aegis-client/src/report/doc.rs
- crates/aegis-client/tests/item_edits.rs (new)
- crates/aegis-client/tests/report_builder.rs
- crates/aegis-workbench/src/app/workbench.rs

Done when:
1. `cargo test --locked -p aegis-client --test item_edits`: 5 passed.
2. `cargo test --locked -p aegis-client --test report_builder`: 16 passed (new mention test included).
3. `cargo test --locked -p aegis-client --test item_text --test systems`: item_text 9 passed, systems 13 passed.
4. `cargo test --locked -p aegis-workbench --test v3_workbench_ui`: 30 passed.
Before-commit: `cargo fmt --all` and `scripts/ci.sh crates/aegis-client crates/aegis-workbench` all ok.

Notes:
- Source diff (no tests) is 323 added / 19 removed lines.
- `component_boxes` in item_diagram.rs now takes the drawn component IDs (it used to zip with all components, which would mislabel boxes for a per-owner diagram).
- `ItemDiagram` only exposes counts and boxes, so the test checks a boundary's drawn member count only through `boundaries` (1 for system 1, 1 for system 2, 0 for Unassigned) and the drawn box IDs; it cannot read a boundary's member list directly.
- The report mention test adds a component first, because the sample workspace has none.
- A first `scripts/ci.sh` run, while another build used the shared target folder, showed a doctest failure and a SIGKILL in a workbench test; the doctests and a second full ci.sh run then passed with no change.
- `RemoveFunction` uses `crate::base::remove_links_ops(project, function, &p)` as for systems; the undo test confirms the project is restored.

NEXT: reviewer
