VERDICT: PASS
## For the owner
What changed: a new `aegis_client::versions::VersionStore` keeps named versions of a project folder in `<folder>/.aegis-history`. This is a git repository written by the pure-Rust `gix` library, so no git install is needed and no process is started.
Each version records the methodology key, version and digest and the engine version. Reading a version made with other methodology content is refused. Baselines are annotated tags, and the list is newest first.
Rework 1 fixed the earlier finding. The tree reader now counts every folder it visits as well as every file, so a crafted history that reuses one subtree can no longer make a read run without end. A test proves this.
Look at: crates/aegis-client/src/versions.rs:432-485 and 554-561 (`walk` and `count`, the reader for untrusted trees: depth, per-file size, total bytes, file count and entry count are each checked before an object is loaded); crates/aegis-client/src/versions.rs:318-350 (`list`: the 64 KiB check on each commit runs after gix has already loaded that commit during its ancestor walk); Cargo.lock (adds about 60 gix crates, among them gix-transport, gix-protocol and gix-command, which this code never calls. It also moves `syn` from 3.0.9 to 3.0.10, which the new crates required).
Risk: a `.aegis-history` that comes with a project folder from someone else is untrusted input.
- Reading a version is now bounded by depth 6, 16 MiB per file, 64 MiB in total (tree objects included) and `2 * MAX_WORKSPACE_FILES` entries. `history_limits_hold` covers each case, including a 10^8-folder fan-out that the entry cap stops.
- `list` still lets gix load every commit, up to 10,000 of them, before the size check runs, so memory per listing is bounded only by the size of each commit.
- The history's own config and `objects/info/alternates` are still read. Only the top folder is checked for a symlink.
- The paths that `files` returns come straight from the tree and are not checked for `..`. That is safe here, because they only feed `Project::from_workspace_files`. A later slice that writes a version back to disk must validate them.
- Licences: `scripts/deny.sh licenses bans sources` passed with no exception.
View: git -C factory/worktrees/203-embedded-versions diff 6cf6a6fe16dacf6bb3ef9a9728fd5ce767a21155..HEAD
## Findings
none
## Lesson
[planner] A slice that writes files back from a version (203c to 203e) must validate each tree path (no `..`, no leading `/`, no `.`-prefixed names) before it touches the folder, because `files` returns tree names exactly as stored.
NEXT: human
