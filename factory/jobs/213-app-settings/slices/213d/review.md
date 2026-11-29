VERDICT: PASS
## For the owner
What changed: App settings now has the open sessions (end one, after you confirm) and the server event log with filter chips under Administration.
It also has a Project access category for an open server project: add members, change their role or remove them, and, for administrators, break the edit lock (after you confirm) and check the audit chain.
The role names, member keys and 23 new texts were added in English, Japanese and pseudo. A new test checks that every job-213 text id exists in all three languages.
Look at: crates/aegis-workbench/src/app/app_settings_project.rs `render_project` (the error line): a membership error from the server takes priority over the add form's "Type a user or group name.", so an old server error can hide the form message until the list reloads. This affects only what is shown.
crates/aegis-workbench/src/app/app_settings_project.rs `render_project` (the admin check): the lock and audit sections are hidden for non-administrators only in the GUI. The server still enforces the permission (BreakLock and VerifyAudit are checked on the server side).
crates/aegis-workbench/src/app/app_settings_project.rs `add_member`: if the role index is out of range it falls back to "viewer", the least capable role. That index only ever comes from 0..6.
Risk: low. Ending a session and breaking the lock both go through the existing ask/confirm path (`confirm` sends `Confirm::command()`). The end-to-end test runs against a real server and proves: bob's session ends while admin's stays, the Logins filter returns only login events, members are added, changed to another role and removed, the audit chain is reported intact, the lock is broken, and Project disappears on going back to the start screen. `ROLE_KEYS` is compared with the server's own `ROLE_NAMES`. No `{:?}` of a Command or Confirm, no new dependency, and member names are trimmed and sent as typed (the server validates them).
View: git -C factory/worktrees/213-app-settings diff 839b744b35906a82187db44f4036ed7b44013517..HEAD
## Findings
- none. Every "Done when" item is covered by a test that would fail without the change: the session, event, member, audit and lock assertions in `sessions_event_log_and_project_access`; the role, key and label assertions and the 95-id catalog check in `crates/aegis-client/tests/app_settings.rs`. Item 4 (look at it on screen in light and dark) is left for the owner, as the prompt planned.
## Lesson
none
NEXT: human
