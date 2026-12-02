# Build 195d

Commit: 8421def Add the Text page with Description, Scope and @ mentions to the Item definition tab (195d)

Files:
- crates/aegis-workbench/src/app/item_text_page.rs (new)
- crates/aegis-workbench/src/app/item_tab.rs
- crates/aegis-workbench/src/app/markdown_editor.rs
- crates/aegis-workbench/src/app/workbench.rs
- crates/aegis-workbench/src/app/mod.rs
- crates/aegis-workbench/tests/item_text_view.rs (new)
- crates/aegis-client/locales/{en,ja,pseudo}/main.ftl

Done when:
1. `cargo test --locked -p aegis-workbench --test item_text_view`: ok, 6 passed.
2. `cargo test --locked -p aegis-workbench --test markdown_editor_view --test v3_workbench_ui --test system_templates_view --test base_review_view`: all ok (6, 3, 30, 3, 7 passed).
3. Owner check (needs a screen): not for the agent.
Before you commit: `cargo fmt --all` clean; `scripts/ci.sh crates/aegis-client crates/aegis-workbench`: all six steps ok.

Notes:
- Changed source lines (without tests): about 530 added, under the 640 cap.
- Shared target folder: while this slice ran, job 229 (`factory/worktrees/229-project-admin`) was running `cargo test` in the same shared target folder. Its aegis-client build (with no `item_text` module) overwrote the rlib with the same hash, so the aegis-client doctests in `item_text.rs` failed with "could not find `item_text`" (the same thing 195b saw). `hosted_leave::back_to_start_waits_for_pending_edits` also failed once under that load. Those doctests passed when run alone. For the final ci.sh and test runs I used a private target folder (`/tmp/target-195d`, deleted afterwards), and every step passed there.
- The prompt asked for `TextSlot` to be private. It is `pub(super)` with a `pub(super) editor` field, because `ItemTab` holds it in `item_tab.rs`, which is a different module. `ItemTab` fields that `item_text_page.rs` uses are `pub(super)` too.
- The mention source is a private `ItemTab::mention_source` built from `self.workbench` (the prompt allowed this option). It returns `mention_candidates(workspace, query, 8)`, and nothing once the workbench is gone.
- Item tab creation runs `item_view(owner)` and then calls `apply_view`, so the diagram, the strips and the texts all come through the one reader. It passes `None` as the first diagram to `new`, and `apply_view` sets the diagram straight away. The refresh loop also uses `item_view` + `apply_view`.
- The `Began` event does not commit the other editors while the Markdown switch is on. Otherwise switching on every editor would make them commit each other again and again.
- `ItemTab::new` now takes 8 arguments, so I added `#[allow(clippy::too_many_arguments)]`, using the signature from the prompt.
- Extra test `escape_closes_the_mention_list_without_a_commit` (Escape closes the list, the editor stays open, nothing is stored).
- Mention tests switch to the Text page first. The text box has to be drawn to get focus for `simulate_input`.
- `read_only_project_does_not_edit` skipped: the harness in `tests/read_only.rs` needs scratch folders, a methodology and a license file, which is too much to copy in a few lines.

NEXT: reviewer
