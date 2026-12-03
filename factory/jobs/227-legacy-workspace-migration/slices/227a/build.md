# 227a build

Commit: none. Blocked, see below.
Files (edited in the worktree, NOT committed, NOT compiled):
- crates/aegis-workbench/src/convert.rs (rewritten)
- crates/aegis-workbench/src/app/files.rs
- crates/aegis-workbench/tests/convert.rs (rewritten)
- crates/aegis-workbench/tests/folder_view.rs
- crates/aegis-client/locales/{en,ja,pseudo}/main.ftl

## Blocker

This session's permission mode refused every `cargo`, `rustfmt`, and `git` command,
including `cargo --version`, `cargo fmt --all`, `git status --short` and
`git diff --numstat`, each with "This command requires approval". Only one
`git rev-parse` call ran. Nobody was there to approve, so I could not:
- run `cargo fmt --all`, `scripts/ci.sh crates/aegis-workbench`, or either `cargo test` command
- count changed lines with `git diff --numstat`
- stage files or commit

I did not try to get around the permission system.

Done when:
1. `cargo test --locked -p aegis-workbench --test convert`: NOT RUN (cargo refused)
2. same command: NOT RUN
3. `cargo test --locked -p aegis-workbench --test folder_view`: NOT RUN

## What is in the worktree

All 12 "Do" steps are written as specified:
- `convert.rs`: `ConvertLimits` (with the given defaults), `ConvertStop`, `Conversion`,
  `ConvertError` (hand-written `Display` and `Error`; every path or text from disk goes through
  `shown`), `convert_legacy`, `convert_with`, `converted_copy`. It takes a shared `try_lock_shared`
  on an existing `.aegis.lock` (never creates one), checks candidates `(converted)` to
  `(converted 99)` for reuse, clears only our own staging folder (empty or holding the marker),
  checks the whole copy set (symlink, depth 1, file count, per-file and total bytes) before
  copying, then copies with re-checks and `sync_all`. It recovers and reads the copy, writes the
  workspace into staging, renames, syncs the parent (Unix), and removes the marker. Every error
  except `Stopped` removes staging.
- `files.rs`: returns early when the open folder already holds `converted_copy(path)`, and picks
  the note from `reopened` / `earlier` (new private helper `converted_note`).
- Locales: `workbench-converted` replaced, `-again` and `-stale` added in en, ja and pseudo.
- Tests: every case in step 11 (`tree` listing, cleanup of `(converted…)` and staging folders),
  plus a check that the conversion succeeds exactly at the total cap. Step 12 updates the
  folder_view test and adds `conversion_messages_are_translated`.

Since nothing compiled, I checked the code by hand against rustfmt's default widths and
compile rules. The first real `cargo fmt` / build may still find errors.

## Size

`convert.rs` is now about 555 lines (old file: 99). By hand I estimate about 545 added source
lines including `files.rs` and the locales, or about 610 counting deletions too. That is near
or over the 560 cap, depending on how the gate counts. Most of the growth is the 12-variant
error type with its `Display`, the bounded copy, and the module doc that step 8 asks for. If
the gate counts additions plus deletions, the cap needs raising (L28: no `rustfmt::skip`
packing).

## For the next session

Rerun this slice with cargo and git allowed. Start from the uncommitted worktree state: run
`cargo fmt --all`, the ci script and both test commands, fix whatever they find, count the
lines, and commit with `Convert an old folder through a staged copy into a new sibling folder (227a)`.

## Rework 1

Gate: 597 counted lines, cap 560. The slice was committed since the notes above
(1ac5e2c "227a: Convert an old folder through a staged copy into a new sibling folder").

Change (uncommitted, in the worktree): `crates/aegis-workbench/src/convert.rs` only,
behaviour unchanged, about 51 lines shorter (hand count, so about 546 counted lines):
- The `Work` struct and its `run` method are gone. The steps now run inline in
  `convert_with`. A small drop guard `Cleanup(Option<&Path>)` removes staging on every
  early return, and a `halt` closure disarms it before returning `Stopped`.
- Each of the six `Display` arms now fits on one line (messages shortened a little;
  the methodology and `Locked` texts are unchanged).
- `sync_dir` (unix and non-unix variants) is replaced by one `#[cfg(unix)]` statement.
- `reopen` removes the stale marker on a best-effort basis (`let _ =`).
- In `read_old`, `found` is now `shown(&format!("{key} {version}"))` (cut as a whole,
  like `expected`), and it returns the `load` chain directly.
- The candidate loop has the `destination.is_none()` check in its match guard.

Blocked again: this session's permission mode refused every `git` and `cargo` command
("This command requires approval": `git diff --numstat`, `git log`, `cargo --version`).
So I could not run `cargo fmt --all`, `scripts/ci.sh crates/aegis-workbench`, either test
command, or count the lines, and I could not make the rework commit.

Done when:
1. `cargo test --locked -p aegis-workbench --test convert`: NOT RUN (cargo refused)
2. same: NOT RUN
3. `cargo test --locked -p aegis-workbench --test folder_view`: NOT RUN

For the next session (with git and cargo allowed): run `cargo fmt --all`, the ci script and
both tests on the current worktree, check `git diff --numstat 1784c15` is ≤560, then commit
`Shorten the staged conversion to fit the review cap (227a)` and set NEXT: reviewer.

NEXT: planner

## Rework (1.2)

227a uncommitted NEXT: planner
