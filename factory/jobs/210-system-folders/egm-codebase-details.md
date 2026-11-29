VERDICT: PASS

# egm-codebase-details: 210-system-folders

Checked spec.md, plan.json, prompts/210a.md and prompts/210b.md against the code on master (694a165), with grep and short reads only.

## Confirmed

- `crates/aegis-model/src/element.rs`: `TargetKind` and `LinkTarget` (lines 56-107) end with `Requirement`, so adding variants after it keeps the order. Both derive `Ord` and are `#[non_exhaustive]`, so crates outside the model need no new match arms. `SYSTEM` (154-163) has `targets: &[]` and `max_links: 0`. `MAX_ELEMENT_LINKS = 256` (line 25). `check_link_element` (722) has per-target arms, and the `Threat` arm uses `threat_scenario_idx`, the same pattern the prompt asks for. `require_unlinked` is `pub(crate)` (710). `check_remove_element` refuses `ElementHasLinks` (686-689), so the step in 210a that unlinks before `RemoveElement` in `Edit::RemoveSystem` is needed and right. The unit-test comment "A kind with no targets (system)" is at line 984.
- `damage_scenario_idx`, `security_control_idx`, `cybersecurity_goal_idx` and `cybersecurity_claim_idx` are `pub` in `project.rs`. `live_damage` and `live_claim` are private, as the prompt says. `ModelError::UnknownDamageScenario`, `UnknownCybersecurityClaim`, `LinkNotAllowed` and `LinkedFromElements` exist in `error.rs`. The `check_remove_*` line numbers are within a few lines of the real ones (10595, 11343, 11503, 11543).
- Store: `LinkWire` and `into_target` (wire.rs 3460-3482) and `LinkView` and `LinkView::of` (op_log.rs 817-838) match the prompt. The snapshot writes through `LinkView::of` (snapshot.rs 333) and loads through `into_target` into `Op::LinkElement` (snapshot.rs 2017, op_log.rs 3196/3205). So no other load path checks links, and the "stop and report" case does not apply.
- `system.rs`: `system_use` is at 321. The goal loop `for (idx, _, g) in self.cybersecurity_goals()` is at 411 and passes `u.goal(idx)` on to the controls, so inserting the explicit-link loop before it gives the "linked goal passes to its controls" behaviour. `u.damages` and `u.claims` exist (360, 369).
- `aegis-client/src/commands.rs`: `MoveToSystem` (363), `RemoveDamage`/`RemoveControl`/`RemoveGoal`/`RemoveClaim`, `live_system` (2071), the `RemoveSystem` ops (2546-2567, clearing attributes then `RemoveElement`), `unchanged` (4124) and `unlink_requirement_links_ops` (1811, with `Goal`/`Control`/`Requirement` arms only). Every edit passes through `clear_descriptions_before_removal` (called at 4116), and that calls `unlink_requirement_links_ops` per op (1777). So adding the `Damage` and `Claim` arms covers `RemoveDamage` and `RemoveClaim`. There is also a label match at 4361 that needs arms for the new edits, which the instruction "fix any other exhaustive match" covers.
- `grid/mod.rs` `add_row_edit`: the arms `Damage` (286), `Controls` (305), `Goals` (309) and `Claims` (313) match the prompt.
- `command_table.rs`: `static COMMANDS: [CommandSpec; 39]` (115). The row syntax matches line 154. `tests/command_table.rs:26` asserts 39. `tests/palette.rs` has no count of commands, so it needs no change. The icon `external-link` already exists in `aegis-workbench/src/app/icons.rs`.
- Locales: `cmd-reload-project` sits at en 400-401, ja 391-392 and pseudo 392-393, so the cited ranges are off by one or two lines only.
- `explorer.rs`: `Node` (127-139) has no `icon` field. `ExplorerIndex` stores `nodes: HashMap<ExplorerKey, Node>`, so removing a node is straightforward. `OWNER_TREE` (246-261) has the top-level folders the 210b tests list: ItemDefinition (with Components, Interfaces, DataFlows, TrustBoundaries), Assets, Damage, Threats, Trees, SharedSteps, Controls, Risks, GoalsAndClaims and Problems. The system loop with `fill(..)` is at 328-339. A system's icon is `"square"` (800).
- Workbench: `run` (1198), the `"pick-up"` and `"drop-here"` arms (1241), `apply_edit` (1075), `set_note` (947), `self.state.selected` and `self.workspace.project()` all exist. `command_actions!` holds `"reload-project" => ReloadProject` (76).
- Allow lists: every file each slice must change is listed.

## Non-blocking notes for builders

1. 210a: `element.rs` imports `ComponentId, ControlId, ElementId, GoalId, ThreatId` only (line 14). `DamageId` and `ClaimId` must be added to that import. The compiler will name this.
2. 210b: `crates/aegis-workbench/tests/explorer_view.rs` has `system_rows` (imported from `aegis_client::systems`) and `press`, but no `row(key)` helper. The builder needs a small local helper that reads the explorer row's icon, using what the file already has.
3. The line numbers cited in prompts for `check_remove_control` (11335 vs 11343) and the locales are a few lines off. Nothing else is affected.
