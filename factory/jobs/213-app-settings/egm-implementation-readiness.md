VERDICT: CHANGES

# EGM implementation-readiness audit: 213-app-settings

Fresh-context read of `spec.md`, `plan.json` and `prompts/213a-213d.md` only (no code read, per the Tier 2 budget). Questions: is every prompt clear, complete on its own, tested by checks that can fail, and does it fit under its `max_lines` cap with locales included?

## Per slice

| Slice | Clear | Self-contained | Falsifiable tests | Line estimate vs cap |
|---|---|---|---|---|
| 213a | yes | yes | yes (hand-written vectors, Debug redaction test, id resolution in en/ja/pseudo) | ~220 module + ~200 test + ~150 locales (50 ids x 3) = ~570 / 580: tight |
| 213b | mostly | yes | yes | ~300 view + ~60 shell + ~15 commands/workbench/mod/table + ~24 locales + ~295 test (165 lines of helpers copied from `start_server.rs` 32-197, plus three tests) = ~690 / 590: **over** |
| 213c | yes | yes | yes | ~250 admin file + ~20 view + ~48 locales + ~120 test = ~440 / 560: room left |
| 213d | yes | yes | yes | ~35 + ~35 client, ~120 admin, ~190 project file, ~15 view, ~75 locales (25 ids x 3), ~130 test = ~600 / 590: **at or over** |

## Blocking defects

1. **213b `max_lines` 590 is not realistic.** Step 6 copies 165 lines of test helpers, and the view, shell wiring, command row and locales add another ~400. Unless `factory/verify.py` leaves `tests/` out of the count, the slice goes over the cap. Fix (planner chooses one): (a) move the Accounts password-change form (step 4 `change_password`, `set_password_fields`, `form_error`, the three password inputs and their locales, and the password parts of test (b)) to 213c, which has about 120 lines spare; or (b) copy only the helpers the tests call and raise the cap to an honest figure, if the gate allows that.
2. **213d is at its cap (~600 / 590)** with no margin for the role chooser being drawn twice (rows and add form) or for the four-part test. Fix: recount, then raise the cap or cut it (for example, the add form could reuse the row role-chooser helper, written once as a function). Once the 213b fix lands, check that 213c still fits if it takes on the password form.
3. **Acceptance criterion 9 cannot fail for most of the new ids.** The 213a test lists only the 213a ids, and 213d adds only role and event-group ids. The ~50 ids added in 213b, 213c and 213d (`app-settings-cancel`, `-nothing-found`, `-current-password`, `-password-login-on`, `-session-facts`, `-lock-held`, `cmd-app-settings-tip` aside, and so on) are not checked in `ja` and `pseudo`. 213c also edits the client locale files while its `ci` list is only `crates/aegis-workbench`. Fix: in 213d (whose `allow` list already has `crates/aegis-client/tests/app_settings.rs`), add a test that every id in the `# App settings (job 213)` block of `en/main.ftl` resolves in `Ja` and `Pseudo`. Alternatively, say in the prompts which existing locale key-parity test already covers this.

## Non-blocking notes (builder may hit these)

- 213b `set_source` compares `signin` and `local_license` for changes, so `SignInView` and `LocalLicense` must be `PartialEq`, and `signin.rs` / `license_file.rs` are not in the `allow` list. If either type lacks `PartialEq`, the prompt should say to compare the fields that matter (`stage`, `user`, `server_url`, and for the license `customer`, `editing`, `grace`, `days_left`) instead of stopping with `NEXT: planner`.
- 213a test builds `SignInView { stage: Stage::ChooseServer, server_url: .., .. }`. If `SignInView` has no `Default`, the `..` needs every field written out. That is harmless, but it adds lines to a tight slice.
- 213c `create_user_from_fields` clears the inputs only on `Ok`. The codebase auditor noted this too: clearing on both paths, as in 213b, would be consistent.
- 213b: "the workbench handles the action itself" and the global `cx.on_action` both exist. The prompt could say plainly that the global handler is the fallback for when no workbench is focused, so a builder does not register both on the workbench path and open the window twice. The single-window check in test (a) would catch that anyway.
- 213d (c) checks `admin_text()` for both the audit result and the break-lock result. That works only because the steps run in order and each `until` waits for its own prefix. Fine as written.
