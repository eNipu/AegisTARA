## Title

GPUI Reports and Project settings

## Design Reference

- `docs/design/project-explorer.md` §§3.1, 9a–9b, and the 209 dependency note in `docs/design/workbench-breakdown.md` line 148. Build after 219, 223 and 224.
- `docs/requirements.md` RPT-01–05, SYS-06 and L10N-08. `docs/decisions.md` D17, D19, D34, D38, D43 and D44. Preserve the current report renderers and Session authority.
- Current entry points are `crates/aegis-workbench/src/app/reports_tab.rs`, `crates/aegis-workbench/src/app/settings_tab.rs`, `crates/aegis-workbench/src/app/workbench.rs`, `crates/aegis-client/src/explorer.rs`, and `crates/aegis-client/src/session.rs`.

## Problem & Goal

Reviewers need to reproduce delivered evidence and know exactly which saved calculation and systems it describes. The current Reports tab already provides a profile form, live preview, system selection and four export buttons. Hosted exports already use Session and record successful exports through the server event-log path. The current CSV ignores system scope, the local sequence starts over on reopen, the hosted export can include pending changes, and identity currently depends on format and cover visibility.

P7. Preserve the existing report controls and export flow so analysts can prepare scoped handoffs from one tab. Add the source revision and calculation identity so reviewers can verify the handoff. Give project administrators one place to find applicable project policies, their sources and existing management actions. Keep attacker profile and configuration conditions under analysis navigation so a settings visit cannot change the risk calculation.

## Acceptance Criteria

1. Evidence from Reports HTML, PDF, XLSX and CSV carries the actual saved local content revision or confirmed server sequence, methodology key, version and digest, engine version and semantics, and whole-project or named-system scope. HTML and PDF carry the identity with the cover disabled. Run `cargo test --locked -p aegis-client --test report_evidence --test system_reports --test report_builder`.
2. Selected systems exclude independently seeded other-system rows in exported risk tables, including CSV. Missing selected names block export and show a scope error in Reports until corrected. Run `cargo test --locked -p aegis-client --test report_evidence --test system_reports` and `cargo test --locked -p aegis-workbench --test v3_workbench_ui`.
3. Local exports require a saved folder and clean edits. Hosted exports require the project and confirmed sequence selected at dispatch and refuse pending changes in Session itself. Cancellation or a project/revision change before accepting a destination writes nothing. A successful hosted export goes through the existing audit route, and audit failure is visible. Run `cargo test --locked -p aegis-client --test session` and `cargo test --locked -p aegis-workbench --test hosted_edit --test v3_workbench_ui`.
4. The Project explorer ends with a keyboard-openable Project settings leaf. Separate analysis leaves preserve undoable attacker-profile and condition edits. Opening and navigating settings leaves independently evaluated inherent and residual risk unchanged. Run `cargo test --locked -p aegis-client --test explorer` and `cargo test --locked -p aegis-workbench --test explorer_view --test v3_workbench_ui`.
5. Settings covers General, Methodology and scales, Risk acceptance, Identifiers, Languages, Base library versions, Members and roles, Checks and Report defaults. Available data comes from the current project, built-in policies or the explicitly labeled workstation report profile. Unsupported values are identified in their own section. Content-language edits use the existing undoable project edit. The hosted members action leads to the existing current-project role-management view. Reports opens with the effective defaults and keeps edits to that report in its tab. Run `cargo test --locked -p aegis-workbench --test v3_workbench_ui --test hosted_edit --test app_settings_view`.
6. Owner real-window smoke on macOS or Windows using `cargo run --locked -p aegis-workbench`. Open a saved project with at least two systems, use the keyboard to open Settings and both analysis leaves, and verify tabs focus and scroll at a reduced window size. Open Reports, select one system and export from the real save dialog. Open the artifact and check its system and source identity. Repeat the export from a hosted project and confirm its event-log entry. Run once after the job; this is an owner check outside the automated slice gates because OS interaction may need permissions.

## Decisions

- A saved local revision is the SHA-256 of the canonical v1 project snapshot produced from the clean saved project, independent of the in-memory edit counter and Git history. Hosted evidence identifies its server-confirmed sequence. No new project storage format is required.
- Local reports use the current runtime engine and evaluated methodology identity. An unpinned legacy project is labeled as such alongside the loaded pack digest so the evidence never describes it as pinned.
- The Settings node shows existing policies and management entry points. Project-level product, phase, owner, configurable acceptance thresholds and approvers, identifier overrides, CAL table, catalogue pins and per-project lint configuration lack current sources. Label those gaps directly. Role management and project rename stay on the existing hosted management surface.
- Reports starts from the active workstation profile with its language and branding, or the built-in profile when none is selected. An inherited system filter is cleared when starting a report because system names are project-specific. Starting from the effective profile keeps preview and export in sync without adding project profile storage.

## Out of scope

Configuration layers and control applications (171/172/190), new persistence or policy editing for unsupported fields, role changes outside existing server enforcement, renderer migration, CLI evidence policy changes, a new audit protocol, and changes to risk calculation.
