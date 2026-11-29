# Build 213c

Commit: 839b744 Manage server users and the password-login switch in App settings (213c)

Files:
- crates/aegis-workbench/src/app/app_settings_admin.rs (new, 299 lines)
- crates/aegis-workbench/src/app/app_settings.rs (new fields, `on_enter(Administration)` sends `LoadUsers`, Administration body calls `render_admin`; `tr`, `col`, `row`, `muted`, `field`, `set_input` made `pub(super)` for the sibling module)
- crates/aegis-workbench/src/app/mod.rs (`mod app_settings_admin;`)
- crates/aegis-client/locales/{en,ja,pseudo}/main.ftl (16 keys each, appended at the end of the `# App settings (job 213)` block)
- crates/aegis-workbench/tests/app_settings_view.rs (two tests and helpers)

Done when:
1. `cargo test --locked -p aegis-workbench --test app_settings_view`: 5 passed (new: `administration_manages_users_and_the_login_switch`, `a_user_without_admin_rights_sees_no_administration`).
2. `scripts/ci.sh crates/aegis-client crates/aegis-workbench`: all steps passed in 2 crates; `cargo test --locked -p aegis-client --test app_settings`: 10 passed.
3. Owner check, not tried (needs a screen): open Administration in the settings window and look at the users table and the confirmation strip in light and dark.

Notes:
- Counted lines (outside tests): 48 locale + 35 app_settings.rs + 1 mod.rs + 299 new file = 383, under the 430 cap.
- Passwords: `create_user_from_fields` always clears the password input, and on success the user name and shown name too. `ask_reset_password` clears the reset input once the request sits in `Confirm::ResetPassword`. Nothing is logged or formatted with `{:?}`.
- Element ids: row buttons use `("app-settings-user-admin" | "-disable" | "-reset-password" | "-delete", ix)`. The grant/remove and disable/enable pairs share one id per row, and the label changes with the state.
- The password-login state lines show only once settings are loaded. The switch is a danger button when it turns login off (it goes through the confirmation strip).
- Non-admin test: before reading `categories()` it waits until the account lines show carol's shown name "Carol", which comes only from `me`. That way the check cannot pass while `me` is still unloaded.
- `ask_reset_password` also clears a stale `form_error` when it succeeds. The prompt did not ask for this, but it matches `change_password`.
- Pseudo strings follow the file's rule: lowercase vowels and y get accents, placeables stay as they are, and each string is wrapped in ⟦…␣⟧.

NEXT: reviewer
