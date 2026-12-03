# Build 232-suggestions-screen / 232c

232c pending NEXT: planner


```
crates/aegis-client/locales/en/main.ftl            |   1 +
 crates/aegis-client/locales/ja/main.ftl            |   1 +
 crates/aegis-client/locales/pseudo/main.ftl        |   1 +
 crates/aegis-client/src/view.rs                    |  33 +++-
 crates/aegis-workbench/src/app/tree_edit.rs        |   7 +-
 crates/aegis-workbench/src/app/tree_suggestions.rs |   6 +
 crates/aegis-workbench/src/app/tree_tab.rs         | 194 ++++++++++++++++-----
 crates/aegis-workbench/tests/suggestions_view.rs   |  96 ++++++++++
 8 files changed, 284 insertions(+), 55 deletions(-)
```

## Rework 1
Commit: 8d00e27 Create the second tree inside the ghost scoping test (232c)
Files: crates/aegis-workbench/tests/suggestions_view.rs
Done when:
1. A drawn ghost highlights the matching row and cannot become an edit or inspector target — `cargo test --locked -p aegis-workbench --test suggestions_view`: ok, 2 passed.
2. Accepted and rejected ghosts leave the overlay and clear selection, and other tree tabs do not show them — same command: ok, 2 passed.
Before commit: `cargo fmt --all` ok; `scripts/ci.sh` all steps passed in 8 crates; `cargo test --locked -p aegis-workbench --test suggestions_view` 2 passed, 0 failed.
Notes: The gate failure was a test-fixture bug, not an implementation bug. The built-in sample ships exactly one attack tree (`sample.rs` even asserts `attack_tree_count() == 1`), so the test's `.expect("second sample tree")` lookup could never succeed. The test now creates the second tree itself with `Workbench::apply_edit(Edit::NewTree { threat: None, .. })` before capturing the initial digest, so all digest assertions stay valid. No production code changed in this round; the rest of the extended test (ghost click, highlighted row, unchanged inspector, refused edits/keyboard/menu/library paths, reject/accept styling, second-tab scoping, bulk accept as one undo) passes against the existing 232c implementation. This rework supersedes the "pending NEXT: planner" stub above; the slice is complete.
NEXT: reviewer

## Rework (1.2)

The sample project has exactly one attack tree, so the test's "second sample tree" lookup can never succeed. I need to create a second tree in the test itself. Let me find how.
I'm on the rework round; the gate failure is the test assuming a second sample tree that doesn't exist (the sample ships exactly one). I'll create the second tree in the test via `Edit::NewTree`, then run the suite.
Both tests pass now. Running the full pre-commit checks:
All green. Committing the fix:
232c 8d00e27 NEXT: reviewer

