# Build 235-app-settings-rest / 235b

235b pending NEXT: planner


```
crates/aegis-client/locales/en/main.ftl            |  18 ++
 crates/aegis-client/locales/ja/main.ftl            |  18 ++
 crates/aegis-client/locales/pseudo/main.ftl        |  18 ++
 crates/aegis-client/src/app_settings.rs            |   5 +
 crates/aegis-client/src/command_table.rs           | 108 ++++++++++
 crates/aegis-client/src/settings.rs                |   6 +
 crates/aegis-client/tests/app_settings.rs          |  15 +-
 crates/aegis-client/tests/command_table.rs         | 112 ++++++++++
 crates/aegis-workbench/src/app/app_settings.rs     |  13 +-
 .../aegis-workbench/src/app/app_settings_keymap.rs | 233 +++++++++++++++++++++
 crates/aegis-workbench/src/app/commands.rs         |  38 +++-
 crates/aegis-workbench/src/app/mod.rs              |   8 +-
 crates/aegis-workbench/src/app/status_bar.rs       |   8 +-
 crates/aegis-workbench/src/app/workbench.rs        |  35 +++-
 crates/aegis-workbench/tests/app_settings_view.rs  |  94 ++++++++-
 crates/aegis-workbench/tests/command_wiring.rs     |  39 +++-
 crates/aegis-workbench/tests/palette_view.rs       |  57 ++++-
 crates/aegis-workbench/tests/update_view.rs        |   3 +-
 18 files changed, 800 insertions(+), 28 deletions(-)
```
