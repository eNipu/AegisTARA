# Build 203b

Commit: 73f2058 Build Versions timeline rows with source and identity, and refuse comparing a baseline of other methodology content (203b)

Files:
- crates/aegis-client/src/timeline.rs (new)
- crates/aegis-client/src/lib.rs
- crates/aegis-client/src/state.rs
- crates/aegis-client/src/session.rs
- crates/aegis-client/locales/en/main.ftl
- crates/aegis-client/locales/ja/main.ftl
- crates/aegis-client/locales/pseudo/main.ftl
- crates/aegis-client/tests/timeline.rs (new)
- crates/aegis-client/tests/session.rs

Done when:
1. `cargo test --locked -p aegis-client --test timeline`: 4 passed.
2. `cargo test --locked -p aegis-client --test session a_server_baseline_carries_its_identity_and_compares`: 1 passed.
3. `cargo test --locked -p aegis-client --test session`: 35 passed.
Before you commit: `cargo fmt --all` clean, `scripts/ci.sh crates/aegis-client` reported fmt, clippy and test ok.

Notes:
- Source lines (without tests): about 300 (timeline.rs 227, session.rs +23/-6, state.rs +12, lib.rs +1, 30 locale lines).
- `compare_with` now takes `&mut self`. It runs one `find` for the baseline row, takes `name` and `baseline_identity` from it, and works out the refusal text plus the owned `epoch`/`id` while `self.open` is borrowed. It calls `self.notice(Severity::Warning, ..)` only after that borrow ends. A missing row or a row without a digest gets the "does not record" text. A row whose `same_methodology` is false gets the "other methodology content" text.
- `short_digest` takes the first 19 chars (`chars().take(19)`), so a non-ASCII digest can never panic on a byte slice.
- Pseudo strings follow the catalog's usual form: `⟦ … ␣⟧`, vowels accented, placeholders unchanged.
- The session test reads the expected digest from `Methodology::iso21434_r155()` and the engine constant directly, so it does not depend on the row code.

NEXT: reviewer
