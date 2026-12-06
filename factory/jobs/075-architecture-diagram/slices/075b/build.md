Commit: 4cd213c92a9287d2b68a934a7b84133c92f911cc Draw saved positions in the architecture schematic (075b)
Files: crates/aegis-canvas/src/diagram.rs, crates/aegis-canvas/src/lib.rs, crates/aegis-client/src/item_diagram.rs, crates/aegis-client/tests/item_diagram.rs
Done when:
- Automatic geometry stays stable and mixed layouts draw the expected boxes, frames and flow ends with sufficient extent: `cargo test --locked -p aegis-canvas diagram::tests` -> ok (5 passed)
- The project, system and unassigned schematics resolve the expected origins and threat targets: `cargo test --locked -p aegis-client --test item_diagram` -> ok (1 passed)
Notes: `data_flow_diagram` delegates to `data_flow_diagram_with_positions(..., &[])` and keeps automatic geometry identical when no positions are set. Mixed/manual mode frames each boundary member individually with clamped nonnegative edges and routes flows from each box's right edge to lanes past the rightmost box.
NEXT: reviewer
