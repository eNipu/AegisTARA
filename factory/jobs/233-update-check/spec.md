## Title

233-update-check: Update check in GPUI: check the signed manifest only when an update address is set, download the installer on request, never run it

## Design Reference

- Backlog line: `factory/backlog.md` line 59 (job 233).
- `docs/decisions.md` D44 ("update check and download (233)" is listed as missing from the GPUI app until this job lands).
- `docs/adr/0042-update-manifest-fetch.md` (no address, no check; transport is not trust; the check runs only when the user asks).
- `docs/adr/0048-installer-download.md` (streaming, size-capped, SHA-256-checked download; the server does not choose the file name; nothing is run; `AEGIS_UPDATE_DIR`).
- Existing code reused unchanged: `crates/aegis-client/src/updates.rs` (`UpdateChecker::check_url`, `UpdateOffer::download`, `DownloadDir`, `UpdateError`, `platform_name`), `crates/aegis-client/src/settings.rs` (`Settings::update_url`, `load`, `save`).
- GPUI home: the App settings window of job 213 (`crates/aegis-workbench/src/app/app_settings.rs`, rules in `crates/aegis-client/src/app_settings.rs`).
- Security pack chapters to update: `docs/security-pack/{en,ja}/01-architecture-and-data-flow.md`, `02-cryptography.md`, `06-security-questionnaire.md`. The D44 commit `041322d` removed the update statements (DF-05, Q-03, Q-06, Q-47 to Q-49); this job puts true ones back.

## Problem & Goal

Since D44 the GPUI app has no way to learn that a new release exists: users must hear about it elsewhere and fetch installers by hand, without the signed-size and SHA-256 check the Slint app gave them. The checking and download code already exists in `aegis-client` but is reachable only through a server `Session`, while most GPUI users work on local folders with no session.

After this job, App settings has an **Updates** page for every user, in every mode (start screen, local folder, server project). It shows the release running, the update address, and two buttons: Check for updates and Download update. A command "Check for updates" (palette and the AegisTARA app menu) opens that page and checks. With no address set, nothing touches the network, ever. The installer is saved and checked against the signed manifest, and the app never runs or opens it.

Business value (P7): a consultant or customer IT can keep every desktop current without editing JSON (GUI-first), air-gapped sites keep a guarantee of zero outbound traffic, and a buyer's security reviewer gets true answers in the security pack (an outbound flow the pack does not list would fail a questionnaire review). Each moving part earns its place: the address field replaces hand-editing `update_url`; the toolkit-free `UpdatePanel` keeps the rules testable without a window; the Updates entity is the one place that talks to the network from the GUI.

## Acceptance Criteria

1. With an empty address (settings `update_url` empty and `AEGIS_UPDATE_URL` unset or empty) `UpdatePanel::can_check` is false and `start_check` returns `None`, so no request is made; the Updates page says that no update address is set. Check: `cargo test --locked -p aegis-client --test update_panel` and `cargo test --locked -p aegis-workbench --test update_view`.
2. `AEGIS_UPDATE_URL` wins over the settings file, and then the address cannot be changed in the app. Check: `update_panel` test.
3. Saving an address accepts only `https://` (or `http://` to a loopback host, for tests and labs) or the empty string, writes it to `update_url` in the settings file, and leaves the other settings fields as they were. Check: `update_panel` test reloads the file with `Settings::load`.
4. Over real TLS with the test certificate authority, a check of a manifest signed by the trusted key yields "available", Download saves `AegisTARA-<release>-<platform><ext>` whose bytes equal the served installer, and the panel shows the path. A wrong-key manifest gives a check failure; a wrong-hash installer gives a download failure, leaves no file and allows a retry. Check: `update_panel` test.
5. No check happens on its own: opening the Updates page with an address set makes zero requests until the user presses Check. Check: `update_view` test counts requests at the test server.
6. From the workbench, the command `check-for-updates` opens App settings on Updates and starts the check; the check finds the offer; Download saves the checked file. Check: `update_view` test.
7. No update code starts a process: `grep -n "process::Command\|open::that" crates/aegis-client/src/update_panel.rs crates/aegis-workbench/src/app/updates.rs crates/aegis-workbench/src/app/app_settings_updates.rs` prints nothing.
8. Every new text exists in English, Japanese and the pseudo-locale. Check: the `update_panel` test renders every phase in the three languages and finds no `[` missing-id marker; `cargo test --locked -p aegis-client --test command_table`.
9. Security pack chapters 1, 2 and 6 (English and Japanese) describe the update flow as built, and `sh scripts/check-security-pack.sh --complete` passes.
10. `scripts/ci.sh` passes for the whole workspace.

## Decisions

- The GPUI home is a new App settings category, **Updates**, shown to every user between License and Administration: settings is where users look for "about/updates", and placing it before Administration keeps `Project` the last category that existing tests rely on.
- The address can be edited in the app (GUI-first rule); it is read-only when `AEGIS_UPDATE_URL` sets it, because the environment wins (ADR 0042).
- The command `check-for-updates` sits in the AegisTARA app menu after App settings, not in a new Help menu: on macOS the app menu is where "Check for Updates" lives, and the menu has no Help group yet.
- The rules live in a new toolkit-free `aegis_client::update_panel` and the network calls run on the app's tokio runtime (`ServerSetup::runtime`); results come back through a channel drained by `Shell::pump`, the same polling pattern the server pane uses, so GPUI tests can wait on them.
- The server `Session` keeps its own `CheckForUpdates`/`DownloadUpdate` commands untouched; removing them is not needed for this job.
- Error details inside a message (`{ $error }`) stay in English, as `UpdateError` is English text; only the frame is translated.
- "Show in folder" after a download uses GPUI `reveal_path`, which opens the file manager at the file and does not run it.
- No progress bar (ADR 0048 leaves it out); the page says "Downloading ... (N MB)".

## Out of scope

- Running, opening or installing the installer; any per-platform install step.
- A timer or a check at start-up.
- A private certificate authority setting for the update server.
- Changing `updates.rs`, the manifest format, the update key list or `HttpDownload`.
- Removing the session's update commands; `docs/decisions.md` and `docs/deployment.md`.
- Security pack chapters 3, 4 and 5.
