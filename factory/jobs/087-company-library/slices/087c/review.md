VERDICT: PASS
## For the owner
What changed: Extended `SubmitOpsRequest`, `Connection`, and `ProjectHandle` with optional `company_library_item_ids` while keeping existing `submit` signatures intact. Validated attribution against preceding tree/node adds and newest origin lines in `actor.rs` without altering retry reconciliation. Added `ProjectStore::append_with_company_uses` so `MemoryStore` and `PostgresStore` commit project ops and approved-item usage increments atomically and roll back together on failure.
Look at:
- `crates/aegis-server/src/actor.rs:844-874` and `1056-1106` — attribution validation runs after decoding and after `reconcile_repeat`, so retries of committed op bytes never recount or alter tallies.
- `crates/aegis-server/src/store/postgres.rs:338-446` — shared `append_inner` aggregates uses in sorted `BTreeMap` UUID order and updates `aegis_company_library` with `org_id`, `status = 'approved'`, and `uses <= i64::MAX - delta` predicates inside the append transaction.
- `crates/aegis-server/src/service.rs:672-690` and `1506-1533` — boundary validation (32-ID cap, canonical UUIDs, non-empty ops, `uses <= ops`) and mapping `StoreFault::Invalid` on attributed submits to `FAILED_PRECONDITION`.
Risk: Low. Both the in-memory RPC suite (`company_library_rpc usage`) and the PostgreSQL suite (`postgres company_library`, including atomic commit/retry, wrong-org, deprecated/draft, sequence-fault, and `i64::MAX` overflow rollback) ran and passed against a real PostgreSQL instance.
View: git -C factory/worktrees/087-company-library diff dbb4e04a1f41d0dc9b64458a811a96afc21771ce..HEAD
## Findings
- none
## Lesson
none
NEXT: human
