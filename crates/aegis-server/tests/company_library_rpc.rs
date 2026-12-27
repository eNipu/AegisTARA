//! Authenticated company catalog lifecycle through the RPC handlers.

use crate::common;

use std::sync::Arc;

use aegis_model::library::LibraryPack;
use aegis_model::library::company::{MAX_COMPANY_ITEM_BYTES, MAX_COMPANY_ITEMS};
use aegis_model::{
    AssetId, AttackTree, ElementRef, GateKind, Node, NodeId, Op, OpCodec, Provenance, TreeId,
};
use aegis_server::auth::AuthMethod;
use aegis_server::methodologies::Methodologies;
use aegis_server::pb::CompanyLibraryState::{Approved, Deprecated, Draft};
use aegis_server::pb::aegis_server::Aegis;
use aegis_server::{AegisService, MemoryStore, Principal, ProjectStore, Registry, pb};
use bytes::Bytes;
use common::{METHODOLOGY, add_contract_headers, fast_config, methodology};
use serde_json::json;
use tonic::{Code, Request, Status};
use uuid::Uuid;

struct Catalog {
    service: AegisService<MemoryStore>,
    store: Arc<MemoryStore>,
    admin: Principal,
    source: String,
    other: String,
}

fn by<T>(who: &Principal, message: T) -> Request<T> {
    let mut contract = Request::new(());
    add_contract_headers(&mut contract);
    let mut request = as_caller(Some(who), message);
    *request.metadata_mut() = contract.metadata().clone();
    request
}

fn as_caller<T>(who: Option<&Principal>, message: T) -> Request<T> {
    let mut request = Request::new(message);
    if let Some(who) = who {
        request.extensions_mut().insert(who.clone());
    }
    request
}

fn user(name: &str) -> Principal {
    let mut who = Principal::user(name);
    who.method = AuthMethod::Password;
    who
}

fn draft(project: &str) -> pb::CreateCompanyLibraryDraftRequest {
    pb::CreateCompanyLibraryDraftRequest {
        project_id: project.into(),
        item_json: json!({
            "id": "client-chosen",
            "kind": "leaf",
            "name": "Reusable step",
            "facets": {"interface": ["CAN", "Ethernet"]},
            "tree": {"label": "Reusable step"}
        })
        .to_string()
        .into(),
        attribution: "Internal test notes".into(),
        confirm_internal_sharing: true,
    }
}

fn get(project: &str, item: &str) -> pb::GetCompanyLibraryItemRequest {
    pb::GetCompanyLibraryItemRequest {
        project_id: project.into(),
        item_id: item.into(),
    }
}

fn transition(
    project: &str,
    item: &str,
    state: pb::CompanyLibraryState,
) -> pb::SetCompanyLibraryStateRequest {
    pb::SetCompanyLibraryStateRequest {
        project_id: project.into(),
        item_id: item.into(),
        state: state.into(),
    }
}

async fn project(service: &AegisService<MemoryStore>, admin: &Principal, name: &str) -> String {
    service
        .create_project(by(
            admin,
            pb::CreateProjectRequest {
                name: name.into(),
                methodology_key: METHODOLOGY.into(),
            },
        ))
        .await
        .expect("create project")
        .into_inner()
        .project
        .expect("project")
        .project_id
}

impl Catalog {
    async fn new() -> Self {
        let store = Arc::new(MemoryStore::new());
        let service = AegisService::new(Arc::new(Registry::new(
            Arc::clone(&store),
            Arc::new(Methodologies::builtin().expect("builtin")),
            Arc::new(fast_config()),
        )));
        let mut admin = user("root");
        admin.admin = true;
        let source = project(&service, &admin, "Source").await;
        let other = project(&service, &admin, "Other").await;
        Self {
            service,
            store,
            admin,
            source,
            other,
        }
    }

    async fn grant(&self, project: &str, member: &str, role: &str) {
        self.service
            .set_membership(by(
                &self.admin,
                pb::SetMembershipRequest {
                    project_id: project.into(),
                    member: member.into(),
                    role: role.into(),
                },
            ))
            .await
            .expect("grant membership");
    }

    async fn revoke(&self, member: &str) {
        self.service
            .remove_membership(by(
                &self.admin,
                pb::RemoveMembershipRequest {
                    project_id: self.source.clone(),
                    member: member.into(),
                },
            ))
            .await
            .expect("revoke membership");
    }

    async fn list(&self, who: &Principal, project: &str) -> Vec<pb::CompanyLibrarySummary> {
        self.service
            .list_company_library(by(
                who,
                pb::ListCompanyLibraryRequest {
                    project_id: project.into(),
                },
            ))
            .await
            .expect("list")
            .into_inner()
            .items
    }

