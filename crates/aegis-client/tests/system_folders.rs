//! System folders: a system links the shared elements it uses, and every
//! removal clears those links in the same undo step (210a).

use std::sync::Arc;

use aegis_client::commands::Edit;
use aegis_client::explorer::{
    ExplorerIndex, ExplorerKey, ExplorerRow, ExplorerState, Folder, Owner,
};
use aegis_client::grid::add_row_edit;
use aegis_client::i18n::{Catalog, Language};
use aegis_client::pages::vocabulary;
use aegis_client::systems::{SYSTEM_KIND_KEY, is_external};
use aegis_client::table::table_rows_for_owner;
use aegis_client::view::TableId;
use aegis_client::workspace::{Origin, Workspace};
use aegis_model::{
    AssetId, ClaimId, ComponentId, ControlId, DamageId, ElementId, GoalId, LinkTarget, Methodology,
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

fn add_component(ws: &mut Workspace, name: &str, system: ElementId) -> ComponentId {
    let id = ComponentId::new_v7();
    run(
        ws,
        &Edit::AddComponent {
            id,
            name: name.into(),
            parent: None,
        },
    );
    run(
        ws,
        &Edit::MoveToSystem {
            components: vec![id],
            system: Some(system),
        },
    );
    id
}

fn index(ws: &Workspace) -> ExplorerIndex {
    let catalog = Catalog::load(Language::En);
    let names = ws.project().methodology().element_names().clone();
    ExplorerIndex::build(ws, &names, &catalog, "Demo")
}

/// Every node expanded, so every row is listed.
fn all_rows(ix: &ExplorerIndex) -> Vec<ExplorerRow> {
    let mut state = ExplorerState::default();
    loop {
        let rows = ix.rows(&state);
        let before = state.expanded.len();
        state.expanded.extend(rows.iter().map(|r| r.key));
        if state.expanded.len() == before {
            return rows;
        }
    }
}

fn row(rows: &[ExplorerRow], key: ExplorerKey) -> &ExplorerRow {
    rows.iter()
        .find(|r| r.key == key)
        .unwrap_or_else(|| panic!("no row {key:?}"))
}

/// The folders shown directly or one level below a system, in row order.
fn folders_of(rows: &[ExplorerRow], system: ElementId) -> Vec<Folder> {
    rows.iter()
        .filter_map(|r| match r.key {
            ExplorerKey::Folder(Owner::System(s), f) if s == system => Some(f),
            _ => None,
        })
        .collect()
}

#[test]
fn new_in_a_system_folder_creates_and_links_in_one_undo_step() {
    let mut ws = workspace();
    let s = add_system(&mut ws, "Secret Brake");
    add_component(&mut ws, "Secret ECU", s);
    let t = add_system(&mut ws, "Secret Gateway");
    let catalog = Catalog::load(Language::En);
    let vocab = vocabulary(ws.project().methodology());
    for (table, folder) in [
        (TableId::Damage, Folder::Damage),
        (TableId::Controls, Folder::Controls),
    ] {
        let before = saved(&ws);
        let project_count = |ws: &Workspace| {
            row(
                &all_rows(&index(ws)),
                ExplorerKey::Folder(Owner::Project, folder),
            )
            .count
        };
        let count_before = project_count(&ws).unwrap_or(0);
        let (edit, sel) =
            add_row_edit(ws.project(), table, Owner::System(s), "X").expect("add edit");
        assert!(
            matches!(&edit, Edit::Batch(list) if list.len() == 2),
            "{table:?}: {edit:?}"
        );
        run(&mut ws, &edit);
        let targets = |owner| {
            table_rows_for_owner(&ws, table, owner, &vocab, &catalog)
                .into_iter()
                .map(|r| r.target)
                .collect::<Vec<_>>()
        };
        assert!(
            targets(Owner::System(s)).contains(&Some(sel)),
            "{table:?} in S"
        );
        assert!(
            !targets(Owner::System(t)).contains(&Some(sel)),
            "{table:?} not in T"
        );
        let rows = all_rows(&index(&ws));
        assert!(
            rows.iter()
                .any(|r| r.key == ExplorerKey::Element(Owner::System(s), folder, sel)),
            "{table:?} row in S"
        );
        assert_eq!(project_count(&ws), Some(count_before + 1), "{table:?}");
        ws.undo().expect("undo");
        assert_eq!(saved(&ws), before, "{table:?} one undo step");
    }
}

#[test]
fn system_kind_is_set_cleared_and_kept_by_remove_and_undo() {
    let mut ws = workspace();
    let system = add_system(&mut ws, "Secret Brake");
    let plain = saved(&ws);
    let set = |external| Edit::SetSystemKind { system, external };
    assert!(!is_external(ws.project(), system));
    assert!(
        set(false)
            .to_ops(ws.project(), "mira", 1)
            .expect("ok")
            .is_empty()
    );
    run(&mut ws, &set(true));
    assert!(is_external(ws.project(), system));
    let again = set(true).to_ops(ws.project(), "mira", 1).expect("ok");
    assert!(again.is_empty(), "{again:?}");
    run(&mut ws, &set(false));
    assert!(!is_external(ws.project(), system));
    assert!(
        ws.project()
            .element(system)
            .is_some_and(|e| e.attribute(SYSTEM_KIND_KEY).is_none())
    );
    assert_eq!(saved(&ws), plain);
    run(&mut ws, &set(true));
    run(&mut ws, &Edit::RemoveSystem { system });
    assert!(!is_external(ws.project(), system));
    ws.undo().expect("undo");
    assert!(is_external(ws.project(), system));
    let missing = Edit::SetSystemKind {
        system: ElementId::new_v7(),
        external: true,
    };
    assert!(missing.to_ops(ws.project(), "mira", 1).is_err());
}

#[test]
fn an_external_system_hides_only_its_empty_folders() {
    let mut ws = workspace();
    let e = add_system(&mut ws, "Secret Cloud");
    let component = add_component(&mut ws, "Secret Backend", e);
    run(
        &mut ws,
        &Edit::AddAssetBound {
            id: AssetId::new_v7(),
            name: "Secret key".into(),
            properties: vec![0],
            component,
        },
    );
    let i = add_system(&mut ws, "Secret Brake");
    run(
        &mut ws,
        &Edit::SetSystemKind {
            system: e,
            external: true,
        },
    );
    let rows = all_rows(&index(&ws));
    assert_eq!(row(&rows, ExplorerKey::System(e)).icon, "external-link");
    assert_eq!(
        folders_of(&rows, e),
        [
            Folder::ItemDefinition,
            Folder::Components,
            Folder::Interfaces,
            Folder::DataFlows,
            Folder::TrustBoundaries,
            Folder::Assets,
            Folder::Problems,
        ]
    );
    assert_eq!(
        row(&rows, ExplorerKey::Folder(Owner::System(e), Folder::Assets)).count,
        Some(1)
    );
    assert_eq!(row(&rows, ExplorerKey::System(i)).icon, "square");
    assert_eq!(
        folders_of(&rows, i),
        [
            Folder::ItemDefinition,
            Folder::Components,
            Folder::Interfaces,
            Folder::DataFlows,
            Folder::TrustBoundaries,
            Folder::Assets,
            Folder::Damage,
            Folder::Threats,
            Folder::Trees,
            Folder::SharedSteps,
            Folder::Controls,
            Folder::Risks,
            Folder::GoalsAndClaims,
            Folder::Problems,
        ]
    );
}
