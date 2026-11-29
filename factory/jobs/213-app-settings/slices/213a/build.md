# 213a build

Commit: 9c400a9 Add the App settings rules to the client core (213a)

Files:
- crates/aegis-client/src/app_settings.rs (new)
- crates/aegis-client/src/lib.rs (`pub mod app_settings;`, alphabetical)
- crates/aegis-client/tests/app_settings.rs (new, 10 tests)
- crates/aegis-client/locales/en/main.ftl, ja/main.ftl, pseudo/main.ftl (one `# App settings (job 213)` block of 50 ids, last in each file)

Done when:
1. `cargo test --locked -p aegis-client --test app_settings`: 10 passed, 0 failed.
2. `scripts/ci.sh crates/aegis-client`: fmt ok, clippy ok, test ok. All steps passed.
`cargo fmt --all` was run before both.

Notes:
- Counted lines (L12): 3 x 52 locale lines + 340 app_settings.rs + 1 lib.rs = 497 of the 500 cap. My first version was 542. I brought it down with plain refactors, not `#[rustfmt::skip]` (L28): `Self::` inside the impls, one-line `write!` arms in the hand-written `Debug`, `title` that picks `(id, name, value)` and calls `tr_with` once, `command` that wraps one `match` in `Command::Admin` (`BreakLock` returns early), and `Option::filter(..).unwrap_or(..)` for the display-name and server-name fallbacks. The `Confirm` field docs moved into each variant's doc line. The crate does not enable `missing_docs`. I amended this local commit while trimming, before any review, so the slice is still one commit.
- `Debug for Confirm` is written by hand. Its output matches the derived output, except that `ResetPassword` prints `password: "…"`. The enum doc says the output must never be logged.
- `license_lines` uses `l.lines()` for any `Online` connection that has a license. An `Online` connection with no license gives the no-server-license line. Any other connection (or `None`) falls back to the local license file.
- Tests compare `Command` values with `assert!(a == b)`, not `assert_eq!`, so a failing test does not print a `Command` through `{:?}` (that form shows passwords). The one exception is the `Err(FormError)` cases, which use `assert_eq!` on the `Result`. The passwords in those cases are test strings.
- The pseudo locale was generated from the en text: lowercase vowels a, e, i, o, u, y become â, é, î, ô, û, ý, each text is wrapped in `⟦ … ␣⟧`, and placeables are left unchanged. Uppercase letters are not accented, which matches the existing pseudo entries.
- No dependency was added. state.rs, view.rs and session.rs are unchanged, and no command-table row was added.

NEXT: reviewer
