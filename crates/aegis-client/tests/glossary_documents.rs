//! Project-wide glossary (FND-11) and related document (FND-12) row edits,
//! projections, atomic undo/redo, attachment refusals, and persistence paths.

use std::sync::Arc;

use aegis_client::commands::{Edit, EditError, ProjectListField};
use aegis_client::pages::{ProjectListKind, project_list, project_list_rows};
use aegis_client::workspace::{Origin, Workspace, WorkspaceError};
use aegis_model::{
    AttrValue, ClaimId, ElementId, ElementKind, ElementRef, EntityKind, GoalId,
    MAX_ATTRIBUTE_TEXT_CHARS, MAX_NAME_CHARS, Methodology, ModelError, Op, OpCodec, PartyId,
    Project, Provenance,
};

fn methodology() -> Arc<Methodology> {
    Arc::new(Methodology::iso21434_r155().expect("builtin"))
}

fn workspace() -> Workspace {
    Workspace::empty(methodology())
}

fn run(ws: &mut Workspace, edit: &Edit) -> Vec<Op> {
    let ops = edit.to_ops(ws.project(), "mira", 10).expect("builds");
    ws.apply(ops.clone(), Origin::Edit).expect("applies");
    ops
}

fn refused(ws: &Workspace, edit: &Edit) -> EditError {
    edit.to_ops(ws.project(), "mira", 10)
        .expect_err("must be refused")
}

#[test]
fn export_projects_document_columns_for_other_element_kinds() {
    let mut ws = workspace();
    let id = ElementId::new_v7();
    let kind = ElementKind::MisuseCase;
    let provenance = Provenance::human("mira", 10);
    let mut ops = vec![Op::AddElement {
        id,
        kind,
        name: "Spoofed key fob".into(),
        provenance: provenance.clone(),
    }];
    for (key, text) in [
        ("document-id", "MC-04"),
        ("version", "2.1"),
        ("link", "https://example.invalid/mc-04"),
    ] {
        ops.push(Op::SetElementAttribute {
            id,
            key: key.into(),
            value: Some(AttrValue::Text(text.into())),
            provenance: provenance.clone(),
        });
    }
    ws.apply(ops, Origin::Edit)
        .expect("misuse case with attributes");

    assert_eq!(
        project_list(&ws, kind),
        (
            [
                "document-title",
                "document-id",
                "document-version",
                "document-link",
            ],
            vec![
                [
                    "Spoofed key fob",
                    "MC-04",
                    "2.1",
                    "https://example.invalid/mc-04",
                ]
                .map(str::to_owned)
                .to_vec()
            ],
        )
    );
}

