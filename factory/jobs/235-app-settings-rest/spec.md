## Title

Complete the App settings categories

## Design Reference

- `docs/design/project-explorer.md` §9c, lines 317–333, and the project boundary at line 301.
- `docs/engineering-standards.md` §§1–2, including P7.
- Existing entry points are `crates/aegis-workbench/src/app/shell.rs`, `crates/aegis-workbench/src/app/app_settings.rs`, `crates/aegis-client/src/app_settings.rs`, and `crates/aegis-client/src/settings.rs`.

## Problem & Goal

Users need to find, change and reset desktop preferences from the existing App settings window. Appearance and language improve legibility and accessibility for English- and Japanese-speaking users. A configurable keymap saves repeated navigation and explains collisions. Editor defaults, local spelling and optional saving reduce repetitive work and missed saves. Developer controls make support diagnosis easier. The AI providers page communicates availability before users try to configure an integration. Keep preferences in the local user's existing settings file, with built-in defaults and per-setting overrides.

## Acceptance Criteria

1. Appearance and Language appear in App settings and are searchable by localized row labels. Theme supports System, Light and Dark. Density changes table spacing and font size changes desktop rem sizing. Language selects OS default, English or Japanese at the next launch. Per-row resets restore defaults. Legacy settings load, changes preserve unrelated settings, and failed saves leave the applied value intact. Run `cargo test --locked -p aegis-client --lib settings::tests`, `cargo test --locked -p aegis-client --test app_settings`, and `cargo test --locked -p aegis-workbench --test app_settings_view --test update_view`.
2. Keymap displays platform shortcuts and contexts, accepts supported overrides, names colliding commands, and resets individual rows. At the next launch accepted overrides replace the respective default binding and appear in command hints. Malformed or colliding saved overrides fall back to defaults. Run `cargo test --locked -p aegis-client --test command_table --test app_settings` and `cargo test --locked -p aegis-workbench --test command_wiring --test palette_view`.
3. New item Markdown editors honor the user's source-view default. Optional autosave saves the already-committed project after a successful Markdown edit to an existing writable standalone folder, through the current workspace writer. Default editing and saving behavior is preserved. Hosted edits use their existing commit path. Run `cargo test --locked -p aegis-workbench --test markdown_editor_view --test app_settings_view`.
4. The Editor category can enable and reset a local English spelling check. An active editor can request a check and see results or a localized unavailable state. Checking leaves the draft unchanged and performs no network I/O. Run `cargo test --locked -p aegis-client --lib spell_check` and `cargo test --locked -p aegis-workbench --test markdown_editor_view`.
5. Developer defaults to off and can enable or reset the existing read-only JSON source control. The Developer page explains terminal log access and opens the existing Problems dock when a project is open. AI providers displays its Phase 7 availability. Run `cargo test --locked -p aegis-client --test app_settings`, `cargo test --locked -p aegis-workbench --test app_settings_view --test command_wiring`, and `scripts/ci.sh`.

## Out of scope

API tokens (job 183), server backup UI, provider setup and secrets, changes to accounts, license and admin behavior, centralized preference sync, project settings, snapshot and workspace format changes, a new log collector, and screenshot or native accessibility automation.

## Decisions

- User preferences belong to the desktop OS user across project modes, matching the existing local settings file.
- Theme applies immediately. Language, font, density and keymap changes are labeled for the next launch to preserve open views and drafts.
- Font sizing uses the GPUI rem scale and density covers table rows and headers, where users trade legibility for more rows.
- Keymap edits cover one modified letter or digit per existing command, scoped to the current platform. Conservative collision detection preserves a reachable Settings shortcut and the existing Explorer/Grid defaults.
- Autosave means saving after a successful Markdown commit in an existing standalone folder. This preserves current validation and undo semantics and lets the user finish the draft before writing it.
- Spell checking is explicit, off by default, English prose only, and uses the installed macOS system word list when present. This provides a bounded offline check without shipping a dictionary or adding a dependency.
- AI provider setup remains in Phase 7. Developer reuses the existing JSON viewer, Problems dock and terminal logging to keep diagnostics local.
