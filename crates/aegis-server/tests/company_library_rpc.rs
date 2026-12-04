//! Authenticated company catalog lifecycle through the RPC handlers.

mod common;

use std::sync::Arc;

use aegis_model::library::LibraryPack;
use aegis_model::library::company::{MAX_COMPANY_ITEM_BYTES, MAX_COMPANY_ITEMS};
use aegis_server::auth::AuthMethod;
use aegis_server::methodologies::Methodologies;
use aegis_server::pb::CompanyLibraryState::{Approved, Deprecated, Draft};
use aegis_server::pb::aegis_server::Aegis;
use aegis_server::{AegisService, MemoryStore, Principal, ProjectStore, Registry, pb};
use bytes::Bytes;
use common::{METHODOLOGY, add_contract_headers, fast_config};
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
