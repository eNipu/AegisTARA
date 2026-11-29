Commit: 50f142a420069ac7142058e1178b8906280a7852 Publish the session's live project, command echoes and leave state (225a)

Files:
- crates/aegis-client/src/workspace.rs (NEXT_REVISION, revision, Replica, replica, from_replica)
- crates/aegis-client/src/state.rs (LeaveView; ProjectView.current/current_rev/leaving; ViewModel.handled)
- crates/aegis-client/src/session.rs (tickets, send_and_wait, handled, replica, replica_rev, leave_failed, CancelLeave, DiscardAndClose)
- crates/aegis-client/src/commands.rs (CancelLeave, DiscardAndClose)
- crates/aegis-client/src/hosted.rs (new: HostedStatus)
- crates/aegis-client/src/lib.rs (pub mod hosted)
- crates/aegis-client/locales/{en,ja,pseudo}/main.ftl (new read-only-server text, 9 new keys)
- crates/aegis-client/tests/hosted_status.rs (new)
- crates/aegis-client/tests/session.rs (5 hosted_ tests appended)

Done when:
1. `cargo test --locked -p aegis-client --test hosted_status`: 5 passed.
2. `cargo test --locked -p aegis-client --test session hosted_`: 5 passed.
3. `cargo test --locked -p aegis-client --test session`: 34 passed.
4. `cargo build --locked -p aegis-shell -p aegis-workbench`: builds.
Also: `cargo fmt --all` clean; `scripts/ci.sh crates/aegis-client`: fmt, clippy, test all passed.
Source lines (without tests): about 400, under the plan's cap of 540.

Notes:
- Revision: the fresh value is taken once in `apply_labeled` after a successful apply. That covers `apply`, `undo`, `undo_to`, `redo`, `accept_suggestion` and `accept_all_suggestions`, because they all change the project through it. `on_rejected` takes one only when it rolled something back. `reset` and `new` go through `Workspace::new`. A refused apply restores the project and keeps the revision; the test checks this with a duplicate `AddAsset`.
- `CancelLeave` sets `open.ending = false` only when it actually dropped a CloseProject/OpenProject drain. If no leave drain was waiting, clearing `ending` would cancel a running EndEdit drain. `leave_failed` is always cleared.
- `DiscardAndClose` leaves an EndEdit or Shutdown drain alone and drops only a leave drain, as `CancelLeave` does. It does not call `history_cleared`, because the project closes right after.
- `DiscardAndClose` cannot recall a submission that is already in flight. The test passes because the release reaches the server before the delayed `SubmitOps`, so that submission is refused. On a fast link, a batch already accepted by the server stays saved. This follows from the design and is not handled here.
- `hosted_failed_close_reports_the_reason` sends `CloseProject` and waits for `Waiting` before the admin breaks the lock. The prompt lists the steps as break the lock, then `CloseProject`. The test uses the other order because otherwise the lock-loss event can arrive first, and the close then completes at once instead of failing (a race).
- The admin break-lock call is pulled into a helper `admin_breaks_lock` in tests/session.rs. The existing test is unchanged.
- `send_and_wait` test runs on a multi-thread runtime and calls through `spawn_blocking`.

NEXT: reviewer