    async fn create(&self, who: &Principal) -> pb::CompanyLibrarySummary {
        self.service
            .create_company_library_draft(by(who, draft(&self.source)))
            .await
            .expect("create draft")
            .into_inner()
    }
}

#[tokio::test]
async fn lifecycle_requires_authentication_and_current_project_access() {
    let c = Catalog::new().await;
    let service = &c.service;
    let list = pb::ListCompanyLibraryRequest {
        project_id: c.source.clone(),
    };
    let id = Uuid::new_v4().to_string();
    let guest = user("guest");
    for (who, code) in [
        (None, Code::Unauthenticated),
        (Some(&guest), Code::PermissionDenied),
    ] {
        let req = as_caller(who, list.clone());
        assert_eq!(
            service
                .list_company_library(req)
                .await
                .expect_err("list denied")
                .code(),
            code
        );
        let req = as_caller(who, get(&c.source, &id));
        assert_eq!(
            service
                .get_company_library_item(req)
                .await
                .expect_err("get denied")
                .code(),
            code
        );
        let req = as_caller(who, draft(&c.source));
        assert_eq!(
            service
                .create_company_library_draft(req)
                .await
                .expect_err("create denied")
                .code(),
            code
        );
        let req = as_caller(who, transition(&c.source, &id, Approved));
        assert_eq!(
            service
                .set_company_library_state(req)
                .await
                .expect_err("transition denied")
                .code(),
            code
        );
    }
    c.grant(&c.source, "local:guest", "viewer").await;
    assert_eq!(
        service
            .create_company_library_draft(by(&guest, draft(&c.source)))
            .await
            .expect_err("viewer cannot create")
            .code(),
        Code::PermissionDenied
    );
}

