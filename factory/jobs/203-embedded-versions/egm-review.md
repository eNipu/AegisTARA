# EGM review: 203-embedded-versions

## egm-codebase-details

Lean Tier 2 audit (grep plus short reads) of `spec.md`, `plan.json` and `prompts/203a.md` to `203e.md` against master at `6cf6a6f`.

### Defects

1. **BLOCKING** (203c step 8, locales): `cmd-show-versions` and `cmd-show-versions-tip` are placed "after `cmd-show-figures-tip`" and are also the first two items of the list "in the job 203 block". If a builder writes both, each catalog has a duplicate message id. `FluentBundle::add_resource` returns an error for an overriding id, and `Catalog::load` (`crates/aegis-client/src/i18n.rs` 139-141) calls `.expect("the bundled Fluent catalog loads")`, so every catalog load panics in all three languages. Fix: put the two `cmd-` keys only after `cmd-show-figures-tip` (en line 249, and the same place in ja and pseudo), and take them out of the job 203 block list.
2. **NOTE** (203a step 2): "`pub mod versions;` after `pub mod view;` (keep the list sorted)" contradicts itself, because `versions` sorts before `view`. The sorted place is after `pub mod updates;` (`crates/aegis-client/src/lib.rs` line 58). The 203b placement (`timeline` after `pub mod time;`, line 51) is correct.
3. **NOTE** (203a Read first): the licence allow list in `deny.toml` is lines 9-27 (allow at 10-19, `exceptions` at 29), not 13-50. `[bans]` is at 83: `multiple-versions = "warn"`, and the `deny` list (95-115) does not name gix or any gix-* crate. `[sources]` (122-124) allows crates.io only. So `scripts/deny.sh licenses bans sources` should pass. Only `licenses` was run by the planner.
4. **NOTE** (203a tests): `Project::apply(&mut self, op: Op)` returns `Result<Op, ModelError>` (`crates/aegis-model/src/project.rs` 8477), so the test must handle that result. `WorkspaceFolder::open(root, Arc<Methodology>)` returns `Result<(Self, Project), FolderError>` (`folder.rs` 180-183), so "its project" means the tuple's second item.
5. **NOTE** (203e test): `Workbench::hosted_status()` returns `Option<HostedStatus>` (`crates/aegis-workbench/src/app/hosted.rs` 421), so the test needs `hosted_status().map(|s| s.pending)` and `.map(|s| s.confirmed_seq)`, not `hosted_status().pending`. `HostedStatus` is in `aegis_client::hosted` (`crates/aegis-client/src/hosted.rs` 13), with `pending: usize` and `confirmed_seq: u64`.
6. **NOTE** (203b step 3, reuse): `compare_with` already finds the baseline row in `open.baselines` by id (`session.rs` 3395-3399). The identity check should reuse that lookup rather than add a second search.
7. **NOTE** (203c and 203d tests, reuse): `folder_view.rs` already has `saved(project) -> Vec<u8>` (lines 38-42, the `Project::save` bytes; `Project::save<W: Write>` is in `crates/aegis-model/src/store/snapshot.rs` 1195) and `answer(cx, button)` (lines 290-293, `simulate_prompt_answer` then `run_until_parked`). The `versions_view.rs` harness should copy these two helpers rather than write new ones for `bytes_v1` and the restore prompt.

### Checked and correct

