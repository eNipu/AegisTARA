## Title

225 GPUI hosted editing: edit server projects in the GPUI workbench through the shared Session

## Design Reference

- Backlog line `(225-gpui-hosted-editing)` in `factory/backlog.md`; table row `225-gpui-hosted-editing` in `docs/design/workbench-breakdown.md` (group 5).
- `factory/jobs/207-gpui-spec/spec.md` section 2 (hosted target: "an adapter sends `Command`s to the shared `Session`"), section 2.1 (row "GPUI hosted": today a read-only snapshot; saved means the accepted server sequence) and the transition policy under it. Owner-approved 2026-11-29 with mockup 206.
- Decisions D4 and D23 (`docs/decisions.md`): one editor per project, others read a saved version; no live stream.
- Delivered prerequisites: 214 (auth origin isolation), 218 (session drain, `crates/aegis-client/src/session.rs` `DrainAction`, `begin_drain`, `abort_drain`), 219 (GPUI save/leave transitions, `crates/aegis-workbench/src/app/files.rs` `leave`/`ask`/`finish`), 224 (engine compatibility, `NumbersCheck::NotComparable`, `begin_edit` refusal).
- Code: `crates/aegis-client/src/{session.rs,state.rs,workspace.rs,command_table.rs}`, `crates/aegis-workbench/src/app/{server.rs,shell.rs,workbench.rs,files.rs}`, `crates/aegis-workbench/src/local.rs`.

## Problem & Goal

Today a GPUI user who opens a company-server project sees a downloaded snapshot that cannot be changed. The read-only reason even says editing "comes in a later version". The Slint app can edit server projects, so GPUI cannot replace Slint (job 192) until it can do the same.

After this job the GPUI workbench edits a server project through the same `Session` the Slint app uses. The session owns the only writable copy, the edit lease, the queue of edits and the server confirmation. The workbench shows a read-only replica of the session's project. It never applies an edit itself, and it never saves anything on its own. Business value: consultants and customer teams can do hosted TARA work in the new UI. "Saved" means the server accepted the change, and the risk numbers on screen are the ones the server checked. Closing, losing the lock or losing the network never drops work without telling the user.

## Acceptance Criteria

1. `Workspace::revision()` changes on every change to the project (apply, undo, undo_to, redo, rejection rollback, suggestion accept, reset). Two different `Workspace` values never share a revision. `Workspace::replica()` / `Workspace::from_replica()` copy the project and its evaluation cache without recomputing. Check: `cargo test --locked -p aegis-client --test hosted_status`.
2. `ProjectView::current` (an `Arc<Replica>`) is the session's project with pending edits included. `ProjectView::current_rev` changes only when that project changed. An edit shows in `current` before the server confirms it; undo removes it; a lease loss resets it to the server's copy. Check: `cargo test --locked -p aegis-client --test session hosted_`.
3. `Session::send_and_wait(command, timeout)` returns the first view model published after the actor has handled that command, or after `timeout`. `ViewModel::handled` counts the commands the actor has handled. Check: `cargo test --locked -p aegis-client --test session hosted_`.
4. `ProjectView::leaving` reports `Waiting { pending }` while a CloseProject/OpenProject drain waits, and `Failed { reason }` after such a drain was aborted. `Command::CancelLeave` stops a waiting drain and keeps the edits queued, and they are saved later. `Command::DiscardAndClose` rolls back unconfirmed edits with a notice, then closes and releases the lease; a reopen shows neither discarded edit. Check: `cargo test --locked -p aegis-client --test session hosted_`.
5. `aegis_client::hosted::HostedStatus` gives the read-only reason and status line for each state (editing, read-only, held by someone, reloading, incompatible engine, saving N, saved, and each numbers check). The reasons and status lines exist in en, ja and pseudo. Check: `cargo test --locked -p aegis-client --test hosted_status`.
6. In GPUI against a real local server: Edit takes the lock, an edit made in a table, the inspector or the tree reaches the server, and undo reverts it. After back to Start and reopen, the project equals the last accepted sequence. Check: `cargo test --locked -p aegis-workbench --test hosted_edit`.
7. Server-confirmed risk: once saved, the session reports `NumbersCheck::Checked` with `risks_verified_seq == Some(confirmed_seq)`. The workbench's residual-risk pills equal pills recomputed from a second user's fresh download of the project. Check: `cargo test --locked -p aegis-workbench --test hosted_edit`.
8. Competing editor: when another user holds the lock, the workbench is read-only and names the holder, and Edit is refused with the server's reason. After the other user saves, Reload shows their change. Check: `cargo test --locked -p aegis-workbench --test hosted_edit`.
9. Rejection: when an admin breaks the lock, the next edit is refused by the server. The workbench goes read-only, the unconfirmed edit disappears, undo is off, and the status bar shows the session's notice. Check: `cargo test --locked -p aegis-workbench --test hosted_edit`.
10. Disconnect and reconnect: edits made while the server is unreachable stay pending ("Saving"), are accepted after the server is back, and survive a reopen. Check: `cargo test --locked -p aegis-workbench --test hosted_leave`.
11. Close with pending work: Back to Start or closing the window waits for the drain. If the wait passes the leave timeout or the drain fails, one dialog offers Try again / Keep waiting, Don't save and Cancel. Cancel keeps the project open with its edits queued. Don't save discards only what the server has not confirmed. A failed drain (lock broken while leaving) leaves the workbench read-only with the reason shown. Check: `cargo test --locked -p aegis-workbench --test hosted_leave`.
12. The whole workspace passes. Check: `scripts/ci.sh`.