#[tokio::test]
async fn lifecycle_visibility_and_transitions_follow_source_grants() {
    let c = Catalog::new().await;
    let service = &c.service;
    let author = user("author");
    let owner = user("owner");
    let reader = user("reader");
    let project_admin = user("project-admin");
    let development = Principal::user("dev");
    let mut group_owner = Principal::user("sso-owner");
    group_owner.method = AuthMethod::Oidc;
    group_owner.issuer = Some("https://id.example".into());
    group_owner.groups = vec!["curators".into()];
    let mut same_subject = group_owner.clone();
    same_subject.subject = author.subject.clone();
    same_subject.groups.clear();

    c.grant(&c.source, "local:author", "analyst").await;
    c.grant(&c.source, "local:owner", "methodology_owner").await;
    c.grant(&c.source, "group:curators", "methodology_owner")
        .await;
    c.grant(&c.source, "local:project-admin", "admin").await;
    c.grant(&c.source, &same_subject.qualified_member_key(), "viewer")
        .await;
    for member in [
        "local:author",
        "local:reader",
        "local:owner",
        "local:project-admin",
        "group:curators",
    ] {
        c.grant(&c.other, member, "viewer").await;
    }
    c.grant(
        &c.other,
        &same_subject.qualified_member_key(),
        "methodology_owner",
    )
    .await;

    let draft = c.create(&author).await;
    let id = &draft.item_id;
    let duplicate = c.create(&author).await;
    assert_eq!(draft.name, duplicate.name);
    assert_ne!(id, &duplicate.item_id);
    assert_ne!(id, "client-chosen");
    assert_eq!(draft.state, i32::from(Draft));
    assert_eq!(draft.uses, 0);
    assert_eq!(draft.kind, "leaf");
    assert!(!draft.can_transition);
    assert_eq!(
        draft
            .facets
            .iter()
            .map(|f| (f.facet.as_str(), f.value.as_str()))
            .collect::<Vec<_>>(),
        [("interface", "CAN"), ("interface", "Ethernet")]
    );
    let stored = c
        .store
        .get_company_item(id.parse().expect("server UUID"))
        .await
        .expect("store")
        .expect("item");
    assert_eq!(stored.summary.author, author.qualified_member_key());

    let missing = Uuid::new_v4().to_string();
    for who in [
        &reader,
        &project_admin,
        &c.admin,
        &development,
        &same_subject,
    ] {
        assert!(c.list(who, &c.other).await.is_empty());
        let hidden = service
            .get_company_library_item(by(who, get(&c.other, id)))
            .await
            .expect_err("hidden draft");
        let absent = service
            .get_company_library_item(by(who, get(&c.other, &missing)))
            .await
            .expect_err("unknown item");
        assert_eq!(hidden.code(), Code::NotFound);
        assert_eq!(hidden.message(), absent.message());
        assert_eq!(
            service
                .set_company_library_state(by(who, transition(&c.other, id, Approved)))
                .await
                .expect_err("hidden transition")
                .code(),
            Code::NotFound
        );
    }
    let response = service
        .get_company_library_item(by(&author, get(&c.other, id)))
        .await
        .expect("author can read")
        .into_inner();
    assert_eq!(response.item.as_ref(), Some(&draft));
    let pack = LibraryPack::from_bytes(&response.pack).expect("one-item pack");
    assert_eq!(pack.items().len(), 1);
    assert_eq!(&pack.items()[0].id, id);
    assert_eq!(pack.sources(), "Internal test notes");
    for who in [&owner, &group_owner] {
        let items = c.list(who, &c.other).await;
        assert_eq!(items.len(), 2);
        assert!(items.iter().all(|item| item.can_transition));
    }
    assert_eq!(
        service
            .set_company_library_state(by(&author, transition(&c.other, id, Approved)))
            .await
            .expect_err("author needs exact role")
            .code(),
        Code::PermissionDenied
    );
    c.revoke("local:author").await;
    assert!(c.list(&author, &c.other).await.is_empty());
    let mut incompatible = by(&owner, transition(&c.other, id, Approved));
    incompatible
        .metadata_mut()
        .insert(pb::ENGINE_SEMANTICS_HEADER, "0".parse().expect("header"));
    assert_eq!(
        service
            .set_company_library_state(incompatible)
            .await
            .expect_err("incompatible transition")
            .code(),
        Code::FailedPrecondition
    );
    assert_eq!(
        service
            .set_company_library_state(by(&owner, transition(&c.other, id, Draft)))
            .await
            .expect_err("draft is not a transition target")
            .code(),
        Code::InvalidArgument
    );
    assert_eq!(
        service
            .set_company_library_state(by(&owner, transition(&c.other, id, Deprecated)))
            .await
            .expect_err("cannot skip approval")
            .code(),
        Code::FailedPrecondition
    );
    let approved = service
        .set_company_library_state(by(&owner, transition(&c.other, id, Approved)))
        .await
        .expect("direct grant approves")
        .into_inner();
    assert_eq!(approved.state, i32::from(Approved));
    assert!(approved.can_transition);
    let public = service
        .get_company_library_item(by(&reader, get(&c.other, id)))
        .await
        .expect("approved item is visible across projects")
        .into_inner();
    assert_eq!(
        public.item.expect("item summary").state,
        i32::from(Approved)
    );
    assert_eq!(public.pack, response.pack);
    assert_eq!(
        service
            .set_company_library_state(by(&owner, transition(&c.other, id, Approved)))
            .await
            .expect_err("stale approval")
            .code(),
        Code::FailedPrecondition
    );

    c.revoke("local:owner").await;
    for who in [
        &owner,
        &reader,
        &project_admin,
        &c.admin,
        &development,
        &same_subject,
        &author,
    ] {
        let items = c.list(who, &c.other).await;
        assert_eq!(items.len(), 1);
        assert_eq!(&items[0].item_id, id);
        assert_eq!(items[0].state, i32::from(Approved));
        assert!(!items[0].can_transition);
        assert_eq!(
            service
                .set_company_library_state(by(who, transition(&c.other, id, Deprecated)))
                .await
                .expect_err("no source owner grant")
                .code(),
            Code::PermissionDenied
        );
    }
    let deprecated = service
        .set_company_library_state(by(&group_owner, transition(&c.other, id, Deprecated)))
        .await
        .expect("verified group grant deprecates")
        .into_inner();
    assert_eq!(deprecated.state, i32::from(Deprecated));
    assert!(!deprecated.can_transition);
    assert_eq!(
        c.list(&reader, &c.other).await.as_slice(),
        std::slice::from_ref(&deprecated)
    );
    let retired = service
        .get_company_library_item(by(&reader, get(&c.other, id)))
        .await
        .expect("deprecated item is visible across projects")
        .into_inner();
    assert_eq!(retired.item, Some(deprecated));
    assert_eq!(
        service
            .set_company_library_state(by(&group_owner, transition(&c.other, id, Approved)))
            .await
            .expect_err("cannot restore")
            .code(),
        Code::FailedPrecondition
    );
}

fn invalid_input(status: Status, field: &str) {
    assert_eq!(status.code(), Code::InvalidArgument);
    assert!(status.message().contains(field), "{status}");
}

