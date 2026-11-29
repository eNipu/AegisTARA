VERDICT: PASS
## For the owner
What changed: a server project in the GPUI workbench is now live. The workbench keeps the shared session, shows a read-only copy of the server's current version, and sends every edit, undo and redo to the session. Nothing is applied locally.
Three new commands (Edit, Stop editing, Reload) take and give back the edit lock. The status bar shows the server's save and risk-check state. Save, Save As and Open Folder show a short explanation when the project is on a server.
The server pane now opens a project once per project id. Later versions arrive through `pump_hosted`.
Look at: crates/aegis-workbench/src/app/hosted.rs:98-131 (`sync_hosted`: swaps the workspace in place and deliberately keeps the status-bar note across the swap, so the "edit lock was lost" warning stays visible). crates/aegis-workbench/src/app/hosted.rs:159-176 (`hosted_command`: waits 250 ms for the session's answer. A slow answer is reported as success and its warning appears on a later pump). crates/aegis-workbench/src/app/server.rs:299 (open is now keyed by project id only. `shown` is reset on close at server.rs:238/287, and the reopen in test 1 relies on that).
Risk: low. Hosted edits go through the same `refuse_read_only` guard as before (workbench.rs:1055, 1131), and test 4 shows nothing reaches the session while read-only. If the server takes longer than 250 ms to answer, an edit can look accepted and then roll back on the next pump, with the session's warning in the status bar. Tests 1-3 cover the edit/undo/reopen round trip against an independent download, a competing editor being named, and a broken lock rolling back. All run against an in-process server.
View: git -C factory/worktrees/225-gpui-hosted-editing diff 50f142a420069ac7142058e1178b8906280a7852..HEAD
## Findings
- none blocking. Small notes: `Workbench::show_project` is now unused by the shell but kept public (build.md says so). In `a_broken_lock_…` the result of `w.apply("Lost Asset")` is not asserted, but the wait for read-only, the missing asset, `can_undo == false` and the "edit lock" note together prove the rollback.
## Lesson
none
NEXT: human
