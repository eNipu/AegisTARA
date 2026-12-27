//! Public plugin API tests (INT-07, D20, D36): scoped service account tokens,
//! admin RPC lifecycle, audit logging, and the GitHub Issues mirror bridge.

use crate::common;

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use aegis_auth::http::HyperClient;
use aegis_model::{
    ElementId, ElementKind, ElementRef, ExternalSystem, Methodology, Op, Project, Provenance,
};
use aegis_server::accounts::{AccountBackend, AuditKind, EventLog, MemoryAccounts};
use aegis_server::github_bridge::{GitHubBridgeConfig, mirror_requirements_to_github};
use aegis_server::ids::ProjectId;
use aegis_server::methodologies::Methodologies;
use aegis_server::pb::aegis_server::Aegis as _;
use aegis_server::service_accounts::{
    ServiceAccountError, ServiceAccountStore, TOKEN_PREFIX, TokenScope,
};
use aegis_server::{AegisService, MemoryStore, Principal, Registry, pb};
use common::{add_contract_headers, fast_config};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpListener;
use tonic::{Code, Request};

fn by<T>(who: &Principal, message: T) -> Request<T> {
    let mut contract = Request::new(());
    add_contract_headers(&mut contract);
    let mut request = Request::new(message);
    *request.metadata_mut() = contract.metadata().clone();
    request.extensions_mut().insert(who.clone());
    request
}

#[tokio::test]
async fn service_token_lifecycle_scopes_expiry_and_audit() {
    let events = EventLog::standalone(AccountBackend::Memory(MemoryAccounts::new()));
    let sa_store = ServiceAccountStore::new(Some(events.clone()));
    let registry = Arc::new(Registry::new(
        Arc::new(MemoryStore::new()),
        Arc::new(Methodologies::builtin().expect("builtin")),
        Arc::new(fast_config()),
    ));
    let svc = AegisService::new(registry).with_service_accounts(sa_store.clone());

    let admin = Principal::admin("admin");
    let user = Principal::user("alice");
    let allowed_proj = ProjectId::new_v7();
    let other_proj = ProjectId::new_v7();

    // Non-admin is refused.
    let err = svc
        .list_service_tokens(by(&user, pb::ListServiceTokensRequest {}))
        .await
        .expect_err("non-admin refused");
    assert_eq!(err.code(), Code::PermissionDenied);

    // Admin creates a scoped token restricted to one project and expiring in the future.
    let now_ms = aegis_server::config::system_clock_ms();
    let created = svc
        .create_service_token(by(
            &admin,
            pb::CreateServiceTokenRequest {
                name: "github-bridge".into(),
                scopes: vec!["propose".into()],
                allowed_project_ids: vec![allowed_proj.to_string()],
                expires_ms: now_ms + 60_000,
            },
        ))
        .await
        .expect("create token")
        .into_inner();
    assert!(created.secret_token.starts_with(TOKEN_PREFIX));
    let info = created.info.expect("info");
    assert_eq!(info.name, "github-bridge");
    assert_eq!(info.scopes, vec!["propose"]);

    // List tokens returns redacted metadata only.
    let listed = svc
        .list_service_tokens(by(&admin, pb::ListServiceTokensRequest {}))
        .await
        .expect("list")
        .into_inner();
    assert_eq!(listed.tokens.len(), 1);
    assert_eq!(listed.tokens[0].id, info.id);

    // Authenticate and verify scope + project restrictions.
    let auth = sa_store
        .authenticate(&created.secret_token, now_ms + 1_000)
        .expect("auth");
    assert_eq!(auth.principal.subject.as_ref(), "sa:github-bridge");
    assert!(!auth.principal.admin);
    assert!(auth.require(TokenScope::Read, allowed_proj).is_ok());
    assert!(auth.require(TokenScope::Propose, allowed_proj).is_ok());
    assert_eq!(
        auth.require(TokenScope::Write, allowed_proj),
        Err(ServiceAccountError::InsufficientScope)
    );
    assert_eq!(
        auth.require(TokenScope::Propose, other_proj),
        Err(ServiceAccountError::InsufficientScope)
    );

    // Expired token is rejected.
    assert_eq!(
        sa_store.authenticate(&created.secret_token, now_ms + 60_000),
        Err(ServiceAccountError::Unauthorized)
    );

    // Revoking rejects even before expiry.
    svc.revoke_service_token(by(
        &admin,
        pb::RevokeServiceTokenRequest {
            id: info.id.clone(),
        },
    ))
    .await
    .expect("revoke");
    assert_eq!(
        sa_store.authenticate(&created.secret_token, now_ms + 1_000),
        Err(ServiceAccountError::Unauthorized)
    );

    // Audit log recorded creation and revocation without leaking the secret.
    let logged = events.recent(20).await.expect("events");
    let kinds: Vec<AuditKind> = logged.iter().map(|e| e.kind).collect();
    assert!(kinds.contains(&AuditKind::ServiceTokenCreated));
    assert!(kinds.contains(&AuditKind::ServiceTokenRevoked));
    for ev in &logged {
        assert!(!ev.detail.contains(&created.secret_token));
        assert!(!ev.target.contains(&created.secret_token));
    }
}

