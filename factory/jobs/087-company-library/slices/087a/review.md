VERDICT: PASS
## For the owner
What changed: Adds `aegis_model::library::company` (pack wrapping, slot-key parsing, one-pass slot binding, size/slot/facet caps).
Adds the `ProjectStore` company-item methods (create/list/get/transition) with unsupported-store defaults, a memory implementation and a PostgreSQL implementation with migration 009.
Capacity (128) is enforced under one mutex (memory) or a per-org advisory lock (PostgreSQL); lifecycle is Draft→Approved→Deprecated by compare-and-set.
Look at: `crates/aegis-server/src/store/postgres.rs` `create_company_item` (advisory lock, count, insert; never run against a database here); `crates/aegis-server/src/store/company_library.rs` `validate_pack` (re-derives the pack via `make_pack` and compares it with the summary); `crates/aegis-model/src/library/company.rs` `label_slots` (hand-rolled `{{ }}` parsing).
Risk: PostgreSQL SQL and the two-org/restart/concurrent-create tests were NOT executed. `AEGIS_TEST_DATABASE_URL` is unset, the harness skipped, and the gate "ok" for that command means only that it compiled. Memory and model behaviour are covered by tests that fail if the code is removed: byte limit exact and +1, concurrent create at 127 of 128, concurrent Draft→Approved race, skip/stale/reverse transitions, slot syntax and value rejections. Reading the SQL found no defect: org predicates are in every query, the primary key is `(org_id, item_id)`, there is no FK from the source project, and the pack size has a CHECK plus a length check before decode.
View: git -C factory/worktrees/087-company-library diff 20f0f7c187e320c2b955b92657f438e59c07550a..HEAD
## Findings
- none blocking.
- Info: `get_company_item` in `MemoryStore` skips `validate_pack`. This is fine because create validates, and it is not a defect.
## Lesson
none
NEXT: human — run `cargo test --locked -p aegis-server --test postgres company_library` with `AEGIS_TEST_DATABASE_URL` set before merge. Done-when 3 is unproven until then.