- **gix 0.91.0** is already in the local cargo registry, so the lock update works offline. Its `sha1` feature exists.
- **gix calls in 203a:** these are all public and not behind a feature: `gix::open::Options::isolated` (`open/options.rs` 38), `ThreadSafeRepository::init_opts`, `open_opts`, `write_blob`, `edit_tree`, `find_header`, `find_tag`, `tag`, `commit_as`, `head_id`, `references`, and `Id::ancestors`.
- **Process use:** `gix-command` is an optional dependency and is not enabled by `sha1`.
- **Folder files:** `WorkspaceFolder` skips names that start with `.` in `create` (232), `sweep` (597) and `collect` through `skipped` (623-625). `save` removes stale files through `removed` in `save_inner`, so writing an older version on restore leaves no files behind.
- **Model API (203a):**
  - `WorkspaceFile { path, bytes }` is at `workspace.rs` 21-26.
  - `to_workspace_files` is at 136.
  - `from_workspace_files<'a, I: IntoIterator<Item = (&'a str, &'a [u8])>>` is at 498.
  - `ENGINE_VERSION` is at `aegis-model` lib.rs 267. `ENGINE_SEMANTICS_VERSION` is re-exported at 279.
  - The `MAX_*` constants and `WorkspaceFile` are re-exported at 343-344.
  - `pack_digest`, `key` and `version` are at 1662, 2256 and 2271.
  - `Methodology::iso21434_r155()` is at `methodology/iso21434.rs` 51, and the key is `"iso21434-r155"`.
  - `sample_ops` is at `sample.rs` 25.
  - In the root `Cargo.toml`, `unic-langid` is at line 80. In `aegis-client/Cargo.toml`, `flate2` is at 40 and `thiserror` is at 25. `lib.rs` has `#![forbid(unsafe_code)]`.
- **Session and proto (203b):**
  - `BaselineRow` and `HistoryRow` are at `state.rs` 302-326.
  - The only `BaselineRow { .. }` literal is at `session.rs` 916, so the new fields break no other code.
  - `notice` is at 688. `CreateBaseline` (2602) is refused while `pending_batches() > 0`. `CompareWith` is at 2621-2626, `LoadHistory` at 2627, and `Page::Versions` loads baselines at 3378. `compare_with(&self)` is at 3390, and the comparison is gated on the Versions page at 3616.
  - After `BaselineCreated`, the session reloads baselines itself (`session.rs` 936).
  - `Severity::Warning` exists.
  - `BaselineInfo` fields 8-12 are as described, and the server records `methodology_digest` (`aegis-server` service, registry and store).
  - `format_ms` is at `time.rs` 37. `Catalog::load`, `tr` and `tr_with` are at `i18n.rs` 127, 155 and 168.
  - The catalogs have 810, 801 and 802 lines, and no `versions-` id exists yet.
  - The session test helpers `until`, `project_ready`, `create_and_open`, `start_editing`, `TestServer::start(Duration::ZERO)` and `server.session("alice", false)` all exist.
- **Workbench (203c-203e):**
  - In `figures_tab.rs` (603 lines): `new`, `set_state`, `defer_workbench`, `tokens`, `breadcrumb_bar`, `section_heading`, `styled_chip`, `figures_tab`, `show_figures`, `refresh_figures`, `ask_delete_figure` and `close_figures` are at the cited lines.
  - In `files.rs`: `set_read_only` (35), `read_only` (42), `refuse_read_only` (57), `folder` (83), `note` (93), `has_unsaved_changes` (100), `replace_workspace` (262, with `close_figures` at 293), `save` (321), `save_as` (346, which sets `folder` at 364 and `saved_seq` at 365), `ask` (416), and `Workspace::new(project, 0)` (257).
  - The `workbench.rs` fields `workspace`, `catalog`, `actor`, `area`, `figures`, `note`, `folder`, `name: String`, `methodology: Arc<Methodology>`, `read_only: Option<String>` and `hosted` exist. So do `now_ms` (239), `figures: None` (375), `show_tab` (974), `set_note` (1030), `changed_skipping` (1037, with `refresh_overview` at 1115), `run` (1299, with `"show-figures"` at 1435), `close_tab` (1625, with the figures branch at 1656-1660), `remove` (2563) and `apply_edit(&Edit, cx)` (1176).
  - In `mod.rs`, `mod updates;` is at 37 and `pub use updates::Updates;` is at 82. In `commands.rs`, `ShowFigures` is at 85.
  - `COMMANDS: [CommandSpec; 48]` (115) with `"show-figures"` at 163, and the test assertion at line 26 are correct. `"book-open"` exists in `icons.rs`, and `close-tab` and `undo` are commands.
  - `DiffLine.kind` is a `String`. `Comparison` derives `PartialEq`, and `comparison(base, baseline, current)` is at `pages.rs` 3808. `Workspace::new` is at 170 and `can_undo` at 263.
  - `HostedLink.session` and `.status` exist. In `pump_hosted`, `let figures` is at 134 and the return is at 147. `hosted_leaving` is at 159.
  - `ProjectView.baselines`, `.comparison` and `.history` are at `state.rs` 498-503, and `ViewModel.project` is at 552.
  - The harness helpers in `figures_view.rs` and `folder_view.rs`, and `add_asset` in `hosted_edit.rs` (143-149), are as cited.
