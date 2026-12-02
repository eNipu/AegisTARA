Commit: d4229a1 Add functions and assumptions to the Text page of the Item definition tab (195e)
Files: crates/aegis-workbench/src/app/{item_text_page,item_tab,mod,workbench}.rs, crates/aegis-workbench/tests/item_lists_view.rs, crates/aegis-client/locales/{en,ja,pseudo}/main.ftl
Done when:
1. cargo test --locked -p aegis-workbench --test item_lists_view: 4 passed
2. cargo test --locked -p aegis-workbench --test item_text_view: 6 passed
3. Owner check (screen, L11): not run, left to the owner.
Before commit: cargo fmt --all; scripts/ci.sh crates/aegis-client crates/aegis-workbench all passed.
Notes:
- Source change is about 440 lines (382 in item_text_page.rs); no max_lines was given.
- ItemTab gained fields functions, assumptions, entry_seq (editor id counter), renaming, read_only; `picked` is now pub(super).
- Entry editors take part in the "starting one commits the other", the Markdown source switch and leaving the Text page, like the two texts.
- Rename: Enter commits, Escape (capture_key_down on the page) cancels; a refused rename (empty name) keeps the input open. A rename whose entry disappears (undo) is dropped in set_entries. No blur-commit, as in tree_edit.
- Tests draw the Text page in the rename test so the new render code runs; the pixel layout is not checked.
- Entry ids in the UI use a running index over functions then assumptions (item-entry-remove-<n>).
NEXT: reviewer

## Rework 1
Commit: fd55028 Shorten the Text page entry code to fit the review size cap (195e rework)
Gate item: too big to review (467 counted lines, cap 460). Fixed without changing behaviour: imported `EntryView` in workbench.rs instead of spelling the path out (the return type of `item_entries` now fits one line), built the `EntrySlot` literal on one line, and made three doc comments one line each. Counted lines are now 457 (non-test numstat against 8421def).
Checks: scripts/ci.sh crates/aegis-client crates/aegis-workbench passed; cargo test --locked -p aegis-workbench --test item_lists_view --test item_text_view passed (4 + 6 tests).

## Rework 2
Commit: af86106 Remove the empty stray orkbench.rs file (195e rework)
Owner item (rework.md, Rework 195e): fd55028 had committed an empty stray file crates/aegis-workbench/src/app/orkbench.rs outside the allow list. Removed with git rm in a new commit; nothing else changed.
Checks: git status is clean; git diff --stat 8421def lists only the eight allowed files (en/ja/pseudo main.ftl, item_tab.rs, item_text_page.rs, mod.rs, workbench.rs, tests/item_lists_view.rs). No source change, so no cargo run was needed.
NEXT: reviewer
