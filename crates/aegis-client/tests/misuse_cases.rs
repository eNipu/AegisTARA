//! Misuse case workspace edits, undo/redo, tree-unlink preservation,
//! validation, selection/inspector wiring, and persistence (FND-13).

use std::collections::BTreeSet;
use std::sync::Arc;

use aegis_client::commands::{Edit, EditError};
use aegis_client::i18n::{Catalog, Language};
use aegis_client::inspector::{inspector_view, reverse_relation_label};
use aegis_client::pages::{ProjectListKind, page_of, selection_visual_id};
use aegis_client::relations::{RelationKey, related, reverse_related};
use aegis_client::review::{selection_for_target, target_for_selection};
use aegis_client::table::selection_label;
use aegis_client::view::{Page, Selection};
use aegis_client::workspace::{Origin, Workspace};
use aegis_model::{
    AssetId, AttrValue, ElementId, ElementKind, ElementRef, LinkTarget, Methodology, Op, OpCodec,
    Project, Provenance, ReviewTarget, ThreatId, TreeId,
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

fn desc_of(project: &Project, id: ElementId) -> String {
    project
        .element(id)
        .and_then(|e| match e.attribute("description") {
            Some(AttrValue::Text(s)) => Some(s.as_ref()),
            _ => None,
        })
        .unwrap_or_default()
        .to_owned()
}

fn linked_threats(project: &Project, id: ElementId) -> BTreeSet<ThreatId> {
    project
        .element(id)
        .map(|e| {
            e.links()
                .iter()
                .filter_map(|&t| match t {
                    LinkTarget::Threat(tid) => Some(tid),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default()
}

fn seed_asset_and_threats(ws: &mut Workspace, recorded: &mut Vec<Op>) -> (ThreatId, ThreatId) {
    let asset = AssetId::new_v7();
    let t1 = ThreatId::new_v7();
    let t2 = ThreatId::new_v7();
    let all_props: Vec<usize> = (0..ws.project().methodology().properties().count()).collect();
    recorded.extend(run(
        ws,
        &Edit::AddAsset {
            id: asset,
            name: "Brake controller".into(),
            properties: all_props,
        },
    ));
    recorded.extend(run(
        ws,
        &Edit::AddThreat {
            id: t1,
            name: "Spoof brake command".into(),
            asset,
            category: 0,
        },
    ));
    recorded.extend(run(
        ws,
        &Edit::AddThreat {
            id: t2,
            name: "Block brake command".into(),
            asset,
            category: 0,
        },
    ));
    (t1, t2)
}

#[test]
fn nm_edits_descriptions_single_pair_unlink_and_noops() {
    let mut ws = workspace();
    let mut recorded = Vec::new();
    let (t1, t2) = seed_asset_and_threats(&mut ws, &mut recorded);

    let m1 = ElementId::new_v7();
    let m2 = ElementId::new_v7();
    let add_m1 = Edit::AddMisuseCase {
        id: m1,
        name: "  Spoofed key fob  ".into(),
    };
    assert_eq!(add_m1.created(), Some(Selection::MisuseCase(m1)));
    run(&mut ws, &add_m1);
    run(
        &mut ws,
        &Edit::AddMisuseCase {
            id: m2,
            name: "Diagnostic port abuse".into(),
        },
    );

    assert_eq!(
        ws.project().element(m1).expect("m1").name(),
        "Spoofed key fob"
    );
    assert_eq!(desc_of(ws.project(), m1), "");

    run(
        &mut ws,
        &Edit::RenameMisuseCase {
            id: m1,
            name: "Relay key fob".into(),
        },
    );
    assert_eq!(
        ws.project().element(m1).expect("m1").name(),
        "Relay key fob"
    );
    // Unchanged rename is a no-op.
    assert!(
        Edit::RenameMisuseCase {
            id: m1,
            name: "  Relay key fob  ".into(),
        }
        .to_ops(ws.project(), "mira", 10)
        .expect("noop")
        .is_empty()
    );

    run(
        &mut ws,
        &Edit::SetMisuseCaseDescription {
            id: m1,
            text: "  Amplify LF signal to unlock vehicle. ".into(),
        },
    );
    run(
        &mut ws,
        &Edit::SetMisuseCaseDescription {
            id: m2,
            text: "Inject raw CAN frames via OBD-II.".into(),
        },
    );
    assert_eq!(
        desc_of(ws.project(), m1),
        "Amplify LF signal to unlock vehicle."
    );
    assert_eq!(
        desc_of(ws.project(), m2),
        "Inject raw CAN frames via OBD-II."
    );
    // Unchanged description is a no-op.
    assert!(
        Edit::SetMisuseCaseDescription {
            id: m1,
            text: "Amplify LF signal to unlock vehicle.".into(),
        }
        .to_ops(ws.project(), "mira", 10)
        .expect("noop")
        .is_empty()
    );

    // N:M links: m1 -> {t1, t2}, m2 -> {t1}.
    for (id, threat) in [(m1, t1), (m1, t2), (m2, t1)] {
        run(
            &mut ws,
            &Edit::SetMisuseCaseThreatLink {
                id,
                threat,
                linked: true,
            },
        );
    }
    assert_eq!(linked_threats(ws.project(), m1), BTreeSet::from([t1, t2]));
    assert_eq!(linked_threats(ws.project(), m2), BTreeSet::from([t1]));

    // Already-satisfied link/unlink toggles are no-ops.
    assert!(
        Edit::SetMisuseCaseThreatLink {
            id: m1,
            threat: t1,
            linked: true,
        }
        .to_ops(ws.project(), "mira", 10)
        .expect("noop")
        .is_empty()
    );
    assert!(
        Edit::SetMisuseCaseThreatLink {
            id: m2,
            threat: t2,
            linked: false,
        }
        .to_ops(ws.project(), "mira", 10)
        .expect("noop")
        .is_empty()
    );

    // Unlink a single pair (m1, t1); (m1, t2) and (m2, t1) survive.
    run(
        &mut ws,
        &Edit::SetMisuseCaseThreatLink {
            id: m1,
            threat: t1,
            linked: false,
        },
    );
    assert_eq!(linked_threats(ws.project(), m1), BTreeSet::from([t2]));
    assert_eq!(linked_threats(ws.project(), m2), BTreeSet::from([t1]));
    assert_eq!(
        related(
            ws.project(),
            RelationKey::THREAT_MISUSE_CASES,
            Selection::Threat(t1)
        ),
        vec![Selection::MisuseCase(m2)]
    );
    assert_eq!(
        reverse_related(
            ws.project(),
            RelationKey::THREAT_MISUSE_CASES,
            Selection::MisuseCase(m1)
        ),
        vec![Selection::Threat(t2)]
    );

    // Blank description clears the attribute cleanly.
    run(
        &mut ws,
        &Edit::SetMisuseCaseDescription {
            id: m2,
            text: "   ".into(),
        },
    );
    assert_eq!(desc_of(ws.project(), m2), "");
    assert!(
        ws.project()
            .element(m2)
            .expect("m2")
            .attribute("description")
            .is_none()
    );
}

#[test]
fn undo_redo_of_both_endpoints_removal_restores_exact_digest() {
    let mut ws = workspace();
    let mut recorded = Vec::new();
    let (t1, t2) = seed_asset_and_threats(&mut ws, &mut recorded);
    let m1 = ElementId::new_v7();
    run(
        &mut ws,
        &Edit::AddMisuseCase {
            id: m1,
            name: "Spoofed brake request".into(),
        },
    );
    run(
        &mut ws,
        &Edit::SetMisuseCaseDescription {
            id: m1,
            text: "Attacker replays CAN frame.".into(),
        },
    );
    run(
        &mut ws,
        &Edit::SetMisuseCaseThreatLink {
            id: m1,
            threat: t1,
            linked: true,
        },
    );
    run(
        &mut ws,
        &Edit::SetMisuseCaseThreatLink {
            id: m1,
            threat: t2,
            linked: true,
        },
    );

    // 1. Remove misuse case -> undo -> redo -> undo.
    let before_case_remove = ws.project().snapshot_digest().expect("digest");
    run(&mut ws, &Edit::RemoveMisuseCase { id: m1 });
    assert!(ws.project().element(m1).is_none());

    ws.undo().expect("undo remove misuse case");
    assert_eq!(
        ws.project().snapshot_digest().expect("digest"),
        before_case_remove
    );
    assert_eq!(desc_of(ws.project(), m1), "Attacker replays CAN frame.");
    assert_eq!(linked_threats(ws.project(), m1), BTreeSet::from([t1, t2]));

    ws.redo().expect("redo remove misuse case");
    assert!(ws.project().element(m1).is_none());
    ws.undo().expect("restore misuse case");

    // 2. Remove linked threat -> undo -> redo.
    let before_threat_remove = ws.project().snapshot_digest().expect("digest");
    run(&mut ws, &Edit::RemoveThreat { threat: t1 });
    assert!(ws.project().threat_scenario_idx(&t1).is_none());
    assert_eq!(linked_threats(ws.project(), m1), BTreeSet::from([t2]));

    ws.undo().expect("undo remove threat");
    assert_eq!(
        ws.project().snapshot_digest().expect("digest"),
        before_threat_remove
    );
    assert!(ws.project().threat_scenario_idx(&t1).is_some());
    assert_eq!(linked_threats(ws.project(), m1), BTreeSet::from([t1, t2]));

    ws.redo().expect("redo remove threat");
    assert!(ws.project().threat_scenario_idx(&t1).is_none());
    assert_eq!(linked_threats(ws.project(), m1), BTreeSet::from([t2]));
}

#[test]
fn remove_misuse_case_preserves_external_description_attachment_refusal() {
    let mut ws = workspace();
    let m1 = ElementId::new_v7();
    run(
        &mut ws,
        &Edit::AddMisuseCase {
            id: m1,
            name: "Attached case".into(),
        },
    );
    ws.apply(
        vec![Op::SetDescription {
            target: ElementRef::Element(m1),
            text: "External description".into(),
            provenance: Provenance::human("mira", 11),
        }],
        Origin::Edit,
    )
    .expect("attach external description");

    let ops = Edit::RemoveMisuseCase { id: m1 }
        .to_ops(ws.project(), "mira", 12)
        .expect("builds remove ops");
    assert!(
        ws.apply(ops, Origin::Edit).is_err(),
        "external attachment must block removal"
    );
    assert!(ws.project().element(m1).is_some());
}

#[test]
fn unlinking_threat_tree_leaves_misuse_case_links_intact() {
    let mut ws = workspace();
    let mut recorded = Vec::new();
    let (t1, _t2) = seed_asset_and_threats(&mut ws, &mut recorded);
    let tree = TreeId::new_v7();
    let m1 = ElementId::new_v7();

    run(
        &mut ws,
        &Edit::NewTree {
            id: tree,
            root: "Compromise braking".into(),
            threat: Some(t1),
        },
    );
    run(
        &mut ws,
        &Edit::AddMisuseCase {
            id: m1,
            name: "Inject false deceleration".into(),
        },
    );
    run(
        &mut ws,
        &Edit::SetMisuseCaseThreatLink {
            id: m1,
            threat: t1,
            linked: true,
        },
    );

    let t_idx = ws.project().threat_scenario_idx(&t1).expect("threat");
    assert!(
        ws.project()
            .threat_scenario(t_idx)
            .expect("t")
            .attack_tree()
            .is_some()
    );

    run(
        &mut ws,
        &Edit::SetThreatTree {
            threat: t1,
            tree: None,
        },
    );

    let t_idx = ws.project().threat_scenario_idx(&t1).expect("threat");
    assert!(
        ws.project()
            .threat_scenario(t_idx)
            .expect("t")
            .attack_tree()
            .is_none()
    );
    assert_eq!(linked_threats(ws.project(), m1), BTreeSet::from([t1]));
    assert_eq!(
        related(
            ws.project(),
            RelationKey::THREAT_MISUSE_CASES,
            Selection::Threat(t1)
        ),
        vec![Selection::MisuseCase(m1)]
    );
}

#[test]
fn wrong_kind_stale_and_invalid_inputs_are_refused() {
    let mut ws = workspace();
    let mut recorded = Vec::new();
    let (t1, _) = seed_asset_and_threats(&mut ws, &mut recorded);

    let m1 = ElementId::new_v7();
    run(
        &mut ws,
        &Edit::AddMisuseCase {
            id: m1,
            name: "Live case".into(),
        },
    );
    let term_id = ElementId::new_v7();
    run(
        &mut ws,
        &Edit::AddProjectListRow {
            list: ProjectListKind::Glossary,
            id: term_id,
            name: "TARA".into(),
        },
    );
    let missing_id = ElementId::new_v7();
    let missing_threat = ThreatId::new_v7();

    for bad_id in [term_id, missing_id] {
        assert_eq!(
            refused(
                &ws,
                &Edit::RenameMisuseCase {
                    id: bad_id,
                    name: "New".into(),
                }
            ),
            EditError::Missing
        );
        assert_eq!(
            refused(
                &ws,
                &Edit::SetMisuseCaseDescription {
                    id: bad_id,
                    text: "Desc".into(),
                }
            ),
            EditError::Missing
        );
        assert_eq!(
            refused(&ws, &Edit::RemoveMisuseCase { id: bad_id }),
            EditError::Missing
        );
        assert_eq!(
            refused(
                &ws,
                &Edit::SetMisuseCaseThreatLink {
                    id: bad_id,
                    threat: t1,
                    linked: true,
                }
            ),
            EditError::Missing
        );
    }

    for linked in [true, false] {
        assert_eq!(
            refused(
                &ws,
                &Edit::SetMisuseCaseThreatLink {
                    id: m1,
                    threat: missing_threat,
                    linked,
                }
            ),
            EditError::Missing
        );
    }

    assert_eq!(
        refused(
            &ws,
            &Edit::AddMisuseCase {
                id: ElementId::new_v7(),
                name: "   ".into(),
            }
        ),
        EditError::EmptyName
    );
    assert_eq!(
        refused(
            &ws,
            &Edit::RenameMisuseCase {
                id: m1,
                name: "".into(),
            }
        ),
        EditError::EmptyName
    );
}

#[test]
fn persistence_snapshot_split_files_and_op_codec_replay() {
    let m = methodology();
    let mut ws = Workspace::empty(Arc::clone(&m));
    let mut recorded_ops = Vec::new();
    let (t1, t2) = seed_asset_and_threats(&mut ws, &mut recorded_ops);

    let m1 = ElementId::new_v7();
    let m2 = ElementId::new_v7();
    for edit in [
        Edit::AddMisuseCase {
            id: m1,
            name: "Spoofed key fob".into(),
        },
        Edit::SetMisuseCaseDescription {
            id: m1,
            text: "Relay LF challenge to unlock.".into(),
        },
        Edit::AddMisuseCase {
            id: m2,
            name: "Malicious OTA package".into(),
        },
        Edit::SetMisuseCaseDescription {
            id: m2,
            text: "Flash unsigned firmware image.".into(),
        },
        Edit::SetMisuseCaseThreatLink {
            id: m1,
            threat: t1,
            linked: true,
        },
        Edit::SetMisuseCaseThreatLink {
            id: m1,
            threat: t2,
            linked: true,
        },
        Edit::SetMisuseCaseThreatLink {
            id: m2,
            threat: t2,
            linked: true,
        },
    ] {
        recorded_ops.extend(run(&mut ws, &edit));
    }

    let assert_expected = |project: Project| {
        assert_eq!(project.element_count(ElementKind::MisuseCase), 2);
        let e1 = project.element(m1).expect("m1 present");
        let e2 = project.element(m2).expect("m2 present");
        assert_eq!(e1.kind(), ElementKind::MisuseCase);
        assert_eq!(e2.kind(), ElementKind::MisuseCase);
        assert_eq!(e1.name(), "Spoofed key fob");
        assert_eq!(e2.name(), "Malicious OTA package");
        assert_eq!(desc_of(&project, m1), "Relay LF challenge to unlock.");
        assert_eq!(desc_of(&project, m2), "Flash unsigned firmware image.");
        assert_eq!(linked_threats(&project, m1), BTreeSet::from([t1, t2]));
        assert_eq!(linked_threats(&project, m2), BTreeSet::from([t2]));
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
fn selection_inspector_and_review_target_wiring() {
    let mut ws = workspace();
    let mut recorded = Vec::new();
    let (t1, _) = seed_asset_and_threats(&mut ws, &mut recorded);
    let m1 = ElementId::new_v7();
    run(
        &mut ws,
        &Edit::AddMisuseCase {
            id: m1,
            name: "Spoofed key fob".into(),
        },
    );
    run(
        &mut ws,
        &Edit::SetMisuseCaseDescription {
            id: m1,
            text: "Relay attack description.".into(),
        },
    );
    run(
        &mut ws,
        &Edit::SetMisuseCaseThreatLink {
            id: m1,
            threat: t1,
            linked: true,
        },
    );

    let sel = Selection::MisuseCase(m1);
    assert_eq!(page_of(sel), Page::MisuseCases);
    assert_eq!(selection_visual_id(ws.project(), sel), "MU00");
    assert_eq!(selection_label(ws.project(), sel), "Spoofed key fob");
    assert_eq!(
        target_for_selection(sel),
        ReviewTarget::Element(ElementRef::Element(m1))
    );
    assert_eq!(
        selection_for_target(ReviewTarget::Element(ElementRef::Element(m1))),
        None
    );

    let catalog = Catalog::load(Language::En);
    assert_eq!(
        reverse_relation_label(RelationKey::THREAT_MISUSE_CASES, &catalog),
        catalog.tr("threats")
    );
    let view = inspector_view(&ws, sel, &catalog).expect("inspector view");
    assert_eq!(view.description, "Relay attack description.");
    assert!(
        view.reverse_relations
            .iter()
            .any(|r| r.key == RelationKey::THREAT_MISUSE_CASES && r.chips.len() == 1)
    );
}
