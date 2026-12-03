# Build 235-app-settings-rest / 235c

235c pending NEXT: planner


```
crates/aegis-client/locales/en/main.ftl            |   5 +
 crates/aegis-client/locales/ja/main.ftl            |   5 +
 crates/aegis-client/locales/pseudo/main.ftl        |   5 +
 crates/aegis-client/src/app_settings.rs            |   5 +
 crates/aegis-client/src/settings.rs                |   8 +
 crates/aegis-client/tests/app_settings.rs          |  12 +-
 crates/aegis-workbench/src/app/app_settings.rs     |  11 +-
 .../aegis-workbench/src/app/app_settings_editor.rs |  68 +++++++++
 crates/aegis-workbench/src/app/files.rs            |  15 ++
 crates/aegis-workbench/src/app/item_text_page.rs   |  13 +-
 crates/aegis-workbench/src/app/markdown_editor.rs  |  14 +-
 crates/aegis-workbench/src/app/mod.rs              |   1 +
 crates/aegis-workbench/src/app/shell.rs            |  10 ++
 crates/aegis-workbench/src/app/workbench.rs        |  19 +++
 crates/aegis-workbench/tests/app_settings_view.rs  | 165 +++++++++++++++++++++
 .../aegis-workbench/tests/markdown_editor_view.rs  |  30 ++++
 crates/aegis-workbench/tests/update_view.rs        |   1 +
 17 files changed, 381 insertions(+), 6 deletions(-)
```
