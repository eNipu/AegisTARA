VERDICT: PASS
## For the owner
What changed:
Split project settings and analysis controls into three uncounted Project explorer leaves (`Configurations`, `AttackerProfile`, `ProjectSettings`) with localized labels and icons.
Added `AnalysisPage` to `SettingsTab` so Configurations and Attacker profile open as separate reusable/closable dock tabs, and routed both status-bar attacker shortcuts to `AttackerProfile`.
Added `ProjectSettingsTab` with the project breadcrumb, General section, project name, and a Project description button opening `ItemDefinition`, wired `show-settings` to it, and handled close and workspace-replacement teardown for all three tabs.

Look at:
- `crates/aegis-workbench/src/app/workbench.rs:365-372` and `998-1025` — `DockEvent::LayoutChanged` evicts closed `Body::Analysis` and `Body::ProjectSettings` entries from `self.tabs` so `analysis_tab` / `project_settings_tab` stay accurate after either `close-tab` or dock close.
- `crates/aegis-workbench/src/app/project_settings_tab.rs:335-378` — new General settings view and button wiring to `ExplorerKey::Folder(Owner::Project, Folder::ItemDefinition)`.
- `crates/aegis-workbench/src/app/settings_tab.rs:275-278` — `AnalysisPage` split keeping existing edit/undo helpers intact while rendering only the selected page.

Risk: Low. The status-bar attacker shortcut clicks (`status_bar.rs:259`, `status_bar.rs:428`) and the Project description button click (`project_settings_tab.rs:369-373`) are not directly clicked in GPUI tests, though they are one-line delegations to `Workbench::open` with constant `ExplorerKey` values; explorer ordering, leaf contracts, keyboard open/reuse/close, analysis edit/undo, risk invariance, and workspace replacement teardown are all covered by passing tests.
View: git -C factory/worktrees/209-gpui-outputs-settings diff 53764747cc478e5b451e661fb4e2e069f29f7827..HEAD
## Findings
none
## Lesson
none
NEXT: human
