VERDICT: PASS
## For the owner
What changed: Leaving a server project (Back to Start, closing the window, Quit) now waits until the server has confirmed the pending edits, and does not just close.
If the wait runs past 10 s or the save fails, one dialog asks: Keep waiting (or Try again), Don't save, or Cancel. Edits are refused while closing.
Five new tests run against a real local server that is stopped and started again: offline edits saved after reconnect, Back to Start waits, Cancel keeps the edits, Don't save drops only unconfirmed edits, and a lock broken during the close.
Look at: crates/aegis-workbench/src/app/hosted.rs:94-125 (pump_hosted: finishes the leave when the session has closed the project, and decides when to ask; this is the whole leave state machine);
crates/aegis-workbench/src/app/hosted.rs:232-250 (what each dialog answer does: Cancel sends CancelLeave, Don't save sends DiscardAndClose, Try again closes again);
crates/aegis-workbench/tests/hosted_leave.rs:60 (the test harness closes every accepted socket so that a disconnect really is one; the tests rely on this).
Risk: low. The window waits for the server rather than closing, so the worst case is a slow close. A lost edit is not a risk here. Checked by the five hosted_leave tests. Each one fails if the drain is skipped, for example the workbench closing at once. One edge was not tested: if the session takes longer than 250 ms to handle a second close (after "Try again"), the next pump may see the old Failed state and ask again with the old reason. That only shows the dialog again. No data is lost.
View: git -C factory/worktrees/225-gpui-hosted-editing diff bd4e6525e46bcc962343013eb11be24c879d5fc8..HEAD
## Findings
- none blocking. The test name `a_lock_broken_..._offers_try_again_...` checks only that the dialog appears and that Cancel works. It never presses Try again. This matches the prompt, which asked for no more.
## Lesson
none
NEXT: human
