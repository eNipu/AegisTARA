//! Who may add review notes, and what the server records (REV-01, REV-02).

use crate::common;

use std::sync::Arc;

use aegis_model::{AttackTree, GateKind, Node, NodeId, Op, OpCodec, Provenance, TreeId};
use aegis_server::auth::AuthMethod;
use aegis_server::methodologies::Methodologies;
use aegis_server::pb::aegis_server::Aegis;
use aegis_server::{AegisService, FolderStore, MemoryStore, Principal, ProjectStore, Registry, pb};
use common::{METHODOLOGY, add_contract_headers, fast_config};
use tokio_stream::StreamExt;
use tonic::{Code, Request};

/// A request from `who`, speaking the current protocol.
fn by<T>(who: &Principal, message: T) -> Request<T> {
    let mut contract = Request::new(());
    add_contract_headers(&mut contract);
    let mut request = Request::new(message);
    *request.metadata_mut() = contract.metadata().clone();
    request.extensions_mut().insert(who.clone());
    request
}

/// A password user whose rights come from the group of the same name.
fn user(name: &str) -> Principal {
    let mut who = Principal::user(name);
    who.method = AuthMethod::Password;
    who.groups = vec![name.into()];
    who
}

fn note(
    project: &str,
    thread: &str,
    kind: pb::ReviewKind,
    text: &str,
) -> pb::AddReviewEntryRequest {
    pb::AddReviewEntryRequest {
        project_id: project.into(),
        kind: kind.into(),
        thread_id: thread.into(),
        target: "project".into(),
        op_seq: 0,
        text: text.into(),
    }
}

#[tokio::test]
async fn reviewers_and_above_add_notes_without_the_lease_and_viewers_only_read() {
    let registry = Arc::new(Registry::new(
        Arc::new(MemoryStore::new()),
        Arc::new(Methodologies::builtin().expect("builtin")),
        Arc::new(fast_config()),
    ));
    let service = AegisService::new(registry);
    let mut admin = Principal::admin("root");
    admin.method = AuthMethod::Password;
    let project = service
        .create_project(by(
            &admin,
            pb::CreateProjectRequest {
                name: "Brake".into(),
                methodology_key: METHODOLOGY.into(),
            },
        ))
        .await
        .expect("create")
        .into_inner()
        .project
        .expect("summary")
        .project_id;
    for role in [
        "viewer",
        "reviewer",
        "analyst",
        "project_owner",
        "methodology_owner",
    ] {
        service
            .set_membership(by(
                &admin,
                pb::SetMembershipRequest {
                    project_id: project.clone(),
                    member: format!("group:{role}"),
                    role: role.into(),
                },
            ))
            .await
            .expect("membership");
    }
    // Someone else holds the edit lease throughout.
    service
        .acquire_lock(by(
            &user("analyst"),
            pb::LockRequest {
                project_id: project.clone(),
            },
        ))
        .await
        .expect("lease");

    service
        .create_baseline(by(
            &admin,
            pb::CreateBaselineRequest {
                project_id: project.clone(),
                name: "Review baseline".into(),
            },
        ))
        .await
        .expect("baseline");
    let before = review_state(&service, &admin, &project).await;

    let add = |who: Principal, message| {
        let service = &service;
        async move { service.add_review_entry(by(&who, message)).await }
    };
    let mut threads = Vec::new();
    for role in ["reviewer", "analyst", "project_owner", "methodology_owner"] {
        let entry = add(
            user(role),
            note(&project, "", pb::ReviewKind::Note, "Why high?"),
        )
        .await
        .unwrap_or_else(|e| panic!("{role}: {e}"))
        .into_inner();
        assert_eq!(entry.author, role);
        assert_eq!(entry.thread_id, entry.entry_id);
        assert_eq!(entry.created_ms, 1_700_000_000_000);
        threads.push(entry.thread_id);
    }
    for who in ["viewer", "stranger"] {
        let refused = add(user(who), note(&project, "", pb::ReviewKind::Note, "Mine"))
            .await
            .expect_err(who);
        assert_eq!(refused.code(), Code::PermissionDenied, "{who}");
    }
    add(
        user("reviewer"),
        note(&project, &threads[0], pb::ReviewKind::Resolve, ""),
    )
    .await
    .expect("resolve");

    let mut ahead = note(&project, "", pb::ReviewKind::Note, "Later");
    ahead.op_seq = 1;
    for (bad, why) in [
        (ahead, "a sequence that does not exist"),
        (
            note(&project, "", pb::ReviewKind::Unspecified, "x"),
            "no kind",
        ),
        (
            note(&project, "nonsense", pb::ReviewKind::Note, "x"),
            "a bad thread ID",
        ),
        (
            note(&project, "", pb::ReviewKind::Note, ""),
            "an empty note",
        ),
    ] {
        let refused = add(user("reviewer"), bad).await.expect_err(why);
        assert_eq!(refused.code(), Code::InvalidArgument, "{why}");
    }

    let list = |who: Principal| {
        let (service, project) = (&service, project.clone());
        async move {
            service
                .list_review_entries(by(
                    &who,
                    pb::ListReviewEntriesRequest {
                        project_id: project,
                        include_change_status: false,
                    },
                ))
                .await
        }
    };
    let record = list(user("viewer"))
        .await
        .expect("viewer reads")
        .into_inner();
    assert!(record.intact);
    assert!(!record.can_add);
    assert_eq!(record.change_through_seq, None);
    assert!(record.target_last_changed.is_empty());
    assert!(
        list(user("reviewer"))
            .await
            .expect("reviewer reads")
            .into_inner()
            .can_add
    );
    assert_eq!(record.entries.len(), 5);
    assert_eq!(record.entries[4].kind(), pb::ReviewKind::Resolve);
    assert_eq!(
        list(user("stranger")).await.expect_err("stranger").code(),
        Code::PermissionDenied
    );

    let audit = service
        .verify_audit(by(
            &admin,
            pb::VerifyAuditRequest {
                project_id: project.clone(),
            },
        ))
        .await
        .expect("verify")
        .into_inner();
    assert!(audit.intact);
    assert_eq!(audit.first_bad_review_entry, 0);
    let after = review_state(&service, &admin, &project).await;
    assert_eq!(before, after);
    assert_eq!(after.0, 0);
}

