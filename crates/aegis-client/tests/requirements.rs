//! Requirements and verifications (TRC-03, TRC-06).

use std::sync::Arc;

use aegis_client::commands::{Edit, EditError, VerificationField};
use aegis_client::excel::read_workbook;
use aegis_client::pages;
use aegis_client::report::{Block, ReportContext, report_doc, report_workbook_xlsx};
use aegis_client::workspace::{Origin, Workspace};
use aegis_model::{
    AttrValue, ComponentId, ConditionId, ControlId, ElementId, ElementKind, ElementRef, GoalId,
    LinkTarget, LintCode, Methodology, ModelError, Op, Project, Provenance,
};

fn methodology() -> Arc<Methodology> {
    Arc::new(Methodology::iso21434_r155().expect("builtin"))
}

fn who() -> Provenance {
    Provenance::human("mira", 1)
}

fn run(ws: &mut Workspace, edit: &Edit) {
    let ops = edit.to_ops(ws.project(), "mira", 1).expect("builds");
    ws.apply(ops, Origin::Edit).expect("applies");
}

struct Fixture {
    ws: Workspace,
    goal: GoalId,
    control: ControlId,
    requirement: ElementId,
}

fn fixture() -> Fixture {
    let mut ws = Workspace::empty(methodology());
    let (goal, control, component) = (GoalId::new_v7(), ControlId::new_v7(), ComponentId::new_v7());
    let (requirement, loose, verification) = (
        ElementId::new_v7(),
        ElementId::new_v7(),
        ElementId::new_v7(),
    );
    let add = |id, kind, name: &str| Op::AddElement {
        id,
        kind,
        name: name.into(),
        provenance: who(),
    };
    let link = |id, target| Op::LinkElement {
        id,
        target,
        provenance: who(),
    };
    let set = |id, key: &str, value: &str| Op::SetElementAttribute {
        id,
        key: key.into(),
        value: Some(AttrValue::Text(value.into())),
        provenance: who(),
    };
    ws.apply(
        vec![
            Op::AddCybersecurityGoal {
                id: goal,
                name: "Authentic updates".into(),
                controls: Vec::new(),
                provenance: who(),
            },
            Op::AddSecurityControl {
                id: control,
                name: "Secure boot".into(),
                provenance: who(),
            },
            Op::AddComponent {
                id: component,
                name: "Gateway".into(),
                parent: None,
                provenance: who(),
            },
            add(requirement, ElementKind::Requirement, "Verify signatures"),
            Op::SetDescription {
                target: ElementRef::Element(requirement),
                text: "The gateway shall verify every image.".into(),
                provenance: who(),
            },
            add(loose, ElementKind::Requirement, "Unplaced"),
            add(verification, ElementKind::Verification, "Penetration test"),
            set(verification, "method", "test"),
            set(verification, "result", "passed"),
            link(requirement, LinkTarget::Goal(goal)),
            link(requirement, LinkTarget::Control(control)),
            link(requirement, LinkTarget::Component(component)),
            link(verification, LinkTarget::Requirement(requirement)),
        ],
        Origin::Edit,
    )
    .expect("fixture");
    Fixture {
        ws,
        goal,
        control,
        requirement,
    }
}

#[test]
fn requirements_survive_saving_and_reach_the_report_and_workbook() {
    let f = fixture();
    let mut bytes = Vec::new();
    f.ws.project().save(&mut bytes).expect("saves");
    let loaded = Project::load(bytes.as_slice(), methodology()).expect("loads");
    assert_eq!(&loaded, f.ws.project());
    let files = f.ws.project().to_workspace_files().expect("files");
    let from_files = Project::from_workspace_files(
        files.iter().map(|x| (x.path.as_str(), x.bytes.as_slice())),
        methodology(),
    )
    .expect("loads files");
    assert_eq!(&from_files, f.ws.project());

    let row = [
        "RQ00 · Verify signatures",
        "The gateway shall verify every image.",
        "G00",
        "SC00",
        "C00",
        "VR00 Penetration test (test, passed)",
    ]
    .map(str::to_owned)
    .to_vec();
    let context = ReportContext {
        project: "Vehicle".into(),
        user: "Mira".into(),
        now_ms: 1,
        seq: 1,
        unsaved: false,
        community: false,
    };
    assert!(
        report_doc(&f.ws, &context)
            .blocks
            .iter()
            .any(|b| matches!(b, Block::Table { rows, .. } if rows.first() == Some(&row)))
    );
    let book = read_workbook(&report_workbook_xlsx(&f.ws)).expect("reads");
    let sheet = book
        .sheets
        .iter()
        .find(|s| s.name == "Requirements")
        .expect("sheet");
    assert_eq!(sheet.rows[0].1, row);
}

