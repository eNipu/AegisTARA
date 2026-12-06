//! Connector framework tests (INT-03, 094a): encrypted credentials, admin-only
//! configuration, per-project mapping validation, bounded queue with timeouts
//! and Retry-After, and audit events without secret leakage.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use aegis_server::accounts::{AccountBackend, AuditKind, EventLog, MemoryAccounts};
use aegis_server::auth::Principal;
use aegis_server::connector::queue::{
    AttemptOutcome, BoundedQueue, RetryPolicy, parse_retry_after,
};
use aegis_server::connector::secret::{
    ConnectorCredentials, SecretKey, open_credentials, seal_credentials,
};
use aegis_server::connector::{ConnectorError, ConnectorKind, ConnectorRegistry, ProjectMapping};
use aegis_server::ids::ProjectId;

#[test]
fn sealed_credentials_round_trip_and_reject_tampering_and_wrong_aad() {
    let key = SecretKey::generate().expect("key");
    let other_key = SecretKey::generate().expect("other key");
    let creds = ConnectorCredentials::JiraCloud {
        email: "sec@example.com".into(),
        api_token: "super-secret-token-123".into(),
    };
    assert!(!format!("{creds:?}").contains("super-secret-token-123"));
    assert!(!format!("{key:?}").contains("0"));

    let sealed = seal_credentials(&key, "jira-prod", &creds).expect("seal");
    assert_eq!(
        open_credentials(&key, "jira-prod", &sealed).expect("open"),
        creds
    );
    assert_eq!(
        open_credentials(&other_key, "jira-prod", &sealed),
        Err(ConnectorError::Crypto)
    );
    assert_eq!(
        open_credentials(&key, "jira-other", &sealed),
        Err(ConnectorError::Crypto)
    );
    let mut tampered = sealed.clone();
    tampered.ciphertext[0] ^= 0xFF;
    assert_eq!(
        open_credentials(&key, "jira-prod", &tampered),
        Err(ConnectorError::Crypto)
    );
}

#[tokio::test]
async fn admin_only_config_mapping_and_redacted_audit_events() {
    let events = EventLog::standalone(AccountBackend::Memory(MemoryAccounts::new()));
    let key = SecretKey::generate().expect("key");
    let reg = ConnectorRegistry::new(key, Some(events.clone()));

    let user = Principal::user("alice");
    let admin = Principal::admin("root");
    let creds = ConnectorCredentials::JiraDataCenter {
        personal_access_token: "pat-very-secret-999".into(),
    };

    // Non-admin is refused.
    assert_eq!(
        reg.set_connector(
            &user,
            "jira-dc",
            ConnectorKind::JiraDataCenter,
            "https://jira.internal.example",
            5_000,
            true,
            &creds,
        )
        .await,
        Err(ConnectorError::Forbidden)
    );

    // Cleartext http:// to non-loopback is refused.
    assert!(matches!(
        reg.set_connector(
            &admin,
            "jira-dc",
            ConnectorKind::JiraDataCenter,
            "http://jira.internal.example",
            5_000,
            true,
            &creds,
        )
        .await,
        Err(ConnectorError::InvalidInput(_))
    ));

    // Admin configures connector and project mapping.
    let summary = reg
        .set_connector(
            &admin,
            "jira-dc",
            ConnectorKind::JiraDataCenter,
            "https://jira.internal.example/",
            5_000,
            true,
            &creds,
        )
        .await
        .expect("configured");
    assert_eq!(summary.base_url, "https://jira.internal.example");
    assert_eq!(reg.list_connectors(), vec![summary]);

    let project_id = ProjectId::new_v7();
    let mapping = ProjectMapping {
        project_id,
        connector_id: "jira-dc".into(),
        remote_project_key: "SEC".into(),
        requirement_issue_type: "Requirement".into(),
        control_issue_type: "Task".into(),
        extra_fields: BTreeMap::from([("priority".into(), "High".into())]),
    };
    assert_eq!(
        reg.set_project_mapping(&user, mapping.clone()).await,
        Err(ConnectorError::Forbidden)
    );
    reg.set_project_mapping(&admin, mapping.clone())
        .await
        .expect("mapped");
    assert_eq!(reg.project_mapping(project_id), Some(mapping));

    // Decrypting credentials works internally and matches original plaintext.
    let (_cfg, opened) = reg.resolve_credentials("jira-dc").expect("resolve");
    assert_eq!(opened, creds);

    // Removing connector is admin-only.
    assert_eq!(
        reg.remove_connector(&user, "jira-dc").await,
        Err(ConnectorError::Forbidden)
    );
    reg.remove_connector(&admin, "jira-dc")
        .await
        .expect("removed");
    assert_eq!(
        reg.resolve_credentials("jira-dc"),
        Err(ConnectorError::NotFound)
    );

    // Audit log captured configure, map, and remove without leaking the PAT.
    let recorded = events.recent(20).await.expect("events");
    let kinds: Vec<AuditKind> = recorded.iter().map(|e| e.kind).collect();
    assert!(kinds.contains(&AuditKind::ConnectorConfigured));
    assert!(kinds.contains(&AuditKind::ConnectorMapped));
    assert!(kinds.contains(&AuditKind::ConnectorRemoved));
    for ev in &recorded {
        assert!(!ev.detail.contains("pat-very-secret-999"));
        assert!(!ev.target.contains("pat-very-secret-999"));
    }
}

