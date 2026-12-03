## Title

Run Workbench GUI tests on macOS CI

## Design Reference

- `docs/decisions.md` lines 336–343, D44 platform support and the GUI coverage gap tracked as job 234.
- `docs/engineering-standards.md` lines 27–39, principle P7.
- `.github/workflows/ci.yml` lines 12–54 and 72–88, CI triggers, permissions, toolchain and pinned setup actions.
- `crates/aegis-workbench/Cargo.toml` lines 32–39 and `crates/aegis-workbench/src/lib.rs` lines 8–14, platform gating for GPUI and the app module.

## Problem & Goal

Linux CI cannot run the GPUI tests for the desktop app. A macOS job gives the team a shared record of GUI regressions after changes land, including changes pushed from a machine that cannot run the GUI suite. Under P7, reuse the existing package tests and workflow setup, keep a single runner, and give the owner control over when paid runner usage starts.

## Acceptance Criteria

1. `actionlint .github/workflows/ci.yml` passes. The new `workbench-gui` job uses `macos-15`, the existing pinned checkout and Rust setup actions, and `cargo test --locked -p aegis-workbench` as a required step.
2. With the repository Actions variable `AEGIS_GUI_CI_ENABLED` absent or different from `true`, the job is skipped. When the owner sets it to `true` after accepting the runner cost, the next existing master or release-tag push runs it. Verify the skipped and enabled states in the corresponding GitHub Actions job logs, and verify that the enabled job runs the Workbench suite successfully.
3. Pull requests skip the new job. Review the workflow diff to verify that the trigger block, existing Linux jobs, and workflow permissions are preserved.

## Decisions

- Use an opt-in repository variable so the implementation can land without incurring macOS runner cost before owner acceptance.
- Use the existing push cadence and a 45-minute timeout to bound runner use while allowing an uncached build.
- The owner verifies the hosted run after enabling it. The builder checks workflow syntax and the test command locally through the existing gates.

## Out of scope

Windows CI, new GUI tests, test or dependency changes, caching, billing changes, and enabling the repository variable.