async fn review_state(
    service: &AegisService<MemoryStore>,
    who: &Principal,
    project: &str,
) -> (
    u64,
    Vec<u8>,
    pb::GetRisksResponse,
    pb::ListBaselinesResponse,
) {
    let mut stream = service
        .open_project(by(
            who,
            pb::OpenProjectRequest {
                project_id: project.into(),
            },
        ))
        .await
        .expect("open")
        .into_inner();
    let first = stream.next().await.expect("header chunk").expect("chunk");
    let seq = first.header.expect("header").last_seq;
    let mut bytes = first.data.to_vec();
    while let Some(chunk) = stream.next().await {
        bytes.extend_from_slice(&chunk.expect("chunk").data);
    }
    let risks = service
        .get_risks(by(
            who,
            pb::GetRisksRequest {
                project_id: project.into(),
            },
        ))
        .await
        .expect("risks")
        .into_inner();
    let baselines = service
        .list_baselines(by(
            who,
            pb::ListBaselinesRequest {
                project_id: project.into(),
            },
        ))
        .await
        .expect("baselines")
        .into_inner();
    (seq, bytes, risks, baselines)
}

#[tokio::test]
async fn change_positions_survive_compaction_and_folder_restart() {
    let path = std::env::temp_dir().join(format!("aegis-review-{}", uuid::Uuid::now_v7()));
    let store = Arc::new(FolderStore::open(&path).expect("folder"));
    let methodologies = Arc::new(Methodologies::builtin().expect("packs"));
    let config = Arc::new(aegis_server::ServerConfig {
        snapshot_every: 1,
        ..fast_config()
    });
    let registry = Arc::new(Registry::new(
        Arc::clone(&store),
        Arc::clone(&methodologies),
        Arc::clone(&config),
    ));
    let service = AegisService::new(Arc::clone(&registry));
    let who = Principal::user("alice");
    let project = registry
        .create("Brake", METHODOLOGY)
        .await
        .expect("project")
        .id;
    let project_string = project.to_string();
    let lease = service
        .acquire_lock(by(
            &who,
            pb::LockRequest {
                project_id: project_string.clone(),
            },
        ))
        .await
        .expect("lease")
        .into_inner();

    let methodology = common::methodology();
    let fx = common::fixture(&methodology);
    let codec = OpCodec::new(methodology);
    let root = NodeId::new_v7();
    let tree = TreeId::new_v7();
    let add_tree = || Op::AddAttackTree {
        role: Default::default(),
        id: tree,
        tree: AttackTree::new(root, Node::gate(GateKind::Or, "Original")).expect("tree"),
        step_feasibility: vec![],
        provenance: Provenance::human("alice", 50),
    };
    let submit = |base_seq, ops: &[Op]| {
        let request = by(
            &who,
            pb::SubmitOpsRequest {
                project_id: project_string.clone(),
                lock_token: lease.token.clone(),
                base_seq,
                ops: ops
                    .iter()
                    .map(|op| codec.encode(op).expect("encode").into())
                    .collect(),
                company_library_item_ids: Vec::new(),
            },
        );
        let service = &service;
        async move {
            service
                .submit_ops(request)
                .await
                .expect("accepted")
                .into_inner()
                .last_seq
        }
    };
    let initial = submit(0, &[fx.ops[0].clone(), fx.ops[1].clone(), add_tree()]).await;
    assert_eq!(initial, 3);

    let asset_target = format!("asset:{}", fx.asset);
    let damage_target = format!("damage:{}", fx.damage);
    let tree_target = format!("tree:{tree}");
    let node_target = format!("tree_node:{tree}:{root}");
    for target in [
        asset_target.clone(),
        damage_target.clone(),
        format!("attack_tree:{tree}"),
        node_target.clone(),
        "future_target:unknown".into(),
    ] {
        let mut draft = note(&project_string, "", pb::ReviewKind::Note, "Check this");
        draft.op_seq = initial;
        draft.target = target;
        service
            .add_review_entry(by(&who, draft))
            .await
            .expect("note");
    }
    let list_request = || {
        by(
            &who,
            pb::ListReviewEntriesRequest {
                project_id: project_string.clone(),
                include_change_status: true,
            },
        )
    };
    let unchanged = service
        .list_review_entries(list_request())
        .await
        .expect("list")
        .into_inner();
    assert_eq!(unchanged.change_through_seq, Some(initial));
    assert!(unchanged.target_last_changed.is_empty());

    let seq = submit(
        initial,
        &[
            Op::RenameAsset {
                id: fx.asset,
                name: "Changed".into(),
                provenance: Provenance::human("alice", 50),
            },
            Op::RenameTreeNode {
                tree,
                id: root,
                label: "Changed".into(),
                provenance: Provenance::human("alice", 40),
            },
        ],
    )
    .await;
    assert_eq!(seq, 5);
    let changed = service
        .list_review_entries(list_request())
        .await
        .expect("list")
        .into_inner();
    assert_eq!(changed.target_last_changed[&asset_target], 4);
    assert_eq!(changed.target_last_changed[&tree_target], 5);
    assert_eq!(changed.target_last_changed[&node_target], 5);

    let seq = submit(seq, &[Op::RemoveAttackTree { id: tree }]).await;
    assert_eq!(seq, 6);
    let removed = service
        .list_review_entries(list_request())
        .await
        .expect("list")
        .into_inner();
    assert_eq!(removed.target_last_changed[&node_target], 6);

    let seq = submit(
        seq,
        &[
            add_tree(),
            Op::RenameAsset {
                id: fx.asset,
                name: "Brake ECU".into(),
                provenance: Provenance::human("alice", 20),
            },
            Op::SetDescription {
                target: aegis_model::ElementRef::Project,
                text: "Later project notes".into(),
                provenance: Provenance::human("alice", 20),
            },
        ],
    )
    .await;
    assert_eq!(seq, 9);
    let latest = service
        .list_review_entries(list_request())
        .await
        .expect("list")
        .into_inner();
    assert_eq!(latest.change_through_seq, Some(9));
    assert_eq!(latest.target_last_changed.len(), 3);
    assert_eq!(latest.target_last_changed[&asset_target], 8);
    assert_eq!(latest.target_last_changed[&tree_target], 7);
    assert_eq!(latest.target_last_changed[&node_target], 7);
    assert!(!latest.target_last_changed.contains_key(&damage_target));
    assert_eq!(
        store
            .load(project)
            .await
            .expect("load")
            .expect("project")
            .snapshot
            .seq,
        9
    );

    registry.shutdown().await;
    drop(service);
    drop(registry);
    drop(store);
    let reopened = AegisService::new(Arc::new(Registry::new(
        Arc::new(FolderStore::open_existing(&path).expect("restart")),
        methodologies,
        config,
    )));
    let restarted = reopened
        .list_review_entries(list_request())
        .await
        .expect("reopened")
        .into_inner();
    assert_eq!(restarted, latest);
    drop(reopened);
    std::fs::remove_dir_all(path).expect("remove test folder");
}
