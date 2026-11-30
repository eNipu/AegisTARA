VERDICT: PASS
## For the owner
What changed: explorer rows of parts a system got from its template now show `↳` (unchanged) or `↳•` (changed here).
The inspector gets a "Base" section: which template and version, unchanged or changed, each changed field as "base → local" with a Reset to base button (hidden when read-only), removed parts and own-step count.
Reset is one undoable edit; texts added in English, Japanese and pseudo.
Look at: crates/aegis-workbench/src/app/inspector.rs:229 (`reset_to_base`: applies through `apply_edit_skipping` with its own id, then rebuilds itself, so GPUI does not re-enter the inspector); crates/aegis-workbench/src/app/workbench.rs:760 (`show_rows` now recomputes `base_marks` over the whole project on every refresh, select and toggle, so a very large project could feel slower); crates/aegis-workbench/src/app/inspector.rs:272 (the inspector reads the workbench during render to get the template name).
Risk: low. The test derives a system from the ECU template, checks Inherited, renames, checks Overridden, selects it, checks the inspector lists one Name override, resets (mark Inherited, name "ECU firmware", no overrides left), undoes (Overridden, "Main firmware"). It would fail without the explorer marks, without the inspector base info or without the reset. The on-screen look (owner check 3) was not run, because it needs a screen.
View: git -C factory/worktrees/212-base-inheritance diff a4094414cc5597a18e9130884f6d699390390375..HEAD
## Findings
none
## Lesson
none
NEXT: human
