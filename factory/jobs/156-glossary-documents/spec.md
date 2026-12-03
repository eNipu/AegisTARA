## Title

Glossary and related documents in Outputs

## Design Reference

- `docs/requirements.md:93–94` (FND-11, FND-12)
- `docs/design/workbench-breakdown.md:193–198` (reuse the delivered foundation in the workbench)
- `docs/engineering-standards.md:27–73` (P7 and performance budgets)
- `crates/aegis-model/src/element.rs:199–219`, `crates/aegis-client/src/pages.rs:1997–2043`, `crates/aegis-client/src/report/doc.rs:960–961`, `crates/aegis-client/src/report/xlsx.rs:1180–1184` (stored lists and output readers)
- `crates/aegis-workbench/src/app/overview_tab.rs:215–290` (Outputs entry point)

## Problem & Goal

Authors need to maintain consistent terminology and identify the exact revisions of supporting documents from the workbench. A single project-wide page in Outputs lets authors update both lists at their source, so reviewers and exports use the same records. Reusing the existing elements and normal edit path earns the feature's complexity under P7.

## Acceptance Criteria

1. The Overview Outputs card opens one dock page through a localized Glossary and documents action. Its Glossary and Related documents tabs show, respectively, term, description, Japanese and visual ID, and title, document ID, version and link. Both tabs work with populated and empty projects and show project-wide rows. The palette opens the same dock page. Check with `cargo test --locked -p aegis-workbench --test v3_workbench_ui glossary_documents`.
2. From either tab an editor can add, rename, edit or clear every optional field and remove a row. One undo restores a removed row with its original ID, attributes and provenance. Redo removes it again. Blank names, wrong row kinds, invalid text, and attached rows refused by the model leave project data and history intact. Reapplying an equal field value produces zero ops. Check with `cargo test --locked -p aegis-client --test glossary_documents`.
3. Both tabs reflect edits and undo/redo while open. Read-only projects retain both lists and refuse mutations. Closing and reopening the page shows the current project; switching projects drops the old page state. Hosted edits use the existing lease and replicate through the current session. Check with `cargo test --locked -p aegis-workbench --test v3_workbench_ui glossary_documents` and `cargo test --locked -p aegis-workbench --test hosted_edit glossary_documents`.
4. The edited records round-trip through snapshots, workspace files and encoded op replay. The report document and XLSX keep using the existing list projection, whose fields and order are covered with literal expectations for both kinds. Check with `cargo test --locked -p aegis-client --test glossary_documents`.

## Out of scope

Additional translation languages, external reference creation or synchronization, hyperlink activation, import, bulk grid editing, changes to reports or XLSX layout, and model, wire or storage format changes.

## Decisions

- Give the Overview Outputs card a secondary action plus a palette command because the existing card click opens Goals.
- Store the document link in the existing `link` text attribute and display it as text because authors need to record the reference without triggering I/O. Use the existing traceability workflow for external references.
- Refuse removal when the existing model protects an attachment because deleting a glossary or document row should never discard separate descriptions, trace links or external references.
- Apply drafts explicitly in the page. Tab changes and page closure discard unapplied input because only submitted edits belong to the project and its undo history.
