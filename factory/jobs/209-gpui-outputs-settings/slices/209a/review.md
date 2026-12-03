VERDICT: PASS
## For the owner
What changed:
- Added streaming `Project::snapshot_digest` (SHA-256 of canonical `Project::save` bytes) in `aegis-model`.
- Added `EvidenceRevision` and `export_evidence_bytes` in `aegis-client` to validate saved/confirmed revisions and explicit system scopes, embedding revision, methodology/pin, engine, and scope identity into HTML, PDF, XLSX, and CSV exports.
- Scoped CSV evidence rows using the same threat scope predicate as the workbook and added integration and unit tests covering all four formats, rejection guards, and digest stability.

Look at:
- `crates/aegis-client/src/report/mod.rs:101-191` — the evidence boundary validation (`ctx.unsaved`, `ServerConfirmed` seq/pending checks, unknown/zero-system selection rejection with 240-char error cap) and identity row assembly.
- `crates/aegis-client/src/report/csv.rs:25-64` — single-line `{:?}` + `csv_field` identity comment escaping and `Scope::shows` threat row filtering.
- `crates/aegis-client/src/report/xlsx.rs:90-105,1260-1267` — case-insensitive `"Evidence"` sheet name reservation in `unique_names` and appending the Evidence sheet after existing sheets.

Risk: Low. The new `export_evidence_bytes` API is additive and leaves existing CLI/default export wrappers untouched; all four render paths, cover-disabled PDF layout, unknown/empty system rejections, unconfirmed/draft rejections, and canonical SHA-256 hashing are verified by `report_evidence`, `pdf::tests`, and `snapshot::tests`.
View: git -C factory/worktrees/209-gpui-outputs-settings diff d22228216023b6e13ddc54003a4ea7d19022fd81..HEAD
## Findings
none
## Lesson
none
NEXT: human
