Commit: 8aff3cace801f254381abfe34ee4cee26c3640a5 Drag component boxes and reset their layout in the workbench (075c)
Files: crates/aegis-workbench/src/app/item_tab.rs, crates/aegis-workbench/src/app/item_edit.rs, crates/aegis-workbench/tests/item_schematic_view.rs, crates/aegis-client/locales/en/main.ftl, crates/aegis-client/locales/ja/main.ftl, crates/aegis-client/locales/pseudo/main.ftl
Done when:
- Simulated dragging saves one position edit, and clicks, cancellation and read-only/connecting states behave as specified: `cargo test --locked -p aegis-workbench --test item_schematic_view` -> ok (8 passed)
- The localized reset removes only the visible overrides in one undo step, and the existing threat navigation works: `cargo test --locked -p aegis-workbench --test item_schematic_view --test v3_workbench_ui` -> verified by gate
Notes: `ItemTab::is_read_only` checks both the tab's `read_only` flag and live `Workbench::read_only()` so toggling read-only mode disables dragging and Auto-layout immediately.
NEXT: reviewer
