//! References to items in other tools (TRC-01).

use std::sync::Arc;

use aegis_client::commands::Edit;
use aegis_client::excel::read_workbook;
use aegis_client::pages::ProjectListKind;
use aegis_client::report::{Block, ReportContext, report_doc, report_workbook_xlsx};
use aegis_client::workspace::{Origin, Workspace};
use aegis_model::{
    AssetId, ConditionId, ElementId, ElementKind, ElementRef, EntityKind, ExternalRef,
    ExternalSystem, MAX_EXTERNAL_REFS, Methodology, ModelError, NodeId, Op, OpCodec, PartyId,
    PartyKind, Project, Provenance, ReviewTarget, SourceStamp, ThreatId, TraceLink, TreeId,
};

fn jira(key: &str, url: &str) -> ExternalRef {
    ExternalRef {
        system: ExternalSystem::Jira,
        key: key.into(),
        title: "Sign updates".into(),
        url: url.into(),
        synced_ms: Some(7),
    }
}

fn methodology() -> Arc<Methodology> {
    Arc::new(Methodology::iso21434_r155().expect("builtin"))
}

const REF_KEYS: [&str; 3] = ["CF-13", "P-42", "DOC-9"];
const LINKS: [(usize, usize, &str); 4] = [
    (0, 1, "derived-from"),
    (1, 0, "verifies"),
    (1, 2, "derived-from"),
    (2, 1, "verifies"),
];

fn owner_ref(key: &str) -> ExternalRef {
    jira(key, &format!("https://tracker.example/{key}"))
}

fn trace_owners() -> (Workspace, [ElementRef; 3]) {
    let mut ws = Workspace::empty(methodology());
    let condition = ConditionId::new_v7();
    let party = PartyId::new_v7();
    let document = ElementId::new_v7();
    let owners = [
        ElementRef::Condition(condition),
        ElementRef::Party(party),
        ElementRef::Element(document),
    ];
    ws.apply(
        vec![
            Op::AddCondition {
                id: condition,
                name: "Gateway fitted".into(),
                description: "Factory configuration".into(),
                present: true,
                provenance: Provenance::human("mira", 10),
            },
            Op::AddParty {
                id: party,
                name: "Supplier".into(),
                kind: PartyKind::Supplier,
                provenance: Provenance::human("mira", 11),
            },
            Op::AddElement {
                id: document,
                kind: ElementKind::Document,
                name: "Build record".into(),
                provenance: Provenance::human("mira", 12),
            },
        ],
        Origin::Edit,
    )
    .expect("owners");
    for (target, key) in owners.into_iter().zip(REF_KEYS) {
        run(
            &mut ws,
            &Edit::SetExternalRefs {
                target,
                refs: vec![owner_ref(key)],
            },
        );
    }
    for (from, to, kind) in LINKS {
        run(
            &mut ws,
            &Edit::SetTraceLink {
                from: owners[from],
                to: owners[to],
                kind: Some(kind.into()),
            },
        );
    }
    (ws, owners)
}

