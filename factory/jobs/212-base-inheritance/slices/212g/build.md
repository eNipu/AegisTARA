Commit: e5b0ab3 Show the Base changed strip on the Item definition tab (212g)
Files:
- crates/aegis-workbench/src/app/item_tab.rs (ReviewStrip, ReviewLine, review field, set_review, review, choose, apply_review, review_view rendered above the integration strip)
- crates/aegis-workbench/src/app/workbench.rs (set_library, review_strip, set_review at Item tab creation and refresh)
- crates/aegis-workbench/tests/base_review_view.rs (new, 3 tests)
- crates/aegis-client/locales/{en,ja,pseudo}/main.ftl (12 item-review-* messages after base-field-category)
Done when:
1. `cargo test --locked -p aegis-workbench --test base_review_view`: 3 passed
2. `cargo test --locked -p aegis-workbench --test system_templates_view`: 3 passed
3. `scripts/ci.sh`: fmt, clippy, test ok, all steps passed in 8 crates
4. Owner check: needs a screen, not run by the agent (L11)
Notes:
- Source lines (git diff --numstat, src only): 233 added + 6 removed = 239, cap 320.
- `set_library` refreshes through `changed_skipping(Ok(()), None, cx)`, the same refresh as after a change (it also clears the status note, as any successful change does).
- `apply_review` returns the `apply_edit_skipping` result and reloads both strips whatever the result.
- `choose` ignores rows without `pick`; the test checks that choosing on the Update row leaves its choice false.
- Chip ids are `review-pick-<i>-take` / `review-pick-<i>-keep` built as SharedString; the chosen chip is highlighted and both chips stay clickable.
- `ReviewStrip.title` passes `BaseReview.template` through `template_name` as the prompt asks; `template` is already the item name, so `template_name` returns it unchanged.
- `read_only_project_refuses_apply` is included: the workbench has `set_read_only` (used by tests/read_only.rs); the test checks that apply returns false, the strip keeps 3 rows and the project is unchanged.
- ReviewStrip/ReviewLine are not re-exported from `app` (like IntegrationStrip); tests reach them through `ItemTab::review()`.
NEXT: reviewer
