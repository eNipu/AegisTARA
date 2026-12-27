//! System links: a system links the project-level damage scenarios,
//! controls, goals and claims it uses, with exact inverses, in the snapshot,
//! the op log and workspace files, and `system_use` counts them (210a).

use crate::common;

use std::sync::Arc;

use aegis_model::{
    ElementKind, LinkTarget, Methodology, ModelError, Op, Project, Provenance, SystemSet,
};
use common::{
    asset_id, builtin, claim_id, component_id, control_id, damage_id, element_id, goal_id,
    read_log, save, threat_cat, threat_id, write_log,
};

const SYS_A: u64 = 1;
const SYS_B: u64 = 2;
const MISUSE: u64 = 3;
const D1: u64 = 20;
const D2: u64 = 21;
const K1: u64 = 30;
const K2: u64 = 31;
const G1: u64 = 40;
const C1: u64 = 50;

fn who() -> Provenance {
    Provenance::human("alice", 1)
}

fn add_system(n: u64, name: &str) -> Op {
    Op::AddElement {
        id: element_id(n),
        kind: ElementKind::System,
        name: name.into(),
        provenance: who(),
    }
}

fn link(system: u64, target: LinkTarget) -> Op {
    Op::LinkElement {
        id: element_id(system),
        target,
        provenance: who(),
    }
}

fn unlink(system: u64, target: LinkTarget) -> Op {
    Op::UnlinkElement {
        id: element_id(system),
        target,
        provenance: who(),
    }
}

/// The four links of system A in `project()`.
fn four() -> [LinkTarget; 4] {
    [
        LinkTarget::Damage(damage_id(D1)),
        LinkTarget::Control(control_id(K1)),
        LinkTarget::Goal(goal_id(G1)),
        LinkTarget::Claim(claim_id(C1)),
    ]
}

/// Systems A and B, a misuse case, damages D1 and D2, controls K1 and K2,
/// a goal G1 with no controls and a claim C1; nothing linked.
fn project() -> (Arc<Methodology>, Project) {
    let m = builtin();
    let mut p = Project::new(Arc::clone(&m));
    for op in [
        add_system(SYS_A, "Secret Powertrain"),
        add_system(SYS_B, "Secret Body"),
        Op::AddElement {
            id: element_id(MISUSE),
            kind: ElementKind::MisuseCase,
            name: "Secret misuse".into(),
            provenance: who(),
        },
        Op::AddDamageScenario {
            id: damage_id(D1),
            name: "Secret damage".into(),
            impacts: vec![],
            provenance: who(),
        },
        Op::AddDamageScenario {
            id: damage_id(D2),
            name: "Secret other damage".into(),
            impacts: vec![],
            provenance: who(),
        },
        Op::AddSecurityControl {
            id: control_id(K1),
            name: "Secret control".into(),
            provenance: who(),
        },
        Op::AddSecurityControl {
            id: control_id(K2),
            name: "Secret other control".into(),
            provenance: who(),
        },
        Op::AddCybersecurityGoal {
            id: goal_id(G1),
            name: "Secret goal".into(),
            controls: vec![],
            provenance: who(),
        },
        Op::AddCybersecurityClaim {
            id: claim_id(C1),
            name: "Secret claim".into(),
            provenance: who(),
        },
    ] {
        p.apply(op).expect("setup");
    }
    (m, p)
}

fn refused(p: &Project, op: Op) -> ModelError {
    let before = p.clone();
    let mut q = p.clone();
    let from_validate = p.validate(&op).expect_err("validate refuses");
    let from_apply = q.apply(op).expect_err("apply refuses");
    assert_eq!(from_validate.to_string(), from_apply.to_string());
    assert!(q == before, "a refused op changed the project");
    from_apply
}

#[test]
fn a_system_links_the_four_shared_kinds_and_inverses_restore() {
    let (_, mut p) = project();
    let before = p.clone();
    let mut inverses = Vec::new();
    for target in four() {
        inverses.push(p.apply(link(SYS_A, target)).expect("link"));
    }
    let system = p.element(element_id(SYS_A)).expect("system");
    for target in four() {
        assert!(system.links().contains(&target), "{target:?} linked");
    }
    assert!(p != before);
    for inverse in inverses.into_iter().rev() {
        p.apply(inverse).expect("inverse");
    }
    assert!(p == before);
}

#[test]
fn other_targets_and_other_kinds_are_refused() {
    let (_, mut p) = project();
    p.apply(Op::AddElement {
        id: element_id(60),
        kind: ElementKind::Requirement,
        name: "Secret requirement".into(),
        provenance: who(),
    })
    .expect("requirement");
    p.apply(Op::AddComponent {
        id: component_id(70),
        name: "Secret ECU".into(),
        parent: None,
        provenance: who(),
    })
    .expect("component");
    for target in [
        LinkTarget::Threat(threat_id(80)),
        LinkTarget::Component(component_id(70)),
        LinkTarget::Requirement(element_id(60)),
    ] {
        let err = refused(&p, link(SYS_A, target));
        assert!(
            matches!(err, ModelError::LinkNotAllowed { .. }),
            "{target:?}: {err:?}"
        );
    }
    let err = refused(&p, link(MISUSE, LinkTarget::Damage(damage_id(D1))));
    assert!(matches!(err, ModelError::LinkNotAllowed { .. }), "{err:?}");
    let err = refused(&p, link(SYS_A, LinkTarget::Damage(damage_id(99))));
    assert!(
        matches!(err, ModelError::UnknownDamageScenario(d) if d == damage_id(99)),
        "{err:?}"
    );
    let err = refused(&p, link(SYS_A, LinkTarget::Claim(claim_id(99))));
    assert!(
        matches!(err, ModelError::UnknownCybersecurityClaim(c) if c == claim_id(99)),
        "{err:?}"
    );
}

