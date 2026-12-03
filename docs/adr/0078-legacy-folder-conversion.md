# ADR 0078: Legacy folder conversion

- Status: accepted (job 227-legacy-workspace-migration, slices 227a-227c)
- Date: 2026-12-03
- Crate: `crates/aegis-workbench` (`src/convert.rs`, `src/app/files.rs`;
  tests `tests/convert.rs`, `tests/convert_versions.rs`,
  `tests/convert_fixtures.rs`, `tests/folder_view.rs`)
- Builds on: `0071-workspace-folder-on-disk.md` (the workspace folder and
  its lock), `0065-workspace-files.md` (the pure file set and its caps)

## Context

Job 164 converted an old standalone project folder by writing the workspace
files beside the old store's files and letting the old store recover in
place. That cannot be: the old store's crash recovery trims uncommitted log
tails, deletes unreferenced snapshot files and creates `.aegis.lock`, so
running it on the user's folder would change the folder it opens. An old
folder can also hold more than the app shows: figures, review notes, access
entries, baselines the app cannot read, and files that are not part of the
project at all.

## Decision

### Staged copy

The old store's own files (`manifest.json`, `ops.jsonl`, `ops.meta`,
`snapshots/`, `figures/`) are copied into a hidden staging folder
`.<destination>.aegis-converting/.aegis-legacy/`, marked by an empty
`.aegis-converting` file. The file count, each file's size and the total
size are checked from the metadata before the first byte and again while
copying; a symbolic link anywhere in the copy set is refused. Entries
inside `snapshots/` and `figures/` that are folders are skipped (and
counted as left behind); the old folder's top level is read only until the
file cap, where that count saturates, and never recursively beyond it.

### Single rename and `(converted)` naming

The workspace files and the versions are written into staging, then staging
is renamed in one step to the first free of `<old name> (converted)`,
`(converted 2)` … `(converted 99)`. A candidate whose
`.aegis-legacy/manifest.json` bytes equal the old manifest's is an earlier
copy of the unchanged folder and is opened instead (the manifest-bytes
reuse rule). An existing folder is never written. Any refusal removes the
staging folder; a crash leaves either a marked staging folder (removed on
the next try) or a finished copy whose marker is removed when it is opened
again.

### The archive

The copy stays inside the new folder as `.aegis-legacy/`: a whole old store
that `aegis-server import-folder` can still import with its full history —
recorded changes with their audit chain, figures, review notes, access
entries and baselines.

### Baselines as versions

While the archive's store is open (its recovery changes only the copy),
each readable old baseline becomes a version in the new folder's history,
oldest first, carrying the identity it recorded or none (the current
methodology is never filled in); the current project is saved as the newest
version. A baseline whose snapshot cannot be read stays only in the
archive.

### The note

After opening, the workbench note says in plain words what was kept as
versions, what is only in the archive (recorded changes, figures, review
notes, access entries, unreadable baselines) and what stayed in the old
folder; `Conversion::archived` records the counts.

## Not chosen

- Writing the workspace files beside the old files and recovering in place
  (job 164): the old store's recovery would trim, delete and lock in the
  user's folder.
- Removing the old folder after the copy: the user asked for a conversion,
  not a move; the old folder stays byte-identical.
- Importing the archive into the app's own store: the app has no use for
  the old audit chain, figures and review notes; only a server import
  shows them.

## Consequences

- The old folder is byte-identical after every conversion, interruption and
  refusal; the conversion costs O(copied bytes + snapshot + ops + one
  baseline snapshot at a time).
- The copied set is stored twice (old folder and archive) until the user
  deletes one of them.
- The app never shows the archived figures, review notes or access entries;
  the note only counts them, and a server import shows them with their
  history.
