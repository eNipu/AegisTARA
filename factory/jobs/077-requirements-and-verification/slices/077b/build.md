# Build 077-requirements-and-verification / 077b

Commit: 75fb2cf 077b: Edit requirements and verification details in Traceability
(rework fix applied on top as a new unsigned commit created by the harness)
Files:
- crates/aegis-workbench/src/app/trace_tab.rs
- crates/aegis-workbench/src/app/requirements_editor.rs
- crates/aegis-workbench/tests/v3_workbench_ui.rs
- crates/aegis-client/locales/en/main.ftl
- crates/aegis-client/locales/ja/main.ftl
- crates/aegis-client/locales/pseudo/main.ftl

Done when:
- `cargo fmt --all` — run by the Taktfab harness on commit; ok in gate #1 (aegis-workbench fmt passed).
- `scripts/ci.sh crates/aegis-client crates/aegis-workbench` — gate #1: aegis-client
  fmt/clippy/test ok, aegis-workbench fmt ok; aegis-workbench clippy/test FAILED on one
  compile error (see Rework 1). Re-run by the harness after the fix.
- `cargo test --locked -p aegis-workbench --test v3_workbench_ui requirement_editor_fields`
  — gate #1: failed to compile for the same single error; fixed in Rework 1, re-run by the harness.

Notes: the requirements/verification record editor (Requirements mode in the Traceability
tab) is implemented as a child entity of TraceTab that observes the Workbench and submits
through `Workbench::apply_edit`; both record kinds, multiline description, item allocation,
pack-translated method/result choices with stored keys, free-text fallback for an empty
pack, legacy value preservation, cancel and read-only rejection are covered by the
`requirement_editor_fields_*` tests. In this Taktfab harness cargo/ci.sh cannot be run
directly; the harness formats, commits and verifies automatically.

## Rework 1
Gate #1 failure: `no method named write_pack found for struct aegis_model::Methodology`
at crates/aegis-workbench/tests/v3_workbench_ui.rs:3018. `write_pack` exists only on
`MethodologyDef` (crates/aegis-model/src/methodology/pack.rs:1166); `Methodology` exposes
the built-in pack text via `Methodology::iso21434_r155_pack()` (iso21434.rs:69), whose doc
test round-trips it through `Methodology::read_pack`. Fix: the fixture now parses that
string directly —
`serde_json::from_str(Methodology::iso21434_r155_pack())` — instead of serializing a
`Methodology`. The fixture edits stay correct: `verification_methods`,
`verification_results` and `translations` are top-level fields of the wire `methodology`
object (`DefWire` in pack.rs), absent from the built-in pack only because empty
vocabularies are skipped at serialization, and empty verification vocabularies are valid
(no `Methodology::new` rule requires them), so the free-text arm still exercises an
empty pack. rustc reported this as the only error across all targets, so the library
code (trace_tab.rs, requirements_editor.rs) type-checked clean in gate #1.
NEXT: reviewer

## Rework (1.2)

I'll start by examining the failing test code and finding the correct Methodology API for serializing a pack.`write_pack` is used inside methodology/mod.rs at line 1433 but on a different type. Let me find its definition and the public serialization API.`write_pack` is on `MethodologyDef`, not `Methodology`. Let me check how to get the def from a `Methodology` and how existing tests build fixture packs.Found it — `Methodology::iso21434_r155_pack()` returns the pack JSON directly (used in `misuse_cases_view.rs:24`). Let me verify its signature and check the current build.md and gate state.Now let me verify `iso21434_r155_pack()` returns the wire-format pack text and that the keys the test manipulates exist in it.The wire layout nests these fields. Let me check which wire struct holds `verif
