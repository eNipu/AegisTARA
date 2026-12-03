Commit: b60a2b9 Silence target-match line lint and fix Postgres test requests (154a) (on top of cb21312, the slice commit)
Files:
- crates/aegis-client/src/connection.rs
- crates/aegis-model/src/lib.rs
- crates/aegis-model/src/review.rs
- crates/aegis-model/tests/review_targets.rs
- crates/aegis-proto/proto/aegis/v1/aegis.proto
- crates/aegis-server/src/actor.rs
- crates/aegis-server/src/registry.rs
- crates/aegis-server/src/service.rs
- crates/aegis-server/src/store/folder.rs
- crates/aegis-server/src/store/memory.rs
- crates/aegis-server/src/store/mod.rs
- crates/aegis-server/src/store/postgres.rs
- crates/aegis-server/tests/license.rs
- crates/aegis-server/tests/postgres.rs
- crates/aegis-server/tests/registry.rs
- crates/aegis-server/tests/review_rpc.rs
Done when:
1. Typed targets round-trip and accepted ops identify stored owners, tree/node edits and removals — `cargo test --locked -p aegis-model --test review_targets`: ok, 3 passed
2. A note becomes stale only for an accepted target edit at a later sequence, including after reload and snapshot compaction — `cargo test --locked -p aegis-server --test review_rpc`: ok, 2 passed
3. Expired licenses still permit reading and refuse writing — `cargo test --locked -p aegis-server --test license an_expired_license_refuses_review_notes_but_still_lists_them`: ok, 1 passed
4. The Postgres review fixture checks the same sequence result when its database is available — `cargo test --locked -p aegis-server --test postgres review_notes_are_kept_and_tampering_shows`: ok, 1 passed (database was available)
Notes:
- Fixed `Op::RemoveTreeNode` pattern in `crates/aegis-model/src/review.rs` to ignore `provenance` (`..`).
- Replaced map indexing with `removals.get(&tree).copied().unwrap_or(0)` in `crates/aegis-server/src/service.rs`.
- Added `crates/aegis-model/tests/review_targets.rs` covering all `ReviewTarget` variants, aliases, invalid strings, and `Op::visit_review_targets` owner/tree/node semantics.
- Extended `review_notes_are_kept_and_tampering_shows` in `crates/aegis-server/tests/postgres.rs` to verify Postgres `list_review_entries` change positions and bounded `visit_review_ops` behavior.
NEXT: reviewer

## Rework (1.2)

154a pending NEXT: reviewer
[80 tool calls]

## Rework 2

Gate failures fixed in b60a2b9:

- `aegis-model/clippy`: `Op::visit_review_targets` in `crates/aegis-model/src/review.rs` was 158 lines, over the pedantic `clippy::too_many_lines` limit of 100. Added `#[allow(clippy::too_many_lines)]`, the same attribute the repo already uses for long exhaustive matches in library code (e.g. `crates/aegis-client/src/inspector.rs:662`, `session.rs:894`), so the grouped match stays exhaustive and every op variant keeps a stored owner. The `aegis-server/clippy` and `aegis-client/clippy` failures were cascades of this single `aegis-model` compile error and cleared with it.
- `aegis-server/test` (Postgres fixture compile, 10 errors): the local `req` closure in `crates/aegis-server/tests/postgres.rs` passed the typed message straight into `common::add_contract_headers(&mut r)`, whose signature is `&mut Request<()>`, which pinned the closure to `Request<()>`. Replaced it with a generic `fn req<T>(who: &Principal, message: T) -> Request<T>` that builds a `Request::new(())` for the contract headers and copies the metadata into the real request — the same pattern as `by` in `crates/aegis-server/tests/review_rpc.rs:17` — and updated the five call sites (`acquire_lock`, two `submit_ops`, `add_review_entry`, `list_review_entries`).

Verification, all run in the worktree with `CARGO_TARGET_DIR` pointed at the main checkout's `target`:

- `cargo fmt --all` — clean
- `scripts/ci.sh crates/aegis-model crates/aegis-proto crates/aegis-server crates/aegis-client` — all 12 steps ok, "all steps passed in 4 crate(s)", exit 0
- `cargo test --locked -p aegis-model --test review_targets` — ok, 3 passed
- `cargo test --locked -p aegis-server --test review_rpc` — ok, 2 passed
- `cargo test --locked -p aegis-server --test license an_expired_license_refuses_review_notes_but_still_lists_them` — ok, 1 passed
- `cargo test --locked -p aegis-server --test postgres review_notes_are_kept_and_tampering_shows` — ok, 1 passed
NEXT: reviewer
