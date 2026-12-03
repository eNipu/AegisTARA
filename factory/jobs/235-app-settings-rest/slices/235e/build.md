# Build 235-app-settings-rest / 235e

235e pending NEXT: planner


```
crates/aegis-client/locales/en/main.ftl            |  6 ++
 crates/aegis-client/locales/ja/main.ftl            |  6 ++
 crates/aegis-client/locales/pseudo/main.ftl        |  6 ++
 crates/aegis-client/src/app_settings.rs            | 14 ++++
 crates/aegis-client/tests/app_settings.rs          | 31 +++++++-
 crates/aegis-workbench/src/app/app_settings.rs     | 13 +++-
 .../src/app/app_settings_developer.rs              | 63 ++++++++++++++++
 crates/aegis-workbench/src/app/mod.rs              |  1 +
 crates/aegis-workbench/src/app/shell.rs            | 28 +++++++
 crates/aegis-workbench/src/app/workbench.rs        | 23 ++++--
 crates/aegis-workbench/tests/app_settings_view.rs  | 86 ++++++++++++++++++++++
 crates/aegis-workbench/tests/command_wiring.rs     | 19 +++++
 crates/aegis-workbench/tests/update_view.rs        |  2 +
 13 files changed, 288 insertions(+), 10 deletions(-)
```
