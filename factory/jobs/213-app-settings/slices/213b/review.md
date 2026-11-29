VERDICT: PASS
## For the owner
What changed: a new App settings window, opened with Cmd+, (Ctrl+, on Windows), from the palette or from the AegisTARA menu, on the start screen and inside a project.
It has a search box and a category list. Accounts shows who is signed in, the change-password form and Sign out. License shows the license lines.
The main window passes the settings window its session, sign-in state, server-project flag and license on every 50 ms pump. The window redraws only when one of these changes.
Look at: crates/aegis-workbench/src/app/shell.rs:61-66 and :328 (two ways to open the window: a global fallback for the start screen, and the workbench's own `run` arm when a project is focused; both are now tested from closed); crates/aegis-workbench/src/app/app_settings.rs `change_password` (all three password inputs are cleared whether the check failed or the command was sent); crates/aegis-workbench/src/app/app_settings.rs `set_source` (goes back to Accounts when a category disappears).
Risk: low. Passwords are never formatted or logged, and the inputs are cleared after each try. Test b covers a mismatch, a wrong current password and a successful change, then sign-out and a new login with the new password. Sign out is blocked while a server project is open (test c). Opening from a project with the window closed is now tested. `w.run` calls `Workbench::run` directly, so this test fails if the workbench arm is removed; the builder checked that mutation. Not checked: how the window looks in light and dark mode, and Cmd+, on a real screen (owner check, Done-when 4).
View: git -C factory/worktrees/213-app-settings diff 9c400a9737a1b69a356f7bb98a20bf3990c05036..HEAD
## Findings
- none. The only finding from the first review (test a found an open window from the workbench but never opened one) is fixed in 462e123: the test closes the window, runs `app-settings` through `Workbench::run`, and checks that there is a new entity and two windows.
## Lesson
none
NEXT: human
