//! Item schematic layout with saved component positions and owner filtering
//! (075b).

use std::collections::HashMap;
use std::sync::Arc;

use aegis_canvas::{Item, Point, Rect};
use aegis_client::explorer::Owner;
use aegis_client::item_diagram::{ItemDiagram, item_diagram};
use aegis_model::{
    AssetId, ComponentId, ComponentPosition, ElementId, ElementKind, Methodology, Op, Project,
    Provenance, ThreatId,
};

fn node_rects(diagram: &ItemDiagram) -> HashMap<ComponentId, Rect> {
    diagram
        .list
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Rect {
                rect,
                node: Some(n),
                ..
            } => Some((diagram.boxes[*n as usize].id, *rect)),
            _ => None,
        })
        .collect()
}

fn fixture() -> (Project, ElementId, ComponentId, ComponentId, ThreatId) {
    let m = Arc::new(Methodology::iso21434_r155().expect("builtin"));
    let props = m.all_properties();
    let spoofing = m.threat_category("spoofing").expect("spoofing");
    let mut p = Project::new(m);
    let prov = Provenance::human("alice", 1_700_000_000_000);
    let sys = ElementId::new_v7();
    let assigned = ComponentId::new_v7();
    let unassigned = ComponentId::new_v7();
    let asset = AssetId::new_v7();
    let threat = ThreatId::new_v7();
    for op in [
        Op::AddElement {
            id: sys,
            kind: ElementKind::System,
            name: "Powertrain".into(),
            provenance: prov.clone(),
        },
        Op::AddComponent {
            id: assigned,
            name: "Engine ECU".into(),
            parent: None,
            provenance: prov.clone(),
        },
        Op::SetComponentSystem {
            id: assigned,
            system: Some(sys),
            provenance: prov.clone(),
        },
        Op::SetComponentPosition {
            id: assigned,
            position: Some(ComponentPosition { x: 320, y: 140 }),
            provenance: prov.clone(),
        },
        Op::AddComponent {
            id: unassigned,
            name: "Diagnostic Port".into(),
            parent: None,
            provenance: prov.clone(),
        },
        Op::AddAsset {
            id: asset,
            name: "Calibration Data".into(),
            properties: props,
            provenance: prov.clone(),
        },
        Op::SetAssetComponent {
            asset,
            component: Some(assigned),
            provenance: prov.clone(),
        },
        Op::AddThreatScenario {
            id: threat,
            name: "Spoof calibration".into(),
            asset,
            category: spoofing,
            catalog_refs: Vec::new(),
            damages: Vec::new(),
            provenance: prov,
        },
    ] {
        p.apply(op).expect("setup op");
    }
    (p, sys, assigned, unassigned, threat)
}

#[test]
fn project_system_and_unassigned_views_resolve_saved_origins_and_threats() {
    let (project, sys, assigned, unassigned, threat) = fixture();
    let saved = ComponentPosition { x: 320, y: 140 };

    // Project view: both components; assigned uses saved origin, unassigned stays automatic.
    let proj = item_diagram(&project, Owner::Project).expect("project diagram");
    assert_eq!(proj.components, 2);
    let proj_rects = node_rects(&proj);
    assert_eq!(proj_rects[&assigned].origin, Point::new(320.0, 140.0));
    assert!(!proj_rects[&unassigned].intersects(&proj_rects[&assigned]));
    let assigned_box = proj.boxes.iter().find(|b| b.id == assigned).expect("box");
    assert_eq!(assigned_box.position, Some(saved));
    assert_eq!(
        assigned_box
            .threats
            .iter()
            .map(|(t, _)| *t)
            .collect::<Vec<_>>(),
        vec![threat]
    );
    let unassigned_box = proj.boxes.iter().find(|b| b.id == unassigned).expect("box");
    assert_eq!(unassigned_box.position, None);
    assert!(unassigned_box.threats.is_empty());

    // System view: only assigned component, keeping saved origin and threat mapping.
    let sys_diag = item_diagram(&project, Owner::System(sys)).expect("system diagram");
    assert_eq!(sys_diag.components, 1);
    let sys_rects = node_rects(&sys_diag);
    assert_eq!(sys_rects[&assigned].origin, Point::new(320.0, 140.0));
    assert_eq!(sys_diag.boxes[0].id, assigned);
    assert_eq!(sys_diag.boxes[0].position, Some(saved));
    assert_eq!(sys_diag.boxes[0].threats[0].0, threat);

    // Unassigned view: only unassigned component, automatic origin at top of column.
    let free = item_diagram(&project, Owner::Unassigned).expect("unassigned diagram");
    assert_eq!(free.components, 1);
    let free_rects = node_rects(&free);
    assert_eq!(free_rects[&unassigned].origin, Point::new(12.0, 12.0));
    assert_eq!(free.boxes[0].id, unassigned);
    assert_eq!(free.boxes[0].position, None);
    assert!(free.boxes[0].threats.is_empty());
}
