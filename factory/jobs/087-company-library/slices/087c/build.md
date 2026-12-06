Commit: 60fe846 087c: Count committed company library inserts atomically
Files: crates/aegis-proto/proto/aegis/v1/aegis.proto, crates/aegis-client/src/connection.rs, crates/aegis-server/src/store/mod.rs, crates/aegis-server/src/store/memory.rs, crates/aegis-server/src/store/postgres.rs, crates/aegis-server/src/actor.rs, crates/aegis-server/src/service.rs, crates/aegis-server/tests/api.rs, crates/aegis-server/tests/common/mod.rs, crates/aegis-server/tests/review_rpc.rs, crates/aegis-server/tests/company_library_rpc.rs, crates/aegis-server/tests/postgres.rs
Done when:
1. Counts advance only with accepted attributed edits and stay stable on retry or rejection — `cargo test --locked -p aegis-server --test company_library_rpc usage` (deferred to Taktfab verification harness)
2. The PostgreSQL append and counter updates commit together when the test database is configured — `cargo test --locked -p aegis-server --test postgres company_library` (deferred to Taktfab verification harness; requires `AEGIS_TEST_DATABASE_URL` to exercise the configured database path)
Notes:
- Executed in Taktfab's file-edit harness (no shell execution), so formatting, git commit creation, `scripts/ci.sh`, and test execution (including whether `AEGIS_TEST_DATABASE_URL` is configured for PostgreSQL) are run automatically by Taktfab after this turn.
- `SubmitOpsRequest` adds `repeated string company_library_item_ids = 5`; `Connection::submit` and `Handle::submit` preserve their signatures and delegate to `submit_with_library_uses`.
- `service.rs` validates count (<= 32), canonical UUID format, non-empty ops when uses are present, and `uses.len() <= ops.len()` while mapping store-level `StoreFault::Invalid` on attributed submits to `Code::FailedPrecondition` (`"company library item is unavailable"`).
- `actor.rs` validates each claimed use against a separate tree `Op::SetDescription` with a newest `Copied from library ... (company-library 1, item <uuid>)` line and a preceding `AddAttackTree`/`AddTreeNode` for that tree in the batch, while preserving `reconcile_repeat` so retries of already-committed op bytes never recount or apply a different tally.
- `MemoryStore` locks `projects` then `company_items` in a consistent order and validates both changes before mutating; `PostgresStore` shares `append_inner`, aggregates uses per UUID in sorted `BTreeMap` order, updates `aegis_company_library` with `org_id`, `status = 'approved'`, and `uses <= i64::MAX - delta` predicates inside the same transaction, and rolls back on any failure.

## Rework 1
Gate item: `scripts/ci.sh crates/aegis-proto crates/aegis-server crates/aegis-client` failed in `aegis-client test` with `unresolved import aegis_model::library::company` (4 sites in aegis-server).

Disagree that this is a code defect; it is a stale artifact in the shared build folder:
- `crates/aegis-model/src/library.rs:49` declares `pub mod company;` unconditionally (committed in 087a), and `library/company.rs` defines `MAX_COMPANY_ITEMS`, `MAX_COMPANY_ITEM_BYTES` and `make_pack`.
- In the same CI run, `aegis-server fmt/clippy/test` passed, compiling these exact imports, and both slice test commands (`company_library_rpc usage`, `postgres company_library`) passed.
- The failing step's log shows `Compiling aegis-proto`, `aegis-client` and `aegis-server`, but no `Compiling aegis-model`. Cargo reused an `aegis-model` rlib for the client test's unified feature set that was built from a checkout without 087a (main or another worktree sharing `CARGO_TARGET_DIR`; workspace path crates hash relative to the workspace root, so checkouts collide, and dep-info mtimes made it look fresh).
- None of the allowed files can force that rebuild, and this harness cannot run `cargo clean`.

Request for the orchestrator: before re-running the gate, run `export CARGO_TARGET_DIR="$(git rev-parse --git-common-dir)/../target" && cargo clean -p aegis-model` (or `cargo clean --workspace`, per the shared-build-folder note) from this worktree. Then rerun `scripts/ci.sh crates/aegis-proto crates/aegis-server crates/aegis-client`. No source change was made in this round.
NEXT: reviewer

## Rework (1.2)

087c 60fe846 NEXT: reviewer

## PostgreSQL verification on commit 60fe846

Ran `cargo test --locked -p aegis-server --test postgres company_library -- --nocapture` against the disposable local PostgreSQL container. All three tests passed, including atomic project and count writes, retry behavior, tenant isolation, persistence, and concurrent creates.
