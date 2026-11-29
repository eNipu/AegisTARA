# 210b integration: merge master

Merged `master` (up to b03d501) into `factory/210-system-folders` in the job worktree.
Merge commit: `52bef00`.

## Conflicts

1. `crates/aegis-client/src/command_table.rs`, the `COMMANDS` array size.
   - Branch: `[CommandSpec; 40]`. It added `toggle-system-kind` (210b).
   - Master: `[CommandSpec; 42]`. It added `show-traceability`, `show-what-if` and `show-summary` (078, 157, 155).
   - Base: 39. Resolved to `[CommandSpec; 43]`. The command rows auto-merged without conflict, and all four new rows are in the file (43 rows counted).
2. `crates/aegis-client/tests/command_table.rs`, the `commands().len()` assertion.
   - Branch had 40, master had 42. Resolved to 43 to match the table.

Git merged the other overlapping files without conflict: the en, ja and pseudo `main.ftl` files, `aegis-workbench/src/app/commands.rs` and `workbench.rs`. Nothing beyond the merge was changed.

## Check

`scripts/ci.sh` over the whole workspace: fmt ok, clippy ok, test ok. All steps passed in 9 crates (exit 0).

NEXT: reviewer
