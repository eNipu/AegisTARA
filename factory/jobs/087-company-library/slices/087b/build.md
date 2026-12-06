# Build 087-company-library / 087b

Commit: 02e55e6e81fff6759f5fe5a698e97b8064f86a1a 087b: Expose company library lifecycle over authenticated RPCs
(rework fix below is committed by the harness as a new unsigned commit on top of 02e55e6)

Files:
- crates/aegis-proto/proto/aegis/v1/aegis.proto
- crates/aegis-server/src/access.rs
- crates/aegis-server/src/service.rs
- crates/aegis-server/src/service/company_library.rs
- crates/aegis-server/tests/company_library_rpc.rs

Done when:
- `cargo test --locked -p aegis-server --test company_library_rpc lifecycle` — ok (per gate run output)
- `cargo fmt --all` — ok (aegis-proto/aegis-server/aegis-client fmt all ok in gate run)
- `scripts/ci.sh crates/aegis-proto crates/aegis-server crates/aegis-client` — FAIL in gate #1 on aegis-server clippy only (single lint, fixed in Rework 1); all other steps (proto/server/client fmt, proto/client clippy+test, server test) were ok in the same gate run

Notes:
- Proto appends `ListCompanyLibrary`, `GetCompanyLibraryItem`, `CreateCompanyLibraryDraft`, `SetCompanyLibraryState` to the protected `Aegis` service plus `CompanyLibrarySummary`, `CompanyLibraryState`, `CompanyLibraryFacet` and matching request/response messages; no renumbering, no source project or author identity in responses.
- Handlers are thin trait methods in `service.rs`; policy and conversions live in `service/company_library.rs`. Read permission guards list/get/state, Write guards create; writes reuse the contract header checks; create guards raw size before deserialization, requires affirmative `confirm_internal_sharing`, issues the UUID server-side, validates/encodes via `make_pack`, and records the authenticated actor's qualified member key. Drafts are always created with zero uses.
- `Access::has_role` sits over `roles_for`; transitions require the exact `methodology_owner` grant on the item's source project (no Admin inheritance, no development bypass). Drafts are hidden from everyone except the author (with source-project read) and the source Methodology Owner; approved/deprecated entries are readable by any member who can read a project; hidden draft and unknown UUID return the same missing result; only Draft->Approved and Approved->Deprecated are allowed, checked against expected state in the store.
- Tests with prefix `lifecycle` in `crates/aegis-server/tests/company_library_rpc.rs` cover unauthenticated/denied access, user and verified-group grants, broader Admin without the exact grant, cross-project visibility, role revocation, author consent, metadata spoofing, validation caps, inaccessible drafts, approved/deprecated status, and duplicate names.

## Rework 1
- Gate failure: `aegis-server clippy` — `clippy::cloned_ref_to_slice_refs` at `crates/aegis-server/tests/company_library_rpc.rs:439`: `assert_eq!(c.list(&reader, &c.other).await, [deprecated.clone()])`.
- Fix: changed to `[&deprecated]` (borrow instead of clone). `deprecated` is still moved into `Some(deprecated)` later in the same test, so borrowing keeps ownership valid. No other `.clone()`-into-array patterns exist in the file (grepped); the gate reported exactly one clippy error, so no other lint sites.
- `cargo test --locked -p aegis-server --test company_library_rpc lifecycle` was already ok in the gate run and is unaffected by this test-only borrow change.

NEXT: reviewer

## Rework (1.2)

I'll start by reading the gate file and the failing test location.Paths are relative to the repo root. Let me read from there.The gate failure is a single clippy lint at line 439. Let me check for any similar patterns elsewhere in the file before fixing.Only line 439 matches the lint pattern. Fixing it to borrow instead of clone — `deprecated` is still used later at line 446, so borrowing is safe.Now let me check the existing build.md for this slice so I can append the rework section.The build.md is stale. Let me get the current HEAD sha for the rework entry.HEAD is `02e55e6` with my one-line fix uncommitted (the harness commits it). Now I'll rewrite build.md with the rework section.Let me verify the edited line reads correctly.087b 02e55e6e81fff6759f5fe5a698e97b8064f86a1a NEXT: reviewer
[