#[tokio::test]
async fn bounded_queue_enforces_capacity_timeout_and_retry_after() {
    assert_eq!(
        parse_retry_after(Some("2"), Duration::from_secs(30)),
        Some(Duration::from_secs(2))
    );
    assert_eq!(
        parse_retry_after(Some("120"), Duration::from_secs(30)),
        Some(Duration::from_secs(30))
    );
    assert_eq!(
        parse_retry_after(Some("invalid"), Duration::from_secs(30)),
        None
    );

    // Queue capacity = 1 rejects concurrent second task with QueueFull.
    let queue = BoundedQueue::new(
        1,
        RetryPolicy {
            max_attempts: 3,
            base_backoff: Duration::from_millis(1),
            max_retry_after: Duration::from_secs(1),
            request_timeout: Duration::from_millis(200),
        },
    );
    let q1 = queue.clone();
    let hold = tokio::spawn(async move {
        q1.execute(|_| async {
            tokio::time::sleep(Duration::from_millis(80)).await;
            AttemptOutcome::Done(42_u32)
        })
        .await
    });
    tokio::time::sleep(Duration::from_millis(15)).await;
    let overflow: Result<u32, ConnectorError> = queue
        .execute(|_| async { AttemptOutcome::Done(7_u32) })
        .await;
    assert_eq!(overflow, Err(ConnectorError::QueueFull));
    assert_eq!(hold.await.expect("join"), Ok(42));

    // Retry-After on HTTP 429 retries and succeeds.
    let calls = Arc::new(AtomicUsize::new(0));
    let calls_ref = Arc::clone(&calls);
    let res = queue
        .execute(|_| {
            let calls_ref = Arc::clone(&calls_ref);
            async move {
                let n = calls_ref.fetch_add(1, Ordering::SeqCst);
                if n == 0 {
                    AttemptOutcome::Retry {
                        retry_after: Some(Duration::from_millis(0)),
                        status: Some(429),
                        detail: "rate limited".into(),
                    }
                } else {
                    AttemptOutcome::Done("ok")
                }
            }
        })
        .await;
    assert_eq!(res, Ok("ok"));
    assert_eq!(calls.load(Ordering::SeqCst), 2);

    // Timeout aborts a stalled attempt.
    let fast_timeout = BoundedQueue::new(
        2,
        RetryPolicy {
            max_attempts: 1,
            base_backoff: Duration::from_millis(1),
            max_retry_after: Duration::from_secs(1),
            request_timeout: Duration::from_millis(30),
        },
    );
    let timed_out: Result<(), ConnectorError> = fast_timeout
        .execute(|_| async {
            tokio::time::sleep(Duration::from_millis(200)).await;
            AttemptOutcome::Done(())
        })
        .await;
    assert_eq!(timed_out, Err(ConnectorError::Timeout));
}
