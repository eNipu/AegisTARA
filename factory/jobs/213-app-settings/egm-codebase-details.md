VERDICT: PASS

# EGM codebase-details audit: 213-app-settings

Fresh-context check of `spec.md`, `plan.json` and `prompts/213a-213d.md` against the code on `master` (041322d).

## Verified against the code

- Client core: `ConnectionView::Online { license: Option<LicenseView> }` (state.rs 19-31), `LicenseKind` 44, `LicenseView` 55, `from_info` 83, `lines` 110, `Notice` 229, `Me { subject, display_name, admin, method }` 339-347, `ServerSettingsView { password_login_enabled, company_login_available }` 369, `UserRow { username, display_name, admin, disabled, last_login, sessions }` 378, `MembershipRow { member, name, role }` 395, `ProjectView.entry` / `lock_holder` 405-411, `ProjectEntry.name`, `ViewModel` fields `revision, connection, project, notices, me, users, admin_text, settings, events, events_error, sessions, memberships, memberships_error, membership_error` (541-579). All match.
- `AdminAction` (view.rs 770-821): `CreateUser{username,display_name,password,admin}`, `SetAdmin`, `SetDisabled{username,disabled}`, `ResetPassword{username,password}`, `DeleteUser`, `RevokeSession{id,username}`, `SetPasswordLogin{enabled}`. Matches 213a step 5.
- `Command` (commands.rs 4534-4680) derives `Clone, Debug, PartialEq, Eq`; `LoadUsers`, `LoadEvents`, `LoadSessions`, `LoadMemberships`, `SetMembership{member,role}`, `RemoveMembership{member}`, `BreakLock` (unit), `VerifyAudit`, `ChangePassword{current,new}`. Matches.
- `SignInView` fields `stage, server_url, transport, server_name, user` and `Stage::{ChooseServer, Online, LoginRequired}` (signin.rs); `LocalLicense { customer, editing, grace, days_left: Option<u64> }`; `Catalog::tr` 155 / `tr_with(&str, &[(&str,&str)])` 168; `Session` is `Clone` (session.rs 186) with `view() -> Arc<ViewModel>` 350.
- `audit.rs`: `EventGroup::{Logins, Exports, AdminActions, Other}`, `EventRow { when, who, what, about, group }`, `SessionRow { id, user, device, started, expires }`, `filter(&[EventRow], Option<EventGroup>)` 137.
- Session texts quoted in prompts exist: "Password login stays on: ..." 1205, "The audit chain is intact: {} change(s) checked." 1237, the two password-change notices 1257/1261, "Break the edit lock" 2740.
- Command table: `[CommandSpec; 43]` at 115, test count `43` at tests/command_table.rs 26; no existing `cmd-,` binding; `"settings-2"` icon already used. `43` appears in no other test, and the row is appended at the end, so no ordering test breaks (L24 checked).
- Workbench: `command_actions!` 37, `set_menus` 112 with AegisTARA menu 126; `Shell { config, server, server_project }`, `server_pane()`, `pump(window, cx)`, `show_workbench` with `WorkbenchEvent::BackToStart` 228; `StartConfig.appearance`; `apply_appearance` (mod.rs 132); `WorkbenchEvent` 168; `Workbench::run` 1247 with `"back-to-start"` 1360; `Workbench::license` (files.rs 52), `StartScreen::license` (start.rs 160); `ServerPane::view` 124, `session` 130, `sign_out` 192, helpers `col/row/muted/field/set_input` 512-554.
- Tests: `start_server.rs` bootstraps `admin` / `"a long admin password"` (57), helpers `until` 159, `connect` 175, `log_in` 184, `run` 194; `Public::connect(&str, TransportKind)` 1073, `Public::log_in(username, password, client_name)` 1122.
- `aegis_server::access::ROLE_NAMES` (pub mod, 53-60) equals the six `ROLE_KEYS` in order; `aegis-server` is already a dev-dependency of aegis-client (Cargo.toml 49), so `new_deps: false` is right (L34).
- Every file a prompt tells the builder to touch is in that slice's `allow` list (L18).

## Server permissions (administration gating)

The window hides categories, but the server enforces every action; nothing relies on the client check alone:
- `admin_accounts` (service.rs 135-140, `NotAdmin` unless `who.admin`) guards server settings, `list_sessions`, `revoke_session`, `list_users`, `create_user`, user updates and `delete_user` (748-872).
- `break_lock` (558/564), `verify_audit` (615/620) and `list_events` (755/761) return `NotAdmin` for non-admins.
- `set_membership` / `remove_membership` require `Permission::Manage` (1278/1321), as the spec's Project-access decision says.
No prompt adds a client-side bypass or changes server code.

## Passwords and tokens

No prompt puts a password or token in a log, file, notice or saved setting. Passwords live only in masked inputs and in `Confirm::ResetPassword` until confirm or cancel; 213b/213c say to clear inputs after sending and never log or print one; 213a requires a hand-written `Debug` that hides the `ResetPassword` password and a test for it. No token is handled. No `tracing` of `Command` values exists in `session.rs` or `connection.rs`.

## Non-blocking notes

1. `spec.md` Design Reference attributes the `Command` variants to `session.rs` lines 2705-2760; they are declared in `commands.rs` 4645-4680 (session.rs holds the handlers). The prompts cite the right file.
2. `Command` derives `Debug`, so `Confirm::command()`, `ChangePassword` and `Admin(CreateUser | ResetPassword)` print passwords under `{:?}`. The prompts forbid logging; the reviewer should check that no `{:?}` of a `Command` reaches a log or notice.
3. 213c `create_user_from_fields` clears the inputs only on `Ok`; on `Err` (empty user name) the typed password stays in the masked input. Nothing is sent or saved, so this is acceptable, but clearing on both paths like 213b's `change_password` would be consistent.
4. L12/L14 (sizing): 213b (590 lines: new window file, shell wiring, command row, three locale blocks) is the tightest slice; the builder must count lines before committing (L12). No re-cut needed now.
5. L27 (hyphenated Fluent ids) and L11 (screen checks as owner checks) are followed in every prompt.
