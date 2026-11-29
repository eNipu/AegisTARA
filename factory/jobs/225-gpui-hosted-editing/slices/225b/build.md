# Build 225b

Commit: bd4e652 Edit server projects in the GPUI workbench through the shared session (225b)

Files:
- crates/aegis-workbench/src/app/hosted.rs (new: HOSTED_ECHO, HostedLink, show_hosted, pump_hosted, sync_hosted, hosted_edit, hosted_command, hosted_changed, hosted_status)
- crates/aegis-workbench/src/app/mod.rs, workbench.rs, files.rs, server.rs, shell.rs, commands.rs, icons.rs
- crates/aegis-client/src/command_table.rs (39 rows), crates/aegis-client/tests/command_table.rs (39)
- crates/aegis-client/locales/{en,ja,pseudo}/main.ftl (6 cmd keys, 4 workbench keys)
- crates/aegis-workbench/tests/hosted_edit.rs (new, 4 tests)

Done when:
1. `cargo test --locked -p aegis-workbench --test hosted_edit an_edit_reaches`: ok
2. `cargo test --locked -p aegis-workbench --test hosted_edit a_second_editor`: ok
3. `cargo test --locked -p aegis-workbench --test hosted_edit a_broken_lock`: ok
4. `cargo test --locked -p aegis-workbench --test hosted_edit read_only_edits`: ok
5. `cargo test --locked -p aegis-workbench --test start_server --test command_wiring --test read_only`: ok (6, 4, 5 passed); `cargo test --locked -p aegis-client --test command_table --test palette`: ok (5, 7 passed)
Before you commit: `cargo fmt --all` clean; `scripts/ci.sh crates/aegis-client crates/aegis-workbench`: all steps passed; `cargo test --locked -p aegis-workbench --test hosted_edit`: 4 passed.

Notes:
- `hosted_edit` and `hosted_command` take `cx` in addition to the prompt's signature, because `sync_hosted` needs it to refresh the views.
- How notes work: `hosted_command` clears the note after the send is accepted, so any note left after `sync_hosted` came from the session. `hosted_changed` wraps `changed_skipping` and puts that note back when the result is `Ok`. In `sync_hosted`, a newer replica also keeps the current note across its in-place `changed(Ok(()))`. Without that, the "edit lock was lost" warning was wiped by the resync that follows it, one pump later, and the broken-lock test failed on exactly that. Only the user's next action replaces a session warning.
- `seen_notice` moves to the newest notice id of every severity. Only Warning/Error notices are shown.
- `files.rs` `replace` now sets `hosted = None` and calls `replace_workspace(Workspace::new(project, 0), …)`. `replace_workspace` sets `saved_seq` from the workspace's `confirmed_seq` (0 for local, the same as before).
- The broken-lock test waits for bob's `admin_text == "Break the edit lock: done."`. Bob's `lock_holder` does not clear after `BreakLock`, because the session only reports the admin result.
- The second-editor test waits with `until` for `note()` to be non-empty after `begin-edit`, because the LockHeld warning arrives after the 250 ms echo.
- In the first test the wait for "saved" also waits for `numbers == Checked` before asserting it, since the server's risk check can land after the save.
- `Workbench::show_project` is kept (public, now unused by the shell).
- Source lines without tests and locales: about 360 added. The prompt gives no cap.

NEXT: reviewer
