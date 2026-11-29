VERDICT: PASS
## For the owner
What changed: Administrators now get an Administration page in the App settings window. They can create users, make someone an administrator or take that away, disable or enable a user, set a new password, delete a user, and see the password-login switch.
Disabling, setting a password, deleting and turning password login off all ask first in the confirmation strip. Granting or removing admin rights and enabling a user happen straight away.
16 new text strings in English, Japanese and pseudo. Two new tests drive a real password server from start to finish.
Look at: crates/aegis-workbench/src/app/app_settings_admin.rs:104-120 (`ask_reset_password`): the typed password is cleared from the input but stays in memory inside the waiting confirmation until you confirm or cancel. That is how 213a designed it, and nothing logs it.
crates/aegis-workbench/src/app/app_settings_admin.rs:189-216 (`render_password_login`): until the server settings load, the button reads "turn password login off". Pressing it only opens the confirmation, and the server refuses when there is no company login.
crates/aegis-workbench/src/app/app_settings_admin.rs:218-298 (`render_user`): there is one shared reset-password input for all users, and each row's buttons change their label with the user's state. Needs your on-screen check in light and dark.
Risk: low. Every action goes through `aegis_client::session`, which this slice did not change. The test checks each action against the live server: bob's new password logs in and the old one is refused. A cancelled delete keeps bob and a confirmed one removes him. Before confirming a disable, bob stays enabled. Turning password login off without a company login is refused and login stays on. A non-admin sees only Accounts and License, and the test first waits for carol's `me` to load. No password is logged or formatted with `{:?}`. The password inputs are cleared after sending or asking.
View: git -C factory/worktrees/213-app-settings diff 462e123317e345384534a4e715b56341d9b1c2a4..HEAD
## Findings
- none
## Lesson
none
NEXT: human
