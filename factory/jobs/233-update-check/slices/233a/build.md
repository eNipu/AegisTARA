# Build 233a

Commit: a8780b9 Add the update panel rules to the client core (233a)

Files:
- crates/aegis-client/src/update_panel.rs (new, 416 lines)
- crates/aegis-client/src/lib.rs (+1, `pub mod update_panel;`)
- crates/aegis-client/locales/{en,ja,pseudo}/main.ftl (+18 ids each, after `app-settings-check-audit`)
- crates/aegis-client/tests/update_panel.rs (new, 7 tests)

Done when:
1. `cargo test --locked -p aegis-client --test update_panel`: 7 passed, 0 failed.
2. No address means no future: `no_address_means_no_request` passes (both `new(None, None, None)` and `with_parts("", ...)`).
3. `grep -n "process::Command\|open::that\|reveal" crates/aegis-client/src/update_panel.rs`: no output (exit 1).
4. `scripts/ci.sh crates/aegis-client`: fmt, clippy, test ok; "all steps passed in 1 crate(s)".
Also `cargo fmt --all` run before the commit.

Notes:
- Source lines (without tests): 416 + 1 + 54 locale lines = 471, under the 480 cap.
- `TrustedKeys::single` / `Version::parse` are `.expect`ed in the tests (per egm-review note 2).
- Pseudo-locale: only lowercase vowels accented, as the prompt says; `AegisTARA` and `{ $var }` kept as is (the existing file mixes accented and plain capitals).
- `with_parts` trims the address too, so it matches `set_address`.
- Extra assertions beyond the prompt: `set_address` returns `Busy` while checking; a second `start_download` is `None` while downloading; `every_phase_is_translated` asserts all 9 phases are covered plus the empty-address and from-env lines in all three languages.
- The panel never spawns, never reads the environment except in `for_this_user`; tests set no environment variables. `new` with `env_dir = None` calls `DownloadDir::for_this_user()`, which reads `HOME` (existing code in updates.rs, as the prompt specifies).

NEXT: reviewer
