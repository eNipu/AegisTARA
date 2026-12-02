# EGM Spec Audit: 233-update-check

Personas: egm-codebase-details (see `egm-codebase-details.md`, 0 BLOCKING, 5 notes) and egm-implementation-readiness (this review).
Scope: spec.md, plan.json, prompts/233a.md, prompts/233b.md.

Result: **1 BLOCKING**, 9 notes.

## Size caps (max_lines counts src and locales only; `*.md` and `*/tests/*` are NOT_COUNTED)

- 233a: `update_panel.rs` about 280-320 lines, 18 ids x 3 locales about 54, `lib.rs` 1. Total about 360 against a cap of 480. Comfortable.
- 233b: `updates.rs` about 100, `app_settings_updates.rs` about 120, shell/commands/workbench/mod about 60, `app_settings.rs` (workbench) about 15, client `app_settings.rs` and `command_table.rs` about 10, locales 9 ids x 3 about 30. Total about 340 against a cap of 560. Comfortable.

## BLOCKING

1. **233b step 8: the test harness may lose the tokio runtime.** The prompt says "copy the harness pieces you need from `app_settings_view.rs`, no password server". The existing `open()` builds `StartConfig { server: Some(ServerSetup { runtime, secrets: memory_secrets(), keep: None }), .. }`. `Updates::check` and `download` return early when there is no runtime, and `has_runtime()` is derived from `config.server`. A builder who drops `ServerSetup` along with the password server gets a test that never leaves `Idle`: `the_command_checks_and_download_saves_the_checked_file` hangs in `until`. Fix: add a sentence such as "Keep `server: Some(ServerSetup { runtime, secrets: memory_secrets(), keep: None })` in the `StartConfig`; it supplies the tokio runtime that `Updates` needs. Only the password-server helper is dropped."

## Notes (non-blocking)

2. (codebase-details note 1) 233b step 8 writes `TrustedKeys::single(...)?` and `Version::parse(...)?`. `#[gpui::test]` functions return `()`. Use `.expect("key")` / `.expect("version")`. Likewise 233a step 4 needs `.expect` on `TrustedKeys::single` (returns `Result`).
3. (codebase-details note 2) `HyperClient` has no `Debug` or `Default`; a hand-written `Debug` for `UpdatePanel` must skip `http`.
4. (codebase-details note 3) 233b "Read first" ranges for workbench `app_settings.rs` are stale (`btn` 310-320, `render` from 365). The builder should grep, not trust the numbers.
5. (codebase-details note 4) Without `ServerSetup` the Check button stays disabled and the background poll never starts. This matches the design; mention it in build.md.
6. (codebase-details note 5) 233a "Done when 3" greps for `reveal` in `update_panel.rs`; avoid that word in comments.
7. 233b step 2 says `check` must "return when there is no runtime or `start_check()` is `None`". The order matters: test `runtime.is_some()` first. Calling `start_check()` first with no runtime would leave the phase stuck at `Checking`. The builder should check the runtime before calling `start_check()`.
8. Spec AC8 says every new text exists in three languages. The 233b ids (category label, placeholder, buttons, command label and tip) are covered by existing tests, not by `update_panel`: `tests/app_settings.rs` collects every `app-settings-*` id after the job-213 heading and asserts it resolves in ja and pseudo, and `command_table` checks the `cmd-` ids. The builder must append the new ids inside that block (after the last `app-settings-*` line), as the prompt already says. No prompt change needed.
9. 233b `check_for_updates`: `open_app_settings` returns `()` and logs on failure, so the view may not exist (window open failed). Use `if let Some((_, view)) = &self.app_settings` and skip silently; do not `unwrap`. In 233a the expected download name `AegisTARA-9.1.0-<platform>.deb` relies on the extension being taken from the manifest URL path (`updates.rs` lines 226-260, `.deb` is in the known list); this holds as written.
10. Testability check: every acceptance criterion has a named command. AC5 (zero requests on open) and AC1/AC2 are falsifiable through the request counter and `start_check().is_none()`. The independent SHA-256 of `abc` and the hand-built expected path avoid circular tests. The wrong-hash case (same length, other bytes) is covered.

## Verdict

One blocking ambiguity (item 1). Fix it in `prompts/233b.md` step 8 before building; the rest are builder-time notes.
