//! The item editor's edits, the per-owner diagram and the Item definition
//! tab's lists (job 195b).

use std::sync::Arc;

use aegis_client::commands::{Edit, EditError};
use aegis_client::explorer::Owner;
use aegis_client::item_diagram::item_diagram;
use aegis_client::item_text::{SectionKind, item_assumptions, item_functions, item_text_sections};
use aegis_client::workspace::{Origin, Workspace};
use aegis_model::{
    AssumptionId, ComponentId, DataFlowId, ElementId, ElementKind, ElementRef, LinkTarget,
    Methodology, Op, TrustBoundaryId,
};

fn workspace() -> Workspace {
    Workspace::empty(Arc::new(Methodology::iso21434_r155().expect("builtin")))
}

fn run(ws: &mut Workspace, edit: &Edit) {
    let ops = edit.to_ops(ws.project(), "mira", 1).expect("builds");
    ws.apply(ops, Origin::Edit).expect("applies");
}

fn refused(ws: &Workspace, edit: &Edit) -> EditError {
    edit.to_ops(ws.project(), "mira", 1)
        .expect_err("must be refused")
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

fn add_in(ws: &mut Workspace, name: &str, system: Option<ElementId>) -> ComponentId {
    let id = ComponentId::new_v7();
    run(
        ws,
        &Edit::AddSystemComponent {
            id,
            name: name.into(),
            system,
        },
    );
    id
}

fn system_of(ws: &Workspace, c: ComponentId) -> Option<ElementId> {
    let idx = ws.project().component_idx(&c).expect("idx");
    ws.project().component(idx).expect("component").system()
}

fn flow(ws: &mut Workspace, from: ComponentId, to: ComponentId) {
    run(
        ws,
        &Edit::AddDataFlow {
            id: DataFlowId::new_v7(),
            name: "Frames".into(),
            from,
            to,
            interface: None,
        },
    );
}

#[test]
fn a_component_made_in_a_system_is_one_undo_step() {
    let mut ws = workspace();
    let sys = add_system(&mut ws, "Brake");
    let before = ws.project().clone();
    let c = add_in(&mut ws, "Gateway", Some(sys));
    assert_eq!(system_of(&ws, c), Some(sys));
    ws.undo().expect("undo");
    assert!(*ws.project() == before);

    let loose = add_in(&mut ws, "Loose", None);
    assert_eq!(system_of(&ws, loose), None);

    let missing = Edit::AddSystemComponent {
        id: ComponentId::new_v7(),
        name: "Ghost".into(),
        system: Some(ElementId::new_v7()),
    };
    assert!(matches!(refused(&ws, &missing), EditError::Missing));
}

#[test]
fn a_boundary_made_around_components_is_one_undo_step() {
    let mut ws = workspace();
    let a = add_in(&mut ws, "A", None);
    let b = add_in(&mut ws, "B", None);
    let before = ws.project().clone();
    let id = TrustBoundaryId::new_v7();
    run(
        &mut ws,
        &Edit::AddTrustBoundaryAround {
            id,
            name: "Zone".into(),
            components: vec![a, b, a],
        },
    );
    let idx = ws.project().trust_boundary_idx(&id).expect("boundary");
    let members = ws
        .project()
        .trust_boundary(idx)
        .expect("boundary")
        .components()
        .len();
    assert_eq!(members, 2);
    ws.undo().expect("undo");
    assert!(*ws.project() == before);

    let bad = Edit::AddTrustBoundaryAround {
        id: TrustBoundaryId::new_v7(),
        name: "Zone".into(),
        components: vec![a, ComponentId::new_v7()],
    };
    assert!(matches!(refused(&ws, &bad), EditError::Missing));

    let empty = TrustBoundaryId::new_v7();
    run(
        &mut ws,
        &Edit::AddTrustBoundaryAround {
            id: empty,
            name: "Empty".into(),
            components: Vec::new(),
        },
    );
    let idx = ws.project().trust_boundary_idx(&empty).expect("boundary");
    assert_eq!(
        ws.project()
            .trust_boundary(idx)
            .expect("boundary")
            .components()
            .len(),
        0
    );
}

#[test]
fn functions_add_rename_remove_with_undo() {
    let mut ws = workspace();
    let sys = add_system(&mut ws, "Brake");
    let c = add_in(&mut ws, "Gateway", Some(sys));
    let f = ElementId::new_v7();
    run(
        &mut ws,
        &Edit::AddFunction {
            id: f,
            name: "Brake request".into(),
            component: Some(c),
        },
    );
    let el = ws.project().element(f).expect("function");
    assert_eq!(el.kind(), ElementKind::Function);
    assert_eq!(el.links(), [LinkTarget::Component(c)]);

    run(
        &mut ws,
        &Edit::RenameFunction {
            function: f,
            name: " Brake command ".into(),
        },
    );
    assert_eq!(ws.project().element(f).expect("f").name(), "Brake command");
    // The same name again sends no op.
    let same = Edit::RenameFunction {
        function: f,
        name: "Brake command".into(),
    };
    assert!(
        same.to_ops(ws.project(), "mira", 1)
            .expect("builds")
            .is_empty()
    );

    run(
        &mut ws,
        &Edit::SetDescription {
            target: ElementRef::Element(f),
            text: "Requests braking.".into(),
        },
    );
    let before = ws.project().clone();
    run(&mut ws, &Edit::RemoveFunction { function: f });
    assert!(ws.project().element(f).is_none());
    assert_eq!(ws.project().description(ElementRef::Element(f)), None);
    ws.undo().expect("undo");
    assert!(*ws.project() == before);
    let el = ws.project().element(f).expect("restored");
    assert_eq!(el.links(), [LinkTarget::Component(c)]);
    assert_eq!(
        ws.project().description(ElementRef::Element(f)),
        Some("Requests braking.")
    );

    assert!(matches!(
        refused(&ws, &Edit::RemoveFunction { function: sys }),
        EditError::Missing
    ));
    assert!(matches!(
        refused(
            &ws,
            &Edit::RenameFunction {
                function: sys,
                name: "X".into()
            }
        ),
        EditError::Missing
    ));
}

#[test]
fn the_diagram_draws_one_owner() {
    let mut ws = workspace();
    let (s1, s2, s3) = (
        add_system(&mut ws, "One"),
        add_system(&mut ws, "Two"),
        add_system(&mut ws, "Empty"),
    );
    let a1 = add_in(&mut ws, "A1", Some(s1));
    let a2 = add_in(&mut ws, "A2", Some(s1));
    let b = add_in(&mut ws, "B", Some(s2));
    let u = add_in(&mut ws, "U", None);
    flow(&mut ws, a1, a2);
    flow(&mut ws, a1, b);
    run(
        &mut ws,
        &Edit::AddTrustBoundaryAround {
            id: TrustBoundaryId::new_v7(),
            name: "Zone".into(),
            components: vec![a1, b],
        },
    );
    let p = ws.project();
    let counts = |o| {
        let d = item_diagram(p, o).expect("drawn");
        (d.components, d.flows, d.boundaries, d.boxes)
    };
    let (c, f, bd, boxes) = counts(Owner::System(s1));
    assert_eq!((c, f, bd), (2, 1, 1));
    let ids: Vec<_> = boxes.iter().map(|x| x.id).collect();
    assert_eq!(ids, [a1, a2]);
    let (c, f, bd, boxes) = counts(Owner::System(s2));
    assert_eq!((c, f, bd), (1, 0, 1));
    assert_eq!(boxes[0].id, b);
    let (c, f, bd, boxes) = counts(Owner::Unassigned);
    assert_eq!((c, f, bd), (1, 0, 0));
    assert_eq!(boxes[0].id, u);
    let (c, f, bd, _) = counts(Owner::Project);
    assert_eq!((c, f, bd), (4, 2, 1));
    assert!(item_diagram(p, Owner::System(s3)).is_none());
}

#[test]
fn sections_functions_and_assumptions_per_owner() {
    let mut ws = workspace();
    let sys = add_system(&mut ws, "Brake");
    let other = add_system(&mut ws, "Steer");
    let c = add_in(&mut ws, "Gateway", Some(sys));
    let (linked, loose) = (ElementId::new_v7(), ElementId::new_v7());
    for (id, name, component) in [(linked, "Linked", Some(c)), (loose, "Loose", None)] {
        run(
            &mut ws,
            &Edit::AddFunction {
                id,
                name: name.into(),
                component,
            },
        );
    }
    run(
        &mut ws,
        &Edit::SetDescription {
            target: ElementRef::Element(sys),
            text: "Brakes.".into(),
        },
    );
    run(
        &mut ws,
        &Edit::SetDescription {
            target: ElementRef::ItemScope,
            text: "Everything.".into(),
        },
    );
    let a = AssumptionId::new_v7();
    ws.apply(
        vec![Op::AddAssumption {
            id: a,
            name: "Keys are secret".into(),
            holds: true,
            provenance: aegis_model::Provenance::human("mira", 1),
        }],
        Origin::Edit,
    )
    .expect("assumption");
    let p = ws.project();

    let s = item_text_sections(p, Owner::System(sys));
    assert_eq!(s.len(), 2);
    assert_eq!(s[0].kind, SectionKind::Description);
    assert_eq!(s[0].target, ElementRef::Element(sys));
    assert_eq!(s[0].text, "Brakes.");
    assert!(!s[0].project_wide);
    assert_eq!(s[1].kind, SectionKind::Scope);
    assert_eq!(s[1].target, ElementRef::ItemScope);
    assert_eq!(s[1].text, "Everything.");
    assert!(s[1].project_wide);
    let s = item_text_sections(p, Owner::Project);
    assert_eq!(s[0].target, ElementRef::ItemDescription);
    assert_eq!(s[0].text, "");
    assert!(s[0].project_wide);

    let names = |o| {
        item_functions(p, o)
            .into_iter()
            .map(|e| e.name)
            .collect::<Vec<_>>()
    };
    assert_eq!(names(Owner::System(sys)), ["Linked"]);
    assert!(names(Owner::System(other)).is_empty());
    assert_eq!(names(Owner::Unassigned), ["Loose"]);
    assert_eq!(names(Owner::Project), ["Linked", "Loose"]);
    let f = &item_functions(p, Owner::System(sys))[0];
    assert_eq!(f.target, ElementRef::Element(linked));
    assert_eq!(Some(f.visual_id.clone()), p.element_visual_id(linked));

    let list = item_assumptions(p);
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].target, ElementRef::Assumption(a));
    assert_eq!(list[0].name, "Keys are secret");
    assert!(!list[0].visual_id.is_empty());
}
