VERDICT: PASS
## For the owner
What changed: Added `Category::AiProviders` (Phase 7 availability notice, no inputs) and `Category::Developer` (opt-in read-only JSON source toggle with reset, terminal `RUST_LOG` note, and an Open Problems action) after `Editor` and before conditional categories, with en/ja/pseudo translations. Wired settings-to-workbench and command-to-settings synchronization through `Shell`, reusing `save_preference`/`write_preference` and `Workbench::refresh_tables`. Extended `SettingsSource` with `workbench_open` updated on screen transitions so the Problems action follows local and hosted project availability independently of `Category::Project`.
Look at:
- `crates/aegis-workbench/src/app/app_settings_developer.rs:14-62` — preference toggle/reset, Problems action gating, and both new category views.
- `crates/aegis-workbench/src/app/shell.rs:212-224` and `461-472` — routing `DeveloperSourceChanged`, `OpenProblems` (with main window activation), and `update_settings_source` on screen transitions.
- `crates/aegis-workbench/src/app/workbench.rs:1824-1841` — `toggle_developer_source` using `write_preference` so failed saves leave the prior value applied while preserving no-path in-memory toggling.
Risk: none — settings writes go through `write_preference` with `MAX_SETTINGS_BYTES` and corrupted-file refusal; live toggle, reset on open tables, failed-save rollback, command sync, Problems routing, and all three locales are covered by tests in `app_settings`, `app_settings_view`, `update_view`, and `command_wiring`.
View: git -C factory/worktrees/235-app-settings-rest diff 13fc80b4f1b61db28ece3c5439d3d71e46ff5500..HEAD
## Findings
none
## Lesson
none
NEXT: human
