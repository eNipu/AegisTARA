VERDICT: PASS
## For the owner
What changed: `ElementRef` gained `Condition` and `Party` variants wired through the wire codec, live-target validation, visual IDs, provenance, diff merging, review targets, and all client mappings (figures, inspector, review, systems, undo labels, view strings), so conditions and parties can carry external refs and trace links in snapshot, workspace files, op log, reports and XLSX. Raw `RemoveCondition`/`RemoveParty` now refuse while attachments exist, and the client removal pipelines clear refs plus both link directions in the same undo step.
Look at: crates/aegis-model/src/project.rs:10307 (`require_no_attachments` guards both removal arms; `is_traced` covers incoming links, proven by the test where clearing only outgoing links still fails removal) and crates/aegis-client/tests/external_refs.rs (`trace_owner_removal_is_guarded_and_one_undo_restores_the_project` compares the entire project after a single undo for condition, document and party-batch removal). The report/XLSX label assertions pin `CF00 · Gateway fitted`/`P00 · Supplier` on the same row as their ref keys, which fails if the new kinds fall through to a generic label.
Risk: none. The undo tests compare the full cloned project (`assert_eq!(ws.project(), &before)`), so a guard or clearing op that silently drops state would fail; the missing-owner test pins the exact `UnknownCondition`/`UnknownParty` error variants; the suspect-link test verifies only the renamed source's outgoing link goes suspect.
View: git -C factory/worktrees/076-external-refs-and-trace-links diff f54063ecabe7f8fedf9081d47705828b83780332..HEAD
## Findings
- none
## Lesson
none
NEXT: human
