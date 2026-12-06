# Build 076-external-refs-and-trace-links / 076b

Commit: abc2757 Fix cloned-ref-to-slice-refs clippy lint in external reference tests (076b)

Files (this rework commit):
- crates/aegis-workbench/tests/external_refs_editor.rs

Full slice file set (from e220ca0 and c461109):
- crates/aegis-client/locales/en/main.ftl
- crates/aegis-client/locales/ja/main.ftl
- crates/aegis-client/locales/pseudo/main.ftl
- crates/aegis-client/src/traceability.rs
- crates/aegis-workbench/src/app/external_refs_editor.rs
- crates/aegis-workbench/src/app/mod.rs
- crates/aegis-workbench/src/app/trace_tab.rs
- crates/aegis-workbench/src/app/trace_targets.rs
- crates/aegis-workbench/tests/external_refs_editor.rs

Done when:
- `cargo fmt --all` — ok, no changes needed
- `scripts/ci.sh crates/aegis-client crates/aegis-workbench` — all steps passed in 2 crate(s) (fmt, clippy, test for both crates)
- `cargo test --locked -p aegis-workbench --test external_refs_editor` — ok, 2 passed; 0 failed

## Rework 1

Gate #1 failed on `scripts/ci.sh crates/aegis-client crates/aegis-workbench`: aegis-workbench clippy
rejected `crates/aegis-workbench/tests/external_refs_editor.rs:402` with
`clippy::cloned-ref-to-slice-refs` for `[concurrent.clone()]` compared against the
`&[ExternalRef]` slice returned by `project().external_refs(...)`.

Fix: replaced `[concurrent.clone()]` with `std::slice::from_ref(&concurrent)`, which compares
slice to slice without cloning. (`[&concurrent]` does not compile here: `ExternalRef` has no
`PartialEq<&ExternalRef>` impl, so the reference-wrapped array form was rejected by rustc.)

Re-ran all pre-commit commands from the worktree root with
`CARGO_TARGET_DIR="$(git rev-parse --git-common-dir)/../target"`: `cargo fmt --all`,
`scripts/ci.sh crates/aegis-client crates/aegis-workbench`, and
`cargo test --locked -p aegis-workbench --test external_refs_editor` — all pass.
New commit abc2757 added on top of c461109 (no amend).

Notes: no other gate items; the 849-line diff warning is unchanged from the previous round and
is within the hard ceiling.

NEXT: reviewer

## Rework (1.2)

I'll start by reading the failing test file region and the gate details.The gate failure is a single clippy lint: `[concurrent.clone()]` compared against a slice. Let me check for any similar patterns in the file, then fix.Now let me verify the fix compiles and passes clippy, using the shared target dir as required.Clippy is clean. Now running the full pre-commit suite: fmt, ci.sh, and the test.All checks pass. Now let me commit and update build.md. First, check the existing build.md from the previous round.076b abc2757 NEXT: reviewer
[15 tool calls]
