//! Trace links and suspect marking (TRC-02).

use std::sync::Arc;

use aegis_client::commands::Edit;
use aegis_client::excel::read_workbook;
use aegis_client::pages;
use aegis_client::report::report_workbook_xlsx;
use aegis_client::workspace::{Origin, Workspace};
use aegis_model::{
    AssetId, ComponentId, ControlId, ElementId, ElementKind, ElementRef, GoalId, Methodology, Op,
    OpCodec, Project, Provenance,
};

fn methodology() -> Arc<Methodology> {
    Arc::new(Methodology::iso21434_r155().expect("builtin"))
}

fn run(ws: &mut Workspace, edit: &Edit, now: u64) {
    let ops = edit.to_ops(ws.project(), "mira", now).expect("builds");
    ws.apply(ops, Origin::Edit).expect("applies");
}

/// One element of several kinds, and a link from each to the goal.
fn fixture() -> (Workspace, Vec<ElementRef>, ElementRef) {
    let mut ws = Workspace::empty(methodology());
    let (asset, component, control, goal, requirement) = (
        AssetId::new_v7(),
        ComponentId::new_v7(),
        ControlId::new_v7(),
        GoalId::new_v7(),
        ElementId::new_v7(),
    );
    run(
        &mut ws,
        &Edit::AddAsset {
            id: asset,
            name: "Firmware".into(),
            properties: vec![0],
        },
        1,
    );
    run(
        &mut ws,
        &Edit::AddControl {
            id: control,
            name: "Secure boot".into(),
        },
        2,
    );
    run(
        &mut ws,
        &Edit::AddGoal {
            id: goal,
            name: "Authentic".into(),
        },
        3,
    );
    let provenance = Provenance::human("mira", 4);
    ws.apply(
        vec![
            Op::AddComponent {
                id: component,
                name: "Gateway".into(),
                parent: None,
                provenance: provenance.clone(),
            },
            Op::AddElement {
                id: requirement,
                kind: ElementKind::Requirement,
                name: "Sign".into(),
                provenance,
            },
        ],
        Origin::Edit,
    )
    .expect("elements");
    let sources = vec![
        ElementRef::Asset(asset),
        ElementRef::Component(component),
        ElementRef::Control(control),
        ElementRef::Element(requirement),
    ];
    let target = ElementRef::Goal(goal);
    run(
        &mut ws,
        &Edit::SetDescription {
            target: sources[0],
            text: "The image.".into(),
        },
        5,
    );
    for &from in &sources {
        run(
            &mut ws,
            &Edit::SetTraceLink {
                from,
                to: target,
                kind: Some("derived-from".into()),
            },
            6,
        );
    }
    (ws, sources, target)
}

fn suspects(ws: &Workspace, sources: &[ElementRef], to: ElementRef) -> Vec<bool> {
    sources
        .iter()
        .map(|&from| ws.project().is_suspect(from, to))
        .collect()
}

#[test]
fn saving_and_loading_makes_no_link_suspect() {
    let (ws, sources, goal) = fixture();
    let mut bytes = Vec::new();
    ws.project().save(&mut bytes).expect("saves");
    let files = ws.project().to_workspace_files().expect("files");
    for loaded in [
        Project::load(bytes.as_slice(), methodology()).expect("loads"),
        Project::from_workspace_files(
            files.iter().map(|f| (f.path.as_str(), f.bytes.as_slice())),
            methodology(),
        )
        .expect("loads files"),
    ] {
        assert_eq!(&loaded, ws.project());
        assert_eq!(loaded.trace_links().count(), sources.len());
        for &from in &sources {
            assert!(!loaded.is_suspect(from, goal), "{from:?}");
        }
    }
    let (from, to, link, provenance) = ws.project().trace_links().next().expect("link");
    let op = Op::SetTraceLink {
        from,
        to,
        link: Some(link.clone()),
        provenance: provenance.clone(),
    };
    let codec = OpCodec::new(methodology());
    let record = codec.encode(&op).expect("encodes");
    assert_eq!(codec.decode(&record).expect("decodes"), op);
}

#[test]
fn changing_a_source_makes_its_link_suspect_until_confirmed() {
    let (mut ws, sources, goal) = fixture();
    assert_eq!(suspects(&ws, &sources, goal), [false; 4]);
    run(
        &mut ws,
        &Edit::SetDescription {
            target: sources[0],
            text: "The signed image.".into(),
        },
        10,
    );
    let ElementRef::Control(control) = sources[2] else {
        panic!("a control");
    };
    run(
        &mut ws,
        &Edit::RenameControl {
            control,
            name: "Verified boot".into(),
        },
        11,
    );
    // A change of the target does not count.
    let ElementRef::Goal(goal_id) = goal else {
        panic!("a goal");
    };
    run(
        &mut ws,
        &Edit::RenameGoal {
            goal: goal_id,
            name: "Authentic updates".into(),
        },
        12,
    );
    assert_eq!(suspects(&ws, &sources, goal), [true, false, true, false]);
    let warnings = pages::problems(&ws)
        .into_iter()
        .filter(|p| p.text.contains("trace link"))
        .count();
    assert_eq!(warnings, 2);
    let book = read_workbook(&report_workbook_xlsx(&ws)).expect("reads");
    let sheet = book
        .sheets
        .iter()
        .find(|s| s.name == "Trace links")
        .expect("sheet");
    let statuses: Vec<&str> = sheet.rows.iter().map(|(_, r)| r[3].as_str()).collect();
    assert_eq!(statuses.iter().filter(|s| **s == "Suspect").count(), 2);

    run(
        &mut ws,
        &Edit::SetTraceLink {
            from: sources[0],
            to: goal,
            kind: Some("derived-from".into()),
        },
        13,
    );
    assert_eq!(suspects(&ws, &sources, goal), [false, false, true, false]);
    ws.undo().expect("undo the confirmation");
    assert_eq!(suspects(&ws, &sources, goal), [true, false, true, false]);
}

#[test]
fn removing_either_end_removes_the_link_and_undo_restores_it() {
    let (mut ws, sources, goal) = fixture();
    let before = ws.project().clone();
    let ElementRef::Goal(goal_id) = goal else {
        panic!("a goal");
    };
    let refused = ws
        .project()
        .clone()
        .apply(Op::RemoveCybersecurityGoal { id: goal_id });
    assert!(refused.is_err());

    run(&mut ws, &Edit::RemoveGoal { goal: goal_id }, 20);
    assert_eq!(ws.project().trace_links().count(), 0);
    ws.undo().expect("undo");
    assert_eq!(ws.project(), &before);

    let ElementRef::Control(control) = sources[2] else {
        panic!("a control");
    };
    run(&mut ws, &Edit::RemoveControl { control }, 21);
    assert_eq!(ws.project().trace_links().count(), 3);
    ws.undo().expect("undo");
    assert_eq!(ws.project(), &before);

    let bad = ws.project().clone().apply(Op::SetTraceLink {
        from: goal,
        to: goal,
        link: Some(aegis_model::TraceLink {
            kind: "derived-from".into(),
            confirmed: Default::default(),
        }),
        provenance: Provenance::default(),
    });
    assert!(bad.is_err(), "no link to itself");
}
