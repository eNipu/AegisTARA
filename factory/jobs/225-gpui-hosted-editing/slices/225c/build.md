# Build 225c

Commit: 205ed9e Leave a server project through the session's drain, asking before anything is lost (225c)

Files:
- crates/aegis-workbench/src/app/hosted.rs (HostedLink.leaving/leave_timeout, set_hosted_leave_timeout, hosted_leaving, leave_hosted, hosted_closed, ask_hosted, restart_leave; pump_hosted takes window)
- crates/aegis-workbench/src/app/files.rs (leave routes to leave_hosted; finish is pub(super))
- crates/aegis-workbench/src/app/shell.rs (pump passes window to pump_hosted)
- crates/aegis-workbench/src/app/workbench.rs (apply_edit_skipping and drop_on refuse while leaving)
- crates/aegis-client/locales/{en,ja,pseudo}/main.ftl (5 new keys each)
- crates/aegis-workbench/tests/hosted_leave.rs (new, 5 tests)

Done when:
1. `cargo test --locked -p aegis-workbench --test hosted_leave edits_made_offline`: ok
2. `cargo test --locked -p aegis-workbench --test hosted_leave back_to_start_waits`: ok
3. `cargo test --locked -p aegis-workbench --test hosted_leave cancel_keeps`: ok
4. `cargo test --locked -p aegis-workbench --test hosted_leave dont_save`: ok
5. `cargo test --locked -p aegis-workbench --test hosted_leave a_lock_broken`: ok
   (all 5 in one run: 5 passed)
6. `cargo test --locked -p aegis-workbench --test hosted_edit --test folder_view --test start_server`: 4 + 16 + 6 passed
Before you commit: `cargo fmt --all` clean; `scripts/ci.sh` "all steps passed in 9 crate(s)"; hosted_leave 5 passed.

Notes:
- Disconnecting: tonic 0.14 runs each accepted connection in its own `tokio::spawn`, so `handle.abort()` on the serve task alone would leave the client connected. `TestServer::serve` therefore keeps a `try_clone` of each accepted std socket, and a drop guard in the serve task calls `shutdown(Both)` on them. When the task is aborted, every connection drops. The disconnect is still `handle.abort()` plus a 100 ms sleep. The address is taken from a probe bind on port 0 and bound again with a 2 s retry on AddrInUse. `registry.shutdown()` is never called.
- `leave_hosted` sends `CloseProject` with `send_and_wait(HOSTED_ECHO)` instead of a bare `send`. Then the next pump cannot see a stale `LeaveView::Failed` left by an earlier attempt, and a close with nothing pending finishes right away instead of on the next 50 ms pump. A refused send sets `workbench-hosted-busy`.
- `Leave::Open` while hosted shows `workbench-hosted-no-folder`, as the prompt says.
- On Cancel the closing note is cleared (`set_note(None)`), so the status bar stops saying "Closing".
- `set_hosted_leave_timeout` sets the timeout on the current `HostedLink`. A reopen makes a new link with the 10 s default.
- In this gpui version `simulate_prompt_answer` takes the button label, not an index (as in folder_view.rs). The tests answer "Cancel" for index 2 and "Don't save" for index 1.
- Assertions added beyond the prompt: no edits are accepted while closing (back_to_start test), editing works again after Cancel, Don't save keeps an edit the server had already confirmed, and the offline test checks the edit is still pending after 500 ms offline (the disconnect is real).
- Source lines changed (without tests and locales): about 194, below the cap of 300.

NEXT: reviewer
