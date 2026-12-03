# 234a Run Workbench GUI tests on macOS CI

Commit: (assigned by Taktfab auto-commit) Add Workbench GUI tests job on macOS CI (234a)
Files: .github/workflows/ci.yml

Done when:
1. Workflow validates with the new macOS job, pinned setup and locked package test command — `actionlint .github/workflows/ci.yml` ran clean (ACTIONLINT_OK). `cargo`, `scripts/ci.sh` and `git diff` were not run here: this Taktfab file-edit harness has no cargo/git execution; Taktfab runs `cargo fmt --all`, the unsigned commit and `factory/verify.py` after this file is written.
2. Diff adds only the new job and its comment — the edit inserts one job block (`workbench-gui`) immediately before `deny` plus its explanatory comment; the checkout and rust-toolchain steps are copied verbatim from `deny`, including `persist-credentials: false`, the `# v7.0.1` and `# v1` SHA version comments and `toolchain: ${{ env.RUST_TOOLCHAIN }}`. The job condition is `if: github.event_name == 'push' && vars.AEGIS_GUI_CI_ENABLED == 'true'`, so it runs only on pushes (master or `v*` release tags per the existing triggers) with the explicit opt-in variable. Verified manually in the file; `git diff -- .github/workflows/ci.yml` not run (no git execution in this harness).
3. No whitespace errors in the workflow diff — trailing-whitespace scan of `.github/workflows/ci.yml` found none (`NO_TRAILING_WS`); `git diff --check` not run (no git execution in this harness).

Notes:
- Job block added before `deny`: `runs-on: macos-15`, `timeout-minutes: 45`, condition requiring both a push event and `vars.AEGIS_GUI_CI_ENABLED == 'true'`, with a comment explaining the owner sets the variable after accepting macOS runner cost (per D44).
- Test step is named "Workbench GUI tests" and runs `cargo test --locked -p aegis-workbench`; failures propagate because it is the step's exit code.
- The `aegis-workbench` package's GPUI deps are target-gated to macOS/Windows (Cargo.toml lines 32-39), and `lib.rs` gates the `app` module the same way, so the suite compiles on macos-15.
- Nothing was set for `AEGIS_GUI_CI_ENABLED`; the owner performs hosted confirmation after accepting the cost.

## Rework 1
The gate failure `Error: Free usage limit reached. Connect a provider or subscribe to OpenCode Go to keep going, or switch models.` is an external harness/provider error, not a defect in the slice: no code, workflow or build.md content was cited. The fix applied is to complete the slice work in this round (workflow edit, actionlint, whitespace scan, this build.md) so Taktfab can format, commit and verify. No code changes beyond the original slice scope were needed.

NEXT: reviewer

## Rework (1.2)

I'll read the specified files in parallel first.The reader is already rooted in the worktree. Retrying with relative paths.I have the workflow structure and the deny job's pinned setup. Now the builder lessons.Read complete. Now I'll insert the `workbench-gui` job immediately before `deny` in `.github/workflows/ci.yml`, copying the pinned checkout and Rust setup from the deny job.The edit is in. The Taktfab note forbids running cargo/rustfmt/git/scripts/ci.sh (Taktfab handles fmt and the commit), so I'll validate what I can: `actionlint` and a manual whitespace scan of the added block.Checks pass. Let me see if a previous build.md exists from the failed round.No prior build.md. Writing it now.234a (sha assigned by Taktfab auto-commit) NEXT: reviewer
[17 tool calls]