#[tokio::test]
async fn lifecycle_validates_consent_payload_and_catalog_capacity() {
    let c = Catalog::new().await;
    let valid = draft(&c.source);
    let mut oversized = valid.item_json.to_vec();
    oversized.resize(MAX_COMPANY_ITEM_BYTES + 1, b' ');
    let mut spoofed: serde_json::Value = serde_json::from_slice(&valid.item_json).expect("fixture");
    spoofed["uses"] = json!(42);
    let mut invalid: serde_json::Value = serde_json::from_slice(&valid.item_json).expect("fixture");
    invalid["facets"]["interface"] = json!(["a", "b", "c", "d", "e", "f", "g", "h", "i"]);
    for (request, field) in [
        (
            pb::CreateCompanyLibraryDraftRequest {
                confirm_internal_sharing: false,
                ..valid.clone()
            },
            "confirm_internal_sharing",
        ),
        (
            pb::CreateCompanyLibraryDraftRequest {
                attribution: "a".repeat(2_001),
                ..valid.clone()
            },
            "attribution is too long",
        ),
        (
            pb::CreateCompanyLibraryDraftRequest {
                attribution: "a".repeat(8_001),
                ..valid.clone()
            },
            "attribution is too long",
        ),
        (
            pb::CreateCompanyLibraryDraftRequest {
                item_json: oversized.into(),
                ..valid.clone()
            },
            "item_json exceeds",
        ),
        (
            pb::CreateCompanyLibraryDraftRequest {
                item_json: Bytes::from_static(b"{"),
                ..valid.clone()
            },
            "malformed company item JSON",
        ),
        (
            pb::CreateCompanyLibraryDraftRequest {
                item_json: spoofed.to_string().into(),
                ..valid.clone()
            },
            "malformed company item JSON",
        ),
        (
            pb::CreateCompanyLibraryDraftRequest {
                item_json: invalid.to_string().into(),
                ..valid.clone()
            },
            "invalid company library item",
        ),
    ] {
        invalid_input(
            c.service
                .create_company_library_draft(by(&c.admin, request))
                .await
                .expect_err("draft rejected"),
            field,
        );
    }
    assert!(c.list(&c.admin, &c.source).await.is_empty());

    let mut request = by(&c.admin, valid);
    request
        .metadata_mut()
        .insert(pb::ENGINE_SEMANTICS_HEADER, "0".parse().expect("header"));
    assert_eq!(
        c.service
            .create_company_library_draft(request)
            .await
            .expect_err("incompatible write")
            .code(),
        Code::FailedPrecondition
    );

    for _ in 0..MAX_COMPANY_ITEMS {
        c.create(&c.admin).await;
    }
    assert_eq!(c.list(&c.admin, &c.source).await.len(), MAX_COMPANY_ITEMS);
    assert_eq!(
        c.service
            .create_company_library_draft(by(&c.admin, draft(&c.source)))
            .await
            .expect_err("catalog full")
            .code(),
        Code::ResourceExhausted
    );
}

fn origin_note(item_id: &str) -> String {
    format!(
        "Copied from library \"Company library\" (company-library 1, item {item_id}), license Company internal."
    )
}

fn new_tree_insert(item_id: &str) -> (TreeId, NodeId, Vec<Op>) {
    let tree = TreeId::new_v7();
    let root = NodeId::new_v7();
    let ops = vec![
        Op::AddAttackTree {
            role: Default::default(),
            id: tree,
            tree: AttackTree::new(root, Node::gate(GateKind::Or, "Goal")).expect("tree"),
            step_feasibility: vec![],
            provenance: Provenance::catalog("editor", 1),
        },
        Op::SetDescription {
            target: ElementRef::Tree(tree),
            text: origin_note(item_id).into(),
            provenance: Provenance::human("editor", 1),
        },
    ];
    (tree, root, ops)
}

fn encode_ops(codec: &OpCodec, ops: &[Op]) -> Vec<Bytes> {
    ops.iter()
        .map(|op| codec.encode(op).expect("encode").into())
        .collect()
}

async fn lock_project(c: &Catalog, who: &Principal, project: &str) -> String {
    c.service
        .acquire_lock(by(
            who,
            pb::LockRequest {
                project_id: project.into(),
            },
        ))
        .await
        .expect("lock")
        .into_inner()
        .token
}

async fn project_seq(c: &Catalog, who: &Principal, project: &str) -> u64 {
    c.service
        .get_project_status(by(
            who,
            pb::GetProjectStatusRequest {
                project_id: project.into(),
            },
        ))
        .await
        .expect("status")
        .into_inner()
        .last_seq
}

async fn item_uses(c: &Catalog, item_id: &str) -> u64 {
    c.store
        .get_company_item(item_id.parse().expect("uuid"))
        .await
        .expect("get")
        .expect("present")
        .summary
        .uses
}

async fn setup_usage() -> (Catalog, Principal, Principal, OpCodec) {
    let c = Catalog::new().await;
    let owner = user("owner");
    let editor = user("editor");
    c.grant(&c.source, "local:owner", "methodology_owner").await;
    c.grant(&c.other, "local:editor", "analyst").await;
    let codec = OpCodec::new(methodology());
    (c, owner, editor, codec)
}

async fn create_approved(c: &Catalog, owner: &Principal) -> String {
    let id = c.create(&c.admin).await.item_id;
    c.service
        .set_company_library_state(by(owner, transition(&c.source, &id, Approved)))
        .await
        .expect("approve");
    id
}

