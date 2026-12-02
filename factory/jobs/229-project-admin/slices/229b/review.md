VERDICT: PASS
## For the owner
What changed: A new command and an Overview button, "Add the sample TARA", fill an empty server project with the example TARA while you hold the edit lock.
It is refused with a note on local projects, on read-only server projects, on projects that already have assets, and for methodologies with no sample (STRIDE).
The button appears and disappears as the edit lock is taken, given back, or the project fills.
Look at: crates/aegis-workbench/src/app/workbench.rs:1395-1415 (the three-way refusal order, then one CreateSample sent through the existing session command); crates/aegis-workbench/src/app/hosted.rs:325 (refresh_overview now runs on every hosted change, so the button follows the lock); crates/aegis-client/src/sample.rs `can_add_sample` (builds the sample ops just to test for None, a small cost per refresh).
Risk: none found. No new dependency, no session or server change, no key binding. server_sample.rs exercises read-only refusal, the fill (counts compared with an independently built local workspace), a repeat refusal with the exact note, and a reopen from the server keeping the counts. Without the handler the fill and reopen assertions would fail. The offer test checks both the Workbench rule and the tab's shown state.
View: git -C factory/worktrees/229-project-admin diff 7ef22c361a75308e676278f245d74f4694cdf025..HEAD
## Findings
none
## Lesson
none
NEXT: human
