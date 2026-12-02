VERDICT: PASS
## For the owner
What changed: a new Versions tab (palette command "Versions") for a project kept in a folder. It lists the folder's saved versions, newest first, with their baselines.
It has a name field, Save version (saves the project first, including a cell you were still typing in, then records a version) and Mark baseline (labels the selected version).
The sample project and read-only projects cannot save. Opening the tab never writes to the folder. Save As starts an empty history. Texts are in en, ja and pseudo.
Look at: crates/aegis-workbench/src/app/versions_tab.rs:347-388 (`save_version`: refusal order, save-then-record, the note is set after the refresh so the result message stays on screen)
  crates/aegis-workbench/src/app/versions_tab.rs:317-342 (`refresh_versions`: checks that the history folder exists before opening the store, so looking writes nothing; the read-only reason shows only when no other banner does)
  crates/aegis-workbench/src/app/workbench.rs:1636-1688 (`close_tab`: `let area` moved below the new branch for the borrow checker; behaviour unchanged)
Risk: low. Losing a half-typed cell is covered by a test that reads the saved version back from disk, independent of the tab, and finds the typed text. The test would fail if `self.save` were skipped. The refresh after Save As is covered: without it the old row would stay and the test would fail. The test also checks that a refused save and opening the tab on a read-only folder create no `.aegis-history`. Version and baseline name size checks are the store's job (203a). This slice adds no new input boundary, dependency or path built from input.
View: git -C factory/worktrees/203-embedded-versions diff 73f20583619bcc7f04ed1fa6a87db020919da906..HEAD
## Findings
- none blocking. Untested but simple: the dated default name used when the name field is blank (versions_tab.rs:364-369), and the server-project refusal (203e will cover it).
## Lesson
none
NEXT: human
