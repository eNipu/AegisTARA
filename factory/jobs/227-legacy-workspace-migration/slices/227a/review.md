VERDICT: PASS
## For the owner
What changed:
- Rewrote `crates/aegis-workbench/src/convert.rs` so legacy `FolderStore` folders are never modified: a shared lock is taken on an existing `.aegis.lock` (never created), files are validated and copied with bounds into a hidden sibling staging folder, recovery runs only on the copy, and the workspace is published atomically as `<old name> (converted)` (or `(converted 2..99)`), reusing an earlier copy when the manifest matches.
- Updated `crates/aegis-workbench/src/app/files.rs` (`open_inner` / `converted_note`) to return early when the open workspace already holds the converted copy of a legacy folder and to show distinct notes for first conversion, reopening an earlier copy, and converting a changed source again.
- Added localized `workbench-converted`, `workbench-converted-again`, and `workbench-converted-stale` strings (`en`, `ja`, `pseudo`) and rewrote `crates/aegis-workbench/tests/convert.rs` and `folder_view.rs` to cover byte-identical preservation, crash-stop recovery, limits, symlinks, locking, rollback, and reuse.
Look at:
- `crates/aegis-workbench/src/convert.rs:181-250` — `convert_with` orchestrates locking, candidate reuse, staging cleanup, copy, recovery, atomic rename, and marker removal.
- `crates/aegis-workbench/src/convert.rs:340-431` — `copy_archive` and `copy_set` enforce the file-count, per-file, total-size, depth-1, and symlink guards both before and during copying.
- `crates/aegis-workbench/src/app/files.rs:218-271` — `open_inner` early-return guard for already-open converted copies and `converted_note` message selection.
Risk: low — `read_capped(&source.join("manifest.json"))` at `convert.rs:193` reads up to 64 MiB before `copy_set` checks `symlink_metadata` on `manifest.json` (a symlinked `manifest.json` is still refused by `copy_set` unless a sibling candidate happens to have matching manifest bytes). All other paths, limits, symlink refusals, lock checks, staging-directory ownership checks, and crash-recovery points are verified by unit and integration tests.
View: git -C factory/worktrees/227-legacy-workspace-migration diff 1784c15287cf3b540e453488a008caf720b95984..HEAD
## Findings
none
## Lesson
none
NEXT: human