#[test]
fn trace_owners_round_trip_and_keep_their_report_labels() {
    let (ws, owners) = trace_owners();
    let mut bytes = Vec::new();
    ws.project().save(&mut bytes).expect("snapshot");
    let files = ws.project().to_workspace_files().expect("files");
    for path in ["external-refs.json", "trace-links.json"] {
        assert!(files.iter().any(|f| f.path == path));
    }
    for loaded in [
        Project::load(bytes.as_slice(), methodology()).expect("loads snapshot"),
        Project::from_workspace_files(
            files.iter().map(|f| (f.path.as_str(), f.bytes.as_slice())),
            methodology(),
        )
        .expect("loads files"),
    ] {
        assert_eq!(&loaded, ws.project());
        assert_eq!(loaded.all_external_refs().len(), REF_KEYS.len());
        for (target, key) in owners.into_iter().zip(REF_KEYS) {
            assert_eq!(loaded.external_refs(target), [owner_ref(key)]);
        }
        assert_eq!(loaded.trace_links().count(), LINKS.len());
        for (from, to, kind) in LINKS {
            assert_eq!(
                loaded.trace_link(owners[from], owners[to]),
                Some(&TraceLink {
                    kind: kind.into(),
                    confirmed: SourceStamp {
                        element: Provenance::human("mira", [10, 11, 12][from]),
                        description: Provenance::default(),
                    },
                })
            );
            assert!(!loaded.is_suspect(owners[from], owners[to]));
        }
    }

    let codec = OpCodec::new(methodology());
    let [
        ElementRef::Condition(condition),
        ElementRef::Party(party),
        _,
    ] = owners
    else {
        panic!("condition and party");
    };
    for (from, to, key, review) in [
        (
            owners[0],
            owners[1],
            "CF-13",
            ReviewTarget::Condition(condition),
        ),
        (owners[1], owners[0], "P-42", ReviewTarget::Party(party)),
    ] {
        for op in [
            Op::SetExternalRefs {
                target: from,
                refs: vec![owner_ref(key)].into(),
                provenance: Provenance::human("mira", 18),
            },
            Op::SetTraceLink {
                from,
                to,
                link: Some(TraceLink {
                    kind: "verifies".into(),
                    confirmed: SourceStamp {
                        element: Provenance::human("mira", 17),
                        description: Provenance::default(),
                    },
                }),
                provenance: Provenance::human("mira", 18),
            },
        ] {
            let record = codec.encode(&op).expect("encodes");
            let decoded = codec.decode(&record).expect("decodes");
            assert_eq!(decoded, op);
            let mut covered = Vec::new();
            decoded.visit_review_targets(|target| covered.push(target));
            assert_eq!(covered, [review]);
        }
    }

    let report = report_doc(
        &ws,
        &ReportContext {
            project: "Vehicle".into(),
            user: "Mira".into(),
            now_ms: 1,
            seq: 1,
            unsaved: false,
            community: false,
        },
    );
    let book = read_workbook(&report_workbook_xlsx(&ws)).expect("reads");
    let sheet = book
        .sheets
        .iter()
        .find(|s| s.name == "External references")
        .expect("sheet");
    for (label, key) in [
        ("CF00 · Gateway fitted", "CF-13"),
        ("P00 · Supplier", "P-42"),
    ] {
        let matches_row = |r: &[String]| {
            r.first().is_some_and(|s| s == label) && r.get(2).is_some_and(|s| s == key)
        };
        assert!(report.blocks.iter().any(|b| matches!(
            b, Block::Table { rows, .. } if rows.iter().any(|r| matches_row(r))
        )));
        assert!(sheet.rows.iter().any(|(_, r)| matches_row(r)));
    }
}

#[test]
fn trace_owner_removal_is_guarded_and_one_undo_restores_the_project() {
    let (mut ws, owners) = trace_owners();
    let [
        ElementRef::Condition(condition),
        ElementRef::Party(party),
        ElementRef::Element(document),
    ] = owners
    else {
        panic!("trace owners")
    };
    let before = ws.project().clone();
    let provenance = Provenance::human("mira", 20);
    for (target, removal, kind) in [
        (
            owners[0],
            Op::RemoveCondition { id: condition },
            EntityKind::Condition,
        ),
        (owners[1], Op::RemoveParty { id: party }, EntityKind::Party),
        (
            owners[2],
            Op::RemoveElement { id: document },
            EntityKind::Element,
        ),
    ] {
        let mut raw = before.clone();
        assert!(matches!(raw.apply(removal.clone()),
            Err(ModelError::ExternalRefsNotCleared { kind: actual }) if actual == kind));
        raw.apply(Op::SetExternalRefs {
            target,
            refs: [].into(),
            provenance: provenance.clone(),
        })
        .expect("clear references");
        assert!(matches!(raw.apply(removal.clone()),
            Err(ModelError::TraceLinksNotRemoved { kind: actual }) if actual == kind));
        for (to, _) in before.trace_links_from(target) {
            raw.apply(Op::SetTraceLink {
                from: target,
                to,
                link: None,
                provenance: provenance.clone(),
            })
            .expect("clear outgoing");
        }
        assert!(matches!(raw.apply(removal),
            Err(ModelError::TraceLinksNotRemoved { kind: actual }) if actual == kind));
    }
    for (index, edit) in [
        (0, Edit::RemoveCondition { condition }),
        (
            2,
            Edit::RemoveProjectListRow {
                list: ProjectListKind::Documents,
                id: document,
            },
        ),
    ] {
        run(&mut ws, &edit);
        assert_owner_removed(ws.project(), owners[index]);
        ws.undo().expect("undo");
        assert_eq!(ws.project(), &before);
    }

    let target = owners[1];
    let mut ops = vec![Op::SetExternalRefs {
        target,
        refs: [].into(),
        provenance: provenance.clone(),
    }];
    ops.extend(LINKS.into_iter().map(|(from, to, _)| Op::SetTraceLink {
        from: owners[from],
        to: owners[to],
        link: None,
        provenance: provenance.clone(),
    }));
    ops.push(Op::RemoveParty { id: party });
    ws.apply(ops, Origin::Edit)
        .expect("remove party with attachments");
    assert_owner_removed(ws.project(), target);
    ws.undo().expect("undo");
    assert_eq!(ws.project(), &before);
}

