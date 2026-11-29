//! System folders: a system links the shared elements it uses, and every
//! removal clears those links in the same undo step (210a).

use std::sync::Arc;

use aegis_client::commands::Edit;
use aegis_client::workspace::{Origin, Workspace};
use aegis_model::{
    ClaimId, ComponentId, ControlId, DamageId, ElementId, GoalId, LinkTarget, Methodology,
};

fn workspace() -> Workspace {
    Workspace::empty(Arc::new(Methodology::iso21434_r155().expect("builtin")))
}

fn run(ws: &mut Workspace, edit: &Edit) {
    let ops = edit.to_ops(ws.project(), "mira", 1).expect("builds");
    ws.apply(ops, Origin::Edit).expect("applies");
}

fn add_system(ws: &mut Workspace, name: &str) -> ElementId {
    let id = ElementId::new_v7();
    run(
        ws,
        &Edit::AddSystem {
            id,
            name: name.into(),
        },
    );
    id
}

fn saved(ws: &Workspace) -> Vec<u8> {
    let mut out = Vec::new();
    ws.project().save(&mut out).expect("save");
    out
}

fn links(ws: &Workspace, system: ElementId) -> Vec<LinkTarget> {
    ws.project()
        .element(system)
        .map(|e| e.links().to_vec())
        .unwrap_or_default()
}

/// A system and one of each shared kind, the target of each, and the edit
/// that removes it.
fn shared(ws: &mut Workspace) -> Vec<(LinkTarget, Edit)> {
    let (damage, control, goal, claim) = (
        DamageId::new_v7(),
        ControlId::new_v7(),
        GoalId::new_v7(),
        ClaimId::new_v7(),
    );
    let name = || "Secret shared".to_string();
    for edit in [
        Edit::AddDamage {
            id: damage,
            name: name(),
        },
        Edit::AddControl {
            id: control,
            name: name(),
        },
        Edit::AddGoal {
            id: goal,
            name: name(),
        },
        Edit::AddClaim {
            id: claim,
            name: name(),
        },
    ] {
        run(ws, &edit);
    }
    vec![
        (LinkTarget::Damage(damage), Edit::RemoveDamage { damage }),
        (
            LinkTarget::Control(control),
            Edit::RemoveControl { control },
        ),
        (LinkTarget::Goal(goal), Edit::RemoveGoal { goal }),
        (LinkTarget::Claim(claim), Edit::RemoveClaim { claim }),
    ]
}

#[test]
fn link_and_unlink_send_nothing_the_second_time() {
    let mut ws = workspace();
    let system = add_system(&mut ws, "Secret Brake");
    let targets = shared(&mut ws);
    let (target, _) = targets[0].clone();
    let link = Edit::LinkToSystem { system, target };
    assert_eq!(link.to_ops(ws.project(), "mira", 1).expect("ops").len(), 1);
    run(&mut ws, &link);
    assert_eq!(links(&ws, system), [target]);
    assert!(
        link.to_ops(ws.project(), "mira", 1)
            .expect("ops")
            .is_empty()
    );

    let unlink = Edit::UnlinkFromSystem { system, target };
    assert_eq!(
        unlink.to_ops(ws.project(), "mira", 1).expect("ops").len(),
        1
    );
    run(&mut ws, &unlink);
    assert!(links(&ws, system).is_empty());
    assert!(
        unlink
            .to_ops(ws.project(), "mira", 1)
            .expect("ops")
            .is_empty()
    );

    let missing = Edit::LinkToSystem {
        system: ElementId::new_v7(),
        target,
    };
    assert!(missing.to_ops(ws.project(), "mira", 1).is_err());
}

#[test]
fn removing_a_linked_element_unlinks_it_in_one_undo_step() {
    let mut ws = workspace();
    let system = add_system(&mut ws, "Secret Brake");
    for (target, remove) in shared(&mut ws) {
        run(&mut ws, &Edit::LinkToSystem { system, target });
        let before = saved(&ws);
        run(&mut ws, &remove);
        let p = ws.project();
        let gone = match target {
            LinkTarget::Damage(d) => p.damage_scenario_idx(&d).is_none(),
            LinkTarget::Control(c) => p.security_control_idx(&c).is_none(),
            LinkTarget::Goal(g) => p.cybersecurity_goal_idx(&g).is_none(),
            LinkTarget::Claim(c) => p.cybersecurity_claim_idx(&c).is_none(),
            _ => false,
        };
        assert!(gone, "{target:?} removed");
        assert!(links(&ws, system).is_empty(), "{target:?} unlinked");
        ws.undo().expect("undo");
        assert_eq!(saved(&ws), before, "{target:?} undo");
        assert_eq!(links(&ws, system), [target]);
        run(&mut ws, &Edit::UnlinkFromSystem { system, target });
    }
}

#[test]
fn removing_a_linked_system_and_undo_restores_the_project() {
    let mut ws = workspace();
    let system = add_system(&mut ws, "Secret Brake");
    let targets = shared(&mut ws);
    for (target, _) in targets.iter().take(2) {
        run(
            &mut ws,
            &Edit::LinkToSystem {
                system,
                target: *target,
            },
        );
    }
    let component = ComponentId::new_v7();
    run(
        &mut ws,
        &Edit::AddComponent {
            id: component,
            name: "Secret ECU".into(),
            parent: None,
        },
    );
    run(
        &mut ws,
        &Edit::MoveToSystem {
            components: vec![component],
            system: Some(system),
        },
    );
    assert_eq!(links(&ws, system).len(), 2);
    let before = saved(&ws);
    run(&mut ws, &Edit::RemoveSystem { system });
    assert!(ws.project().element(system).is_none());
    ws.undo().expect("undo");
    assert_eq!(saved(&ws), before);
    assert_eq!(links(&ws, system).len(), 2);
}