#[test]
fn a_requirement_allocated_to_nothing_is_a_warning() {
    let mut f = fixture();
    let unplaced = |ws: &Workspace| {
        pages::problems(ws)
            .into_iter()
            .filter(|p| p.text.contains("is not allocated"))
            .map(|p| p.visual_id)
            .collect::<Vec<_>>()
    };
    assert_eq!(unplaced(&f.ws), ["RQ01"]);
    let loose =
        f.ws.project()
            .elements(ElementKind::Requirement)
            .find(|(_, r)| r.name() == "Unplaced")
            .map(|(id, _)| id)
            .expect("requirement");
    f.ws.apply(
        vec![Op::SetElementAttribute {
            id: loose,
            key: "allocated-item".into(),
            value: Some(AttrValue::Choice("yes".into())),
            provenance: who(),
        }],
        Origin::Edit,
    )
    .expect("allocated to the item");
    assert!(unplaced(&f.ws).is_empty());
}

#[test]
fn removing_a_linked_target_unlinks_it_and_undo_restores_the_link() {
    let mut f = fixture();
    let before = f.ws.project().clone();
    let refused =
        f.ws.project()
            .clone()
            .apply(Op::RemoveSecurityControl { id: f.control });
    assert!(matches!(
        refused,
        Err(ModelError::LinkedFromElements { elements: 1, .. })
    ));
    let wrong_kind = f.ws.project().clone().apply(Op::LinkElement {
        id: f.requirement,
        target: LinkTarget::Requirement(f.requirement),
        provenance: who(),
    });
    assert!(wrong_kind.is_err(), "a requirement does not verify itself");

    run(&mut f.ws, &Edit::RemoveGoal { goal: f.goal });
    run(&mut f.ws, &Edit::RemoveControl { control: f.control });
    let links = f.ws.project().element(f.requirement).expect("kept").links();
    assert_eq!(links.len(), 1, "only the component: {links:?}");
    let component =
        f.ws.project()
            .components()
            .next()
            .map(|(_, id, _)| id)
            .expect("component");
    run(&mut f.ws, &Edit::RemoveComponent { component });
    let requirement = f.ws.project().element(f.requirement).expect("kept");
    assert!(requirement.links().is_empty());
    for _ in 0..3 {
        f.ws.undo().expect("undo");
    }
    assert_eq!(f.ws.project(), &before);
}

#[test]
fn removing_requirement_records_and_undo_restores_the_project() {
    let mut f = fixture();
    let verification =
        f.ws.project()
            .elements(ElementKind::Verification)
            .next()
            .expect("verification")
            .0;
    let records = [
        (ElementKind::Requirement, f.requirement),
        (ElementKind::Verification, verification),
    ];
    run(
        &mut f.ws,
        &Edit::SetRequirementItemAllocation {
            id: f.requirement,
            allocated: true,
        },
    );
    for (_, id) in records {
        let target = ElementRef::Element(id);
        run(
            &mut f.ws,
            &Edit::SetDescription {
                target,
                text: "Review evidence".into(),
            },
        );
        run(
            &mut f.ws,
            &Edit::SetDescriptionTranslation {
                target,
                lang: "ja".into(),
                text: "証拠".into(),
            },
        );
        run(
            &mut f.ws,
            &Edit::SetExternalRefs {
                target,
                refs: vec![aegis_model::ExternalRef {
                    system: aegis_model::ExternalSystem::Polarion,
                    key: "REQ-9".into(),
                    title: "".into(),
                    url: "".into(),
                    synced_ms: None,
                }],
            },
        );
    }
    let before = f.ws.project().clone();
    for (kind, id) in records {
        run(&mut f.ws, &Edit::RemoveRequirementRecord { kind, id });
        assert!(f.ws.project().element(id).is_none());
        if kind == ElementKind::Requirement {
            assert!(
                f.ws.project()
                    .element(verification)
                    .expect("surviving verification")
                    .links()
                    .is_empty()
            );
        }
        f.ws.undo().expect("undo removal");
        assert_eq!(f.ws.project(), &before);
        assert_eq!(
            f.ws.project().element_visual_id(id),
            before.element_visual_id(id)
        );
    }

    run(
        &mut f.ws,
        &Edit::SetRequirementRecordLink {
            kind: ElementKind::Verification,
            id: verification,
            target: LinkTarget::Requirement(f.requirement),
            linked: false,
        },
    );
    assert!(f.ws.project().element(f.requirement).is_some());
    assert!(
        f.ws.project()
            .element(verification)
            .expect("unlinked verification")
            .links()
            .is_empty()
    );
    f.ws.undo().expect("undo unlink");
    assert_eq!(f.ws.project(), &before);
}

