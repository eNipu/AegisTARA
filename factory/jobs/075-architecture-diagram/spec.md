## Title

ARC-03: Save and reset architecture diagram positions

## Design Reference

- `docs/requirements.md:151` (ARC-03).
- `crates/aegis-model/src/item.rs` and `crates/aegis-model/src/store/{snapshot,op_log,wire,workspace}.rs` for component state and its stored representations.
- `crates/aegis-canvas/src/diagram.rs`, `crates/aegis-client/src/item_diagram.rs` and `crates/aegis-workbench/src/app/{item_tab,item_edit}.rs` for layout, scope and interaction.

## Problem & Goal

Reviewers can already follow a component to its threats, but the schematic always arranges components in a column. Saving placements lets authors arrange the architecture to suit a review and lets colleagues reopen the same arrangement. Auto-layout restores a readable baseline in one undoable action as the architecture evolves. The existing click-through keeps the review connected to the threat records (P7).

## Acceptance Criteria

1. A component's position starts unset. Setting or clearing it changes the project diff and supports exact undo. Snapshot, op log and workspace files round-trip the coordinates. Existing files without positions retain automatic layout, and malformed coordinate arrays are rejected. Check with `cargo test --locked -p aegis-model --test store --test workspace`.
2. Removing a positioned component through the client and undoing restores the full saved project, including its position. Reparenting or changing system assignment retains the position. A bare model removal requires clearing the position first. Check with `cargo test --locked -p aegis-client --test remove_loaded --test component_positions` and `cargo test --locked -p aegis-model --test store`.
3. Every schematic respects its component filter, uses saved origins for placed boxes and automatic origins for the rest, keeps stable box-to-component and threat mappings, and sizes the scrollable surface for the drawn content. Flow ends and boundary frames follow the boxes. The all-automatic path still produces the existing layout. Check with `cargo test --locked -p aegis-canvas diagram::tests` and `cargo test --locked -p aegis-client --test item_diagram`.
4. Dragging on the Schematic page previews a move and saves one undoable edit on release. Click, arrow-key threat selection and threat opening still work. Cancelled gestures, clicks, read-only tabs and connect mode produce no placement edit. Check with `cargo test --locked -p aegis-workbench --test item_schematic_view --test v3_workbench_ui` on a supported desktop target.
5. The localized Auto-layout button clears overrides for the current schematic in a single undo step. Overrides outside the current schematic survive. Undo restores the previous positions and redo returns to automatic layout for the affected boxes. The button is disabled if the view is read-only or has no overrides. Check with `cargo test --locked -p aegis-client --test component_positions` and `cargo test --locked -p aegis-workbench --test item_schematic_view` on a supported desktop target.

## Out of scope

PDF and HTML figure layout, import and export tools, per-view copies of positions, automatic obstacle avoidance for manually arranged diagrams, and changes to threat discovery or navigation.

## Decisions

- Store one optional top-left position per component as `diagram_position: [x, y]` with unsigned 16-bit pixel coordinates. It follows the component through hierarchy and system changes, and the optional field keeps existing snapshots and workspace files readable.
- Reset the components drawn in the current schematic. Shared components also return to automatic placement in other views because there is one position per component.
- Keep automatic origins for unplaced components and permit overlap in manual mode. For manual diagrams, attach flows to the moved boxes and frame individual boundary members so the workbench can support free placement without a routing solver.
- Use an in-canvas drag outline with one project write on release. This preserves an immediate visual response without reapplying diagram edits during pointer movement.
