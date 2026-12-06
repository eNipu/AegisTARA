# Build 087-company-library / 087a

Commit: 9fa5ba8566cbdb2ca8da96e91a92503e5283748a 087a: Store and validate company library items (rework fix applied on top as a new unsigned commit by the harness)
Files:
- crates/aegis-model/src/library.rs
- crates/aegis-model/src/library/company.rs
- crates/aegis-model/tests/company_library.rs
- crates/aegis-server/src/store/mod.rs
- crates/aegis-server/src/store/company_library.rs
- crates/aegis-server/src/store/memory.rs
- crates/aegis-server/src/store/postgres.rs
- crates/aegis-server/migrations/009_company_library.sql
- crates/aegis-server/tests/postgres.rs
- crates/aegis-server/tests/company_library_store.rs

Done when:
- `cargo test --locked -p aegis-model --test company_library` — ok (gate run)
- `cargo test --locked -p aegis-server --test company_library_store` — ok (gate run; memory catalog transitions, capacity, concurrent creates/transitions)
- `cargo test --locked -p aegis-server --test postgres company_library` — ok, but `AEGIS_TEST_DATABASE_URL` is not set in this environment, so the PostgreSQL harness printed "skipping" and no database test actually ran. Restart persistence and two-org isolation are implemented in `postgres.rs` + migration `009_company_library.sql` but were not executed against a live database here.
- `cargo fmt --all` — ok (gate run)
- `scripts/ci.sh crates/aegis-model crates/aegis-server` — FAILED at gate on `aegis-model/clippy` (one `clippy::assigning_clones` error); fixed in Rework 1 below. `aegis-server/clippy` failed only because its dependency aegis-model did not compile; no aegis-server lint was reported. All other CI steps (fmt, test) were ok.

Notes:
- The only gate failure was a single clippy lint, not a logic failure; all three test commands passed at the gate.
- PostgreSQL coverage is compile-checked only; a run with a real `AEGIS_TEST_DATABASE_URL` is still advisable before merge.

## Rework 1
- gate.md item: `aegis-model/clippy` error `assigning the result of ToOwned::to_owned() may be inefficient` at `crates/aegis-model/src/library/company.rs:29` (`item.id = id.to_owned();`), with suggested fix `id.clone_into(&mut item.id)`.
- Fix: replaced the assignment with `id.clone_into(&mut item.id);` in `make_pack`. No behavior change; `id` is a `&str` and `item.id` a `String`, so `ToOwned::clone_into` applies directly.
- The `aegis-server/clippy` step in the same gate failed only as a downstream effect (aegis-model lib did not compile, so dependents failed); the gate output shows no aegis-server lint of its own. Grep over all touched files found no other field-assignment `to_owned()` patterns introduced by this slice (remaining `to_owned()` uses are struct-literal initializers or `BTreeSet::insert`, which the lint does not flag).

NEXT: reviewer

## Rework (1.2)

The gate failure is a clippy `assigning_clones` error in `company.rs:29`. Let me read the file and fix it.One clippy fix needed: `id.to_owned()` assignment → `clone_into`. Applying it now.Let me check for any other `assigning_clones`-style patterns in the files I own, then update build.md with the rework section.`AEGIS_TEST_DATABASE_URL` is unset here, so the PostgreSQL suite ran in skip mode. Now I'll write the full build.md with the rework section.087a 9fa5ba8566cbdb2ca8da96e91a92503e5283748a NEXT: reviewer
[14 tool calls]