#[test]
fn glossary_and_documents_edits_projections_clears_and_noops() {
    assert_eq!(
        ProjectListKind::Glossary.element_kind(),
        Some(ElementKind::Term)
    );
    assert_eq!(
        ProjectListKind::Documents.element_kind(),
        Some(ElementKind::Document)
    );
    assert_eq!(
        ProjectListKind::Glossary.headers(),
        ["term", "term-description", "term-japanese", "id"]
    );
    assert_eq!(
        ProjectListKind::Documents.headers(),
        [
            "document-title",
            "document-id",
            "document-version",
            "document-link",
        ]
    );

    let mut ws = workspace();
    let term_id = "00000000-0000-7000-8000-000000000003"
        .parse()
        .expect("term ID");
    let doc_id = "00000000-0000-7000-8000-000000000004"
        .parse()
        .expect("document ID");

    run(
        &mut ws,
        &Edit::AddProjectListRow {
            list: ProjectListKind::Glossary,
            id: term_id,
            name: "  CAN Bus  ".into(),
        },
    );
    run(
        &mut ws,
        &Edit::SetProjectListField {
            list: ProjectListKind::Glossary,
            id: term_id,
            field: ProjectListField::Name,
            text: " CAN ".into(),
        },
    );
    run(
        &mut ws,
        &Edit::SetProjectListField {
            list: ProjectListKind::Glossary,
            id: term_id,
            field: ProjectListField::Description,
            text: "  Controller Area Network  ".into(),
        },
    );
    run(
        &mut ws,
        &Edit::SetProjectListField {
            list: ProjectListKind::Glossary,
            id: term_id,
            field: ProjectListField::Japanese,
            text: " 車載ネットワーク ".into(),
        },
    );

    run(
        &mut ws,
        &Edit::AddProjectListRow {
            list: ProjectListKind::Documents,
            id: doc_id,
            name: "  ISO Draft  ".into(),
        },
    );
    run(
        &mut ws,
        &Edit::SetProjectListField {
            list: ProjectListKind::Documents,
            id: doc_id,
            field: ProjectListField::Name,
            text: " ISO/SAE 21434 ".into(),
        },
    );
    run(
        &mut ws,
        &Edit::SetProjectListField {
            list: ProjectListKind::Documents,
            id: doc_id,
            field: ProjectListField::DocumentId,
            text: " ISO-21434 ".into(),
        },
    );
    run(
        &mut ws,
        &Edit::SetProjectListField {
            list: ProjectListKind::Documents,
            id: doc_id,
            field: ProjectListField::Version,
            text: " 2021 ".into(),
        },
    );
    run(
        &mut ws,
        &Edit::SetProjectListField {
            list: ProjectListKind::Documents,
            id: doc_id,
            field: ProjectListField::Link,
            text: " https://example.invalid/21434 ".into(),
        },
    );

    // Direct model attributes match normalized values.
    let term = ws.project().element(term_id).expect("term");
    assert_eq!(term.kind(), ElementKind::Term);
    assert_eq!(term.name(), "CAN");
    assert_eq!(
        term.attribute("description"),
        Some(&AttrValue::Text("Controller Area Network".into()))
    );
    assert_eq!(
        term.attribute("ja"),
        Some(&AttrValue::Text("車載ネットワーク".into()))
    );

    let doc = ws.project().element(doc_id).expect("document");
    assert_eq!(doc.kind(), ElementKind::Document);
    assert_eq!(doc.name(), "ISO/SAE 21434");
    assert_eq!(
        doc.attribute("document-id"),
        Some(&AttrValue::Text("ISO-21434".into()))
    );
    assert_eq!(
        doc.attribute("version"),
        Some(&AttrValue::Text("2021".into()))
    );
    assert_eq!(
        doc.attribute("link"),
        Some(&AttrValue::Text("https://example.invalid/21434".into()))
    );

    // The later rows have lower IDs and sort after the first rows by name.
    let choice_term = "00000000-0000-7000-8000-000000000001"
        .parse()
        .expect("legacy term ID");
    let manual_id = "00000000-0000-7000-8000-000000000002"
        .parse()
        .expect("manual ID");
    run(
        &mut ws,
        &Edit::AddProjectListRow {
            list: ProjectListKind::Documents,
            id: manual_id,
            name: "Owner Manual".into(),
        },
    );
    ws.apply(
        vec![
            Op::AddElement {
                id: choice_term,
                kind: ElementKind::Term,
                name: "ECU".into(),
                provenance: Provenance::human("mira", 11),
            },
            Op::SetElementAttribute {
                id: choice_term,
                key: "description".into(),
                value: Some(AttrValue::Choice("ecu_choice".into())),
                provenance: Provenance::human("mira", 11),
            },
            Op::SetElementAttribute {
                id: choice_term,
                key: "ja".into(),
                value: Some(AttrValue::Level("level_one".into())),
                provenance: Provenance::human("mira", 11),
            },
        ],
        Origin::Edit,
    )
    .expect("legacy choice/level");

    let expected_choice_row = ["ECU", "ecu_choice", "level_one", "GL01"]
        .map(str::to_owned)
        .to_vec();
    let expected_glossary_row = vec![
        "CAN".to_owned(),
        "Controller Area Network".to_owned(),
        "車載ネットワーク".to_owned(),
        "GL00".to_owned(),
    ];
    assert_eq!(
        project_list_rows(&ws, ProjectListKind::Glossary),
        vec![
            (choice_term, expected_choice_row.clone()),
            (term_id, expected_glossary_row.clone()),
        ]
    );
    assert_eq!(
        project_list(&ws, ElementKind::Term),
        (
            ["term", "term-description", "term-japanese", "id"],
            vec![expected_choice_row, expected_glossary_row]
        )
    );

    let expected_doc_row = vec![
        "ISO/SAE 21434".to_owned(),
        "ISO-21434".to_owned(),
        "2021".to_owned(),
        "https://example.invalid/21434".to_owned(),
    ];
    let expected_manual_row = ["Owner Manual", "", "", ""].map(str::to_owned).to_vec();
    assert_eq!(
        project_list_rows(&ws, ProjectListKind::Documents),
        vec![
            (manual_id, expected_manual_row.clone()),
            (doc_id, expected_doc_row.clone()),
        ]
    );
    assert_eq!(
        project_list(&ws, ElementKind::Document),
        (
            [
                "document-title",
                "document-id",
                "document-version",
                "document-link",
            ],
            vec![expected_manual_row, expected_doc_row]
        )
    );

    // Equal normalized names and identical stored text are no-ops.
    for noop in [
        Edit::SetProjectListField {
            list: ProjectListKind::Glossary,
            id: term_id,
            field: ProjectListField::Name,
            text: "  CAN  ".into(),
        },
        Edit::SetProjectListField {
            list: ProjectListKind::Glossary,
            id: term_id,
            field: ProjectListField::Description,
            text: "  Controller Area Network  ".into(),
        },
        Edit::SetProjectListField {
            list: ProjectListKind::Documents,
            id: doc_id,
            field: ProjectListField::Name,
            text: " ISO/SAE 21434 ".into(),
        },
        Edit::SetProjectListField {
            list: ProjectListKind::Documents,
            id: doc_id,
            field: ProjectListField::Version,
            text: "2021".into(),
        },
    ] {
        assert!(
            noop.to_ops(ws.project(), "mira", 12)
                .expect("noop builds")
                .is_empty()
        );
    }

    // Blank optional values clear existing attributes; clearing again is a no-op.
    run(
        &mut ws,
        &Edit::SetProjectListField {
            list: ProjectListKind::Glossary,
            id: term_id,
            field: ProjectListField::Japanese,
            text: "   ".into(),
        },
    );
    assert_eq!(
        ws.project().element(term_id).expect("term").attribute("ja"),
        None
    );
    let clear_ja_again = Edit::SetProjectListField {
        list: ProjectListKind::Glossary,
        id: term_id,
        field: ProjectListField::Japanese,
        text: String::new(),
    };
    assert!(
        clear_ja_again
            .to_ops(ws.project(), "mira", 13)
            .expect("noop clear")
            .is_empty()
    );

    run(
        &mut ws,
        &Edit::SetProjectListField {
            list: ProjectListKind::Documents,
            id: doc_id,
            field: ProjectListField::Link,
            text: String::new(),
        },
    );
    assert_eq!(
        ws.project().element(doc_id).expect("doc").attribute("link"),
        None
    );
    let clear_link_again = Edit::SetProjectListField {
        list: ProjectListKind::Documents,
        id: doc_id,
        field: ProjectListField::Link,
        text: "  ".into(),
    };
    assert!(
        clear_link_again
            .to_ops(ws.project(), "mira", 14)
            .expect("noop clear")
            .is_empty()
    );
}

