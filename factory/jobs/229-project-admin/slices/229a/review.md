VERDICT: PASS
## For the owner
What changed: App settings > Project access now has a Project name section (Rename works only after you press Edit) and, for administrators, a Delete project button that asks first.
The start screen's server project list has a Delete button per row for administrators, and it also asks first. The server still makes the final decision.
An open project window now shows a rename (title, Overview) and goes back to the start screen when the session no longer has the project open (it was deleted, or the login ended).
Look at: crates/aegis-workbench/src/app/hosted.rs:128 — new rule: when the session has no open project and the window is not leaving, the window goes back to the start screen. I checked every place the session drops the open project (log out, logged out, leave, open another project, deleted). In each one the window should leave, and none of them happens briefly during a reconnect or resync.
crates/aegis-workbench/src/app/hosted.rs:307 — not in the prompt (rework 1): while the window is closing, a new warning or error no longer replaces the "Closing..." note. This fixes a race that already existed and made hosted_leave fail under load. The notice still counts as a change, and a failed save still opens the leave dialog. Warnings that arrive during closing do not show in the status bar.
crates/aegis-workbench/src/app/server.rs:247 — ask_delete: an OS prompt, and it deletes only when the answer is button 0 ("Delete project"). Cancel is tested.
Risk: low. Deleting cannot be undone, but both paths ask first, and the server refuses non-admins (tested with carol: refusal notice shown, project still listed). One small side effect: following a rename calls `changed`, which clears the status-bar note. The new tests cover rename, delete from App settings and delete from the start screen against an in-process server. The existing hosted_edit, hosted_leave and app_settings_view tests pass.
View: git -C factory/worktrees/229-project-admin diff b1f1cd6e8035ed90ad8d07c6ae9c402aa7292820..HEAD
## Findings
- none blocking. Done when 1-3 are met. Each new test would fail without its change: the window rename needs the new pump branch, `workbench().is_none()` needs the "project gone" branch, the prompt/Cancel/Delete steps need ask_delete, and rename_project and the confirmation table cover the client rules.
- crates/aegis-workbench/src/app/app_settings_project.rs:233 — form_error is shown under both the members form and the Project name section, so one error appears twice. The prompt asked for this; it is taste, not a defect.
## Lesson
[reviewer] A rework that fixes a gate flake can change behaviour outside the prompt (here: notices are hidden while leaving). Read that change as new scope and put it in Risk.
NEXT: human