#[tokio::test]
async fn github_issues_bridge_mirrors_requirements_and_skips_linked() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    let next_num = Arc::new(AtomicU64::new(10));
    let server = tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = listener.accept().await else {
                break;
            };
            let next_num = Arc::clone(&next_num);
            tokio::spawn(async move {
                let mut buf = vec![0_u8; 16 * 1024];
                let Ok(n) = sock.read(&mut buf).await else {
                    return;
                };
                if n == 0 {
                    return;
                }
                let raw = String::from_utf8_lossy(&buf[..n]);
                let (head, body) = raw.split_once("\r\n\r\n").unwrap_or((&raw, ""));
                let parsed: Value = serde_json::from_str(body).unwrap_or(Value::Null);
                let ok_auth = head.contains("Bearer gh-secret-test-token");
                let ok_path = head.starts_with("POST /repos/acme/ecu-sec/issues ");
                let (status, resp_body) = if ok_auth && ok_path && parsed["title"].is_string() {
                    let num = next_num.fetch_add(1, Ordering::SeqCst);
                    (
                        "201 Created",
                        json!({
                            "number": num,
                            "html_url": format!("https://github.com/acme/ecu-sec/issues/{num}")
                        })
                        .to_string(),
                    )
                } else {
                    ("401 Unauthorized", "{}".to_owned())
                };
                let resp = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{resp_body}",
                    resp_body.len()
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            });
        }
    });

    let meth = Arc::new(Methodology::iso21434_r155().expect("builtin"));
    let mut project = Project::new(meth);
    let prov = Provenance::human("alice", 1_700_000_000_000);
    let req_id = ElementId::new_v7();
    project
        .apply(Op::AddElement {
            id: req_id,
            kind: ElementKind::Requirement,
            name: "Authenticate CAN-FD frames".into(),
            provenance: prov.clone(),
        })
        .expect("add req");
    project
        .apply(Op::SetDescription {
            target: ElementRef::Element(req_id),
            text: "Use SecOC CMAC-128 on safety-critical frames.".into(),
            provenance: prov,
        })
        .expect("desc");

    let cfg = GitHubBridgeConfig {
        api_base_url: format!("http://{addr}"),
        owner: "acme".into(),
        repo: "ecu-sec".into(),
        github_token: "gh-secret-test-token".into(),
    };
    let http = HyperClient::new();
    let report =
        mirror_requirements_to_github(&http, &cfg, &project, "sa:github-bridge", 1_700_000_050_000)
            .await
            .expect("mirror");
    assert_eq!(report.created.len(), 1);
    assert_eq!(report.skipped, 0);
    assert_eq!(report.created[0].number, 10);
    assert_eq!(
        report.created[0].html_url,
        "https://github.com/acme/ecu-sec/issues/10"
    );

    for op in report.ops {
        project.apply(op).expect("apply link");
    }
    let refs = project.external_refs(ElementRef::Element(req_id));
    assert_eq!(refs.len(), 1);
    assert_eq!(refs[0].system, ExternalSystem::Url);
    assert_eq!(refs[0].key.as_ref(), "GH-#10");

    // Second run skips the already-mirrored requirement.
    let second =
        mirror_requirements_to_github(&http, &cfg, &project, "sa:github-bridge", 1_700_000_060_000)
            .await
            .expect("second mirror");
    assert!(second.created.is_empty());
    assert_eq!(second.skipped, 1);

    server.abort();
}

