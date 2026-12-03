# Build 209-gpui-outputs-settings / 209a

Commit: 7085c78 209a: Render revision identity and system scope in evidence
(the rework-1 fix below is committed on top as a new unsigned commit by the harness)

Files:
- crates/aegis-model/src/store/snapshot.rs
- crates/aegis-client/src/report/mod.rs
- crates/aegis-client/src/report/doc.rs
- crates/aegis-client/src/report/html.rs
- crates/aegis-client/src/report/pdf.rs
- crates/aegis-client/src/report/csv.rs
- crates/aegis-client/src/report/xlsx.rs
- crates/aegis-client/tests/system_reports.rs
- crates/aegis-client/tests/report_builder.rs
- crates/aegis-client/tests/report_evidence.rs

```
 crates/aegis-client/src/report/csv.rs        |  34 ++-
 crates/aegis-client/src/report/doc.rs        |  31 ++-
 crates/aegis-client/src/report/html.rs       |   2 +-
 crates/aegis-client/src/report/mod.rs        | 107 ++++++++++++-
 crates/aegis-client/src/report/pdf.rs        |  43 +++-
 crates/aegis-client/src/report/xlsx.rs       |  26 ++-
 crates/aegis-client/tests/report_evidence.rs | 325 +++++++++++++++++++++++++++
 crates/aegis-model/src/store/snapshot.rs     |  50 +++++
 8 files changed, 607 insertions(+), 11 deletions(-)
```

Done when:
- `cargo test --locked -p aegis-client --test report_evidence --test system_reports --test report_builder` — ok in the gate run (all three targets passed)
- `scripts/ci.sh crates/aegis-model crates/aegis-client` — FAILED in the gate only on aegis-model lib-test compile (2 errors in the new snapshot_digest test); fixed in Rework 1. aegis-client fmt/clippy/test were ok.
- `cargo fmt --all` — run by the harness with the rework commit

## Rework 1
Gate failures (both in `snapshot_digest_hashes_the_canonical_saved_bytes`):
1. `Provenance` not in scope in the `#[cfg(test)]` module — fixed by using `crate::Provenance::default()`.
2. `properties: [0].into_iter().collect()` — `PropertySet` collects from `methodology::Property`, not integers — fixed by binding the methodology (`let m = testkit::second(); let mut project = Project::new(Arc::clone(&m));`) and using `m.all_properties()`, which is non-empty for the `second` test methodology.

No other gate items: the aegis-client steps and the three report test targets were already green.

NEXT: reviewer

## Rework (1.2)

I'll start by reading the gate file, the prompt, and the affected area of snapshot.rs to fix the compile errors.The gate shows two errors in the test I added. Let me check how `Provenance` and `PropertySet` are referenced elsewhere in this file and the crate.Let me look at the existing `Op::AddAsset` usage at line 1555 in this file to copy the correct construction.`testkit` maps to `tests/common/mod.rs` where `second()` returns `Arc<Methodology>`. Now I'll fix the test: bind the methodology, use `m.all_properties()`, and import `Provenance`.Now let me verify the `snapshot_digest` implementation itself is present and well-formed.The implementation looks fine. Let me check the `DigestWriter` struct definition just above and confirm the whole diff state of the worktree.Let me verify the `seco