#[tokio::test]
async fn usage_counts_independent_commits_retries_and_ordinary_submits() {
    let (c, owner, editor, codec) = setup_usage().await;
    let item_a = create_approved(&c, &owner).await;
    let item_b = create_approved(&c, &owner).await;
    let token = lock_project(&c, &editor, &c.other).await;

    // First committed insert of item A.
    let (tree_a, root_a, ops_a) = new_tree_insert(&item_a);
    let raw_a = encode_ops(&codec, &ops_a);
    let req_a = pb::SubmitOpsRequest {
        project_id: c.other.clone(),
        lock_token: token.clone(),
        base_seq: 0,
        ops: raw_a.clone(),
        company_library_item_ids: vec![item_a.clone()],
    };
    let seq1 = c
        .service
        .submit_ops(by(&editor, req_a.clone()))
        .await
        .expect("commit a")
        .into_inner()
        .last_seq;
    assert_eq!(seq1, 2);
    assert_eq!(item_uses(&c, &item_a).await, 1);
    assert_eq!(item_uses(&c, &item_b).await, 0);

    // Retry of the exact same bytes after a lost response must not recount.
    let retry_seq = c
        .service
        .submit_ops(by(&editor, req_a))
        .await
        .expect("retry exact")
        .into_inner()
        .last_seq;
    assert_eq!(retry_seq, seq1);
    assert_eq!(item_uses(&c, &item_a).await, 1);
    assert_eq!(item_uses(&c, &item_b).await, 0);

    // Retrying already-committed op bytes with different or empty metadata
    // must never apply a different tally.
    for ids in [vec![item_b.clone()], Vec::new()] {
        let reconciled = c
            .service
            .submit_ops(by(
                &editor,
                pb::SubmitOpsRequest {
                    project_id: c.other.clone(),
                    lock_token: token.clone(),
                    base_seq: 0,
                    ops: raw_a.clone(),
                    company_library_item_ids: ids,
                },
            ))
            .await
            .expect("reconcile")
            .into_inner()
            .last_seq;
        assert_eq!(reconciled, seq1);
    }
    assert_eq!(item_uses(&c, &item_a).await, 1);
    assert_eq!(item_uses(&c, &item_b).await, 0);

    // Second commit: independent item B plus two inserts of item A (one as a
    // node insert appending a newest origin line to an existing description).
    let (_, _, mut batch) = new_tree_insert(&item_b);
    let (_, _, ops_a2) = new_tree_insert(&item_a);
    batch.extend(ops_a2);
    batch.push(Op::AddTreeNode {
        tree: tree_a,
        parent: root_a,
        id: NodeId::new_v7(),
        node: Node::step("Copied step"),
        index: 1,
        position: 0,
        provenance: Provenance::catalog("editor", 2),
    });
    batch.push(Op::SetDescription {
        target: ElementRef::Tree(tree_a),
        text: format!("{}\n{}", origin_note(&item_a), origin_note(&item_a)).into(),
        provenance: Provenance::human("editor", 2),
    });
    let seq2 = c
        .service
        .submit_ops(by(
            &editor,
            pb::SubmitOpsRequest {
                project_id: c.other.clone(),
                lock_token: token.clone(),
                base_seq: seq1,
                ops: encode_ops(&codec, &batch),
                company_library_item_ids: vec![item_b.clone(), item_a.clone(), item_a.clone()],
            },
        ))
        .await
        .expect("commit batch")
        .into_inner()
        .last_seq;
    assert_eq!(seq2, seq1 + 6);
    assert_eq!(item_uses(&c, &item_a).await, 3);
    assert_eq!(item_uses(&c, &item_b).await, 1);

    // Ordinary submit with empty company_library_item_ids does not touch counts.
    let (_, _, ordinary_ops) = new_tree_insert(&item_b);
    let seq3 = c
        .service
        .submit_ops(by(
            &editor,
            pb::SubmitOpsRequest {
                project_id: c.other.clone(),
                lock_token: token,
                base_seq: seq2,
                ops: encode_ops(&codec, &ordinary_ops),
                company_library_item_ids: Vec::new(),
            },
        ))
        .await
        .expect("ordinary submit")
        .into_inner()
        .last_seq;
    assert_eq!(seq3, seq2 + 2);
    assert_eq!(item_uses(&c, &item_a).await, 3);
    assert_eq!(item_uses(&c, &item_b).await, 1);

    let listed = c.list(&editor, &c.other).await;
    let listed_a = listed.iter().find(|i| i.item_id == item_a).expect("a");
    let listed_b = listed.iter().find(|i| i.item_id == item_b).expect("b");
    assert_eq!(listed_a.uses, 3);
    assert_eq!(listed_b.uses, 1);
}