- **Allow globs:** each `allow` list covers every file its prompt edits or creates.
- **Test targets:** every test target named in `checks` exists or is created by its slice.

## egm-implementation-readiness

Tier 2 read of `spec.md`, `plan.json` and `prompts/203a.md` to `203e.md` only. Line estimates count source, tests and the three catalogs, and use the figures tab (603 lines) as the size reference. The duplicate `cmd-show-versions` keys in 203c step 8 are already reported above as BLOCKING and are not repeated here.

### Defects

1. **BLOCKING** (203e `max_lines` 300): step 5 copies `figures_view.rs` lines 1-245 into `versions_hosted.rs`. That harness alone uses about 80% of the cap. It leaves about 55 lines for the two tests (about 70), `set_hosted_state` and the hosted render branches (about 70), the five server branches in `impl Workbench` (about 60), `hosted.rs` (2) and the locales (3). The estimate is about 450. Fix: raise the cap to about 500, or allow a shared `tests/common/` harness.
2. **BLOCKING** (203c `max_lines` 600): the new tab (struct, getters, `set_state`, a two-column render, the button bar: about 280), the `impl Workbench` block (`show_versions`, `refresh_versions`, `save_version`, `mark_baseline`, `close_versions`: about 150), about 15 lines of wiring, 14 keys in 3 catalogs (about 45), and `versions_view.rs` with an 80-line copied harness plus five tests (about 250). The estimate is about 740. Fix: raise to about 800.
3. **BLOCKING** (203a `max_lines` 600): `versions.rs` needs ten documented error variants, an identity parser, a capped recursive tree walk, the tag scan, `save`, `list`, `files` and `project` (about 420). `tests/versions.rs` has seven tests, three of which write gix commits by hand: a 16 MiB blob, a `Link` entry and an 8-deep tree (about 250). That is about 680 before `Cargo.lock`. `gix` with `default-features = false, features = ["sha1"]` still pulls in roughly 40-60 `gix-*` and support crates, which is several hundred lock lines. Fix: confirm that `factory/verify.py` does not count `Cargo.lock` (if it does, exclude it), and raise the cap to about 750.
4. **BLOCKING** (203b `max_lines` 380): `timeline.rs` has a struct with 12 documented fields and nine documented functions (about 210). `tests/timeline.rs` has four tests that build four `VersionInfo` and two 10-field `BaselineRow` literals (about 160). Add the session test (about 30), the `compare_with` gate (about 20), `state.rs` and the fill (about 17) and 8 keys in 3 catalogs (about 30). The estimate is about 470. Fix: raise to about 520.
5. **BLOCKING** (203d `max_lines` 400): the tab additions are fields, five accessors, the `why_not` text, two buttons and a comparison section (about 105). `impl Workbench` gets `compare_version`, `stop_comparing`, `refresh_comparison`, an 11-step `restore_version` and `ask_restore_version` (about 140). The locales are 12 keys in 3 catalogs (about 36), and the five tests compare bytes and store names (about 190). The estimate is about 470. Fix: raise to about 520.
6. **BLOCKING** (203b step 6, test `a_server_baseline_carries_its_identity_and_compares`): the test sends `CreateSample`, waits only for `project_ready`, and then sends `CreateBaseline("B1")`. The prompt itself says `CreateBaseline` is refused while `pending_batches() > 0`, and the sample's ops are uploaded as pending batches. The baseline can be refused, so the test may fail or be flaky. Fix: wait (`until`) for no pending batches, or for the confirmed sequence to cover the sample, before `CreateBaseline`. Name the exact view field to poll.
7. **NOTE** (203a step 4): the test name `the same files make no new version` has spaces and is not a valid Rust identifier. Use `the_same_files_make_no_new_version`.
8. **NOTE** (203a test 2): "after one more op" does not say which op or how to build it. `Op` variants are not in Read first. Say which op to use, for example by holding back the last op of `sample_ops` for the second save.
9. **NOTE** (203a test 1): `files(id)` returns git tree order. Git sorts a tree entry as if it ended in `/`, so `systems/…` and `systems.json` sort differently from plain strings. Say that both sides are sorted by path before the comparison, not just `to_workspace_files()`.
10. **NOTE** (203a `mark_baseline`): two different baseline names on the same commit within the same millisecond give the same tag name. `MustNotExist` then fails with a `Git` error instead of saving. This is acceptable, but say so in the prompt, or add a counter suffix.
11. **NOTE** (spec AC5, 203a Done when 4): the `! grep -q "std::process"` check is not in `plan.json` `checks`, so `verify.py` does not enforce it. Add it to the 203a checks, or tell the reviewer to run it.
12. **NOTE** (spec AC6, 203b step 3): the session's new refusal (a baseline with no or other methodology identity) has no test, and the session test covers only the matching case. The two refusal texts are also hard-coded English in `session.rs`, not catalog ids. Confirm that this matches how other session notices work, or state it as deliberate.
13. **NOTE** (spec AC10): the ids added in 203c-203e (`versions-empty`, `versions-save`, `versions-restore-*`, `versions-server-changes`, and others) are not covered by `every_new_message_is_translated`, and `tests/timeline.rs` is not in those slices' `allow` lists. A missing `ja` or `pseudo` id falls back to `[id]` with no failing test, unless the repo already has a catalog-parity test. Fix: name that parity test in 203c-203e, or have each view test assert its new ids for En, Ja and Pseudo.
14. **NOTE** (203b, 203e exact strings): assertions such as `status == "Confirmed by the server at change 7"` and the `format!` in 203e hold only if `Catalog` turns off Fluent's Unicode isolation marks (FSI/PDI around placeables) and formats `seq` without digit grouping. 203b's Read first covers only `i18n.rs` 152-185. Point the builder at where isolation is set, or say which form of the value (string or number) to pass to `tr_with`.
15. **NOTE** (203d test `restore_and_compare_refuse_other_methodology_content`): `VersionStore::save` returns `None` when the files equal the newest version, and then no row exists. Say that this version is written into a folder that has no earlier version, or after an edit.
16. **NOTE** (203e test 1): `seq = hosted_status().confirmed_seq` is read after the baseline appears. It equals the row's `seq` only if creating a baseline does not advance the confirmed sequence. Say so, or read `seq` once pending reaches 0 and before `mark_baseline`.
17. **NOTE** (203c step 4, `save_version`): "Then `refresh_versions`" comes after the early returns, so the prompt does not say which paths refresh. State that it runs after every store call, whether the result is `Some`, `None` or an error, before returning.
18. **NOTE** (spec Decisions, Save As): "Save As into a new folder starts that folder's own empty history" is wired in 203c step 6 but has no test. Optional: one assertion in `versions_view.rs` that the tab shows no rows after `save_as`.

