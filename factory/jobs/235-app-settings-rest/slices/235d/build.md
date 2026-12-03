# Build 235-app-settings-rest / 235d

235d pending NEXT: planner


```
crates/aegis-client/locales/en/main.ftl            |   7 +
 crates/aegis-client/locales/ja/main.ftl            |   7 +
 crates/aegis-client/locales/pseudo/main.ftl        |   7 +
 crates/aegis-client/src/app_settings.rs            |   6 +-
 crates/aegis-client/src/lib.rs                     |   1 +
 crates/aegis-client/src/settings.rs                |   4 +
 crates/aegis-client/src/spell_check.rs             | 230 +++++++++++++++++++++
 crates/aegis-client/tests/app_settings.rs          |  25 +++
 crates/aegis-workbench/src/app/app_settings.rs     |   2 +
 .../aegis-workbench/src/app/app_settings_editor.rs |  15 ++
 crates/aegis-workbench/src/app/item_text_page.rs   |  14 +-
 crates/aegis-workbench/src/app/markdown_editor.rs  | 126 ++++++++++-
 crates/aegis-workbench/src/app/shell.rs            |   3 +-
 crates/aegis-workbench/src/app/workbench.rs        |  10 +-
 crates/aegis-workbench/tests/app_settings_view.rs  |  17 +-
 .../aegis-workbench/tests/markdown_editor_view.rs  |  66 ++++++
 16 files changed, 531 insertions(+), 9 deletions(-)
```