fn assert_owner_removed(project: &Project, target: ElementRef) {
    assert!(project.visual_id(target).is_none());
    assert!(project.external_refs(target).is_empty());
    assert_eq!(project.trace_links_from(target).count(), 0);
    assert_eq!(project.trace_sources(target).count(), 0);
}

#[test]
fn missing_trace_owners_are_refused_and_only_outgoing_links_go_suspect() {
    let (mut ws, owners) = trace_owners();
    for missing in [
        ElementRef::Condition(ConditionId::new_v7()),
        ElementRef::Party(PartyId::new_v7()),
    ] {
        let check = |op| {
            let err = ws.project().clone().apply(op).expect_err("missing owner");
            match missing {
                ElementRef::Condition(id) => {
                    assert!(matches!(err, ModelError::UnknownCondition(actual) if actual == id))
                }
                ElementRef::Party(id) => {
                    assert!(matches!(err, ModelError::UnknownParty(actual) if actual == id))
                }
                _ => panic!("missing condition or party"),
            }
        };
        check(Op::SetExternalRefs {
            target: missing,
            refs: vec![owner_ref("M-1")].into(),
            provenance: Provenance::default(),
        });
        for (from, to) in [(missing, owners[2]), (owners[2], missing)] {
            check(Op::SetTraceLink {
                from,
                to,
                link: Some(TraceLink {
                    kind: "verifies".into(),
                    confirmed: SourceStamp::default(),
                }),
                provenance: Provenance::default(),
            });
        }
    }
    let ElementRef::Condition(id) = owners[0] else {
        panic!("condition")
    };
    ws.apply(
        vec![Op::RenameCondition {
            id,
            name: "Gateway replaced".into(),
            provenance: Provenance::human("alex", 30),
        }],
        Origin::Edit,
    )
    .expect("rename");
    for (from, to, _) in LINKS {
        assert_eq!(ws.project().is_suspect(owners[from], owners[to]), from == 0);
    }
}

#[test]
fn unlinking_or_removing_a_step_keeps_tree_attachments_until_tree_removal() {
    let mut ws = Workspace::empty(methodology());
    let asset = AssetId::new_v7();
    run(
        &mut ws,
        &Edit::AddAsset {
            id: asset,
            name: "Firmware".into(),
            properties: vec![0, 3],
        },
    );
    let target = ElementRef::Asset(asset);
    let tree = TreeId::new_v7();
    let node = NodeId::new_v7();
    let threat = ThreatId::new_v7();
    run(
        &mut ws,
        &Edit::AddThreat {
            id: threat,
            name: "Tamper".into(),
            asset,
            category: 0,
        },
    );
    run(
        &mut ws,
        &Edit::NewTree {
            id: tree,
            root: "Tamper".into(),
            threat: Some(threat),
        },
    );
    let attack_tree = ws
        .project()
        .attack_tree(ws.project().attack_tree_idx(&tree).expect("tree"))
        .expect("live");
    let parent = attack_tree.id_of(attack_tree.root()).expect("root");
    run(
        &mut ws,
        &Edit::AddTreeChild {
            tree,
            parent,
            id: node,
            gate: None,
            label: "Open case".into(),
        },
    );
    let owner = ElementRef::Tree(tree);
    let refs = [owner_ref("TREE-3")];
    run(
        &mut ws,
        &Edit::SetExternalRefs {
            target: owner,
            refs: refs.to_vec(),
        },
    );
    run(
        &mut ws,
        &Edit::SetTraceLink {
            from: owner,
            to: target,
            kind: Some("derived-from".into()),
        },
    );
    let before = ws.project().clone();
    for edit in [
        Edit::SetThreatTree { threat, tree: None },
        Edit::RemoveTreeNode { tree, node },
    ] {
        run(&mut ws, &edit);
        assert_eq!(ws.project().external_refs(owner), refs);
        assert_eq!(
            ws.project().trace_link(owner, target),
            before.trace_link(owner, target)
        );
        ws.undo().expect("undo");
        assert_eq!(ws.project(), &before);
    }
    run(&mut ws, &Edit::RemoveTree { tree });
    assert_owner_removed(ws.project(), owner);
    ws.undo().expect("undo");
    assert_eq!(ws.project(), &before);
}

fn run(ws: &mut Workspace, edit: &Edit) {
    let ops = edit.to_ops(ws.project(), "mira", 1).expect("builds");
    ws.apply(ops, Origin::Edit).expect("applies");
}

