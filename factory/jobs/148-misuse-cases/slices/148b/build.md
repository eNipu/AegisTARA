# Build 148-misuse-cases / 148b

148b uncommitted NEXT: planner


```
crates/aegis-client/src/explorer.rs            |  2 +
 crates/aegis-client/src/grid/edit.rs           | 45 +++++++++++++-
 crates/aegis-client/src/grid/fill.rs           | 12 +++-
 crates/aegis-client/src/grid/mod.rs            |  7 ++-
 crates/aegis-client/src/grid/paste.rs          | 24 ++++++++
 crates/aegis-client/src/table.rs               | 81 +++++++++++++++++++++-----
 crates/aegis-client/src/view.rs                | 28 ++++++++-
 crates/aegis-workbench/src/app/table_chrome.rs |  1 +
 crates/aegis-workbench/src/app/table_edit.rs   |  3 +
 crates/aegis-workbench/src/app/workbench.rs    |  1 +
 10 files changed, 186 insertions(+), 18 deletions(-)
```


## Rework 1
- Moved `misuse_by_threat` reverse grouping in `crates/aegis-client/src/table.rs` from `tree_table_rows` into `table_rows_for_owner` where `table` and `misuse_by_threat` belong.
- Added no-op / target validation guards for `ColumnKind::EditableText` in `crates/aegis-client/src/grid/paste.rs` and `crates/aegis-client/src/grid/fill.rs`.
- Updated `crates/aegis-client/tests/table_conventions.rs`, `crates/aegis-client/tests/table_features.rs`, `crates/aegis-client/tests/shared_fragments.rs`, and `crates/aegis-client/tests/grid_edit.rs` for `TableId::MisuseCases` (`TableId::ALL.len() == 11`) and the visible `Threats.misuse-cases` link column.
- Added `crates/aegis-client/tests/misuse_tables.rs` covering seeded rows, ordered threat link chips, unlinked threat, project vs. system/unassigned scopes, source JSON, grid edits/paste/fill, and delete/undo.
- Added `threats_misuse_case_picker_links_unlinks_and_undoes_live` in `crates/aegis-workbench/tests/table_edit_view.rs`.

NEXT: reviewer

## Rework (1.2)

148b uncommitted NEXT: reviewer
[66 tool calls]


## Rework 2
Blocked on allow-list scope:
- `scripts/ci.sh crates/aegis-client crates/aegis-workbench` fails in `crates/aegis-client/tests/configuration.rs` (`configuration_page_metadata_and_selection`, lines 306–307), which still asserts the pre-148b placeholder state:
  - `assert!(Page::MisuseCases.tables().is_empty());`
  - `assert_eq!(Page::MisuseCases.layout(), PageLayout::Custom);`
- Step 1 requires `Page::MisuseCases.tables()` to return `&[TableId::MisuseCases]` (which also makes `Page::MisuseCases.layout()` return `PageLayout::Table(TableId::MisuseCases.columns())`).
- `crates/aegis-client/tests/configuration.rs` is outside the 148b allowed file list, so I cannot update those two assertions without violating the Do-not list. Please add `crates/aegis-client/tests/configuration.rs` to the 148b allow list (and check whether any remaining `crates/aegis-client/tests/*.rs` after `configuration.rs` also assert the old `Page::MisuseCases` layout/tables).

NEXT: planner
