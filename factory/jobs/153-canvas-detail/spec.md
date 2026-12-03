## Title

Canvas detail levels for attack trees

## Design Reference

- `docs/requirements.md` UI-19 and G54, plus `docs/decisions.md` D30 for the workbench context.
- `docs/engineering-standards.md` sections 1 and 2, especially P4 and P7.
- `crates/aegis-canvas/src/render.rs`, `crates/aegis-canvas/src/scene.rs`, `crates/aegis-client/src/view.rs`, and `crates/aegis-workbench/src/app/tree_tab.rs`.

## Problem & Goal

Analysts need to scan a large attack tree, inspect feasibility inputs, and compare risk before and after controls without losing their place. Compact gives a readable overview at useful scales. Factors brings the active methodology’s inputs onto the step cards. Full exposes the before/after comparison. Pinning keeps a chosen level visible while the analyst zooms or pans. Fixed node geometry keeps edges, hit targets, and the existing minimap aligned. Three deterministic SVG snapshots cover the card designs without a desktop capture.

## Acceptance Criteria

1. Auto picks Compact below 80%, Factors from 80% to below 120%, and Full at 120% and above. A pin overrides auto at every zoom, and Auto resumes immediately when selected. The canvas test checks both boundaries and all three pins. Run `cargo test --locked -p aegis-canvas --test detail`.
2. Compact shows node identity and the existing rating/status cues at readable zoom. Factors adds the methodology’s factors in declaration order on committed steps, including unset entries. Full adds initial and residual feasibility where applicable, plus separately labeled worst initial and residual threat risks on the root when the tree has direct threat links. Missing values are explicit and proposals never acquire committed risk or factor data. Run `cargo test --locked -p aegis-client --test combined` and `cargo test --locked -p aegis-canvas --test detail`.
3. Each detail level uses the same world boxes, edge anchors, and hit targets. Canvas tests independently project the scene geometry, verify populated rows fit, and check one SVG snapshot per level. Run `cargo test --locked -p aegis-canvas --test detail`.
4. The workbench exposes Auto and all three pins from the tree toolbar, including in read-only tabs. It displays the selected content in the actual interactive cards and retains a pin through viewport changes and workspace refreshes in that tab. The minimap still hides when the tree fits and pans the tree when clicked or dragged. Run `cargo test --locked -p aegis-workbench --test v3_workbench_ui` on macOS or Windows.

## Out of scope

Project operations, snapshot and workspace formats, engine calculations, threat-specific risk selection, report/export design changes, and minimap redesign.

## Decisions

- Pin state belongs to the open tree tab and starts in Auto. Inspection preferences need no project edit or storage schema.
- Reserve a single card size for each scene, based on the pack’s factor count. Two factor columns leave room for every supported factor and for independent before/after rows.
- Risk is a threat-level result. When several threats directly link the tree, show the highest available cached result in each phase on the root, with the word “worst” in both labels. This handles shared trees without implying per-step risk or a matched pair from one threat.
- The standalone SVG/report path keeps its existing renderer. Detail snapshots use the new opt-in renderer with a fixed comparison viewport.