#[tokio::test]
async fn usage_rejects_malformed_attribution_without_counting() {
    let (c, owner, editor, codec) = setup_usage().await;
    let item_a = create_approved(&c, &owner).await;
    let token = lock_project(&c, &editor, &c.other).await;

    // Seed one existing tree so we can test description edits without adds.
    let existing_tree = TreeId::new_v7();
    let existing_root = NodeId::new_v7();
    let base_seq = c
        .service
        .submit_ops(by(
            &editor,
            pb::SubmitOpsRequest {
                project_id: c.other.clone(),
                lock_token: token.clone(),
                base_seq: 0,
                ops: encode_ops(
                    &codec,
                    &[Op::AddAttackTree {
                        role: Default::default(),
                        id: existing_tree,
                        tree: AttackTree::new(existing_root, Node::gate(GateKind::Or, "Existing"))
                            .expect("tree"),
                        step_feasibility: vec![],
                        provenance: Provenance::human("editor", 1),
                    }],
                ),
                company_library_item_ids: Vec::new(),
            },
        ))
        .await
        .expect("seed tree")
        .into_inner()
        .last_seq;
    assert_eq!(base_seq, 1);

    // Over 32 IDs (33 valid inserts).
    let mut over_cap_ops = Vec::new();
    let mut over_cap_ids = Vec::new();
    for _ in 0..33 {
        let (_, _, ops) = new_tree_insert(&item_a);
        over_cap_ops.extend(ops);
        over_cap_ids.push(item_a.clone());
    }

    // Valid single insert ops reused for ID-format and count guards.
    let (_, _, one_insert) = new_tree_insert(&item_a);

    // Description on a non-tree target (Project) after an AddAttackTree.
    let non_tree_target = vec![
        one_insert[0].clone(),
        Op::SetDescription {
            target: ElementRef::Project,
            text: origin_note(&item_a).into(),
            provenance: Provenance::human("editor", 2),
        },
    ];

    // Tree description without any preceding tree/node add in the batch.
    let no_preceding_add = vec![Op::SetDescription {
        target: ElementRef::Tree(existing_tree),
        text: origin_note(&item_a).into(),
        provenance: Provenance::human("editor", 2),
    }];

    // Description before the node add on the same tree.
    let add_after_description = vec![
        Op::SetDescription {
            target: ElementRef::Tree(existing_tree),
            text: origin_note(&item_a).into(),
            provenance: Provenance::human("editor", 2),
        },
        Op::AddTreeNode {
            tree: existing_tree,
            parent: existing_root,
            id: NodeId::new_v7(),
            node: Node::step("Late step"),
            index: 1,
            position: 0,
            provenance: Provenance::catalog("editor", 2),
        },
    ];

    // Origin line is not the newest line.
    let stale_origin_line = vec![
        one_insert[0].clone(),
        Op::SetDescription {
            target: match &one_insert[1] {
                Op::SetDescription { target, .. } => *target,
                _ => unreachable!(),
            },
            text: format!("{}\nManual follow-up line", origin_note(&item_a)).into(),
            provenance: Provenance::human("editor", 2),
        },
    ];

    // Wrong pack ID in the origin note.
    let wrong_pack = vec![
        one_insert[0].clone(),
        Op::SetDescription {
            target: match &one_insert[1] {
                Op::SetDescription { target, .. } => *target,
                _ => unreachable!(),
            },
            text: format!("Copied from library \"Demo\" (demo 1, item {item_a}), license MIT.")
                .into(),
            provenance: Provenance::human("editor", 2),
        },
    ];

    // Mismatched item UUID in the origin note.
    let other_uuid = Uuid::new_v4().to_string();
    let (_, _, wrong_item_ops) = new_tree_insert(&other_uuid);

    let cases: Vec<(&str, Vec<Op>, Vec<String>)> = vec![
        ("over 32 IDs", over_cap_ops, over_cap_ids),
        (
            "uppercase UUID",
            one_insert.clone(),
            vec![item_a.to_ascii_uppercase()],
        ),
        (
            "hyphenless UUID",
            one_insert.clone(),
            vec![item_a.replace('-', "")],
        ),
        ("non-UUID", one_insert.clone(), vec!["not-a-uuid".into()]),
        ("uses without ops", Vec::new(), vec![item_a.clone()]),
        (
            "more uses than ops",
            vec![one_insert[0].clone()],
            vec![item_a.clone(), item_a.clone()],
        ),
        (
            "duplicate use with one description",
            one_insert,
            vec![item_a.clone(), item_a.clone()],
        ),
        (
            "non-tree description",
            non_tree_target,
            vec![item_a.clone()],
        ),
        (
            "description without preceding add",
            no_preceding_add,
            vec![item_a.clone()],
        ),
        (
            "add after description",
            add_after_description,
            vec![item_a.clone()],
        ),
        (
            "origin line not newest",
            stale_origin_line,
            vec![item_a.clone()],
        ),
        ("wrong pack", wrong_pack, vec![item_a.clone()]),
        ("wrong item uuid", wrong_item_ops, vec![item_a.clone()]),
    ];

    for (label, ops, ids) in cases {
        let err = c
            .service
            .submit_ops(by(
                &editor,
                pb::SubmitOpsRequest {
                    project_id: c.other.clone(),
                    lock_token: token.clone(),
                    base_seq,
                    ops: encode_ops(&codec, &ops),
                    company_library_item_ids: ids,
                },
            ))
            .await
            .expect_err(label);
        assert_eq!(err.code(), Code::InvalidArgument, "{label}: {err}");
        assert_eq!(
            project_seq(&c, &editor, &c.other).await,
            base_seq,
            "{label}"
        );
        assert_eq!(item_uses(&c, &item_a).await, 0, "{label}");
    }
}

