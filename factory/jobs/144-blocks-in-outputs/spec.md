## Open questions

- **Answered 2026-12-03 (Owner):** Wait for job `087-company-library` to land first, then wire slice `144b` directly to `087`'s authorized company draft writer and browser.
- Recommended answer — land job 087 first and use its authorized company draft writer and browser. Which landed endpoint, capability, and screen should receive the explicit fragment copy? The current tree drawer reads the demo pack and exposes insertion only. Confirm the destination, write authorization and test entry point, then refresh slice 144b's paths, line ranges and gate before starting the session. Guessing would risk exposing project content or bypassing the publishing workflow.

## Title

Save a shared fragment to the library

## Design Reference

- `docs/requirements.md` lines 216–220 (BLK-01 to BLK-05) and 263–266 (LIB-05 to LIB-08, job 087).
- `docs/decisions.md` D14 and D29 (explicit copy, suggested ratings by choice, publish permissions).
- `docs/engineering-standards.md` sections 1–2 (P7 and interaction budgets).
- Existing entry points are `crates/aegis-client/src/library.rs`, `crates/aegis-model/src/library.rs`, and `crates/aegis-workbench/src/app/tree_tab.rs` with `crates/aegis-workbench/src/app/workbench.rs`. Job 142 supplies the project fragment role and references.

## Problem & Goal

A consultant can share a fragment inside one project but needs an explicit way to reuse it in another. Saving a portable copy as a draft avoids rebuilding a reviewed structure while leaving publication under the company library's existing controls. The existing browser makes the copy discoverable and insertable without a second catalog. Keeping references local to the project lets each new use adapt independently.

## Acceptance Criteria

1. A fragment becomes a detached `ItemKind::Fragment` with its root name, gate kinds, ordered children, expanded nested fragments, and shared-step names and attack types. A shared DAG descendant is copied once per path. Save direct feasibility only by explicit opt-in as a methodology key. Check literal expected shapes and key values with `cargo test --locked -p aegis-client --test fragment_library`.
2. Non-fragments, missing sources, invalid item shapes, and expanded copies over 256 nodes or 32 levels fail without producing an item. Exact-limit cases pass. Conversion leaves the source snapshot byte-identical. Check with `cargo test --locked -p aegis-client --test fragment_library`.
3. With the authorized job 087 destination available, the fragment action explicitly saves one draft and the same browser can find and preview it after reopen. Inserting a visible item through the existing library flow creates an independent copy with an origin note and follows the existing rating opt-in and review marks. Check with `cargo test --locked -p aegis-workbench --test fragment_library_view`.
4. An unavailable or forbidden destination, a stale source, or a failed save produces no success state or added browser row. One in-flight action cannot submit twice. Successful or failed saves leave project content and undo history intact. Check with `cargo test --locked -p aegis-workbench --test fragment_library_view`.

## Out of scope

Report, XLSX and outline work delivered on 2026-11-28. Company library storage, lifecycle and publish policy belong to job 087. Snapshot and library schema changes, project edit operations, template generation, and background saving are outside this job.

## Decisions

- Export root text as the draft name and use a fresh item ID per explicit save, so equal names never silently merge.
- Keep only portable fields supported by the existing library item. Omit factor ratings, derived feasibility, assumptions, conditions, mitigations, via links, project IDs and internal provenance. The save UI discloses the copy's scope because these fields depend on the source project.
- Preserve the ordered structure by expanding reachable references and DAG occurrences under the existing library limits, so the resulting draft works through the current copy and insert flow.
