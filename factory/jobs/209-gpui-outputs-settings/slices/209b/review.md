VERDICT: PASS
## For the owner
What changed:
Local and hosted report exports now produce evidence only from a clean saved folder or an exact confirmed server revision, using `export_evidence_bytes` and `write_private_file`.
The workbench stamps picker requests with workspace generation plus folder/seq or project ID/seq, discards cached Reports state on workspace replacement, and runs local export work on the background executor.
`Session` gains `Command::ExportEvidence` with project/sequence/pending checks, epoch-scoped completion, and explicit error reporting if the server audit call fails after writing the file.
Look at:
- `crates/aegis-workbench/src/app/workbench.rs:1906-1982` — picker flow capturing `ReportStamp`, re-checking stamp and clean/scope state after dialog resolution, and moving local evidence rendering/writing to the background executor with generation-guarded status updates.
- `crates/aegis-client/src/session.rs:1532-1678` — `Session::export` validation for `ExportEvidence` (open project, ID/seq match, no pending batches, missing systems) and audit-failure error propagation through `Internal::Exported`.
- `crates/aegis-workbench/src/app/reports_tab.rs:250-307` — disabling export buttons on source or scope errors while keeping unavailable system chips and "All systems" actionable.
Risk: low — stale-sequence, pending-edit, unsaved-local, stale-scope, picker cancellation, and same-folder workspace-replacement invalidation are all covered by headless workbench and real-server session tests (`cargo test --locked -p aegis-client --test session` and `cargo test --locked -p aegis-workbench --test hosted_edit --test v3_workbench_ui`). One narrow path not directly exercised by a test is a failing `record_export` RPC after a successful file write, which was verified by inspection in `session.rs:1659-1668`.
View: git -C factory/worktrees/209-gpui-outputs-settings diff d90dcd7f81a8f1378ef5cf070f9397ed26b6b976..HEAD
## Findings
none
## Lesson
none
NEXT: human