#[tokio::test]
async fn usage_rejects_unavailable_items_and_prevents_partial_counts() {
    let (c, owner, editor, codec) = setup_usage().await;
    let approved = create_approved(&c, &owner).await;
    let draft_item = c.create(&c.admin).await.item_id;
    let deprecated_item = create_approved(&c, &owner).await;
    c.service
        .set_company_library_state(by(
            &owner,
            transition(&c.source, &deprecated_item, Deprecated),
        ))
        .await
        .expect("deprecate");
    let missing_id = Uuid::new_v4().to_string();
    let token = lock_project(&c, &editor, &c.other).await;

    for (label, id) in [
        ("draft", &draft_item),
        ("deprecated", &deprecated_item),
        ("missing", &missing_id),
    ] {
        let (_, _, ops) = new_tree_insert(id);
        let err = c
            .service
            .submit_ops(by(
                &editor,
                pb::SubmitOpsRequest {
                    project_id: c.other.clone(),
                    lock_token: token.clone(),
                    base_seq: 0,
                    ops: encode_ops(&codec, &ops),
                    company_library_item_ids: vec![id.clone()],
                },
            ))
            .await
            .expect_err(label);
        assert_eq!(err.code(), Code::FailedPrecondition, "{label}: {err}");
        assert_eq!(project_seq(&c, &editor, &c.other).await, 0, "{label}");
    }

    // Batch with one approved item and one unavailable item must leave no
    // partial counts, roll back project ops, and never publish/deprecate items.
    for (label, bad_id) in [
        ("approved + deprecated", &deprecated_item),
        ("approved + draft", &draft_item),
    ] {
        let (_, _, mut ops) = new_tree_insert(&approved);
        let (_, _, bad_ops) = new_tree_insert(bad_id);
        ops.extend(bad_ops);
        let err = c
            .service
            .submit_ops(by(
                &editor,
                pb::SubmitOpsRequest {
                    project_id: c.other.clone(),
                    lock_token: token.clone(),
                    base_seq: 0,
                    ops: encode_ops(&codec, &ops),
                    company_library_item_ids: vec![approved.clone(), bad_id.clone()],
                },
            ))
            .await
            .expect_err(label);
        assert_eq!(err.code(), Code::FailedPrecondition, "{label}: {err}");
        assert_eq!(project_seq(&c, &editor, &c.other).await, 0, "{label}");
        assert_eq!(item_uses(&c, &approved).await, 0, "{label}");
    }

    let draft_stored = c
        .store
        .get_company_item(draft_item.parse().expect("uuid"))
        .await
        .expect("get")
        .expect("present");
    assert_eq!(
        draft_stored.summary.state,
        aegis_server::store::company_library::CompanyState::Draft
    );
    assert_eq!(draft_stored.summary.uses, 0);

    let deprecated_stored = c
        .store
        .get_company_item(deprecated_item.parse().expect("uuid"))
        .await
        .expect("get")
        .expect("present");
    assert_eq!(
        deprecated_stored.summary.state,
        aegis_server::store::company_library::CompanyState::Deprecated
    );
    assert_eq!(deprecated_stored.summary.uses, 0);

    // Actor remains healthy after rollbacks and accepts a valid commit.
    let (_, _, ok_ops) = new_tree_insert(&approved);
    let seq = c
        .service
        .submit_ops(by(
            &editor,
            pb::SubmitOpsRequest {
                project_id: c.other.clone(),
                lock_token: token,
                base_seq: 0,
                ops: encode_ops(&codec, &ok_ops),
                company_library_item_ids: vec![approved.clone()],
            },
        ))
        .await
        .expect("valid commit after rollback")
        .into_inner()
        .last_seq;
    assert_eq!(seq, 2);
    assert_eq!(item_uses(&c, &approved).await, 1);
}

