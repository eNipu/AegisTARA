//! Component diagram positions as reversible edits (075a): set and reset,
//! no-op suppression, undo/redo, and retention across parent and system
//! changes.

use std::sync::Arc;

use aegis_client::commands::{Edit, EditError};
use aegis_client::workspace::{Origin, Workspace};
use aegis_model::{
    ComponentId, ComponentPosition, ElementId, ElementKind, Methodology, Op, Project, Provenance,
};

fn pos(x: u16, y: u16) -> ComponentPosition {
    ComponentPosition { x, y }
}

fn saved(ws: &Workspace) -> Vec<u8> {
    let mut out = Vec::new();
    ws.project().save(&mut out).expect("save");
    out
}

fn position_of(ws: &Workspace, id: ComponentId) -> Option<ComponentPosition> {
    let p = ws.project();
    p.component(p.component_idx(&id).expect("idx"))
        .expect("live")
        .diagram_position()
}

/// A workbench with a system and two components, the second a child of the
/// first.
fn loaded() -> (Workspace, ComponentId, ComponentId, ElementId) {
    let m = Arc::new(Methodology::iso21434_r155().expect("builtin"));
    let mut ws = Workspace::empty(Arc::clone(&m));
    let (a, b, sys) = (
        ComponentId::new_v7(),
        ComponentId::new_v7(),
        ElementId::new_v7(),
    );
    let p = Provenance::human("alice", 1_700_000_000_000);
    for op in [
        Op::AddElement {
            id: sys,
            kind: ElementKind::System,
            name: "Body".into(),
            provenance: p.clone(),
        },
        Op::AddComponent {
            id: a,
            name: "Gateway".into(),
            parent: None,
            provenance: p.clone(),
        },
        Op::AddComponent {
            id: b,
            name: "Door ECU".into(),
            parent: Some(a),
            provenance: p.clone(),
        },
    ] {
        ws.apply(vec![op], Origin::Edit).expect("setup");
    }
    (ws, a, b, sys)
}

fn run(ws: &mut Workspace, edit: &Edit) {
    let ops = edit.to_ops(ws.project(), "alice", 1).expect("builds");
    ws.apply(ops, Origin::Edit).expect("applies");
}

#[test]
fn noop_set_and_reset_emit_no_ops() {
    let (ws, a, b, _sys) = loaded();
    let p = ws.project();
    for edit in [
        Edit::SetComponentPosition {
            component: a,
            position: None,
        },
        Edit::ResetComponentPositions {
            components: vec![a, b],
        },
        Edit::ResetComponentPositions { components: vec![] },
    ] {
        assert!(
            edit.to_ops(p, "alice", 1).expect("ops").is_empty(),
            "{edit:?} must emit no ops"
        );
    }
    // A missing ID is an error, not a no-op.
    let missing = ComponentId::new_v7();
    assert!(matches!(
        Edit::SetComponentPosition {
            component: missing,
            position: Some(pos(1, 2)),
        }
        .to_ops(p, "alice", 1),
        Err(EditError::Missing)
    ));
    // A set to the current position of a live component is a no-op too.
    let mut ws = ws;
    run(
        &mut ws,
        &Edit::SetComponentPosition {
            component: a,
            position: Some(pos(9, 9)),
        },
    );
    assert!(
        Edit::SetComponentPosition {
            component: a,
            position: Some(pos(9, 9)),
        }
        .to_ops(ws.project(), "alice", 2)
        .expect("ops")
        .is_empty()
    );
}

