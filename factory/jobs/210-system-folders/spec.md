## Title

210 System folders: systems link the shared elements they use, New in a system folder creates and links, systems are Internal or External

## Design Reference

- Backlog line `(210-system-folders)` in `factory/backlog.md` (accepted 2026-11-29).
- `docs/design/project-explorer.md` section 3.2 (system folders), 3.3 (Internal and External), section 4 (owner Q1: damage scenarios, controls, goals and claims live at project level; a system links to them, shows them with `⇢`; New in a system folder creates at project level and links in one undo step), section 9 row "System folders" (job 210).
- `docs/design/workbench-architecture.md` section 3.2 (ownership table).
- Already in the code (built outside the factory, commit e7f3fda and job 182): `crates/aegis-client/src/explorer.rs` builds every system with the same folders, marks the shared-kind folders `linked` (`⇢`) and has the Project / TARA steps modes. Membership is derived only, in `Project::system_use` (`crates/aegis-model/src/system.rs` lines 307-418): a damage scenario, goal or claim belongs to a system only through a threat that links it; a control through its targets, tree mitigations and goals.
- Generic element store: `crates/aegis-model/src/element.rs` (`ElementKind::System`, `LinkTarget`, `TargetKind`, `KindDef SYSTEM` with `targets: &[]`, `max_links: 0`); the store formats `crates/aegis-model/src/store/{wire.rs,op_log.rs,snapshot.rs,workspace.rs}`.

## Problem & Goal

Today "New" in a system's Damage scenarios or Security controls grid adds the element at project level with no link, so the new row vanishes from the folder the user is working in; the user must open a threat elsewhere to make it show. Nothing marks a system as External (back end, workshop tester), so context-only systems show every empty TARA folder.

After this job a system stores explicit links to the project-level damage scenarios, controls, goals and claims it uses, in all three storage formats. A system folder lists derived plus linked elements. New in a system's Damage scenarios or Security controls grid creates the element at project level and links it to that system in one undo step. A system can be switched between Internal and External from the command palette; an External system shows only its item definition, its problems and any folder that still holds elements.

Business value: a consultant can work through one system without leaving its folder, which is the owner's Q1 answer and the base for per-system work (189, 140). External systems keep the tree short for context-only parts, so customers see what is analysed and what is not.

## Acceptance Criteria

1. A system element may link a damage scenario, a security control, a cybersecurity goal and a claim (`LinkTarget::Damage`, `LinkTarget::Claim` are new; `Control` and `Goal` exist). A system linking a threat, a component or a requirement is refused with `ModelError::LinkNotAllowed`; a misuse case linking a damage scenario is refused the same way. Check: `cargo test --locked -p aegis-model --test system_links`.
2. `Op::LinkElement` / `Op::UnlinkElement` with the new targets are undone by their inverses, and a project with such links round-trips through the snapshot, the op log and workspace files byte for byte. Projects without them save the same bytes as before. Check: `cargo test --locked -p aegis-model --test system_links` and `cargo test --locked -p aegis-model --test systems`.
3. Removing a damage scenario or a claim that a system links is refused (`ModelError::LinkedFromElements`), like goals and controls already are. Check: `cargo test --locked -p aegis-model --test system_links`.
4. `Project::system_use` adds each system to the set of every damage scenario, control, goal and claim it links, and a linked goal passes the system on to the controls it lists. The test fixture states every expected set by hand. Check: `cargo test --locked -p aegis-model --test system_links`.
5. `Edit::LinkToSystem` and `Edit::UnlinkFromSystem` add and remove one link; doing either twice sends no op the second time. `Edit::RemoveSystem` on a linked system, `Edit::RemoveDamage`, `Edit::RemoveControl`, `Edit::RemoveGoal` and `Edit::RemoveClaim` on a linked element each succeed in one undo step, and undo restores the project byte for byte. Check: `cargo test --locked -p aegis-client --test system_folders`.
6. `add_row_edit` for `TableId::Damage` or `TableId::Controls` (and `Goals`, `Claims`) with `Owner::System(s)` returns one `Edit::Batch` that adds the element and links it to `s`. After it, the new element is a row of `table_rows_for_owner(.., Owner::System(s), ..)` and a child of the explorer folder `Folder(Owner::System(s), Damage)` (or `Controls`). One undo removes both. Check: `cargo test --locked -p aegis-client --test system_folders`.
7. `Edit::SetSystemKind { system, external }` sets the attribute `system-kind` = `Choice("external")` or clears it; Internal is the default (no attribute). `RemoveSystem` + undo keeps the kind. Check: `cargo test --locked -p aegis-client --test system_folders`.
8. In the explorer an External system has the icon `external-link`, always shows Item definition (with its four sub-folders) and Problems, and shows each other folder only when its count is above 0. An Internal system keeps every folder. Check: `cargo test --locked -p aegis-client --test system_folders` and `cargo test --locked -p aegis-client --test explorer`.
9. The command `toggle-system-kind` (palette, Edit group) switches the selected explorer system between Internal and External; with no system selected it shows a note. Labels exist in en, ja and pseudo. Undo reverts it. Check: `cargo test --locked -p aegis-workbench --test explorer_view` and `cargo test --locked -p aegis-client --test command_table`.
10. The whole workspace passes. Check: `scripts/ci.sh`.
11. Owner check (needs a screen, lesson L11): in the GPUI sample, open Gateway › Damage scenarios, press New: the row stays in the grid and in the explorer folder with `⇢`; select Brake ECU, run "toggle-system-kind" from the palette and see its icon change and its empty folders go; undo brings them back.

