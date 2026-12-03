VERDICT: PASS
## For the owner
What changed: Added live inherited/overridden folder subtotals in the explorer (both Project and TARA Steps modes) and compact status badges on the item schematic and attack tree canvases, all fed from cached `base::base_marks` (which now skips dead trees). Added a shared deterministic `base_inheritance_rows` helper in `report/doc.rs` and used it to append a localized "Base inheritance" table to configured reports and a "Base inheritance" sheet to scoped XLSX workbooks without altering existing columns or Overview counts. Added localized en/ja/pseudo strings and end-to-end tests in `base_outputs.rs` and `base_inheritance_view.rs`.
Look at:
- `crates/aegis-client/src/explorer.rs:388-419` — `count_base_members` aggregates deduplicated `(folder, selection)` counts up the folder hierarchy and into synthetic TARA step folders when no project-level folder of that kind exists.
- `crates/aegis-client/src/report/doc.rs:670-735` — `base_inheritance_rows` maps live marks to visible IDs (qualifying tree steps by owning tree visual ID), applies scope and profile filters, and sorts deterministically.
- `crates/aegis-client/src/report/xlsx.rs:1263-1282` — appends the "Base inheritance" sheet after Overview count updates and reserves its name in `unique_names` alongside "Evidence".
Risk: Low — folder counts and canvas badges rely on `ExplorerIndex::base_marks` staying in sync on every edit, undo, mode switch, and detach; checked via `base_inheritance_view` keeping both canvases open across edits, undo, mode switch, and detach, and via `base_outputs` and `report_evidence` for scoped report/XLSX output and determinism.
View: git -C factory/worktrees/236-base-inheritance-rest diff 31acbd43cace6ab4878666cde9da44aab38260bf..HEAD
## Findings
None.
## Lesson
none
NEXT: human