#[test]
fn validation_rejects_wrong_targets_mismatched_fields_blank_names_and_invalid_text() {
    let mut ws = workspace();
    let term_id = ElementId::new_v7();
    let doc_id = ElementId::new_v7();
    let missing_id = ElementId::new_v7();

    run(
        &mut ws,
        &Edit::AddProjectListRow {
            list: ProjectListKind::Glossary,
            id: term_id,
            name: "HSM".into(),
        },
    );
    run(
        &mut ws,
        &Edit::AddProjectListRow {
            list: ProjectListKind::Documents,
            id: doc_id,
            name: "UN R155".into(),
        },
    );

    // Wrong-kind and missing targets are rejected with EditError::Missing
    // before field handling or unchanged checks.
    assert!(matches!(
        refused(
            &ws,
            &Edit::SetProjectListField {
                list: ProjectListKind::Glossary,
                id: doc_id,
                field: ProjectListField::DocumentId,
                text: String::new(),
            },
        ),
        EditError::Missing
    ));
    assert!(matches!(
        refused(
            &ws,
            &Edit::SetProjectListField {
                list: ProjectListKind::Documents,
                id: term_id,
                field: ProjectListField::Version,
                text: "1.0".into(),
            },
        ),
        EditError::Missing
    ));
    assert!(matches!(
        refused(
            &ws,
            &Edit::SetProjectListField {
                list: ProjectListKind::Glossary,
                id: missing_id,
                field: ProjectListField::Description,
                text: String::new(),
            },
        ),
        EditError::Missing
    ));
    assert!(matches!(
        refused(
            &ws,
            &Edit::RemoveProjectListRow {
                list: ProjectListKind::Glossary,
                id: doc_id,
            },
        ),
        EditError::Missing
    ));
    assert!(matches!(
        refused(
            &ws,
            &Edit::RemoveProjectListRow {
                list: ProjectListKind::Documents,
                id: missing_id,
            },
        ),
        EditError::Missing
    ));

    // Mismatched list/field pairs are rejected with EditError::UnknownChoice,
    // including blank text that must not short-circuit as unchanged.
    for field in [
        ProjectListField::DocumentId,
        ProjectListField::Version,
        ProjectListField::Link,
    ] {
        assert!(matches!(
            refused(
                &ws,
                &Edit::SetProjectListField {
                    list: ProjectListKind::Glossary,
                    id: term_id,
                    field,
                    text: String::new(),
                },
            ),
            EditError::UnknownChoice
        ));
    }
    for field in [ProjectListField::Description, ProjectListField::Japanese] {
        assert!(matches!(
            refused(
                &ws,
                &Edit::SetProjectListField {
                    list: ProjectListKind::Documents,
                    id: doc_id,
                    field,
                    text: String::new(),
                },
            ),
            EditError::UnknownChoice
        ));
    }

    // Blank names are rejected with EditError::EmptyName.
    for list in [ProjectListKind::Glossary, ProjectListKind::Documents] {
        assert!(matches!(
            refused(
                &ws,
                &Edit::AddProjectListRow {
                    list,
                    id: ElementId::new_v7(),
                    name: "   ".into(),
                },
            ),
            EditError::EmptyName
        ));
    }
    assert!(matches!(
        refused(
            &ws,
            &Edit::SetProjectListField {
                list: ProjectListKind::Glossary,
                id: term_id,
                field: ProjectListField::Name,
                text: String::new(),
            },
        ),
        EditError::EmptyName
    ));
    assert!(matches!(
        refused(
            &ws,
            &Edit::SetProjectListField {
                list: ProjectListKind::Documents,
                id: doc_id,
                field: ProjectListField::Name,
                text: "  ".into(),
            },
        ),
        EditError::EmptyName
    ));

    // Invalid text (control characters or over-length) is caught by the model.
    let newline_ops = Edit::SetProjectListField {
        list: ProjectListKind::Glossary,
        id: term_id,
        field: ProjectListField::Description,
        text: "Hardware\nSecurity".into(),
    }
    .to_ops(ws.project(), "mira", 15)
    .expect("builds");
    assert_eq!(
        ws.apply(newline_ops, Origin::Edit),
        Err(WorkspaceError::Model(ModelError::InvalidAttributeValue {
            element: term_id,
        }))
    );

    let too_long_ops = Edit::SetProjectListField {
        list: ProjectListKind::Documents,
        id: doc_id,
        field: ProjectListField::Link,
        text: "a".repeat(MAX_ATTRIBUTE_TEXT_CHARS + 1),
    }
    .to_ops(ws.project(), "mira", 16)
    .expect("builds");
    assert_eq!(
        ws.apply(too_long_ops, Origin::Edit),
        Err(WorkspaceError::Model(ModelError::InvalidAttributeValue {
            element: doc_id,
        }))
    );

    let invalid_name_ops = Edit::SetProjectListField {
        list: ProjectListKind::Glossary,
        id: term_id,
        field: ProjectListField::Name,
        text: "n".repeat(MAX_NAME_CHARS + 1),
    }
    .to_ops(ws.project(), "mira", 17)
    .expect("builds");
    assert_eq!(
        ws.apply(invalid_name_ops, Origin::Edit),
        Err(WorkspaceError::Model(ModelError::NameTooLong {
            kind: EntityKind::Element,
            max: MAX_NAME_CHARS,
        }))
    );
}

