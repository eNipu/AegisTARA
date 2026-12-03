VERDICT: PASS
## For the owner
What changed: Added the optional boolean `methodology.hide_misuse_cases` pack switch and registered `Page::MisuseCases` in `PageGroup::AssetsThreats` with visibility filtering in process map, session navigation, and nav counts. Added workspace edits (`AddMisuseCase`, `RenameMisuseCase`, `SetMisuseCaseDescription`, `RemoveMisuseCase`, `SetMisuseCaseThreatLink`) with full attribute/link cleanup on removal so undo/redo restores exact snapshots. Wired `Selection::MisuseCase`, inspector/review/picker/undo-label integration, and the `THREAT_MISUSE_CASES` relation registry row with tests across model pack parsing, process map, relations, and persistence.
Look at:
- `crates/aegis-client/src/commands.rs:3416-3457` — `RemoveMisuseCase` clears all attributes and outgoing links before `RemoveElement` in one transaction while `clear_descriptions_before_removal` (`commands.rs:1918`) leaves external description attachments untouched so model refusal is preserved.
- `crates/aegis-client/src/relations.rs:441-454` — `THREAT_MISUSE_CASES` reads links stored on `MisuseCase` elements in reverse direction and guards against stale threat selections.
- `crates/aegis-model/src/methodology/pack.rs:647-676` — canonical pack serialization omits `hide_misuse_cases` when `false` to preserve legacy pack digests and emits it only when `true`.
Risk: Low — `Session::show_page` and `nav_counts` visibility guards (`crates/aegis-client/src/session.rs:3624, 4273`) are simple `is_visible` checks not directly exercised by a session-level test in this slice (covered structurally via `Page::is_visible` and `process_map`, with UI/workbench wiring planned in 148c); pack parsing, undo/redo digests, tree-unlink preservation, relation traversal, and persistence (snapshot, split files, `OpCodec` replay) are directly tested.
View: git -C factory/worktrees/148-misuse-cases diff cc32523e5d743c4853eeb33e0e04422e16840a3a..HEAD
## Findings
none
## Lesson
none
NEXT: human