## Planner fixes

Caps: `factory/verify.py` line 26 (`NOT_COUNTED`) excludes `*/tests/*`, fixtures, docs and `*Cargo.lock` from `max_lines`. The size findings below counted test files and the lock file. Re-estimated without them, every cap already holds a margin of about a third, so no cap changes. This rule is now also recorded in spec Decisions.

codebase-details:
1. BLOCKING, fixed: 203c step 8 now adds `cmd-show-versions` and `-tip` exactly once, after `cmd-show-figures-tip`, and only `versions-*` ids go in the job 203 block. The step also warns that a duplicate id makes `Catalog::load` panic.
2. NOTE, fixed: 203a step 2 now says `pub mod versions;` goes after `pub mod updates;` (line 58) and before `pub mod view;`.
3. NOTE, fixed: 203a Read first now cites `deny.toml` 9-30 (allow at 10-19, exceptions at 29), `[bans]` at 83 with its deny list at 95-115, and `[sources]` at 122-124.
4. NOTE, fixed: 203a now states that `Project::apply` returns `Result<Op, ModelError>` and that tests use `?`. It also states that `WorkspaceFolder::open` returns a `(WorkspaceFolder, Project)` tuple and that the test compares the second item.
5. NOTE, fixed: 203e Read first gives `hosted_status() -> Option<HostedStatus>` (`aegis_client::hosted`, `pending: usize`, `confirmed_seq: u64`). The test now uses `.map(|s| s.pending) == Some(0)` and `.map(|s| s.confirmed_seq).expect(..)`.
6. NOTE, fixed: 203b step 3 reuses the existing `open.baselines.iter().find(..)` lookup (3395-3399) for both the name and the identity.
7. NOTE, fixed: the 203c harness reuses `saved()` (folder_view 38-42). 203d copies `answer()` (folder_view 290-293) and uses `saved()` for `bytes_v1` and the byte comparisons, in place of figures_view 341-344.

