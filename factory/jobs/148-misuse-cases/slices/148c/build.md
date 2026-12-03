# Build 148-misuse-cases / 148c

148c pending NEXT: planner


```
crates/aegis-client/locales/en/main.ftl           |   2 +
 crates/aegis-client/locales/ja/main.ftl           |   2 +
 crates/aegis-client/locales/pseudo/main.ftl       |   2 +
 crates/aegis-client/src/command_table.rs          |   3 +-
 crates/aegis-client/src/explorer.rs               |  28 ++-
 crates/aegis-client/src/pages.rs                  |  11 +
 crates/aegis-client/src/palette.rs                |  12 +-
 crates/aegis-client/tests/command_table.rs        |   2 +-
 crates/aegis-client/tests/explorer.rs             |   3 +-
 crates/aegis-client/tests/misuse_navigation.rs    | 171 ++++++++++++++
 crates/aegis-client/tests/palette.rs              |  15 +-
 crates/aegis-client/tests/report_configuration.rs | 177 ++------------
 crates/aegis-workbench/src/app/commands.rs        |   1 +
 crates/aegis-workbench/src/app/workbench.rs       |  38 ++-
 crates/aegis-workbench/tests/misuse_cases_view.rs | 269 ++++++++++++++++++++++
 15 files changed, 562 insertions(+), 174 deletions(-)
```


## Rework 1
- Fixed shadowed `catalog` variable in `crates/aegis-client/src/palette.rs` (`let catalog_refs = ...;`) so `catalog.tr("misuse-case")` resolves to the `&Catalog` parameter.

NEXT: reviewer

## Rework (1.2)

148c pending NEXT: reviewer
[48 tool calls]

## Rework 2
- Restored the three accidentally deleted tests (`glossary_and_documents_reach_the_report_and_workbook_and_survive_a_save`, `traceability_counts_what_each_threat_links_to`, and `a_what_if_shows_risk_changes_without_making_them`) unchanged at the end of `crates/aegis-client/tests/report_configuration.rs`.

NEXT: reviewer

## Rework (2.1)

148c pending NEXT: reviewer
[6 tool calls]
