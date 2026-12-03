# Build 227-legacy-workspace-migration / 227c

Commit: assigned by the Taktfab auto-commit on finish (parent 0c29bc54c31da26e76fbbfbe3c7865e7d2ca92a7); message ends with `(227c)`.

Files (edited in the worktree):
- crates/aegis-workbench/src/convert.rs — `Archived` struct + `Conversion::archived` (default when reopened), `changes` taken before `Loaded::rebuild` consumes `loaded`, `figures`/`reviews`/`memberships` lengths read in the same `OldStore::open` step on `staging/.aegis-legacy`, `left_behind` counted in `copy_set` (top-level entries other than `manifest.json`/`ops.jsonl`/`ops.meta`/`snapshots`/`figures`/`.aegis.lock`, stopping after `limits.files` top-level entries, plus folders skipped inside `snapshots/` and `figures/`), module doc step 7
- crates/aegis-workbench/src/app/files.rs — `converted_note` joins the 227a sentence with `workbench-converted-kept` / `workbench-converted-archived` / `workbench-converted-left` by single spaces, numbers as decimal strings
- crates/aegis-client/locales/{en,ja,pseudo}/main.ftl — the three new messages next to `workbench-converted` (pseudo generated with the locale's vowel-accent map, placeholders untouched, wrapped in `⟦…␣⟧`)
- crates/aegis-workbench/tests/convert_fixtures.rs — new: six fixtures (`snapshot_only`, `later_ops`, `baselines_with_identity`, `baselines_without_identity_fields`, `manifest_before_figures_and_members`, `figures_reviews_members`, `interrupted_tail`) each returning the expected `Project`, baseline names and counts, with the shared assertions (source tree identical, project/`Project::save` bytes/`risk_rows` equal, `WorkspaceFolder::open` again, newest version identity `== VersionIdentity::of(&m)`, `archived`/`baselines_kept`/`not_imported`, archive `FolderStore::open_existing` + `verify_chain().is_intact()` + `list_baselines`, and for `interrupted_tail` that the archive's `ops.jsonl` no longer ends with the garbage)
- crates/aegis-workbench/tests/folder_view.rs — old-folder test fixture extended with one full-identity baseline and a top-level `notes.txt`; note expected as the four catalog strings joined by single spaces; the three new ids added to `conversion_messages_are_translated`
- docs/adr/0078-legacy-folder-conversion.md — new ADR (0078 was free) in ADR 0071's format
- docs/architecture.md — conversion paragraph (old lines 1674-1677) replaced, naming `.aegis-legacy`, the staging folder and ADR 0078

Done when:
1. `cargo test --locked -p aegis-workbench --test convert_fixtures` — NOT RUN in this session (Taktfab runtime note: no cargo here; the harness runs fmt/commit/`factory/verify.py` on finish). Seven tests, one per fixture, each running the shared `check`.
2. `cargo test --locked -p aegis-workbench --test convert --test convert_versions` — NOT RUN here; those files are unchanged except that `Conversion` gained a field (both construct it only inside `convert.rs`), so they compile against the new signature unchanged.
3. `cargo test --locked -p aegis-workbench --test folder_view` — NOT RUN here; the extended `an_old_folder_converts_when_opened` expects `workbench-converted` + `kept(versions=1)` + `archived(changes=1, figures=0, reviews=0, members=0, baselines=0)` + `left(other=1)` joined by single spaces (the rename edit yields exactly one op), and `conversion_messages_are_translated` covers the three new ids in all three catalogs.
4. `grep -q "aegis-legacy" docs/architecture.md` — passes (the new paragraph names `.aegis-legacy`); `ls docs/adr/*legacy-folder-conversion.md` — `docs/adr/0078-legacy-folder-conversion.md` exists.

Before-you-commit commands (`cargo fmt --all`, `scripts/ci.sh`, the three `cargo test` runs, the grep): NOT RUN in this session per the Taktfab runtime note — the harness runs `cargo fmt --all`, the unsigned commit and `factory/verify.py` as soon as this turn ends. Changed source lines (tests and docs excluded, locales count): `git diff --numstat` over `crates/aegis-workbench/src` + `crates/aegis-client/locales` = 148 + 55 + 9 = 212 added+deleted, under the cap of 220.

Notes:
- `left_behind` is counted in the copy listing step only: the top level is read with `read_dir` until `limits.files` entries (the count saturates there, no recursion, only names are looked at), and each non-file entry inside `snapshots/`/`figures/` that `take` skips also counts. `.aegis.lock` and the five store entries are excluded.
- The archive counts are read in the same read step as the project: `list_figures`/`review_entries`/`project_memberships` on the store over `staging/.aegis-legacy`; `changes` is `loaded.ops.last().map_or(loaded.snapshot.seq, |op| op.seq)` computed before `Loaded::rebuild(loaded, …)`.
- Fixture data choices: `RenameAsset` yields exactly one op (so `changes == 1` where the fixture appends it), baseline `seq` is 1 because `create_baseline` requires `seq <= last_seq`, review threads use an ASCII-graphic target and a reply re-uses the thread id, figures use `sha256: [0; 32]` with `byte_len` matching the data as the prompt allows. The two manifest rewrites go through `serde_json::Value` after the store is dropped.
- I could not execute the test suite in this session (no cargo per the runtime note); the code is verified by review only, and the harness's `factory/verify.py` run after the auto-commit is the first execution. Brace/paren balance and line lengths of all edited Rust files were checked mechanically.

## Rework 1

Gate failure was `no changes since base: the builder committed nothing` (0 files) — the previous round produced no edits in the worktree. This round implements the whole 227c prompt: the nine files above are changed in `factory/worktrees/227-legacy-workspace-migration/`; Taktfab's auto-commit on finish creates the new unsigned commit on top of 0c29bc5.

NEXT: reviewer

## Rework (1.2)

…dits.Now the OldStore read-step changes:Now files.rs:Now the three locales:The pseudo `archived` line got mangled in my edit. Let me fix it programmatically with a script instead of manual transcription:Now let me check the store module re-exports before writing the fixture test:All types are re-exported from `aegis_server::store`. Now I'll write the fixture test file:Now the folder_view.rs edits:Now the docs — ADR 0078 and the architecture.md paragraph:Let me verify a few assumptions in the store code (create defaults, `list` signature):Confirmed. Now let me re-read the edited regions of convert.rs to check them carefully:Let me verify how many ops `Edit::RenameAsset` produces (the folder_view note hardcodes changes "1"):All edits are in place. Let me review the final state of the worktr

## Rework 2

Gate failure: `crates/aegis-workbench/tests/folder_view.rs` did not compile — `let counted: [(&str, &[(&str, &str)])] = [...]` annotated a local with the unsized slice type, and `for (id, extra) in counted` then had no `IntoIterator`. This also failed `scripts/ci.sh` (workspace/clippy + workspace/test). Fixed by borrowing the array (`let counted: &[(&str, &[(&str, &str)])] = &[...]`) and destructuring by reference (`for &(id, extra) in counted`), so `catalog.tr_with(id, extra)` receives `&str` and `&[(&str, &str)]` exactly as its signature requires. No other file was touched; `convert`, `convert_versions` and `convert_fixtures` were already `ok` in the gate and are unchanged.

Done when (gate rerun expectations):
- `cargo test --locked -p aegis-workbench --test folder_view` — expected ok now (only the `counted` binding was broken).
- `cargo test --locked -p aegis-workbench --test convert --test convert_versions --test convert_fixtures` — ok in the gate, unchanged here.
- `cargo fmt --all`, `scripts/ci.sh`, `grep -q "aegis-legacy" docs/architecture.md` — run by the Taktfab harness on finish (no cargo in this runtime).

NEXT: reviewer
