# Build 203d

Commit: 012940c Compare a version with the current state and restore a version from the Versions tab (203d)

Files:
- crates/aegis-workbench/src/app/versions_tab.rs
- crates/aegis-workbench/src/app/workbench.rs
- crates/aegis-client/locales/en/main.ftl
- crates/aegis-client/locales/ja/main.ftl
- crates/aegis-client/locales/pseudo/main.ftl
- crates/aegis-workbench/tests/versions_view.rs

Done when:
1. `cargo test --locked -p aegis-workbench --test versions_view compare_follows_edits`: pass
2. `cargo test --locked -p aegis-workbench --test versions_view restore`: pass (restore_brings_back..., restore_and_compare_refuse..., restore_asks_first; read_only_compares_but_does_not_restore also passes)
3. `cargo test --locked -p aegis-workbench --test versions_view`: 11 passed
4. `cargo test --locked -p aegis-workbench --test folder_view`: 16 passed

Before you commit: `cargo fmt --all` clean; `scripts/ci.sh crates/aegis-client crates/aegis-workbench`: all steps passed (fmt, clippy, test in both crates).

Size: 373 changed source lines without tests (versions_tab.rs +336/-6, workbench.rs +1, catalogs 3 x 12), under the 400 cap.

Notes:
- Two small departures from the prompt, both on the safe side:
  - `restore_version` needs `.aegis-history` to exist before opening the store. `VersionStore::open` creates an empty history when there is none, which would be a write before `store.project(..)`. With no history, the note is the `UnknownVersion` text. `compare_version` makes the same check and notes `versions-need-folder`, as the prompt says.
  - The prompt says to stop at the first failure. Once the folder already holds the restored version (`folder.save(&old)` succeeded), a failure to record the "Restored ..." version does not stop the restore: the workspace is still replaced, so the screen always matches the folder. The note is then the error and the function returns false. Every failure before the folder is written stops with nothing restored.
- The 203c harness had no `saved(project)` helper, although the prompt says it did. I added it (the `Project::save` bytes), along with `answer` (copied from folder_view.rs) and small helpers (`add_asset`, `folder_with`, `select_newest`, `compare`, `restore`, `diff_lines`, `current_bytes`).
- The comparison section sits under the list in a left column. It is height-capped (280 px) and scrolls. The DiffLine kind chips all use the accent colours.
- `refresh_comparison` reuses the base project kept in the tab (`Arc<Project>`) and never opens the store, so each edit costs O(change).
- The pseudo catalog lines were made with the same accent mapping as the existing pseudo entries.

NEXT: reviewer
