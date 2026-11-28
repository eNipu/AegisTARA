//! Who may add review notes, and what the server records (REV-01, REV-02).

mod common;

use std::sync::Arc;

use aegis_server::auth::AuthMethod;
use aegis_server::methodologies::Methodologies;
use aegis_server::pb::aegis_server::Aegis;
use aegis_server::{AegisService, MemoryStore, Principal, Registry, pb};
use common::{METHODOLOGY, add_contract_headers, fast_config};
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
    let risks = service
        .get_risks(by(
            &admin,
            pb::GetRisksRequest {
                project_id: project,
            },
        ))
        .await
        .expect("risks")
        .into_inner();
    assert_eq!(risks.as_of_seq, 0, "notes are not edits");
}