implementation-readiness:
1. BLOCKING (203e cap 300), no change: the ~245-line copied harness and the tests are in `tests/` and are not counted. The counted part (render branches, server branches, `hosted.rs`, locales) is about 135 lines.
2. BLOCKING (203c cap 600), no change: excluding `versions_view.rs`, the counted part is about 490 lines. 600 is the per-slice maximum.
3. BLOCKING (203a cap 600), no change: neither `Cargo.lock` nor `tests/versions.rs` is counted. The counted part is `versions.rs` (about 420 lines) plus 3 `Cargo.toml` lines.
4. BLOCKING (203b cap 380), no change: excluding `tests/timeline.rs` and `tests/session.rs`, the counted part is about 280 lines.
5. BLOCKING (203d cap 400), no change: excluding the tests, the counted part is about 280 lines.
6. BLOCKING, fixed: the 203b session test now waits until `p.sync == SyncView::Synced && p.confirmed_seq == SAMPLE_OPS` (const at `tests/session.rs` 28) before it sends `CreateBaseline`.
7. NOTE, fixed: the test is renamed `the_same_files_make_no_new_version`.
8. NOTE, fixed: 203a test 2 holds back the last op of `sample_ops` (`split_last`), saves, then applies that op for the second version. The test expects names `["two", "one"]`.
9. NOTE, fixed: 203a test 1 sorts both sides by path. `files` documents that it returns git tree order, which is not plain string order.
10. NOTE, fixed: 203a `mark_baseline` says that a tag-name collision in the same millisecond is accepted as a `Git` error and that no counter is added. Recorded in spec Decisions.
11. NOTE, fixed: `! grep -q "std::process" crates/aegis-client/src/versions.rs` is added to the 203a `checks` in `plan.json` and to its Before you commit list (verify.py runs checks with `shell=True`).
12. NOTE, fixed (stated as deliberate): 203b step 3 and spec Decisions now say that the refusal texts are plain English like every other session notice (session.rs 1021, 1058, 2606). They also say the refusal has no session test because the test server always records the identity, and that the rule is tested on rows in `tests/timeline.rs`.
13. NOTE, fixed: there is no catalog-parity test in the repo. 203c adds `every_new_message_is_translated` with `NEW_IDS` to `versions_view.rs`, and 203d appends its 12 ids. 203e adds the same test to `versions_hosted.rs`. Spec AC10 now names these tests.
14. NOTE, fixed: 203b Read first now says that `tr_with` takes `&str` values (numbers go in as `n.to_string()`, so no digit grouping) and strips the U+2068/U+2069 isolation marks (`i18n.rs` 160-185).
15. NOTE, fixed: 203d `restore_and_compare_refuse_other_methodology_content` writes that version into a fresh folder with no history and expects `Some`.
16. NOTE, fixed: 203e reads `seq` once pending reaches 0 and before `mark_baseline`.
17. NOTE, fixed: 203c `save_version` now says that `refresh_versions` runs after every store call (`Some`, `None` or an error) before returning, and that the early refusals do not refresh.
18. NOTE, fixed: 203c `saving_unchanged_adds_nothing` now ends with a `save_as` into a new folder and asserts that the tab has no rows.