#[test]
fn a_linked_damage_or_claim_cannot_be_removed() {
    let (_, mut p) = project();
    let damage = LinkTarget::Damage(damage_id(D1));
    let claim = LinkTarget::Claim(claim_id(C1));
    p.apply(link(SYS_A, damage)).expect("link");
    p.apply(link(SYS_A, claim)).expect("link");
    let err = refused(&p, Op::RemoveDamageScenario { id: damage_id(D1) });
    assert!(
        matches!(err, ModelError::LinkedFromElements { .. }),
        "{err:?}"
    );
    let err = refused(&p, Op::RemoveCybersecurityClaim { id: claim_id(C1) });
    assert!(
        matches!(err, ModelError::LinkedFromElements { .. }),
        "{err:?}"
    );
    p.apply(unlink(SYS_A, damage)).expect("unlink");
    p.apply(unlink(SYS_A, claim)).expect("unlink");
    p.apply(Op::RemoveDamageScenario { id: damage_id(D1) })
        .expect("remove damage");
    p.apply(Op::RemoveCybersecurityClaim { id: claim_id(C1) })
        .expect("remove claim");
}

#[test]
fn snapshot_op_log_and_workspace_files_round_trip() {
    let (m, mut p) = project();
    let unlinked = save(&p);
    for target in four() {
        p.apply(link(SYS_A, target)).expect("link");
    }
    let bytes = save(&p);
    assert_ne!(bytes, unlinked);
    let loaded = Project::load(bytes.as_slice(), Arc::clone(&m)).expect("load");
    assert!(loaded == p);
    assert_eq!(save(&loaded), bytes);

    let mut ops = vec![add_system(SYS_A, "a")];
    ops.extend(four().map(|t| link(SYS_A, t)));
    ops.extend(four().map(|t| unlink(SYS_A, t)));
    let log = write_log(&m, &ops);
    let text = String::from_utf8_lossy(&log);
    assert!(text.contains("\"damage\""), "{text}");
    assert!(text.contains("\"claim\""), "{text}");
    let read: Vec<Op> = read_log(&m, &log).into_iter().map(|r| r.op).collect();
    assert_eq!(read, ops);

    let files = p.to_workspace_files().expect("write");
    let back = Project::from_workspace_files(
        files.iter().map(|f| (f.path.as_str(), f.bytes.as_slice())),
        Arc::clone(&m),
    )
    .expect("read");
    assert_eq!(save(&back), bytes);
    assert!(back == p);

    for target in four() {
        p.apply(unlink(SYS_A, target)).expect("unlink");
    }
    assert_eq!(save(&p), unlinked);
}

#[test]
fn system_use_counts_explicit_links() {
    let (m, mut p) = project();
    for op in [
        link(SYS_A, LinkTarget::Damage(damage_id(D1))),
        link(SYS_A, LinkTarget::Claim(claim_id(C1))),
        link(SYS_A, LinkTarget::Goal(goal_id(G1))),
        Op::LinkGoalControl {
            goal: goal_id(G1),
            control: control_id(K1),
            provenance: who(),
        },
        link(SYS_B, LinkTarget::Control(control_id(K2))),
    ] {
        p.apply(op).expect("link");
    }
    let u = p.system_use();
    let a = u.set_of([element_id(SYS_A)]);
    let b = u.set_of([element_id(SYS_B)]);
    let damage = |p: &Project, n| p.damage_scenario_idx(&damage_id(n)).expect("damage");
    let control = |n| p.security_control_idx(&control_id(n)).expect("control");
    assert_eq!(u.damage(damage(&p, D1)), a);
    assert_eq!(
        u.claim(p.cybersecurity_claim_idx(&claim_id(C1)).expect("claim")),
        a
    );
    assert_eq!(
        u.goal(p.cybersecurity_goal_idx(&goal_id(G1)).expect("goal")),
        a
    );
    assert_eq!(u.control(control(K1)), a);
    assert_eq!(u.control(control(K2)), b);
    assert_eq!(u.damage(damage(&p, D2)), SystemSet::EMPTY);

    for op in [
        Op::AddComponent {
            id: component_id(70),
            name: "Secret ECU".into(),
            parent: None,
            provenance: who(),
        },
        Op::SetComponentSystem {
            id: component_id(70),
            system: Some(element_id(SYS_B)),
            provenance: who(),
        },
        Op::AddAsset {
            id: asset_id(71),
            name: "Secret asset".into(),
            properties: m.all_properties(),
            provenance: who(),
        },
        Op::SetAssetComponent {
            asset: asset_id(71),
            component: Some(component_id(70)),
            provenance: who(),
        },
        Op::AddThreatScenario {
            id: threat_id(72),
            name: "Secret threat".into(),
            asset: asset_id(71),
            category: threat_cat(&m, "spoofing"),
            catalog_refs: vec![],
            damages: vec![damage_id(D1)],
            provenance: who(),
        },
    ] {
        p.apply(op).expect("threat");
    }
    let u = p.system_use();
    let ab = u.set_of([element_id(SYS_A), element_id(SYS_B)]);
    assert_eq!(ab.len(), 2);
    assert_eq!(u.damage(damage(&p, D1)), ab);
}
