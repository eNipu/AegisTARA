# Build 236-base-inheritance-rest / 236e

236e pending NEXT: planner


```
crates/aegis-client/locales/en/main.ftl            |   7 +
 crates/aegis-client/locales/ja/main.ftl            |   7 +
 crates/aegis-client/locales/pseudo/main.ftl        |   7 +
 crates/aegis-client/src/base.rs                    |  12 ++
 crates/aegis-client/src/explorer.rs                |  51 ++++++
 crates/aegis-client/src/report/doc.rs              | 115 +++++++++++-
 crates/aegis-client/src/report/xlsx.rs             |  28 ++-
 crates/aegis-client/tests/base_outputs.rs          | 194 +++++++++++++++++++++
 crates/aegis-workbench/src/app/item_tab.rs         |  35 +++-
 crates/aegis-workbench/src/app/item_text_page.rs   |   1 +
 crates/aegis-workbench/src/app/panels.rs           |  43 ++++-
 crates/aegis-workbench/src/app/tree_tab.rs         |  33 +++-
 crates/aegis-workbench/src/app/workbench.rs        |  44 ++++-
 .../aegis-workbench/tests/base_inheritance_view.rs | 135 +++++++++++++-
 14 files changed, 683 insertions(+), 29 deletions(-)
```
