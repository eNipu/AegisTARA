# Build 232-suggestions-screen / 232b

232b pending NEXT: planner


```
crates/aegis-client/locales/en/main.ftl            |   6 +
 crates/aegis-client/locales/ja/main.ftl            |   6 +
 crates/aegis-client/locales/pseudo/main.ftl        |   6 +
 crates/aegis-workbench/src/app/hosted.rs           |  85 +++++++---
 crates/aegis-workbench/src/app/mod.rs              |   1 +
 crates/aegis-workbench/src/app/tree_suggestions.rs | 170 ++++++++++++++++++++
 crates/aegis-workbench/src/app/tree_tab.rs         | 153 +++++++++---------
 crates/aegis-workbench/src/app/workbench.rs        |  47 +++++-
 crates/aegis-workbench/src/local.rs                |  17 +-
 crates/aegis-workbench/tests/hosted_edit.rs        | 157 ++++++++++++++++++-
 crates/aegis-workbench/tests/suggestions_view.rs   | 172 +++++++++++++++++++++
 11 files changed, 722 insertions(+), 98 deletions(-)
```

## Rework 1

Gate failure: "too big to review: 491 changed lines, cap 456". Fixed in this
worktree with a new commit; no functionality was cut.

Commit: 82bdd58185bd81b838bbbcae86957261e294793b Trim drawer reformat churn and fix review panel tests (232b)

Files (this rework commit):
- crates/aegis-workbench/src/app/tree_tab.rs
- crates/aegis-workbench/src/app/tree_suggestions.rs
- crates/aegis-workbench/tests/hosted_edit.rs
- crates/aegis-workbench/tests/suggestions_view.rs

What changed:
- Size: ~140 of the 491 counted lines were pure re-indentation of the existing
  library-drawer closure in `tree_tab.rs`, caused by chaining
  `.or_else(|| self.suggestion_panel(...))` onto it. Restored the base block
  byte-for-byte and added the fallback as a separate statement
  (`let drawer = drawer.or_else(...)`). `tree_tab.rs` went from 153 to 15
  counted lines. To keep the types unified, `suggestion_panel` now returns
  `Option<Stateful<Div>>` with its own `.id("tree-suggestion-drawer")`, matching
  the library drawer. Total vs base e1c3410: 358 counted lines (cap 456);
  tests are not counted.
- The previous commit did not compile (the gate short-circuited on size):
  the drawer `Option<Stateful<Div>>` vs `Option<Div>` mismatch above, and both
  headless click helpers passed `&str` to `debug_bounds`, which requires
  `&'static str`. Helpers now leak the owned selector (test-only; call sites
  use dynamic `format!` IDs).
- `hosted_tree_review` asserted the replica's `Workspace::confirmed_seq()`
  against the session view's server seq (0 vs 16). In hosted mode the server
  seq lives in `HostedLink`/`status()`, not the replica. The test now snapshots
  the workspace seq before staging and asserts it is unchanged; the unchanged
  committed state is still proven by the session `current_rev` and the
  pre-action snapshot digest assertions.

Done when:
1. Standalone tree tab requests/resolves by stable ID, read-only refuses —
   `cargo test --locked -p aegis-workbench --test suggestions_view`: ok,
   2 passed (`toolbar_reviews_exact_proposals_and_bulk_accept_is_one_undo`,
   `read_only_tree_refuses_a_valid_request`).
2. Hosted previews mirror independently of revision; accepted nodes sync and
   undo — `cargo test --locked -p aegis-workbench --test hosted_edit hosted_tree_review`:
   ok, 1 passed.

Before-you-commit commands (all pass, run from the worktree root with
CARGO_TARGET_DIR pointed at the main checkout's target/):
- `cargo fmt --all`: ok
- `scripts/ci.sh crates/aegis-client crates/aegis-workbench`: all steps passed
  (fmt, clippy, test for both crates; full aegis-workbench suite includes the
  other 6 hosted_edit tests)
- both test commands above: ok

Notes:
- The gate suggested asking the planner to split, but the overage was
  formatting churn plus latent compile/test bugs, not feature scope; removing
  the churn brought the slice under the cap with all prompt behavior intact,
  so no split is needed.
- macOS GPUI headless tests ran under their existing platform gates.
- No files outside the prompt's allowlist were touched; no new dependencies;
  no snapshot-format or persistence changes.

NEXT: reviewer

## Rework (1.2)

…d the fallback as a separate statement, eliminating the re-indentation churn.
`tree_tab.rs` is currently at 15 lines counted (previously 153); total ≈ 353, which is under the 456 cap. Running the full verification chain now.
The previous chained version may never have compiled (the gate likely short-circuited on size). I need to reconcile the drawer types. Let me check how `drawer` is consumed.
`drawer` is consumed via `.child(x)`, so both work as long as the types are unified. Give the suggestion panel its own `.id()`, make it `Stateful<Div>` just like the library drawer, and update the return type.
Library compiles now; the test click helpers need owned selectors. Let me check the reference pattern and the helpers.
`debug_bounds` needs `&'static str`. Let me see the call sites to pick t
