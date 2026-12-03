# Build 235-app-settings-rest / 235a

Commit: 148541e 235a: Add appearance and language preferences
Commit: 0ee1e84 Validate font size with filter to satisfy clippy (235a)

Files:
- crates/aegis-client/src/settings.rs
- crates/aegis-client/src/app_settings.rs
- crates/aegis-client/tests/app_settings.rs
- crates/aegis-client/locales/en/main.ftl
- crates/aegis-client/locales/ja/main.ftl
- crates/aegis-client/locales/pseudo/main.ftl
- crates/aegis-workbench/src/app/app_settings.rs
- crates/aegis-workbench/src/app/app_settings_preferences.rs
- crates/aegis-workbench/src/app/mod.rs
- crates/aegis-workbench/src/app/shell.rs
- crates/aegis-workbench/src/app/workbench.rs
- crates/aegis-workbench/src/app/table_tab.rs
- crates/aegis-workbench/tests/app_settings_view.rs
- crates/aegis-workbench/tests/update_view.rs

Done when:
1. Old settings retain values; unrelated fields survive updates — `cargo test --locked -p aegis-client --lib settings::tests` — ok (2 passed)
2. Localized category search and conditional visibility — `cargo test --locked -p aegis-client --test app_settings` — ok (15 passed)
3. Settings window changes/resets preferences, applies theme, keeps current preference after failed write — `cargo test --locked -p aegis-workbench --test app_settings_view --test update_view` — ok (7 + 4 passed)

Before commit (all pass): `cargo fmt --all`, `scripts/ci.sh crates/aegis-client crates/aegis-workbench` (fmt/clippy/test ok in both crates), plus the three Done-when test commands above.

Notes: The original build.md stub said "NEXT: planner" but the slice was implemented and committed (148541e); this report supersedes that stub. The gate's only failures were clippy in both crates (same lint); fixed in the rework below.

## Rework 1

Gate failure: `clippy::manual_unwrap_or` on `Settings::font_size` (settings.rs:361) failed clippy for aegis-client and aegis-workbench. Clippy's suggested `self.font_size.unwrap_or(16)` would accept unsupported numeric values, violating the prompt's "missing or unsupported numeric values resolve to visible defaults". Instead rewrote the match as `self.font_size.filter(|size| matches!(size, 14 | 16 | 18 | 20)).unwrap_or(16)`, which keeps the accepted-size validation and satisfies the lint. No behavior change; all gate tests still pass. New commit 0ee1e84 (not amended).

NEXT: reviewer

## Rework (1.2)

The gate failure is a single clippy `manual_unwrap_or` lint on `Settings::font_size`. The validation of supported sizes must stay, so I'll restructure with `filter` + `unwrap_or` instead of the flagged `match` (clippy's suggested plain `unwrap_or(16)` would drop the validation the prompt requires).
All checks pass. Committing the fix:
235a 0ee1e84 NEXT: reviewer

