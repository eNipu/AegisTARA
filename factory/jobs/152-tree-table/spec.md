## Title
Attack tree table mode (UI-14)

## Design Reference
- `docs/requirements.md:286`, UI-14 (jobs 129 and 152).
- `docs/engineering-standards.md:27`, P7 and the performance budgets in section 2. `docs/decisions.md`, D23 owner rule.
- `crates/aegis-client/src/view.rs` (`ColumnSpec`), `crates/aegis-client/src/table.rs` (table cells, relations and applicability), `crates/aegis-client/src/settings.rs` (local preferences), and `crates/aegis-workbench/src/app/workbench.rs` (`Folder::Trees` and canvas navigation).

## Problem & Goal
Reviewers currently open trees one by one to assess what drives feasibility. A table spanning the center dock makes side-by-side review practical. Initial and residual groups show which ratings and resulting feasibility explain the effect of controls. Pack-derived headings keep the comparison meaningful when methodologies differ. Conditions and the existing tree description give reviewers the context needed to interpret or follow up on a row. A remembered mode and column visibility save repeat setup during review (P7).

## Acceptance Criteria
1. The ISO sample projection emits ID, name, two computed groups with five factor columns and one feasibility column each, conditions, and comment. A likelihood-only CRA workspace gets no factor columns. Keys and ordering are independent of UI language. Check with `cargo test --locked -p aegis-client --test tree_table`.
2. The projection displays initial and residual results from their respective cached evaluations, distinguishes unavailable factor ratings from values, scopes rows like the attack tree explorer, and exposes condition chips, comments, and exclusion state. Independent sample and controlled-fixture assertions verify values and stage association. Check with `cargo test --locked -p aegis-client --test tree_table`.
3. Opening the Attack Trees folder offers Tree list and Table modes. Table mode uses the full center panel with horizontally scrollable computed columns, condition links, exclusion hatching, a column chooser that protects ID, and navigation from a tree row to its existing canvas. Automated headless coverage exercises the real workbench setup and toggle handlers, checks a project update and row navigation, and verifies mode and visibility across restart and isolation by settings path. Check with `cargo test --locked -p aegis-workbench --test table_view tree_folder`.

## Out of scope
Inline editing in the tree table, tree or condition schema changes, score recalculation, exports, and changes to other tables or to individual tree canvases.

## Decisions
- The Attack Trees folder hosts the toggle and defaults to its existing list. Individual trees retain their canvas tabs, and shared fragments retain their separate folder.
- Factor columns show localized recorded levels of the step chosen by each existing evaluation. The feasibility column shows the evaluated root, so a control ceiling can change feasibility without inventing residual factor ratings.
- The pack schema provides a localized label and stable key for each factor. Compact headings are derived from those labels, with the full labels available on hover and stable keys used for column identity.
- Comment is the existing tree description, preferring its UI-language translation when available. That preserves existing authorship and storage.
- The table uses the existing local user settings path for mode and the existing column settings map for visibility. Visibility is scoped by methodology key so switching packs preserves each pack's choices.
