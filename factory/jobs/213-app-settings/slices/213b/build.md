# Build 213b

Commit: 7c48a51e03af959f02298b4c5fce425be500d3a6 Open an App settings window with Accounts and License (213b)

Files:
- crates/aegis-workbench/src/app/app_settings.rs (new: `SettingsSource`, `AppSettingsEvent`, `AppSettingsView` and its render)
- crates/aegis-workbench/src/app/shell.rs (`open_app_settings`, `app_settings`, `app_settings_window`, `settings_source`, global `OpenAppSettings` fallback, pump feeds `set_source`, `WorkbenchEvent::OpenAppSettings` arm)
- crates/aegis-workbench/src/app/commands.rs (`"app-settings" => OpenAppSettings`; first in the AegisTARA menu)
- crates/aegis-workbench/src/app/mod.rs (module and re-exports)
- crates/aegis-workbench/src/app/workbench.rs (`WorkbenchEvent::OpenAppSettings`, run arm)
- crates/aegis-client/src/command_table.rs (row `app-settings`, `cmd-,`, 44 rows)
- crates/aegis-client/tests/command_table.rs (count 44)
- crates/aegis-client/locales/{en,ja,pseudo}/main.ftl (cmd-app-settings, tip, six app-settings-* strings)
- crates/aegis-workbench/tests/app_settings_view.rs (new, three tests a/b/c)

Done when:
1. `cargo test --locked -p aegis-workbench --test app_settings_view`: ok, 3 passed.
2. `cargo test --locked -p aegis-workbench --test command_wiring`: ok, 4 passed.
3. `cargo test --locked -p aegis-client --test command_table`: ok, 5 passed.
4. Owner check, not tried (needs a screen): `⌘,` on the start screen and in a project opens the window; it looks right in light and dark.
Also `cargo fmt --all` and `scripts/ci.sh crates/aegis-client crates/aegis-workbench`: all steps passed.

Notes:
- **Line cap: 549 counted lines against a cap of 540 (9 over).** The breakdown is app_settings.rs 416, shell.rs 93, locales 24, and 16 in the other files. I already trimmed it from 600 with real simplifications (helpers `me()` and `signed_in()`, one array for the three password fields, a single bounds variable). The rest is one doc line per public item, plus the required `on_enter` match and confirmation-strip API. Lesson L28 says not to compress code to fit the cap. I ask the planner to raise the cap for 213b to about 560. Nothing else is missing.
- The settings window is a separate `Root` window. It receives the main window's session, sign-in view, `server_project` and license through `Shell::pump` → `set_source`. `set_source` redraws only when the revision, sign-in view, `server_project` or license changes. `seen` starts as `None`, so the first pump redraws once.
- `OpenAppSettings` has one global `App::on_action` handler, registered in `Shell::new`. It is the fallback when no workbench is focused. A focused workbench handles the action in `run` and emits `WorkbenchEvent::OpenAppSettings`, and the shell turns that into a call to `open_app_settings`. Opening again brings the existing window to the front. After the window is closed, the next open makes a new view (test a).
- No `Command` or `Confirm` is formatted anywhere. The password inputs are cleared after every `change_password` call, whether the check failed or the command was sent.
- The tests copy only the helpers they use from `start_server.rs` (`on_start` and `draw` left out), plus `settings`, `with_settings`, `signed_in_admin` and `open_settings`.

## Rework 1

Commit: 7ef8e86e06429897577da25a60d97c93d4f39e01 Trim the App settings view under the review cap (213b rework)

Gate item: 549 counted lines against a cap of 540. It is now 537 (no non-test change was compressed onto skipped-format lines; L28 respected).
- `render_accounts`: the account lines go straight into `col().children(...)`. The extra `collect::<Vec<_>>()` is gone (-5).
- License body: `col().children(self.license_lines())`. Strings are text children of the flex column, with no `div` per line (-2).
- Search subscription: redraws on any `InputEvent` instead of matching only `Change`. Redrawing on focus, blur or enter is harmless (-4).
- shell.rs: removed a blank line splitting the `use super::...` group (-1).
- I tried and reverted two inlinings (`account_lines`, `signed_in`) and a non-match form of `change_password`. rustfmt made them longer.

Checks: `app_settings_view` 3 passed, `command_wiring` 4 passed, `command_table` 5 passed. `cargo fmt --all` and `scripts/ci.sh crates/aegis-client crates/aegis-workbench`: all steps passed.

NEXT: reviewer

## Rework 2

Commit: 462e123317e345384534a4e715b56341d9b1c2a4 Test that the workbench opens a closed App settings window (213b rework)

Review Finding 1 (test a only found an already-open window from the workbench): fixed. In test a, after `w.run("app-settings")` finds the open window, the test now closes the settings window, runs `w.run("app-settings")` again, and checks that `settings()` is `Some`, that its entity id differs from `first`, and that `windows().len() == 2`. The category, account, license and search checks then run on this new view. The final close-and-reopen step stays and now compares against the second entity.
- Mutation check: with the `"app-settings" => cx.emit(WorkbenchEvent::OpenAppSettings)` arm at workbench.rs:1364 deleted, test a fails at the new `expect("settings opened from the workbench")`. I restored the arm afterwards.

Checks: `app_settings_view` 3 passed. `cargo fmt --all` and `scripts/ci.sh crates/aegis-client crates/aegis-workbench`: all steps passed.

NEXT: reviewer