#[test]
fn remove_undo_redo_and_description_attachment_refusal() {
    let mut ws = workspace();
    let term_id = ElementId::new_v7();
    let doc_id = ElementId::new_v7();

    run(
        &mut ws,
        &Edit::AddProjectListRow {
            list: ProjectListKind::Glossary,
            id: term_id,
            name: "TARA".into(),
        },
    );
    run(
        &mut ws,
        &Edit::SetProjectListField {
            list: ProjectListKind::Glossary,
            id: term_id,
            field: ProjectListField::Description,
            text: "Threat Analysis and Risk Assessment".into(),
        },
    );
    run(
        &mut ws,
        &Edit::SetProjectListField {
            list: ProjectListKind::Glossary,
            id: term_id,
            field: ProjectListField::Japanese,
            text: "脅威分析".into(),
        },
    );
    // Add a legacy extra attribute outside the page's columns.
    ws.apply(
        vec![Op::SetElementAttribute {
            id: term_id,
            key: "legacy-note".into(),
            value: Some(AttrValue::Text("imported-v0".into())),
            provenance: Provenance::human("mira", 20),
        }],
        Origin::Edit,
    )
    .expect("legacy term attr");

    run(
        &mut ws,
        &Edit::AddProjectListRow {
            list: ProjectListKind::Documents,
            id: doc_id,
            name: "Item Spec".into(),
        },
    );
    run(
        &mut ws,
        &Edit::SetProjectListField {
            list: ProjectListKind::Documents,
            id: doc_id,
            field: ProjectListField::DocumentId,
            text: "DOC-42".into(),
        },
    );
    run(
        &mut ws,
        &Edit::SetProjectListField {
            list: ProjectListKind::Documents,
            id: doc_id,
            field: ProjectListField::Version,
            text: "2.1".into(),
        },
    );
    run(
        &mut ws,
        &Edit::SetProjectListField {
            list: ProjectListKind::Documents,
            id: doc_id,
            field: ProjectListField::Link,
            text: "https://example.invalid/spec".into(),
        },
    );
    ws.apply(
        vec![Op::SetElementAttribute {
            id: doc_id,
            key: "legacy-origin".into(),
            value: Some(AttrValue::Choice("legacy_import".into())),
            provenance: Provenance::human("mira", 21),
        }],
        Origin::Edit,
    )
    .expect("legacy doc attr");

    // Glossary remove -> one undo restores exact canonical digest -> redo removes again.
    let term_before_digest = ws.project().snapshot_digest().expect("digest");
    run(
        &mut ws,
        &Edit::RemoveProjectListRow {
            list: ProjectListKind::Glossary,
            id: term_id,
        },
    );
    assert!(ws.project().element(term_id).is_none());
    assert!(project_list_rows(&ws, ProjectListKind::Glossary).is_empty());

    ws.undo().expect("undo term removal");
    assert_eq!(
        ws.project().snapshot_digest().expect("digest"),
        term_before_digest
    );
    assert_eq!(
        ws.project()
            .element(term_id)
            .expect("restored term")
            .attribute("legacy-note"),
        Some(&AttrValue::Text("imported-v0".into()))
    );

    ws.redo().expect("redo term removal");
    assert!(ws.project().element(term_id).is_none());

    // Document remove -> one undo restores exact canonical digest -> redo removes again.
    let doc_before_digest = ws.project().snapshot_digest().expect("digest");
    run(
        &mut ws,
        &Edit::RemoveProjectListRow {
            list: ProjectListKind::Documents,
            id: doc_id,
        },
    );
    assert!(ws.project().element(doc_id).is_none());
    assert!(project_list_rows(&ws, ProjectListKind::Documents).is_empty());

    ws.undo().expect("undo doc removal");
    assert_eq!(
        ws.project().snapshot_digest().expect("digest"),
        doc_before_digest
    );
    assert_eq!(
        ws.project()
            .element(doc_id)
            .expect("restored doc")
            .attribute("legacy-origin"),
        Some(&AttrValue::Choice("legacy_import".into()))
    );

    ws.redo().expect("redo doc removal");
    assert!(ws.project().element(doc_id).is_none());

    // Removal with an existing description attachment is refused and rolled back.
    let attached_id = ElementId::new_v7();
    run(
        &mut ws,
        &Edit::AddProjectListRow {
            list: ProjectListKind::Glossary,
            id: attached_id,
            name: "PKI".into(),
        },
    );
    run(
        &mut ws,
        &Edit::SetProjectListField {
            list: ProjectListKind::Glossary,
            id: attached_id,
            field: ProjectListField::Description,
            text: "Public Key Infrastructure".into(),
        },
    );
    run(
        &mut ws,
        &Edit::SetDescription {
            target: ElementRef::Element(attached_id),
            text: "Detailed note attached to this term.".into(),
        },
    );

    let before_digest = ws.project().snapshot_digest().expect("digest");
    let before_pending = ws.pending_batches();
    let before_revision = ws.revision();
    let before_labels: Vec<_> = ws.edits().map(|(label, _)| label.clone()).collect();

    let remove_ops = Edit::RemoveProjectListRow {
        list: ProjectListKind::Glossary,
        id: attached_id,
    }
    .to_ops(ws.project(), "mira", 25)
    .expect("builds remove ops");
    assert_eq!(
        ws.apply(remove_ops, Origin::Edit),
        Err(WorkspaceError::Model(ModelError::DescriptionNotCleared {
            kind: EntityKind::Element,
        }))
    );

    assert_eq!(
        ws.project().snapshot_digest().expect("digest"),
        before_digest
    );
    assert_eq!(ws.pending_batches(), before_pending);
    assert_eq!(ws.revision(), before_revision);
    let after_labels: Vec<_> = ws.edits().map(|(label, _)| label.clone()).collect();
    assert_eq!(after_labels, before_labels);
    assert_eq!(
        ws.project()
            .element(attached_id)
            .expect("still exists")
            .attribute("description"),
        Some(&AttrValue::Text("Public Key Infrastructure".into()))
    );
}

