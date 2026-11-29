VERDICT: CHANGES

# EGM Spec Audit (Tier 2): 213-app-settings

Synthesis of `egm-codebase-details.md` (PASS) and `egm-implementation-readiness.md` (CHANGES).

## Codebase details: PASS

Every symbol, field, signature, file path, session text and `allow` path in the spec and prompts matches `master` (041322d). The server enforces every admin action (`NotAdmin`, `Permission::Manage`). No prompt logs, stores or prints a password, and `Confirm::ResetPassword` has a hand-written `Debug` that hides the password, with a test. `aegis-server` is already a dev-dependency of the client, so `new_deps: false` holds.

## Blocking defects (planner fixes once before 213a builds)

1. **213b `max_lines` 590 is unrealistic (~690 estimated).** It copies 165 lines of test helpers from `start_server.rs` and adds the window, shell wiring, command row and locales. Fix: move the Accounts password-change form and its test steps to 213c (about 120 lines spare), or copy only the helpers the tests use and set an honest cap.
2. **213d sits at its cap (~600 / 590).** Recount, then raise the cap or cut (write the role chooser once and use it in both the rows and the add form). Recheck 213c after fix 1.
3. **Acceptance criterion 9 is not falsifiable for the ~50 Fluent ids added in 213b-213d.** Only the 213a ids and the role and event-group ids are checked in `ja` and `pseudo`, and 213c edits the client locales without client `ci`. Fix: in 213d, add a client test that every id in the `# App settings (job 213)` block of `en/main.ftl` resolves in `Ja` and `Pseudo`, or name the existing parity test that already covers it.

## Non-blocking

- 213b `set_source` assumes `SignInView` and `LocalLicense` are `PartialEq`, and neither file is in `allow`. Say what to compare if they are not.
- 213c `create_user_from_fields` should clear the inputs on `Err` too (both auditors noted this).
- 213b: state that the global `OpenAppSettings` handler is the fallback for when no workbench is focused.
- `spec.md` attributes the `Command` variants to `session.rs` 2705-2760; they are declared in `commands.rs` 4645-4680 (the prompts are right).
- Reviewer: check that no `{:?}` of a `Command` (which shows passwords) reaches a log or notice.

No architectural contradiction with `docs/decisions.md` was found, so the owner does not need to stop the job.