#[tokio::test]
async fn usage_rejects_invalid_edits_stale_leases_and_unauthorized_callers() {
    let (c, owner, editor, codec) = setup_usage().await;
    let viewer = user("viewer");
    c.grant(&c.other, "local:viewer", "viewer").await;
    let item_a = create_approved(&c, &owner).await;
    let token = lock_project(&c, &editor, &c.other).await;

    // Unauthorized caller cannot submit or count.
    let (_, _, valid_ops) = new_tree_insert(&item_a);
    let err = c
        .service
        .submit_ops(by(
            &viewer,
            pb::SubmitOpsRequest {
                project_id: c.other.clone(),
                lock_token: token.clone(),
                base_seq: 0,
                ops: encode_ops(&codec, &valid_ops),
                company_library_item_ids: vec![item_a.clone()],
            },
        ))
        .await
        .expect_err("viewer denied");
    assert_eq!(err.code(), Code::PermissionDenied);
    assert_eq!(project_seq(&c, &editor, &c.other).await, 0);
    assert_eq!(item_uses(&c, &item_a).await, 0);

    // Invalid lock token is rejected without counting.
    let err = c
        .service
        .submit_ops(by(
            &editor,
            pb::SubmitOpsRequest {
                project_id: c.other.clone(),
                lock_token: "wrong-token".into(),
                base_seq: 0,
                ops: encode_ops(&codec, &valid_ops),
                company_library_item_ids: vec![item_a.clone()],
            },
        ))
        .await
        .expect_err("bad token");
    assert_eq!(err.code(), Code::FailedPrecondition);
    assert_eq!(project_seq(&c, &editor, &c.other).await, 0);
    assert_eq!(item_uses(&c, &item_a).await, 0);

    // Invalid model edit in the batch rolls back and does not count.
    let (_, _, mut broken_batch) = new_tree_insert(&item_a);
    broken_batch.push(Op::RenameAsset {
        id: AssetId::new_v7(),
        name: "Missing".into(),
        provenance: Provenance::human("editor", 1),
    });
    let err = c
        .service
        .submit_ops(by(
            &editor,
            pb::SubmitOpsRequest {
                project_id: c.other.clone(),
                lock_token: token.clone(),
                base_seq: 0,
                ops: encode_ops(&codec, &broken_batch),
                company_library_item_ids: vec![item_a.clone()],
            },
        ))
        .await
        .expect_err("rejected op");
    assert_eq!(err.code(), Code::InvalidArgument);
    assert_eq!(project_seq(&c, &editor, &c.other).await, 0);
    assert_eq!(item_uses(&c, &item_a).await, 0);

    // Advance sequence with an ordinary op, then test stale base_seq.
    let seq = c
        .service
        .submit_ops(by(
            &editor,
            pb::SubmitOpsRequest {
                project_id: c.other.clone(),
                lock_token: token.clone(),
                base_seq: 0,
                ops: encode_ops(
                    &codec,
                    &[Op::AddAttackTree {
                        role: Default::default(),
                        id: TreeId::new_v7(),
                        tree: AttackTree::new(NodeId::new_v7(), Node::gate(GateKind::Or, "Base"))
                            .expect("tree"),
                        step_feasibility: vec![],
                        provenance: Provenance::human("editor", 1),
                    }],
                ),
                company_library_item_ids: Vec::new(),
            },
        ))
        .await
        .expect("advance seq")
        .into_inner()
        .last_seq;
    assert_eq!(seq, 1);

    let err = c
        .service
        .submit_ops(by(
            &editor,
            pb::SubmitOpsRequest {
                project_id: c.other.clone(),
                lock_token: token.clone(),
                base_seq: 0,
                ops: encode_ops(&codec, &valid_ops),
                company_library_item_ids: vec![item_a.clone()],
            },
        ))
        .await
        .expect_err("stale base");
    assert_eq!(err.code(), Code::FailedPrecondition);
    assert_eq!(project_seq(&c, &editor, &c.other).await, 1);
    assert_eq!(item_uses(&c, &item_a).await, 0);

    // Released lease is rejected without counting.
    c.service
        .release_lock(by(
            &editor,
            pb::ReleaseLockRequest {
                project_id: c.other.clone(),
                token: token.clone(),
            },
        ))
        .await
        .expect("release");
    let err = c
        .service
        .submit_ops(by(
            &editor,
            pb::SubmitOpsRequest {
                project_id: c.other.clone(),
                lock_token: token,
                base_seq: 1,
                ops: encode_ops(&codec, &valid_ops),
                company_library_item_ids: vec![item_a.clone()],
            },
        ))
        .await
        .expect_err("released lease");
    assert_eq!(err.code(), Code::FailedPrecondition);
    assert_eq!(project_seq(&c, &editor, &c.other).await, 1);
    assert_eq!(item_uses(&c, &item_a).await, 0);
}
