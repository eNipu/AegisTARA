VERDICT: PASS
## For the owner
What changed: Traceability gets a "Trace links" mode. You pick a source element and see its outgoing directed links with relation label and suspect/confirmed status.
You can add a link (searchable live target, never the source), change its relation (declared choices or a valid custom key), confirm a suspect link, or remove it. All of it goes through `Workbench::apply_edit`, so undo/redo work.
Drafts are guarded against concurrent changes (duplicate pair, changed original, deleted endpoint), and everything is disabled when read-only.
Look at: crates/aegis-workbench/src/app/trace_links_editor.rs:126-169 (apply: endpoint, duplicate and stale-original guards before `SetTraceLink`); trace_links_editor.rs:171-193 (Confirm re-sends the saved key, Remove sends `None`); crates/aegis-workbench/src/app/trace_tab.rs:575-581 (matrix key handler skips the new mode).
Risk: low. No new dependency, file or network access. Key syntax and the link cap are still enforced by the client edit, and a test proves "INVALID" is rejected with the draft kept. The test drives real clicks and covers the stale, read-only, duplicate, self-link, undo/redo and suspect-transition cases. Suspect state is read from the model, not copied. Minor gaps that I do not count as defects: the Enter-key submit path and the read-only guard inside `apply()` are not exercised, because the Apply button is disabled in that state.
View: git -C factory/worktrees/076-external-refs-and-trace-links diff abc27571ff92ff4c6ae637c6f943b2f70943a21f..HEAD
## Findings
- none. The gate passed. The diff is 535 counted lines against a soft target of 460, which is a warning only. `build.md` is a placeholder ("pending NEXT: planner") and does not describe the commit. That is an orchestrator artifact, not a code defect.
## Lesson
none
NEXT: human