/// A service with one project "Brakes", owned by `alice`.
async fn owned_project() -> (AegisService<MemoryStore>, ServiceAccountStore, String) {
    let tokens = ServiceAccountStore::new(None);
    let service = AegisService::new(Arc::new(Registry::new(
        Arc::new(MemoryStore::new()),
        Arc::new(Methodologies::builtin().expect("builtin")),
        Arc::new(fast_config()),
    )))
    .with_service_accounts(tokens.clone());
    let project = service
        .create_project(by(&Principal::user("alice"), new_project("Brakes")))
        .await
        .expect("create project")
        .into_inner()
        .project
        .expect("project")
        .project_id;
    (service, tokens, project)
}

fn new_project(name: &str) -> pb::CreateProjectRequest {
    pb::CreateProjectRequest {
        name: name.into(),
        methodology_key: common::METHODOLOGY.into(),
    }
}

fn membership(project: &str, member: &str, role: &str) -> pb::SetMembershipRequest {
    pb::SetMembershipRequest {
        project_id: project.into(),
        member: member.into(),
        role: role.into(),
    }
}

/// The project gives the account a role, the token narrows it: a scope or a
/// project the administrator left out must stay closed whatever the role is.
#[tokio::test]
async fn a_token_can_do_no_more_than_its_scopes_and_projects() {
    let (service, tokens, project) = owned_project().await;
    let alice = Principal::user("alice");
    let other = service
        .create_project(by(&alice, new_project("Steering")))
        .await
        .expect("create project")
        .into_inner()
        .project
        .expect("project")
        .project_id;
    for id in [&project, &other] {
        service
            .set_membership(by(
                &alice,
                membership(id, "local:sa:bridge", "project_owner"),
            ))
            .await
            .expect("make the account an owner");
    }
    let token = |scope: &'static str| {
        let (service, tokens, project) = (&service, &tokens, project.clone());
        async move {
            let secret = service
                .create_service_token(by(
                    &Principal::admin("root"),
                    pb::CreateServiceTokenRequest {
                        name: "bridge".into(),
                        scopes: vec![scope.into()],
                        allowed_project_ids: vec![project],
                        expires_ms: 0,
                    },
                ))
                .await
                .expect("create token")
                .into_inner()
                .secret_token;
            let now = aegis_server::config::system_clock_ms();
            tokens.authenticate(&secret, now).expect("auth").principal
        }
    };
    let status = |who: &Principal, id: &str| {
        let request = pb::GetProjectStatusRequest {
            project_id: id.into(),
        };
        let request = by(who, request);
        let service = &service;
        async move { service.get_project_status(request).await.map(|_| ()) }
    };
    let lock = |who: &Principal, id: &str| {
        let request = pb::LockRequest {
            project_id: id.into(),
        };
        let request = by(who, request);
        let service = &service;
        async move { service.acquire_lock(request).await.map(|_| ()) }
    };

    let reader = token("read").await;
    let writer = token("write").await;
    status(&reader, &project).await.expect("its own project");
    let refused = |r: Result<(), tonic::Status>| {
        let code = r.expect_err("must be refused").code();
        assert!(
            matches!(code, Code::PermissionDenied | Code::NotFound),
            "{code:?}"
        );
    };
    refused(lock(&reader, &project).await);
    lock(&writer, &project).await.expect("write scope");
    for who in [&reader, &writer] {
        refused(status(who, &other).await);
        refused(lock(who, &other).await);
        refused(
            service
                .set_membership(by(who, membership(&project, "mallory", "project_owner")))
                .await
                .map(|_| ()),
        );
        refused(
            service
                .create_project(by(who, new_project("Mine")))
                .await
                .map(|_| ()),
        );
    }
}

#[tokio::test]
async fn the_last_owner_keeps_the_role() {
    let (service, _, project) = owned_project().await;
    let alice = Principal::user("alice");
    let set = |member: &'static str, role: &'static str| {
        service.set_membership(by(&alice, membership(&project, member, role)))
    };
    let err = set("user:alice", "viewer").await.expect_err("last owner");
    assert_eq!(err.code(), Code::InvalidArgument);
    set("user:alice", "project_owner").await.expect("no change");
    set("user:bob", "project_owner").await.expect("second");
    set("user:alice", "viewer").await.expect("not the last");
}
