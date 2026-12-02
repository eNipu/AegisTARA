VERDICT: PASS
## For the owner
What changed: A system's (and the project's) Item definition tab now has a Schematic and a Text page. The Text page shows Description and Scope in the Markdown editor; a commit is one undo step, and typing `@` lists elements to mention.
The tab and the refresh loop now read everything through one `item_view`/`apply_view` pair, so the texts refresh after every change, undo and rename.
Look at: item_text_page.rs `on_text_event` (Commit -> `SetDescription` through `apply_edit_skipping` then `reload`; Began commits the other editors; skipped in Markdown-switch mode), markdown_editor.rs `on_key` popup branch (Enter/Tab pick, Escape closes without committing; arrow and Enter picking is not covered by a test, only Escape and `pick_mention` are), workbench.rs `item_view` (refresh loop refactor).
Risk: Low. Each "Done when" test fails if its feature is removed: the undo test checks stored text and editor text before and after undo; the mention test goes through typing, listing, picking, rename, removal and undo; the Escape test would see `editing` turn false without the popup branch. The new `Began` rule (no cross-commit while the Markdown switch is on) is untested but only prevents a commit loop. Text length is capped by `max_chars` in the editor. Mention candidates are capped at 8. No new dependency, no secrets.
View: git -C factory/worktrees/195-item-tab diff 2926f7a0a99fa6298c15d994eaf264bd10b152fe..HEAD
## Findings
- none (read_only test skipped with a stated reason; `TextSlot` is `pub(super)` rather than private because `ItemTab` lives in another module: acceptable)
## Lesson
none
NEXT: human
