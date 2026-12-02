VERDICT: PASS
## For the owner
What changed: The Figures tab now has three buttons at the bottom: Add figure… (a PNG, JPEG or SVG picked in the OS file picker), Save (the new caption and target) and Delete… (asks once, then deletes on the server).
A new palette command "Figures" (`show-figures`) opens the tab. The command table now has 48 rows.
A new GPUI test covers these steps on a real test server: read-only refused, text file refused, add, re-caption and attach to an asset, no-op save, reopen, Cancel, then delete.
Look at: crates/aegis-workbench/src/app/figures_tab.rs:493 — "nothing changed" compares the trimmed caption and the tab target with the normalized row (`"project"`, not the server's `""`). The test only checks the no-op case for an asset target, not for the project target.
crates/aegis-workbench/src/app/figures_tab.rs:507 — `delete_figure` (and `save_figure`) do not check `self.hosted`. In a local project `hosted_command` returns Ok without sending anything, so a direct call would return true. The UI cannot reach this, because the buttons need a server row. Only `add_figure` gives the `figures-local-only` note, as the prompt asked.
crates/aegis-workbench/src/app/figures_tab.rs:326 — the button bar and its deferred listeners are not clicked by any test; the test calls the workbench methods directly. Use the owner check in build.md (needs a real window).
Risk: Low. Delete cannot be undone on the server, so it asks first: Critical prompt, confirm is answer 0. The test answers Cancel and waits 500 ms, twice the 250 ms wait in `hosted_command`, and the row is still there. It then answers "Delete figure" and the row is gone. Uploads go through `read_figure`/`check_figure` from 230a, which check the file and its type. Nothing new is stored on disk, and no dependency was added.
View: git -C factory/worktrees/230-figures-screen diff 806a4b8d77a4aada71c6041dff2e776292f67c3c..HEAD
## Findings
- none blocking. Each "Done when" item is met. Each assertion fails if its feature is broken:
  - the read-only note check fails if the read-only refusal is removed;
  - the second `save()` returning false fails if the no-change comparison is removed;
  - the Cancel check fails if the `Some(0)` check is wrong.
## Lesson
none
NEXT: human
