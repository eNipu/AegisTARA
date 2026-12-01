VERDICT: PASS
## For the owner
What changed: a new `aegis_client::update_panel` module holds the update address, the check/download state and the text shown to the user, with no server session and no GUI code.
With no update address it gives out no network request at all; `AEGIS_UPDATE_URL` overrides the settings file and locks it; addresses must be https (or http to this computer only).
18 new translated messages (en/ja/pseudo) and 7 tests, including a real signed check and download over TLS on loopback.
Look at: crates/aegis-client/src/update_panel.rs:302 — `start_check` returns `None` when the address is empty; this is the air-gapped-site "no address, no request" guarantee.
crates/aegis-client/src/update_panel.rs:276 — `set_address` order: env lock, busy, https rule, then save; on a failed save the old address is kept.
crates/aegis-client/tests/update_panel.rs:298 — an untrusted signing key leads to CheckFailed, and a wrong hash leads to DownloadFailed with an empty folder, so the existing signature and hash checks are exercised through the panel.
Risk: low. The panel reuses the unchanged manifest and download code in updates.rs, so trust still rests on the signed manifest. It starts no process and no task (the grep for Command/open/reveal is clean), and only `for_this_user` reads the environment. The tests cover the empty address, the environment lock, the address rules, the stale-result guards and a real TLS round trip.
View: git -C factory/worktrees/233-update-check diff b5e6e6bd428697746a0212ff9a28312ebb9957e4..HEAD
## Findings
- none. The tests can fail: removing the `can_check` guard breaks `no_address_means_no_request`; removing the phase guards breaks `stale_results_are_ignored`; a missing locale id breaks `every_phase_is_translated` (it asserts all 9 phases are present in all 3 languages). The failed-save path in `set_address` (`AddressError::Save`, which keeps the old address) has no test. This is minor and simple code, and not a "Done when" item.
## Lesson
none
NEXT: human
