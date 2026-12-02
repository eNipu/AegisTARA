# Build 233b

Commit: ef546fa Add the Updates page and check-for-updates command to the GPUI app (233b)

Files:
- crates/aegis-client/src/app_settings.rs, crates/aegis-client/src/command_table.rs
- crates/aegis-client/locales/{en,ja,pseudo}/main.ftl
- crates/aegis-client/tests/app_settings.rs, crates/aegis-client/tests/command_table.rs
- crates/aegis-workbench/src/app/updates.rs (new), app_settings_updates.rs (new), app_settings.rs, shell.rs, commands.rs, workbench.rs, mod.rs
- crates/aegis-workbench/tests/app_settings_view.rs, crates/aegis-workbench/tests/update_view.rs (new)
- docs/security-pack/{en,ja}/01-architecture-and-data-flow.md, 02-cryptography.md, 06-security-questionnaire.md
- docs/adr/0048-installer-download.md

Done when:
1. `cargo test --locked -p aegis-workbench --test update_view`: 4 passed. BUT the download half of test 3 is not as written (see Blocker).
2. `cargo test --locked -p aegis-workbench --test app_settings_view`: 6 passed; `cargo test --locked -p aegis-client --test app_settings --test command_table`: 12 + 5 passed.
3. `grep -n "process::Command\|open::that" ...update_panel.rs ...updates.rs ...app_settings_updates.rs`: prints nothing.
4. `sh scripts/check-security-pack.sh --complete`: "security pack ok (12 files)".
5. `scripts/ci.sh`: fmt, clippy, test all ok (exit 0).

Source lines (no tests/docs/locales): about 286 changed.

## Blocker (why NEXT: planner)

Step 8, test `the_command_checks_and_download_saves_the_checked_file`, cannot be
built as written. The prompt asks for a manifest whose artifact url is
`http://127.0.0.1:<port>/setup.deb`, but `aegis_license::Manifest::check`
(`download_url` in crates/aegis-license/src/manifest.rs) refuses any artifact
URL that is not `https://`, so `Issuer::sign_manifest` fails ("a download
address must be a plain https URL"). An `https://` installer needs a TLS test
server and a client trusting a test CA (`UpdatePanel::with_http` +
`aegis_auth::tls::config_with_roots`, as in crates/aegis-client/tests/update_panel.rs),
which needs `aegis-auth`, `rustls`, `tokio-rustls`, `rustls-pki-types` as
workbench dev-dependencies; the prompt forbids new dependencies.

What I built instead (renamed honestly to
`the_command_checks_and_a_failed_download_saves_nothing`): the manifest names
`https://127.0.0.1:<port>/setup.deb` (sha256 of `abc`, 3 bytes); the manifest
itself is still fetched over loopback `http://` (allowed by the panel). The test
runs `check-for-updates` from the sample workbench, asserts the settings window
opens on `Category::Updates`, waits for `Available` 9.1.0, then
`download_update`, waits for `DownloadFailed`, asserts no
`AegisTARA-9.1.0-<platform>.deb` exists in the scratch folder, and the lines say
"Could not download the update" and not "does not run the installer". The test
server answers a non-HTTP (TLS hello) request with a plain 404 and closes, with
a 2 s read timeout, so the TLS handshake fails fast.

Options for the planner: (a) accept this test (the successful download path is
already covered end to end over TLS in crates/aegis-client/tests/update_panel.rs);
or (b) allow the four dev-dependencies above for aegis-workbench and
I add a TLS server and `with_http` so the test saves `abc` as written.

Notes:
- Without a `ServerSetup` (no tokio runtime) `Updates::check`/`download` return
  before `start_check`, so the phase never sticks at Checking; the Check button
  stays disabled (`can_check() && has_runtime()`), by design.
- `Updates` is pumped from `Shell::pump`, which the 50 ms poll task calls; that
  task runs only when a `ServerSetup` exists, the same condition as a runtime.
- `Shell::check_for_updates` opens/activates the settings window, selects
  Updates if the view exists (no unwrap), then checks. A global
  `CheckForUpdates` fallback action sits next to `OpenAppSettings`.
- Show in folder calls `cx.reveal_path` only; nothing runs or opens the installer.
- The pseudo locale wraps and accents the placeholder URL like every other pseudo string.
- Owner check (needs a screen): open App settings, Updates, and see the page
  laid out; Show in folder opens the file manager at the saved file.

NEXT: planner
