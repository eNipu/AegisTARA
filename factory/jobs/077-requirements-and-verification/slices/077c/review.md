VERDICT: PASS
## For the owner
What changed: The requirement/verification detail panel in the Traceability tab now shows a link section: current saved links as rows with a link/unlink button, plus a group switcher (goals/controls/components for requirements, requirements for verifications) and an ID/name filter for picking new targets. Each toggle submits `Edit::SetRequirementRecordLink` through the normal Workbench edit path, so every change is its own undo step and is refused in read-only mode.
Look at: crates/aegis-workbench/src/app/requirements_editor.rs:329 `set_link` (single entry point used by both buttons and tests, returns false without an edit when read-only); crates/aegis-workbench/src/app/requirements_editor.rs:389 `render_links` (`links.binary_search` is safe because `Element::links()` is documented sorted at crates/aegis-model/src/element.rs:415); crates/aegis-workbench/tests/v3_workbench_ui.rs:3257 `requirement_editor_links_follow_the_selected_record_and_undo` (drives the real buttons and asserts stored link sets, inspector propagation, undo, target removal, and read-only refusal).
Risk: none. Link state is derived from stored `Element::links()`, so deletion/undo cannot leave stale controls; the model's existing removal cleanup (from 077a, commands.rs:3544 arm) drops links to removed elements and undo restores them, which the second test proves. No new dependency, no untrusted input at a boundary (the filter string is local UI text matched case-insensitively against titles), only the five allowed files touched.
View: git -C factory/worktrees/077-requirements-and-verification diff 88dd29eab132c73e4dc7fb3e94546ade9a718463..HEAD
## Findings
- none
## Lesson
none
NEXT: human
