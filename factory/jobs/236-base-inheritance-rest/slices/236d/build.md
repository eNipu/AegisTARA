# Build 236-base-inheritance-rest / 236d

236d pending NEXT: planner


```
crates/aegis-client/locales/en/main.ftl            |  17 ++
 crates/aegis-client/locales/ja/main.ftl            |  17 ++
 crates/aegis-client/locales/pseudo/main.ftl        |  17 ++
 crates/aegis-workbench/src/app/panels.rs           | 195 ++++++++++++++++++++-
 crates/aegis-workbench/src/app/workbench.rs        | 129 +++++++++++++-
 .../aegis-workbench/tests/base_inheritance_view.rs |  83 ++++++++-
 crates/aegis-workbench/tests/base_review_view.rs   |  76 +++++++-
 7 files changed, 527 insertions(+), 7 deletions(-)
```

## Rework 1

Commit: 31acbd4 Keep the skipped explorer untouched during bottom refresh (236d)
Files: crates/aegis-workbench/src/app/workbench.rs

Gate failure fixed: `apply_edit_skipping_avoids_double_lease_and_refreshes_siblings`
panicked with "cannot update ExplorerPanel while it is already being updated".
The slice had added `self.explorer.update(cx, |_, cx| cx.notify())` at the top of
`Workbench::refresh_bottom`, which `changed_skipping` calls unconditionally — even
when the explorer is the skipped entity (test step 3 updates the panel and applies
an edit from inside it). Removed that line. It was redundant: every `refresh_bottom`
caller follows with a workbench `cx.notify()` (or `show_rows` already updates the
panel when not skipping), and `ExplorerPanel::base_folder` reads the Workbench
entity during render, so GPUI's accessed-entity cache invalidation re-renders the
Base folder on any workbench notify, including read-only toggles. The skip
invariant (a skipped entity is never touched) is restored.

Done when:
- `cargo fmt --all` — pass
- `scripts/ci.sh crates/aegis-workbench crates/aegis-client` — all steps passed in 2 crate(s) (fmt, clippy, test for both; the previously failing lib test now passes)
- `cargo test --locked -p aegis-workbench --test base_review_view --test base_inheritance_view` — 4 + 3 tests passed, 0 failed

Notes: one-line deletion only; no behavior change beyond restoring the skip
contract. The original build.md stub above ("pending NEXT: planner") predates this
rework round; the slice itself was committed as 29d968f and gated, and this round
adds commit 31acbd4 on top (no amend).

NEXT: reviewer

## Rework (1.2)

Found the bug: my slice added an unconditional `self.explorer.update(...)` inside `refresh_bottom`, which runs even when the explorer is the skipped entity. Let me check its callers before fixing.
The fix is clear: remove the unconditional explorer update from `refresh_bottom`. The panel reads Workbench during render, so GPUI's accessed-entity cache invalidation already re-renders it on any workbench notify. Let me verify the hosted callers notify workbench too:
All callers notify the workbench afterwards, so the line is redundant. Applying the fix:
All checks pass. Committing and updating build.md:
236d 31acbd4 NEXT: reviewer

