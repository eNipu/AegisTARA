# Build 203a

Commit: 36fe8e6 Keep named project versions in an embedded git history with baselines and methodology identity (203a)

Files:
- Cargo.toml (gix =0.91.0, default-features off, sha1, with the D5 comment)
- Cargo.lock (cargo added gix and its crates)
- crates/aegis-client/Cargo.toml (gix.workspace = true)
- crates/aegis-client/src/lib.rs (pub mod versions)
- crates/aegis-client/src/versions.rs (new)
- crates/aegis-client/tests/versions.rs (new, 7 tests)

Done when:
1. `cargo test --locked -p aegis-client --test versions`: 7 passed.
2. `cargo test --locked -p aegis-client --test folder`: 15 passed.
3. `scripts/deny.sh licenses bans sources`: exit 0, with no deny.toml change.
4. `! grep -q "std::process" crates/aegis-client/src/versions.rs`: exit 0.
Also: `cargo fmt --all` made no changes and `scripts/ci.sh crates/aegis-client` passed fmt, clippy and test.

Notes:
- Size: 596 counted lines (versions.rs 592, Cargo.toml 2, client Cargo.toml 1, lib.rs 1). The cap is 600. The first draft was 676 lines. I cut it to fit with real simplifications and no `rustfmt::skip`: the identity keys are one `KEYS` array, the tree walk is one recursive private method (`walk`, 7 parameters counting self), `signer` uses `str::replace`, and the fields of the error variants have no doc lines. Every variant still has its doc.
- `save` with too many files returns `TooLarge { id: "" }`, because no version id exists yet.
- In `list`, a commit object over 64 KiB is never decoded. Its name and author are `""`, its `saved_ms` is 0 and its identity is `None`.
- `parse_identity` reads the lines of `body.trim_end()`. An unknown key, a repeated key, a line without `": "` or a value outside 1..=256 chars gives `None`.
- `baselines()` skips symbolic tag refs (`try_id`), missing objects, non-tag objects, tags over 64 KiB, tags that do not decode and tags whose target is not a commit. The target comes from `decoded.target()`.
- In `VersionError`, ids are shown cut to 12 chars through `short(.id)`. The field keeps the full 40-hex id. An unknown id from the caller is stored cut to 256 chars.
- `commit_id` uses `try_find_header`, so a missing object gives `UnknownVersion`, not `Git`.
- In the tests, `std::process::id()` appears only in tests/versions.rs, for temp folder names. The limits test also checks that a tree exactly 6 deep still reads. That shows the depth guard is the one refusing the 8-deep tree (L09).

## Rework 1

Commit: 5234811 Count every folder and file a version tree visits so a reused subtree cannot hang a read (203a)

Files: crates/aegis-client/src/versions.rs, crates/aegis-client/tests/versions.rs

Review finding (walk counted only blobs): fixed.
- `walk` now carries `seen: &mut (u64, usize)` (bytes, entries) in place of `total`, so it still has 7 parameters.
- A new private `count(seen, size) -> Option<String>` adds one entry and its bytes. It returns the limit passed: bytes over `MAX_PROJECT_FILE_BYTES`, or entries over `2 * MAX_WORKSPACE_FILES`.
- At the top of each `walk` call, after the depth check, the tree's header size is counted (`find_header`) before `find_tree` loads it. Every folder visit, the root included, counts as one entry, and its tree bytes count toward the same 64 MiB total as the files. So a reused subtree counts each time it appears, and no tree is loaded once the total is over. Blobs go through `count` as before: the per-file 16 MiB check, then `count`, then the `MAX_WORKSPACE_FILES` check.
- Test: `history_limits_hold` has a new case. It writes one empty subtree reused 100 times per level, 4 levels deep (10^8 folders to visit, no files), with `repo.write_object(gix::objs::Tree { .. })`. `files` returns `TooLarge` and the message names "entries", which shows the entry cap stopped it and not the byte cap. The list count is now 5.
- Size: versions.rs is still 592 counted lines, 596 in total (cap 600). To make room I tightened code with no change in behaviour: `mark_baseline` checks a taken name with `into_values().flatten().any(..)`, the tag name uses `short(..)` (12 chars, the same as `&hex[..SHOWN_ID_CHARS]`), the baseline sort uses `for_each`, and `list` checks the header size inline.
- Not changed: the `list` memory note (gix loads each commit during the ancestor walk) and the repo-local config/alternates note. The review raised these as risks, not findings to fix.

Done when (rerun):
1. `cargo test --locked -p aegis-client --test versions`: 7 passed.
2. `cargo test --locked -p aegis-client --test folder`: 15 passed.
3. `scripts/deny.sh licenses bans sources`: exit 0.
4. `! grep -q "std::process" crates/aegis-client/src/versions.rs`: exit 0.
Also: `cargo fmt --all` was run, and `scripts/ci.sh crates/aegis-client` passed fmt, clippy and test.

NEXT: reviewer
