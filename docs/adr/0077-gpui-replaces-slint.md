# ADR 0077: GPUI replaces the Slint desktop app

- **Status:** Accepted
- **Date:** 2026-11-29
- **Related:** D37, D44; ADR 0031 (Slint shell), 0063 (renderer), 0066 (toolkit spike)

## Context

D37 kept the Slint app until the GPUI workbench covered the daily work, and job
192 required a parity and migration matrix before removal. Two apps meant two
places to fix, and the Slint toolkit carried license conditions (D7, D9).

## Decision

The owner decided on 2026-11-29 to replace Slint now. `crates/aegis-shell`,
its license exceptions and its build steps are removed; `deny.toml` bans the
`slint` crate. Brand assets moved to `crates/aegis-workbench/brand/`. The last
tree with the Slint app is branch `slint-shell`.

## Consequences

- The capabilities listed in D44 are not available in the app until their jobs
  land. Server administration is the largest: no other tool creates users on a
  password-login server after the first administrator.
- No Linux desktop app, and no GUI tests on the Linux CI.
- Standalone mode starts no embedded server; it reads and writes the workspace
  folder. The app makes no update check. The security pack says so.
- The Slint attribution notice and badge are no longer needed.
- To fix something in the old app, work on branch `slint-shell`; to bring it
  back, revert the removal commit.
