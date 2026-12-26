//! `WithServiceTokens` accepts a valid service token in `auth_layer` and
//! refuses a revoked one.

use std::collections::BTreeSet;

use aegis_server::auth::Principal;
use aegis_server::auth_layer::{Authn as _, RequestInfo, WithServiceTokens};
use aegis_server::service_accounts::{ServiceAccountStore, TokenScope};

struct RejectInner;

impl aegis_server::auth_layer::Authn for RejectInner {
    async fn authenticate(&self, _request: &RequestInfo) -> Result<Principal, String> {
        Err("inner rejected".into())
    }
}

#[tokio::test]
async fn with_service_tokens_authenticates_valid_sa_bearer_and_rejects_bad() {
    let store = ServiceAccountStore::new(None);
    let admin = Principal::admin("admin");
    let now = aegis_server::config::system_clock_ms();
    let issued = store
        .create_token(
            &admin,
            "ci-bridge",
            BTreeSet::from([TokenScope::Read]),
            Vec::new(),
            now,
            None,
        )
        .await
        .expect("token");
    let authn = WithServiceTokens {
        inner: RejectInner,
        tokens: store.clone(),
    };

    let mut headers = http::HeaderMap::new();
    headers.insert(
        "authorization",
        format!("Bearer {}", issued.secret_token)
            .parse()
            .expect("hdr"),
    );
    let principal = authn
        .authenticate(&RequestInfo {
            headers,
            method: "POST".into(),
            url: "http://127.0.0.1/aegis.v1.Aegis/ListProjects".into(),
        })
        .await
        .expect("sa auth ok");
    assert_eq!(principal.subject.as_ref(), "sa:ci-bridge");
    assert!(!principal.admin);

    // Revoked token is rejected cleanly.
    store
        .revoke_token(&admin, &issued.info.id)
        .await
        .expect("revoke");
    let mut headers2 = http::HeaderMap::new();
    headers2.insert(
        "authorization",
        format!("Bearer {}", issued.secret_token)
            .parse()
            .expect("hdr"),
    );
    assert!(
        authn
            .authenticate(&RequestInfo {
                headers: headers2,
                method: "POST".into(),
                url: "http://127.0.0.1/aegis.v1.Aegis/ListProjects".into(),
            })
            .await
            .is_err()
    );
}