## Decisions

- A "link" is a stored generic element link on the system (`Op::LinkElement`), not a new op. Reason: the store, inverses, inbound counts and the removal guard already exist for element links.
- `LinkTarget::Damage(DamageId)` and `LinkTarget::Claim(ClaimId)` (and `TargetKind::Damage`, `TargetKind::Claim`) are appended after `Requirement`, so the derived `Ord` keeps every existing link order and existing files save the same bytes. Wire names `damage` and `claim` (snake_case, like the others). An older app cannot read a file that holds one of them; the format grew the same way for `Requirement` (TRC-03).
- `SYSTEM.targets = [Damage, Control, Goal, Claim]`, `max_links = MAX_ELEMENT_LINKS` (256). Reason: the existing per-element bound; a system linking more than 256 shared elements is far above real projects.
- `system_use` = derived set ∪ explicit links. No risk number reads `system_use` (module doc), so engine results do not change.
- Removal: the model refuses removing a linked damage scenario or claim; the client edit unlinks it first in the same undo step (`unlink_requirement_links_ops` gains the two arms; it already covers goals and controls from every element, systems included). `RemoveSystem` unlinks the system's own links before `RemoveElement`. Lesson L30.
- The system kind is the element attribute `system-kind` with `AttrValue::Choice("external")`; absent means Internal. Reason: no format change, the same pattern as the requirement attribute `allocated-item`.
- An External system hides empty TARA folders but never one that holds elements, so nothing becomes unreachable. Engine and reports treat it like any system (out of scope).
- The kind is switched by a palette command on the selected system row, because GPUI has no system inspector yet. The row shows the kind by its icon; no new `ExplorerRow` field.
- The Goals and claims folder opens no grid today (`table_for_folder` returns `None`), so New there needs a later grid; `add_row_edit` already links goals and claims for a system owner.
- `add_row_edit` builds `Edit::Batch([AddX, LinkToSystem])`. `LinkToSystem::to_ops` checks only that the system is live and leaves target checks to the model, so it can follow its own Add in a batch; `Workspace::apply` checks ops in order.

## Out of scope

- UI to link an existing shared element to a system, or to remove it from one system only (the edits exist; Delete in a system grid still removes the project-level element).
- "Used in" in the inspector and the lint warning for a shared element no system uses (project-explorer.md section 4, later).
- Templates, integration properties, inheritance (section 5).
- Docs (`docs/adr/0068-generic-element-store.md` link target list) follow after the code.

## Open questions

None.
