Commit: pending Add reversible edits for glossary and document rows (156a)
Files: crates/aegis-client/src/pages.rs, crates/aegis-client/src/commands.rs, crates/aegis-client/tests/glossary_documents.rs
Done when:
1. Both editable lists preserve projected values, validate edits, handle no-ops, and delete and undo atomically — check: `cargo test --locked -p aegis-client --test glossary_documents` (deferred to Taktfab file-edit harness)
2. Edited rows survive all three existing persistence paths with the expected values — check: `cargo test --locked -p aegis-client --test glossary_documents` (deferred to Taktfab file-edit harness)
Notes: Implemented `ProjectListKind` and `project_list_rows` in `pages.rs` sharing the existing projection logic with `project_list`; added `ProjectListField` and `Edit::{AddProjectListRow, SetProjectListField, RemoveProjectListRow}` with validation, `unchanged` no-op detection, and full attribute clearing before `Op::RemoveElement` in `commands.rs`; added integration tests in `tests/glossary_documents.rs`. Formatting, commit creation, and CI/test verification are handled by Taktfab's file-edit harness.
NEXT: reviewer

## Rework (1.2)

156a pending NEXT: reviewer

## Rework (2.1)

156a pending NEXT: reviewer

