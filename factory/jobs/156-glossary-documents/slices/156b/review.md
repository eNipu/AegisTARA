VERDICT: PASS
## For the owner
What changed: Overview's Outputs card and the command palette open one dock panel with Glossary and Related documents tabs; both lists edit through the shared `Workbench::apply_edit_skipping` path, so save, undo/redo, read-only mode and the hosted edit lease all apply, and document links render as inert text.
Look at: crates/aegis-workbench/src/app/glossary_documents_tab.rs:230 (submit_and_reload — every mutation goes through apply_edit_skipping with the panel's own entity as skip, and a refused edit keeps the draft open); crates/aegis-workbench/src/app/glossary_documents_tab.rs:330 (render_cell — link values are plain text children, never activated); crates/aegis-workbench/src/app/workbench.rs:3111 (refresh_glossary_documents honors the skipped entity in changed_skipping, files.rs set_read_only, hosted.rs lock changes, and replace_workspace removes the panel).
Risk: none. The hostile-looking link value (`<script>` URL) is asserted to round-trip as inert text in both the UI and hosted tests; read-only refusal is asserted at both the rendered-control level (note unchanged, no handler invoked) and the handler level, and the hosted test asserts no command is sent to the server before the lease.
View: git -C factory/worktrees/156-glossary-documents diff a0c0206c36cc3e5e5ed76f413b28ba3d0f34d280..HEAD
## Findings
- none
## Lesson
none
NEXT: human