#[test]
fn requirement_record_edits_validate_normalize_and_round_trip() {
    let lists = r#""verification_methods": [{"key": "test", "label": "Test"}],
"verification_results": [{"key": "passed", "label": "Passed"}],"#;
    let methodology = Arc::new(Methodology::read_pack(pack(lists).as_bytes()).expect("valid"));
    let mut ws = Workspace::empty(methodology.clone());
    let (requirement, verification) = (ElementId::new_v7(), ElementId::new_v7());
    for (kind, id) in [
        (ElementKind::Requirement, requirement),
        (ElementKind::Verification, verification),
    ] {
        run(
            &mut ws,
            &Edit::AddRequirementRecord {
                kind,
                id,
                name: " New ".into(),
            },
        );
        assert_eq!(ws.project().element(id).expect("created").name(), "New");
    }
    let rename = Edit::RenameRequirementRecord {
        kind: ElementKind::Requirement,
        id: requirement,
        name: " Sign updates ".into(),
    };
    let allocate = Edit::SetRequirementItemAllocation {
        id: requirement,
        allocated: true,
    };
    let field = |field, value: &str| Edit::SetVerificationField {
        id: verification,
        field,
        value: value.into(),
    };
    let method = field(VerificationField::Method, " test ");
    let result = field(VerificationField::Result, " needs review ");
    let link = Edit::SetRequirementRecordLink {
        kind: ElementKind::Verification,
        id: verification,
        target: LinkTarget::Requirement(requirement),
        linked: true,
    };
    for edit in [&rename, &allocate, &method, &result, &link] {
        run(&mut ws, edit);
    }
    let req = ws.project().element(requirement).expect("requirement");
    assert_eq!(req.name(), "Sign updates");
    assert_eq!(
        req.attribute("allocated-item"),
        Some(&AttrValue::Choice("yes".into()))
    );
    assert!(req.links().is_empty());
    let ver = ws.project().element(verification).expect("verification");
    assert_eq!(
        ver.attribute("method"),
        Some(&AttrValue::Choice("test".into()))
    );
    assert_eq!(
        ver.attribute("result"),
        Some(&AttrValue::Text("needs review".into()))
    );
    assert_eq!(ver.links(), &[LinkTarget::Requirement(requirement)]);
    let has_lint = |ws: &Workspace, code| ws.project().lint().iter().any(|f| f.code() == code);
    let unallocated = LintCode::RequirementNotAllocated { requirement };
    let undeclared = LintCode::UndeclaredVerificationValue { verification };
    assert!(!has_lint(&ws, unallocated));
    assert!(has_lint(&ws, undeclared));

    let mut bytes = Vec::new();
    ws.project().save(&mut bytes).expect("save edited project");
    let loaded = Project::load(bytes.as_slice(), methodology).expect("load edited project");
    assert_eq!(&loaded, ws.project());

    ws.apply(
        vec![Op::SetElementAttribute {
            id: verification,
            key: "method".into(),
            value: Some(AttrValue::Text("test".into())),
            provenance: who(),
        }],
        Origin::Edit,
    )
    .expect("legacy representation");
    for edit in [rename, allocate, method, result] {
        assert!(
            edit.to_ops(ws.project(), "reviewer", 2)
                .expect("valid no-op")
                .is_empty()
        );
    }

    let wrong_kind = Edit::RenameRequirementRecord {
        kind: ElementKind::Verification,
        id: requirement,
        name: "Sign updates".into(),
    };
    assert_eq!(
        wrong_kind.to_ops(ws.project(), "mira", 1),
        Err(EditError::Missing)
    );
    let invalid_kind = Edit::AddRequirementRecord {
        kind: ElementKind::MisuseCase,
        id: ElementId::new_v7(),
        name: "Misuse".into(),
    };
    assert_eq!(
        invalid_kind.to_ops(ws.project(), "mira", 1),
        Err(EditError::UnknownChoice)
    );

    let before = ws.project().clone();
    let clear = field(VerificationField::Result, " \t ");
    run(&mut ws, &clear);
    assert!(
        ws.project()
            .element(verification)
            .expect("verification")
            .attribute("result")
            .is_none()
    );
    assert!(!has_lint(&ws, undeclared));
    assert!(
        clear
            .to_ops(ws.project(), "mira", 1)
            .expect("already clear")
            .is_empty()
    );
    ws.undo().expect("undo clearing");
    assert_eq!(ws.project(), &before);

    run(
        &mut ws,
        &Edit::SetRequirementItemAllocation {
            id: requirement,
            allocated: false,
        },
    );
    assert!(
        ws.project()
            .element(requirement)
            .expect("requirement")
            .attribute("allocated-item")
            .is_none()
    );
    assert!(has_lint(&ws, unallocated));
}