#[test]
fn persistence_snapshot_split_files_and_op_codec_replay() {
    let m = methodology();
    let mut ws = Workspace::empty(Arc::clone(&m));
    let term_id = ElementId::new_v7();
    let doc_id = ElementId::new_v7();
    let mut recorded_ops = Vec::new();

    for edit in [
        Edit::AddProjectListRow {
            list: ProjectListKind::Glossary,
            id: term_id,
            name: "OTA".into(),
        },
        Edit::SetProjectListField {
            list: ProjectListKind::Glossary,
            id: term_id,
            field: ProjectListField::Description,
            text: "Over-the-Air update".into(),
        },
        Edit::SetProjectListField {
            list: ProjectListKind::Glossary,
            id: term_id,
            field: ProjectListField::Japanese,
            text: "無線更新".into(),
        },
        Edit::AddProjectListRow {
            list: ProjectListKind::Documents,
            id: doc_id,
            name: "Security Architecture".into(),
        },
        Edit::SetProjectListField {
            list: ProjectListKind::Documents,
            id: doc_id,
            field: ProjectListField::DocumentId,
            text: "ARCH-007".into(),
        },
        Edit::SetProjectListField {
            list: ProjectListKind::Documents,
            id: doc_id,
            field: ProjectListField::Version,
            text: "3.0".into(),
        },
        Edit::SetProjectListField {
            list: ProjectListKind::Documents,
            id: doc_id,
            field: ProjectListField::Link,
            text: "https://example.invalid/arch-007".into(),
        },
    ] {
        recorded_ops.extend(run(&mut ws, &edit));
    }

    let assert_expected = |project: Project| {
        let term = project.element(term_id).expect("term");
        assert_eq!(term.kind(), ElementKind::Term);
        assert_eq!(term.name(), "OTA");
        assert_eq!(
            term.attribute("description"),
            Some(&AttrValue::Text("Over-the-Air update".into()))
        );
        assert_eq!(
            term.attribute("ja"),
            Some(&AttrValue::Text("無線更新".into()))
        );

        let doc = project.element(doc_id).expect("doc");
        assert_eq!(doc.kind(), ElementKind::Document);
        assert_eq!(doc.name(), "Security Architecture");
        assert_eq!(
            doc.attribute("document-id"),
            Some(&AttrValue::Text("ARCH-007".into()))
        );
        assert_eq!(
            doc.attribute("version"),
            Some(&AttrValue::Text("3.0".into()))
        );
        assert_eq!(
            doc.attribute("link"),
            Some(&AttrValue::Text("https://example.invalid/arch-007".into()))
        );

        let loaded_ws = Workspace::new(project, 0);
        assert_eq!(
            project_list_rows(&loaded_ws, ProjectListKind::Glossary),
            vec![(
                term_id,
                vec![
                    "OTA".to_owned(),
                    "Over-the-Air update".to_owned(),
                    "無線更新".to_owned(),
                    "GL00".to_owned(),
                ]
            )]
        );
        assert_eq!(
            project_list_rows(&loaded_ws, ProjectListKind::Documents),
            vec![(
                doc_id,
                vec![
                    "Security Architecture".to_owned(),
                    "ARCH-007".to_owned(),
                    "3.0".to_owned(),
                    "https://example.invalid/arch-007".to_owned(),
                ]
            )]
        );
    };

    // 1. Snapshot save/load.
    let mut snapshot_bytes = Vec::new();
    ws.project().save(&mut snapshot_bytes).expect("save");
    let from_snapshot = Project::load(snapshot_bytes.as_slice(), Arc::clone(&m)).expect("load");
    assert_expected(from_snapshot);

    // 2. Split workspace files round-trip.
    let files = ws
        .project()
        .to_workspace_files()
        .expect("to_workspace_files");
    let from_split = Project::from_workspace_files(
        files.iter().map(|f| (f.path.as_str(), f.bytes.as_slice())),
        Arc::clone(&m),
    )
    .expect("from_workspace_files");
    assert_expected(from_split);

    // 3. OpCodec encode/decode replay into a separate empty project.
    let codec = OpCodec::new(Arc::clone(&m));
    let mut replayed = Project::new(Arc::clone(&m));
    for op in &recorded_ops {
        let encoded = codec.encode(op).expect("encode");
        let decoded = codec.decode(&encoded).expect("decode");
        replayed.apply(decoded).expect("replay");
    }
    assert_expected(replayed);
}

