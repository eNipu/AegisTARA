# Build 210b

Commit: a784cb8 Create and link from a system folder, and mark systems internal or external (210b)

Files:
- crates/aegis-client/src/grid/mod.rs (add_row_edit: Damage/Controls/Goals/Claims under Owner::System -> Edit::Batch[add, LinkToSystem] via private helper `linked`; doc updated)
- crates/aegis-client/src/systems.rs (SYSTEM_KIND_KEY, is_external)
- crates/aegis-client/src/commands.rs (Edit::SetSystemKind: to_ops + unchanged)
- crates/aegis-client/src/explorer.rs (Node.icon override; ExplorerIndex::hide_empty called in build for External systems before marks; module and build doc one line each)
- crates/aegis-client/src/command_table.rs (row "toggle-system-kind", 40 commands)
- crates/aegis-client/locales/{en,ja,pseudo}/main.ftl (3 keys each)
- crates/aegis-workbench/src/app/commands.rs, crates/aegis-workbench/src/app/workbench.rs (ToggleSystemKind action, `run` arm)
- crates/aegis-client/tests/system_folders.rs (3 tests), crates/aegis-client/tests/command_table.rs (39 -> 40), crates/aegis-workbench/tests/explorer_view.rs (1 test)

Done when:
1. `cargo test --locked -p aegis-client --test system_folders` -> ok, 6 passed (new_in_a_system_folder_creates_and_links_in_one_undo_step)
2. same command -> system_kind_is_set_cleared_and_kept_by_remove_and_undo passes
3. same command -> an_external_system_hides_only_its_empty_folders passes; `cargo test --locked -p aegis-client --test explorer` -> ok, 9 passed
4. `cargo test --locked -p aegis-client --test command_table` -> ok, 5 passed (palette.rs has no command count; its 7 tests pass unchanged)
5. `cargo test --locked -p aegis-workbench --test explorer_view` -> ok, 4 passed
6. `cargo test --locked -p aegis-client --test grid_edit` -> ok, 27 passed
7. `git diff --numstat HEAD~1 -- crates ':!crates/*/tests/*'` -> 128 added + 11 removed lines (locales 9 of them), under 300
8. Visual check is an owner check (see Notes), not claimed.

`cargo fmt --all` and `scripts/ci.sh` -> "all steps passed in 9 crate(s)".

Notes:
- Removing an empty folder of an External system: only top-level OWNER_TREE folders (parent None) other than ItemDefinition and Problems, and only when `count == Some(0)`; a folder with `count == None` (kind absent from the items map) is kept. Empty folders have no element children, so nothing becomes unreachable.
- `unchanged` for SetSystemKind requires a live system, so a missing system still reaches `to_ops` and errors (tested).
- Pseudo text keeps "TARA" unaccented as in `report-title`.
- The workbench "no system selected" test checks the saved bytes are unchanged after running the command with Root selected; the note text itself is not asserted.
- Owner check (lesson L11), not done by the builder: in the GPUI sample, New in Gateway > Damage scenarios keeps the new row in that folder; Brake ECU switched External from the palette shows the external-link icon and fewer folders.

NEXT: reviewer
