VERDICT: PASS
## For the owner
What changed: Extended `ProjectSettingsTab` with all nine localized policy sections (General, Methodology and scales, Risk acceptance, Identifiers, Languages with inline `Edit::SetProjectLanguages` editing, Base library versions, Members and roles, Checks, Report defaults) backed by a testable `sections()` view accessor, added `Workbench::default_report_profile()` shared between Project settings and initial Reports tab form/preview construction, and wired `WorkbenchEvent::OpenProjectManagement` to open App settings on `Category::Project` in hosted mode.
Look at:
- `crates/aegis-workbench/src/app/project_settings_tab.rs:307-407` — `sections()` builds all nine sections and uses `profile.language as usize` indexing into a 3-element locale-key array (matches `ReportLanguage` declaration order `English/Japanese/Bilingual`) and `named as usize` for workstation vs built-in profile source.
- `crates/aegis-workbench/src/app/project_settings_tab.rs:530-556` — `Render::render` attaches action buttons by section index (`0`, `4`, `6`, `7`, `8`) onto the `sections()` output.
- `crates/aegis-workbench/src/app/shell.rs:358-369` — `WorkbenchEvent::OpenProjectManagement` opens App settings, refreshes the settings source, and selects `Category::Project` only when available.
Risk: low — `ReportLanguage as usize` indexing in `project_settings_tab.rs:324` would drift if `ReportLanguage` variants were ever reordered, and real-window scroll/focus/save-dialog smoke is outside automated tests (explicitly left to owner smoke in the prompt); automated tests verify English and Japanese localized scales/matrix cells, pinned template update detection, unset fields, shared workstation report defaults between Settings and Reports form/preview, language edit + undo with unchanged threat risks, and hosted `project-management` routing with permissions preserved.
View: git -C factory/worktrees/209-gpui-outputs-settings diff 4d1b00f97e6733499b280fc1120aa1c7736e84ff..HEAD
## Findings
none
## Lesson
none
NEXT: human