fn project_with_a_reference() -> (Workspace, AssetId, ElementRef) {
    let mut ws = Workspace::empty(methodology());
    let asset = AssetId::new_v7();
    run(
        &mut ws,
        &Edit::AddAsset {
            id: asset,
            name: "Firmware".into(),
            properties: vec![0],
        },
    );
    let target = ElementRef::Asset(asset);
    run(
        &mut ws,
        &Edit::SetExternalRefs {
            target,
            refs: vec![jira("  SEC-42 ", "https://tracker.example/SEC-42")],
        },
    );
    (ws, asset, target)
}

#[test]
fn references_are_saved_loaded_reported_and_undone() {
    let (mut ws, _, target) = project_with_a_reference();
    let expected = [jira("SEC-42", "https://tracker.example/SEC-42")];
    assert_eq!(ws.project().external_refs(target), expected);

    let mut bytes = Vec::new();
    ws.project().save(&mut bytes).expect("saves");
    let loaded = Project::load(bytes.as_slice(), methodology()).expect("loads");
    assert_eq!(&loaded, ws.project());
    let mut again = Vec::new();
    loaded.save(&mut again).expect("saves");
    assert_eq!(again, bytes, "same bytes again");

    let files = ws.project().to_workspace_files().expect("files");
    assert!(files.iter().any(|f| f.path == "external-refs.json"));
    let from_files = Project::from_workspace_files(
        files.iter().map(|f| (f.path.as_str(), f.bytes.as_slice())),
        methodology(),
    )
    .expect("loads files");
    assert_eq!(&from_files, ws.project());

    let op = Op::SetExternalRefs {
        target,
        refs: expected.to_vec().into(),
        provenance: Provenance::human("mira", 2),
    };
    let codec = OpCodec::new(methodology());
    let record = codec.encode(&op).expect("encodes");
    assert_eq!(codec.decode(&record).expect("decodes"), op);

    let context = ReportContext {
        project: "Vehicle".into(),
        user: "Mira".into(),
        now_ms: 1,
        seq: 1,
        unsaved: false,
        community: false,
    };
    let doc = report_doc(&ws, &context);
    assert!(doc.blocks.iter().any(|b| matches!(
        b,
        Block::Table { rows, .. } if rows.iter().any(|r| r.contains(&"SEC-42".to_owned()))
    )));
    let book = read_workbook(&report_workbook_xlsx(&ws)).expect("reads");
    assert!(book.sheets.iter().any(|s| s.name == "External references"));

    ws.undo().expect("undo");
    assert!(ws.project().external_refs(target).is_empty());
    assert!(
        !ws.project()
            .to_workspace_files()
            .expect("files")
            .iter()
            .any(|f| f.path == "external-refs.json"),
        "a project without references is saved as before"
    );
}

#[test]
fn removing_the_element_clears_its_references_and_one_undo_restores_both() {
    let (mut ws, asset, target) = project_with_a_reference();
    let before = ws.project().clone();
    let refused = ws.apply(vec![Op::RemoveAsset { id: asset }], Origin::Edit);
    assert!(
        refused.is_err(),
        "the model keeps references with their element"
    );

    run(&mut ws, &Edit::RemoveAsset { asset });
    assert!(ws.project().external_refs(target).is_empty());
    ws.undo().expect("undo");
    assert_eq!(ws.project(), &before);
}

#[test]
fn bad_references_are_refused() {
    let (ws, _, target) = project_with_a_reference();
    let apply = |refs: Vec<ExternalRef>| {
        ws.project().clone().apply(Op::SetExternalRefs {
            target,
            refs: refs.into(),
            provenance: Provenance::default(),
        })
    };
    for url in [
        "javascript:alert(1)",
        "file:///etc/passwd",
        "https://",
        "https://a b",
        "HTTPS://upper.example",
    ] {
        assert!(
            matches!(
                apply(vec![jira("A-1", url)]),
                Err(ModelError::InvalidExternalRef { position: 0 })
            ),
            "{url}"
        );
    }
    assert!(apply(vec![jira("", "")]).is_err(), "empty key");
    assert!(apply(vec![jira("A-1", ""), jira("A-1", "")]).is_err());
    let many = (0..=MAX_EXTERNAL_REFS)
        .map(|i| jira(&format!("A-{i}"), ""))
        .collect();
    assert!(matches!(
        apply(many),
        Err(ModelError::TooManyExternalRefs { .. })
    ));
    assert!(apply(vec![jira("A-1", "")]).is_ok());
}
