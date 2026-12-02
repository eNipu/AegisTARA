Commit: 967ee44 Show a Versions tab for a project folder with Save version, Mark baseline and a show-versions command (203c)

Files:
- crates/aegis-workbench/src/app/versions_tab.rs (new: tab, render, impl Workbench show/refresh/save_version/mark_baseline/close)
- crates/aegis-workbench/src/app/mod.rs (module + re-export)
- crates/aegis-workbench/src/app/workbench.rs (import, `versions` field, `show-versions` in run, close_tab branch)
- crates/aegis-workbench/src/app/files.rs (close_versions in replace_workspace, refresh_versions at end of save_as)
- crates/aegis-workbench/src/app/commands.rs (`ShowVersions` action)
- crates/aegis-client/src/command_table.rs (row `show-versions` View "book-open", 49 commands)
- crates/aegis-client/tests/command_table.rs (expects 49)
- crates/aegis-client/locales/{en,ja,pseudo}/main.ftl (2 cmd ids after cmd-show-figures-tip, 12 ids in the job 203 block; each id once)
- crates/aegis-workbench/tests/versions_view.rs (new: 5 gpui tests + translation test)

Done when:
1. `cargo test --locked -p aegis-workbench --test versions_view`: ok, 6 passed.
2. `cargo test --locked -p aegis-workbench --test folder_view`: ok, 16 passed.
3. `cargo test --locked -p aegis-client --test command_table --test palette`: ok, 5 + 8 passed; `cargo test --locked -p aegis-workbench --test command_wiring --test palette_view`: ok, 4 + 1 passed.
Also: `cargo fmt --all` clean; `scripts/ci.sh crates/aegis-client crates/aegis-workbench`: all steps passed.

Notes:
- Size: non-test source is versions_tab.rs 434 lines + 18 lines of wiring, about 452 (cap 600). Tests (284) and catalogs (42) bring the total diff to 779 insertions.
- `close_tab`: the versions branch calls `self.close_versions(window, cx)`, which borrows all of `self` mutably. The existing `let area = &self.area;` at the top was live across that call. I moved it down to just before the `self.tabs` match, and the shortcuts branch now uses `&self.area`. Behaviour is unchanged.
- `refresh_versions` banner precedence: the no-folder or store-error banner comes first, and the read-only reason shows when there is no other banner (`banner.or_else(read_only)`). The prompt does not say which wins when both apply. `locked` is true whenever read-only or folderless, so the buttons are disabled either way.
- In `save_version` and `mark_baseline` the status note is set after `refresh_versions`, so the result message is the final note. `to_workspace_files` runs inside the same `VersionStore::open(..).and_then(..)` chain, so a StoreError (converted with `From`) also refreshes the tab and becomes the note.
- The read-only test also opens the tab on the read-only folder and checks that `.aegis-history` is still absent, so it covers "looking never writes". The sample test checks that the tab is locked and shows the need-folder banner.
- The ja text is my own translation. The pseudo text uses the same accent mapping as the existing pseudo entries, with `{ $var }` placeables left unchanged.

NEXT: reviewer
