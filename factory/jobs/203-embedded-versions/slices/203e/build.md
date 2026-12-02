# Build 203e

Commit: fb4dea1 Show server baselines and confirmed changes in the Versions tab and compare with a server baseline (203e)

Files:
- crates/aegis-workbench/src/app/versions_tab.rs
- crates/aegis-workbench/src/app/hosted.rs
- crates/aegis-client/locales/en/main.ftl
- crates/aegis-client/locales/ja/main.ftl
- crates/aegis-client/locales/pseudo/main.ftl
- crates/aegis-workbench/tests/versions_hosted.rs (new)

Done when:
1. `cargo test --locked -p aegis-workbench --test versions_hosted`: ok, 3 passed (baseline confirmed at the server's change number with identity `iso21434-r155`, confirmed changes listed, compare shows `Added` "Spare ECU", stop clears it)
2. Same command: `save_and_restore_are_not_offered_on_a_server` passes (both refused with the exact notes)
3. `cargo test --locked -p aegis-workbench --test versions_view`: ok, 6 passed; `--test hosted_edit`: ok, 11 passed
4. `cargo fmt --all` then `scripts/ci.sh`: all steps passed in 8 crates (fmt, clippy, test)

Notes:
- Source lines without tests: 207+/38- in versions_tab.rs, 2+/1- in hosted.rs, 3 locale lines; about 212 added lines, under the 300 cap.
- `mark_baseline` and the server compare return `session.send(..).is_ok()` rather than a bare `true`. They return false only when the session is gone. On a server project `mark_baseline` skips the local read-only refusal, because the session's `CreateBaseline` needs no edit lock. It refuses only while leaving, or when the name is blank.
- The server compare lives in a small private helper, `compare_server_baseline`. An id that is not a row of the tab gets the `VersionError::UnknownVersion` text as its note. A row that cannot be compared gets its `why_not`.
- `stop_comparing` sends `CompareWith(None)` and also clears the tab at once. The next pump then shows the session's `None`. `close_versions` sends `CompareWith(None)` as well.
- `set_hosted_state` returns false without notifying only when it is already hosted, unlocked, has no base, and the rows, changes, banner and comparison are all equal.
- In hosted mode the changes section (`versions-changes`, `max_h` 240, scrolls) sits between the list and the comparison.
- The test harness was copied from figures_view.rs lines 1-245. The unused `session()` helper and its imports were dropped so clippy stays clean.


## Rework 1

Commit: 6904fe9 Let the server session clear the comparison when comparing stops on a server project (203e)
Files: crates/aegis-workbench/src/app/versions_tab.rs

Review finding (stop_comparing on a server project cleared the tab locally, so the test could not fail): fixed by the reviewer's first option. On a server project `stop_comparing` now sends `CompareWith(None)` and returns without touching the tab. The session's `None` reaches the tab on the next poll through `refresh_versions`, so the screen no longer flickers. The local branch still clears the tab directly. The test is unchanged: its `until("comparison stopped", ..)` now waits for the session.
Mutation check: with the send removed, `a_server_baseline_is_confirmed_and_compared` times out at "comparison stopped" (FAILED); with the send restored it passes.

Done when:
1-2. `cargo test --locked -p aegis-workbench --test versions_hosted`: ok, 3 passed
3. `--test versions_view`: ok, 6 passed; `--test hosted_edit`: ok, 11 passed
4. `cargo fmt --all` then `scripts/ci.sh`: all steps passed in 8 crates (fmt, clippy, test)

NEXT: reviewer
