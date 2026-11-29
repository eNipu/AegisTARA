# Build 213d

Commit: 0047a6e Show sessions, the event log and Project access in App settings (213d)

Files:
- crates/aegis-client/src/app_settings.rs (ROLE_KEYS, role_label_id, member_key, event_group_label_id)
- crates/aegis-client/locales/{en,ja,pseudo}/main.ftl (23 new ids each, in the job-213 block)
- crates/aegis-client/tests/app_settings.rs (roles/keys/labels test; job-213 block id test)
- crates/aegis-workbench/src/app/app_settings.rs (fields event_group, member_name, member_group, member_role=1; on_enter Administration/Project; Project body)
- crates/aegis-workbench/src/app/app_settings_admin.rs (sessions, ask_revoke, events, events_error, set_event_group, refresh_admin; sessions and event-log sections, Refresh button)
- crates/aegis-workbench/src/app/app_settings_project.rs (new: members, add/change/remove, lock_line, ask_break_lock, check_audit, role_choice, render_project)
- crates/aegis-workbench/src/app/mod.rs (module registered)
- crates/aegis-workbench/tests/app_settings_view.rs (new test sessions_event_log_and_project_access, parts a-d)

Done when:
1. `cargo test --locked -p aegis-workbench --test app_settings_view`: 6 passed, 0 failed.
2. `cargo test --locked -p aegis-client --test app_settings`: 12 passed, 0 failed.
3. `scripts/ci.sh`: fmt, clippy, test ok; all steps passed in 8 crates.
4. Owner check (needs a screen, not tried): open a server project, press Cmd+, and check that Project access shows the members and, for an administrator, the edit lock and the audit check. Check that Administration shows the sessions and the event log with its filter chips. Check both in light and dark.

Notes:
- Counted lines (outside tests): 524. Cap is 580.
- The job-213 block test collected 95 ids from en, which matches the hand count. Before this slice, ja and pseudo already had all 72 ids from 213a-213c, so I added no missing 213b/213c ids.
- `refresh_admin` reuses `on_enter(Administration)`, which sends LoadUsers, LoadSessions and LoadEvents. Nothing is duplicated.
- If the role index is out of range, `add_member` falls back to "viewer", the least capable role, instead of indexing `ROLE_KEYS[...]` directly. `member_role` is only set from 0..6, so this cannot happen in practice.
- The Project section shows `members_error` in the danger colour. When there is no members error, it shows the add form's `form_error` ("Type a user or group name.") in the same place.
- The admin check for the edit-lock and audit sections reads `vm.me.admin` directly, because `AppSettingsView::me` is private to app_settings.rs.
- The server accepted every membership change the admin made. No server change was needed.
- No `Command` or `Confirm` is formatted with `{:?}` anywhere.

NEXT: reviewer