#[test]
fn parties_and_conditions_are_project_lists_too() {
    let field = |list, id, field, text: &str| Edit::SetProjectListField {
        list,
        id,
        field,
        text: text.into(),
    };
    let add = |list, id, name: &str| Edit::AddProjectListRow {
        list,
        id,
        name: name.into(),
    };
    let (parties, conditions) = (ProjectListKind::Parties, ProjectListKind::Conditions);
    let mut ws = workspace();
    let (bosch, obd) = (ElementId::new_v7(), ElementId::new_v7());

    run(&mut ws, &add(parties, bosch, " Bosch "));
    run(
        &mut ws,
        &field(parties, bosch, ProjectListField::Role, "supplier"),
    );
    run(&mut ws, &add(conditions, obd, "OBD port fitted"));
    run(
        &mut ws,
        &field(conditions, obd, ProjectListField::Present, "false"),
    );
    let row = |id, cells: [&str; 3]| vec![(id, cells.map(str::to_owned).to_vec())];
    assert_eq!(
        project_list_rows(&ws, parties),
        row(bosch, ["Bosch", "supplier", "P00"])
    );
    assert_eq!(
        project_list_rows(&ws, conditions),
        row(obd, ["OBD port fitted", "false", "CF00"])
    );
    // The same value again changes nothing; other fields and words are refused.
    assert!(
        run(
            &mut ws,
            &field(parties, bosch, ProjectListField::Role, "supplier")
        )
        .is_empty()
    );
    for (list, id, f, text) in [
        (parties, bosch, ProjectListField::Role, "vendor"),
        (parties, bosch, ProjectListField::Link, "x"),
        (conditions, obd, ProjectListField::Present, "maybe"),
    ] {
        assert!(matches!(
            refused(&ws, &field(list, id, f, text)),
            EditError::UnknownChoice
        ));
    }

    // A party named on a goal and a claim goes in one step, and comes back.
    let (goal, claim) = (GoalId::new_v7(), ClaimId::new_v7());
    let party = PartyId::from_uuid(*bosch.as_uuid()).expect("party ID");
    for edit in [
        Edit::AddGoal {
            id: goal,
            name: "Authentic updates".into(),
        },
        Edit::AddClaim {
            id: claim,
            name: "Covered by the supplier".into(),
        },
        Edit::LinkGoalParty {
            goal,
            party,
            linked: true,
        },
        Edit::LinkClaimParty {
            claim,
            party,
            linked: true,
        },
    ] {
        run(&mut ws, &edit);
    }
    let before = ws.project().clone();
    run(
        &mut ws,
        &Edit::RemoveProjectListRow {
            list: parties,
            id: bosch,
        },
    );
    assert!(project_list_rows(&ws, parties).is_empty());
    ws.undo().expect("undo");
    assert!(ws.project() == &before, "undo brings the party back");
}