#[test]
fn reset_clears_each_distinct_positioned_component_in_id_order() {
    let (mut ws, a, b, _sys) = loaded();
    let c = ComponentId::new_v7();
    run(
        &mut ws,
        &Edit::AddComponent {
            id: c,
            name: "TCU".into(),
            parent: None,
        },
    );
    run(
        &mut ws,
        &Edit::SetComponentPosition {
            component: a,
            position: Some(pos(1, 2)),
        },
    );
    run(
        &mut ws,
        &Edit::SetComponentPosition {
            component: b,
            position: Some(pos(3, 4)),
        },
    );

    // Out of order, with a duplicate and an already automatic component.
    let ops = Edit::ResetComponentPositions {
        components: vec![b, c, a, b],
    }
    .to_ops(ws.project(), "alice", 2)
    .expect("ops");
    let (lo, hi) = if a < b { (a, b) } else { (b, a) };
    assert_eq!(
        ops,
        vec![
            Op::SetComponentPosition {
                id: lo,
                position: None,
                provenance: Provenance::human("alice", 2),
            },
            Op::SetComponentPosition {
                id: hi,
                position: None,
                provenance: Provenance::human("alice", 2),
            },
        ]
    );
    ws.apply(ops, Origin::Edit).expect("reset");
    assert_eq!(position_of(&ws, a), None);
    assert_eq!(position_of(&ws, b), None);
    assert_eq!(position_of(&ws, c), None);
    assert_eq!(
        ws.undo_label().expect("label").imperative(),
        "reset 2 component layouts"
    );

    // A reset naming an out-of-scope component is refused as a whole.
    let missing = ComponentId::new_v7();
    assert!(matches!(
        Edit::ResetComponentPositions {
            components: vec![a, missing],
        }
        .to_ops(ws.project(), "alice", 3),
        Err(EditError::Missing)
    ));
}

#[test]
fn undo_and_redo_with_multiple_positions_are_exact() {
    let (mut ws, a, b, _sys) = loaded();
    let before = saved(&ws);
    run(
        &mut ws,
        &Edit::Batch(vec![
            Edit::SetComponentPosition {
                component: a,
                position: Some(pos(5, 6)),
            },
            Edit::SetComponentPosition {
                component: b,
                position: Some(pos(300, 400)),
            },
        ]),
    );
    assert_eq!(position_of(&ws, a), Some(pos(5, 6)));
    assert_eq!(position_of(&ws, b), Some(pos(300, 400)));

    ws.undo().expect("undo");
    assert_eq!(position_of(&ws, a), None);
    assert_eq!(position_of(&ws, b), None);
    assert_eq!(saved(&ws), before, "undo must restore the saved bytes");

    ws.redo().expect("redo");
    assert_eq!(position_of(&ws, a), Some(pos(5, 6)));
    assert_eq!(position_of(&ws, b), Some(pos(300, 400)));
}

#[test]
fn position_survives_reparenting_and_system_changes() {
    let (mut ws, a, b, sys) = loaded();
    run(
        &mut ws,
        &Edit::SetComponentPosition {
            component: a,
            position: Some(pos(11, 22)),
        },
    );
    run(
        &mut ws,
        &Edit::SetComponentPosition {
            component: b,
            position: Some(pos(33, 44)),
        },
    );

    // System assignment changes keep the position on the same component.
    let p = Provenance::human("alice", 1_700_000_000_000);
    ws.apply(
        vec![Op::SetComponentSystem {
            id: a,
            system: Some(sys),
            provenance: p.clone(),
        }],
        Origin::Edit,
    )
    .expect("into system");
    assert_eq!(position_of(&ws, a), Some(pos(11, 22)));
    ws.apply(
        vec![Op::SetComponentSystem {
            id: a,
            system: None,
            provenance: p.clone(),
        }],
        Origin::Edit,
    )
    .expect("out of system");
    assert_eq!(position_of(&ws, a), Some(pos(11, 22)));

    // Reparenting keeps it too.
    run(
        &mut ws,
        &Edit::SetComponentParent {
            component: b,
            parent: None,
        },
    );
    assert_eq!(position_of(&ws, b), Some(pos(33, 44)));
    run(
        &mut ws,
        &Edit::SetComponentParent {
            component: b,
            parent: Some(a),
        },
    );
    assert_eq!(position_of(&ws, b), Some(pos(33, 44)));

    // And the positions still round-trip through a save and load.
    let bytes = saved(&ws);
    let back =
        Project::load(bytes.as_slice(), Arc::clone(ws.project().methodology())).expect("loads");
    assert_eq!(&back, ws.project());
    assert_eq!(
        back.component(back.component_idx(&a).expect("idx"))
            .expect("live")
            .diagram_position(),
        Some(pos(11, 22))
    );
}
