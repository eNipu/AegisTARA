VERDICT: PASS
## For the owner
What changed: Added pack-aware column expansion (`ColumnLabel::FactorGroup`, `ExpandedColumnSpec`, `ColumnSpec::expand_for_pack`) in `aegis-client::view`, implemented `tree_table_columns` and `tree_table_rows` in `aegis-client::table` with localized labels (`en`, `ja`, `pseudo`), and added integration tests in `crates/aegis-client/tests/tree_table.rs`.
Look at:
- `crates/aegis-client/src/table.rs:342-382` — `tree_stage` resolves initial and residual root feasibility and follows fragment references up to `MAX_FRAGMENT_DEPTH` crossings to find the deciding step.
- `crates/aegis-client/src/view.rs:319-363` — `ColumnSpec::expand_for_pack` expands factor-group templates in pack order and builds localized abbreviated headings and tooltips.
- `crates/aegis-client/src/table.rs:386-481` — `tree_table_rows` filters to `TreeRole::Threat` in owner scope, reuses `matches_owner` and `exclusion_state`, and maps cells to caller-supplied column order.
Risk: none — read-only projection over validated `Project`/`Methodology` data with fragment traversal bounded by `MAX_FRAGMENT_DEPTH`; verified by ISO sample (EN/JA), CRA factorless layout, mitigation winner-reversal across a fragment reference, owner scoping, reordered columns, and disabled-condition exclusion tests.
View: git -C factory/worktrees/152-tree-table diff d9b4753c68ad55d884dfbbbd84fe45e4d3fec04f..HEAD
## Findings
None.
## Lesson
none
NEXT: human