## Decisions

- One authority: the workbench's `Workspace` in hosted mode is a replica copied from `ProjectView::current`, replaced in place (tabs kept) whenever `current_rev` changes. Edits and undo/redo are only sent as `Command`s. Reason: the backlog forbids a second writable copy.
- Synchronous feel without prediction: the workbench sends with `send_and_wait` (bound `HOSTED_ECHO`, 250 ms) and reads the echo, so callers that select a new row right after an edit keep working. The actor applies edits optimistically without waiting for the network, so the wait is short. Reason: predicting edits in the replica would need rollback rules and would become a second authority.
- The workbench validates an edit with `Edit::to_ops` on the replica before sending, so an invalid edit is refused at once and an empty one is not sent. Nothing is applied locally.
- `Workspace::revision()` comes from one process-wide atomic counter. Reason: a resync replaces `open.ws`, and a per-value counter could repeat a cached number.
- Copying the replica costs O(project size) on the session thread and again on the UI thread, once per project change (not per publish). Measuring this against the `large` 50 ms budget is a follow-up. If it fails, sharing structure is a separate job (P3).
- The edit lock is explicit: new commands `begin-edit` ("Edit"), `end-edit` ("Stop editing") and `reload-project` ("Reload"), appended at the end of the command table. Reason: D4/D23. Taking the lock on open would block colleagues who only read.
- In hosted mode, Save commits open cell editors and says changes are saved automatically. Save As and Open Folder are refused with a note to go back to Start. Reason: exporting a server project to a folder is not in this job, and mixing a folder with a session would create two authorities.
- Discard means "drop what the server has not confirmed". An edit already in flight when Don't save is chosen may still be accepted if it reached the server before the lease release, and a reopen shows the server's truth.
- "Rejection" in the real-server tests is the server refusing a submit after an admin broke the lock (`LockInvalid`) and refusing the lock (`LockHeld`). `RejectedOp`/`StaleBase` need fault injection and stay covered by the existing `aegis-client` session tests.
- The workbench does not swap server risk numbers into its pills when `NumbersCheck::ServerNumbersShown`. It shows that state in the status line instead. Out of scope here.
- Leave timeout: 10 s by default, settable per workbench for tests (`set_hosted_leave_timeout`).

## Out of scope

- Hosted baselines, history, versions, reports export from the server, figures, memberships and admin screens (203, 209, 213).
- Draft forms (`BeginDraft`/`CommitDraft`). The GPUI tables create rows with direct edits.
- Swapping in the server's risk numbers when the engines disagree.
- Performance work on replica copies beyond recording the cost.
- Any change to the Slint app, the server or the snapshot/op formats.
