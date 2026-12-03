VERDICT: PASS
## For the owner
What changed: Added the `Editor` category to App Settings with two optional boolean preferences (`editor_source_default` and `editor_autosave`) persisted in `Settings`, localized in `en`/`ja`/`pseudo`, with per-row reset buttons. Wired live preference updates through `AppSettingsEvent` and `Shell` to open `Workbench` tabs and `MarkdownEditor` instances without disturbing active drafts. Factored `Workbench::save_committed_folder` so standalone Markdown commits optionally autosave only after `apply_edit_skipping` accepts `Edit::SetDescription`.
Look at:
- `crates/aegis-workbench/src/app/files.rs:407-429` — `autosave_markdown` guard conditions (opted-in, open folder, writable, standalone) and factored `save_committed_folder` write path.
- `crates/aegis-workbench/src/app/markdown_editor.rs:254-275` and `crates/aegis-workbench/src/app/markdown_editor.rs:386-400` — separation of `begin_edit` (`source_default`) from explicit `set_source` so open drafts and manual overrides behave cleanly.
- `crates/aegis-workbench/src/app/item_text_page.rs:429-434` — post-commit autosave trigger gated on `apply_edit_skipping` returning `true`.
Risk: Low — autosave writes all committed changes in the open standalone folder whenever a Markdown description commit succeeds; verified by `editor_preferences_apply_to_existing_tabs_and_save_only_accepted_commits` (including default-off, reset, and rejected-edit cases) and `source_default_applies_to_the_next_draft_and_allows_manual_override`.
View: git -C factory/worktrees/235-app-settings-rest diff ccfb367a9fd82ef603fa22400a10fb6a969cfeea..HEAD
## Findings
none
## Lesson
none
NEXT: human