#[test]
fn a_requirement_has_a_description_and_references_but_no_conditions() {
    let mut f = fixture();
    let target = ElementRef::Element(f.requirement);
    run(
        &mut f.ws,
        &Edit::SetExternalRefs {
            target,
            refs: vec![aegis_model::ExternalRef {
                system: aegis_model::ExternalSystem::Polarion,
                key: "REQ-9".into(),
                title: "".into(),
                url: "".into(),
                synced_ms: None,
            }],
        },
    );
    let project = f.ws.project();
    let refused = project
        .clone()
        .apply(Op::RemoveElement { id: f.requirement });
    assert!(refused.is_err());

    let condition = ConditionId::new_v7();
    let mut copy = project.clone();
    copy.apply(Op::AddCondition {
        id: condition,
        name: "Fitted".into(),
        description: "".into(),
        present: true,
        provenance: who(),
    })
    .expect("condition");
    assert!(matches!(
        copy.apply(Op::NeedCondition {
            element: target,
            condition,
            provenance: who(),
        }),
        Err(ModelError::UnsupportedConditionTarget { .. })
    ));

    let mut bytes = Vec::new();
    project.save(&mut bytes).expect("saves");
    let loaded = Project::load(bytes.as_slice(), methodology()).expect("loads");
    assert_eq!(&loaded, project);
    assert_eq!(loaded.external_refs(target).len(), 1);
    assert!(loaded.description(target).is_some());
}

/// A minimal valid pack with `extra` before `"properties"`.
fn pack(extra: &str) -> String {
    format!(
        r#"{{
"format": "aegis-methodology-pack",
"version": 1,
"methodology": {{
"key": "tiny", "version": "1", "label": "Tiny",
"impact_categories": [{{"key": "harm", "label": "Harm", "levels": [{{"key": "low", "label": "Low"}}, {{"key": "high", "label": "High"}}], "risk_matrix": [["low", "high"], ["high", "high"]]}}],
{extra}"properties": [{{"key": "i", "label": "I"}}],
"threat_categories": [{{"key": "t", "label": "T", "violates": ["i"]}}],
"catalog_schemes": [{{"key": "s", "label": "S", "syntax": {{"prefix": "", "required": 1, "segments": [{{"min": 1, "max": 9}}]}}}}], "feasibility_levels": [{{"key": "low", "label": "Low"}}, {{"key": "high", "label": "High"}}], "risk_levels": [{{"key": "low", "label": "Low"}}, {{"key": "high", "label": "High"}}]
}}
}}
"#
    )
}

#[test]
fn the_report_shows_the_packs_labels_for_declared_values() {
    let lists = r#""trace_relations": [{"key": "derived-from", "label": "Derived from"}],
"verification_methods": [{"key": "pentest", "label": "Penetration test"}],"#;
    let methodology = Arc::new(Methodology::read_pack(pack(lists).as_bytes()).expect("valid"));
    let mut ws = Workspace::empty(methodology);
    let (requirement, verification) = (ElementId::new_v7(), ElementId::new_v7());
    let add = |id, kind, name: &str| Op::AddElement {
        id,
        kind,
        name: name.into(),
        provenance: who(),
    };
    ws.apply(
        vec![
            add(requirement, ElementKind::Requirement, "Sign"),
            add(verification, ElementKind::Verification, "Attack it"),
            Op::SetElementAttribute {
                id: verification,
                key: "method".into(),
                value: Some(AttrValue::Choice("pentest".into())),
                provenance: who(),
            },
            Op::LinkElement {
                id: verification,
                target: LinkTarget::Requirement(requirement),
                provenance: who(),
            },
        ],
        Origin::Edit,
    )
    .expect("applies");
    run(
        &mut ws,
        &Edit::SetTraceLink {
            from: ElementRef::Element(verification),
            to: ElementRef::Element(requirement),
            kind: Some("derived-from".into()),
        },
    );
    let book = read_workbook(&report_workbook_xlsx(&ws)).expect("reads");
    let cell = |name: &str, column: usize| {
        let sheet = book.sheets.iter().find(|s| s.name == name).expect(name);
        sheet.rows[0].1[column].clone()
    };
    assert_eq!(cell("Requirements", 5), "VR00 Attack it (Penetration test)");
    assert_eq!(cell("Trace links", 1), "Derived from");
}
