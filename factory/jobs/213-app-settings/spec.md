## Title

213-app-settings: App settings window with Accounts, License, Administration and Project access

## Design Reference

- `factory/backlog.md`, the line ending `(213-app-settings)`.
- `docs/design/project-explorer.md` section 9c (App settings, draft note) and the table row "Administration, accounts, preferences" (line 299).
- `docs/decisions.md` D44 (GPUI replaces Slint; "server administration ... job 213") and ADR `docs/adr/0077-gpui-replaces-slint.md`.
- `docs/engineering-standards.md` section 11 (dialogs and confirmation).
- The old Slint pages: branch `slint-shell`, `crates/aegis-shell/src/controller.rs` (admin handlers near lines 1000-1040 and 2520-2620).
- Client core that already does all the server work: `crates/aegis-client/src/commands.rs` lines 4645-4680 (`Command::LoadUsers`, `LoadEvents`, `LoadSessions`, `Admin(AdminAction)`, `LoadMemberships`, `SetMembership`, `RemoveMembership`, `BreakLock`, `VerifyAudit`, `ChangePassword`, declared there), `crates/aegis-client/src/session.rs` (where they are handled, lines 2705-2760), `crates/aegis-client/src/state.rs` (`ViewModel` lines 540-579, `Me`, `UserRow`, `MembershipRow`, `ServerSettingsView`, `LicenseView`), `crates/aegis-client/src/view.rs` (`AdminAction` lines 770-821), `crates/aegis-client/src/audit.rs`.

## Problem & Goal

D44 removed the Slint app, and with it the only screens where an administrator manages a company server: users, the password-login switch, open sessions, the event log, the audit-chain check, project members, breaking an edit lock, and a user changing their own password. Today a customer who installs the server cannot add a colleague, reset a forgotten password, end the sessions of someone who left the company or prove the project history is untouched. That blocks every server deployment, so the consultancy cannot hand a server to a customer (business value, rule P7).

This job adds an App settings window to the GPUI app, opened with `⌘,` (`Ctrl+,` on Windows), the palette or the AegisTARA menu. It has a category list with a search box on the left and the chosen category on the right. This job ships four categories:

- **Accounts and servers**: who is signed in, how, to which server; change your own password; sign out.
- **License**: the server's license, or the local license file.
- **Administration** (administrators only): password-login switch; users (create, admin on/off, disable/enable, set a new password, delete); open sessions (end one); event log with a group filter.
- **Project access** (while a server project is open): members (add, change role, remove); for administrators also break the edit lock and check the audit chain.

All server work already exists in `aegis_client::session`; this job is the client rules (a small testable module) and the GPUI window. Each moving part maps to one lost Slint function; nothing else is added.

## Acceptance Criteria

1. `aegis_client::app_settings::categories(admin, server_project)` gives Accounts and License always, Administration only for an administrator, Project access only while a server project is open, in that order. Check: `cargo test --locked -p aegis-client --test app_settings`.
2. Search over category names and row labels, case-insensitive, gives the hand-written expected categories for "password", "SEAT", "lock" and the empty query. Check: same test.
3. Every confirmation (`Confirm`) names the thing in its title and maps to exactly one session command; the password and new-user forms refuse empty fields and differing new passwords. Check: same test.
4. `⌘,` / the palette entry "App settings" / the action from the start screen opens one settings window; asking again does not open a second one. Check: `cargo test --locked -p aegis-workbench --test app_settings_view`.
5. Signed in as an administrator on a password server, Accounts shows the user and the method, a wrong current password is refused by the server with a notice, a right one changes it (log in again with the new one works), and Sign out returns the server pane to the login form; Sign out is disabled while a server project is open. Check: same test.
6. Administration: create user `bob`, grant and remove admin rights, disable (after a confirmation) and enable, set a new password (after a confirmation; bob logs in with it), delete (after a confirmation; Cancel keeps bob). Turning password login off on a server without company login is refused and stays on. Check: same test.
7. Administration: the session list shows bob's session after bob logs in, and ending it (after a confirmation) removes it; the event log shows the logins and the Logins filter keeps only login rows, the Exports filter shows none. Check: same test.
8. Project access on a server project: add `user:bob` as reviewer, change to analyst, remove; Check audit chain says the chain is intact; Break the edit lock asks first and then reports a result. Check: same test.
9. Every new Fluent id exists in `en`, `ja` and `pseudo`: the command-table test covers `cmd-app-settings` and its tip; a 213d test reads every id in the `# App settings (job 213)` block at the end of `en/main.ftl` (at least 90 ids, written by hand as the floor) and checks each resolves in `Ja` and `Pseudo`. Check: `cargo test --locked -p aegis-client --test command_table --test app_settings`.
10. Whole workspace gate. Check: `scripts/ci.sh`.
11. Owner check (needs a screen, not an agent): press `⌘,` on the start screen and in a server project; the window looks like the rest of the app in light and dark.

## Decisions

- A separate OS window, one at a time, as section 9c says; a second request activates it. Reason: like Zed, and it stays open beside the workbench.
- Only Accounts and servers, License, Administration and Project access ship now; Appearance, Language, Keymap, Editor, AI providers, Developer and the default/user layer model come later. Reason: the backlog line says these parts come first; the others already work from menus.
- Members, edit-lock break and audit check live in a "Project access" category shown while a server project is open, not under Administration. Reason: they act on the open project, and members need the project's `manage` permission, not administrator rights.
- Confirmations are an inline strip in the settings window (title naming the thing, red main button that says the action, Cancel), not a modal overlay. Reason: the workbench has no dialog component yet; the strip keeps every section 11 rule except the focus trap, which a settings window does not need.
- Removing a member and changing a role need no confirmation; deleting a user, setting a password, disabling a user, ending a session, breaking a lock and turning password login off do. Reason: section 11, rule 1 (cannot be undone or ends other users' sessions).
- Sign out is disabled while a server project is open, with a line that says to close the project first. Reason: leaving a server project drains pending edits through Back to Start; a second way out would skip that.
- Texts the session already produces (`admin_text`, notices, `LicenseView::lines`, event rows) stay as the session writes them (English). Reason: translating them is a client-core change outside this job.
- Search matches category names and row labels only, not values. Reason: enough to find a setting; values change.
- Every new Fluent id of slices 213a-213d goes inside the one `# App settings (job 213)` block at the end of each `main.ftl` (except `cmd-app-settings` and its tip, which sit next to the other `cmd-` rows). Reason: one test then checks all of them in `ja` and `pseudo`; no existing test compares the three catalogs.
- `max_lines` counts only what `factory/verify.py` counts: `*/tests/*`, fixtures, benches, fuzz, docs and `*.md` are left out; `.ftl` locales and `Cargo.toml` count. Estimates (counted lines): 213a ~370, 213b ~400, 213c ~320, 213d ~430; caps are about a third above. Reason: the audit counted test helpers that the gate ignores.
- Reviewer: no `{:?}` of a `Command` or `Confirm` reaches a log, notice or label, since `Command` shows passwords in `Debug`. Reason: the server-side redaction does not cover client-side formatting.
- API tokens, backups and a roles/permissions editor are not built: the server has no API for them. Server project rename and delete are job 229; update check is job 233.

## Out of scope

- Appearance, Language, Keymap, Editor, AI providers and Developer categories; the default/user settings layers.
- Any server or protocol change; any change to `aegis_client::session` or `connection`.
- Translating session-made texts.
- Slint (`crates/aegis-shell` no longer exists on `master`).
