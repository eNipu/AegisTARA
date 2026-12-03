VERDICT: PASS
## For the owner
What changed: Added `Edit::ReaddBasePart` and `Edit::ResetOwnTreeStep` to restore removed base parts at the exact pinned template version and remove unshared local leaf steps from inherited trees. Exposed `missing_system_parts`, `missing_tree_parts`, `resettable_tree_steps`, and `BaseInfo::removed_links` in `aegis-client::base`. Wired localized "Reset to base" actions in `InspectorPanel` with read-only hiding, deferred `Workbench::apply_edit` dispatch, and full client + headless workbench tests.
Look at:
- `crates/aegis-client/src/base.rs:1158-1260` — `Restore::new` and `Restore::restorable`: enforces exact pinned pack/version, live parent dependency, live-descendant non-duplication, and valid condition answers.
- `crates/aegis-client/src/base.rs:1734-1787` — `Adding::threat_ops`: reattaches a still-live inherited tree or recreates the template tree and replaces dead node links when restoring a threat.
- `crates/aegis-workbench/src/app/inspector.rs:450-597` — `InspectorPanel::readd_base_part`, `reset_own_tree_step`, and `render_base`: deferred edit dispatch and read-only button gating.
Risk: Low — restoration reuses the 236a `Adding` builders without advancing the version pin, replaces dead link records in the same edit, and refuses live-descendant cloning, missing parents, wrong pack versions, and missing condition answers; checked with round-trip save/load and undo tests in `base_structure.rs` and `base_inheritance_view.rs`.
View: git -C factory/worktrees/236-base-inheritance-rest diff 08f6a3ab213e477e993c021903a99cfecaa889a8..HEAD
## Findings
None.
## Lesson
none
NEXT: human
