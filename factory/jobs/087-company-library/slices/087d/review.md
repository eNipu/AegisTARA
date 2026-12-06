VERDICT: PASS
## For the owner
What changed: Added `aegis_client::company_library` to snapshot selected tree branches into portable drafts with derived facets, rank approved company library rows locally against those facets, and validate/fill company template packs for the existing insert flow. Added the four authenticated `Connection` RPC wrappers (`list_company_library`, `get_company_library_item`, `create_company_library_draft`, `set_company_library_state`) and appended flattened plain-text sources to `origin_note` for company packs. Added integration tests covering drafts, caps, ranking, envelope validation, slot binding, attribution, and undo.
Look at:
- `crates/aegis-client/src/company_library.rs:86-201` — bounded branch snapshot, shared-link/DAG rejection, facet derivation, and template-vs-base kind inference.
- `crates/aegis-client/src/company_library.rs:230-320` — deterministic local ranking (`rank_suggestions`) and bounded server-pack decoding and slot binding (`decode_company_pack`, `filled_company_pack`).
- `crates/aegis-client/src/library.rs:366-369` — company-only `Sources:` suffix on `origin_note`, leaving built-in packs unchanged.
Risk: Low. The `Connection` RPC wrappers are thin pass-throughs to generated tonic methods (with `write_request` on the two writes) and are compile-checked here rather than exercised over a live RPC transport; they will be exercised end-to-end in 087e. All local logic (branch capture, exact 256-node/32-level/8-facet caps, deterministic ranking, canonical envelope rejection, slot binding, origin note, and single-step undo equality) is covered by `cargo test --locked -p aegis-client --test company_library` and `library_insert`, both passing in the gate.
View: git -C factory/worktrees/087-company-library diff 60fe846d2699f7c86eee13de94c1639682f091e6..HEAD
## Findings
None.
## Lesson
none
NEXT: human
