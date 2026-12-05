use std::sync::Arc;

use aegis_model::library::LibraryItem;
use aegis_model::library::company::{MAX_COMPANY_ITEM_BYTES, MAX_COMPANY_ITEMS, make_pack};
use aegis_server::ProjectId;
use aegis_server::store::company_library::{CompanyRecord, CompanyState, CompanySummary};
use aegis_server::store::{MemoryStore, ProjectStore, StoreFault};
use tokio::sync::Barrier;
use uuid::Uuid;

fn record() -> CompanyRecord {
    let id = Uuid::new_v4();
    let item: LibraryItem = serde_json::from_str(
        r#"{"id":"old","kind":"leaf","name":"Same name","tree":{"label":"Step"}}"#,
    )
    .expect("fixture item");
    let pack = make_pack(&id.to_string(), item.clone(), "Internal model")
        .expect("pack")
        .to_bytes();
    CompanyRecord {
        summary: CompanySummary {
            id,
            source_project: ProjectId::new_v7(),
            author: "alice".into(),
            state: CompanyState::Draft,
            uses: 0,
            name: item.name,
            kind: item.kind,
            facets: item.facets,
        },
        pack,
    }
}

#[tokio::test]
async fn memory_validates_new_records_before_storing_them() {
    let store = MemoryStore::new();
    let draft = record();
    let mut invalid = draft.clone();
    invalid.summary.state = CompanyState::Approved;
    assert!(matches!(
        store.create_company_item(&invalid).await,
        Err(StoreFault::Invalid(_))
    ));
    invalid.summary.state = CompanyState::Draft;
    invalid.summary.uses = 1;
    assert!(matches!(
        store.create_company_item(&invalid).await,
        Err(StoreFault::Invalid(_))
    ));
    invalid.summary.uses = 0;
    invalid.summary.name.push('!');
    assert!(matches!(
        store.create_company_item(&invalid).await,
        Err(StoreFault::Invalid(_))
    ));

    let mut padded = draft.clone();
    padded.pack.resize(MAX_COMPANY_ITEM_BYTES, b' ');
    store
        .create_company_item(&padded)
        .await
        .expect("exact raw byte limit");
    assert_eq!(
        store.get_company_item(draft.summary.id).await.expect("get"),
        Some(padded.clone())
    );
    padded.pack.push(b' ');
    assert!(matches!(
        store.create_company_item(&padded).await,
        Err(StoreFault::Invalid(message)) if message == "company item pack exceeds 64 KiB"
    ));
    assert!(matches!(
        store.create_company_item(&draft).await,
        Err(StoreFault::Exists)
    ));
    assert_eq!(
        store.list_company_items().await.expect("list"),
        vec![draft.summary]
    );
    assert!(
        MemoryStore::new()
            .list_company_items()
            .await
            .expect("fresh list")
            .is_empty()
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn memory_capacity_is_atomic() {
    let store = Arc::new(MemoryStore::new());
    for _ in 0..MAX_COMPANY_ITEMS - 1 {
        store.create_company_item(&record()).await.expect("room");
    }
    let start = Arc::new(Barrier::new(2));
    let race = || {
        let (store, start) = (store.clone(), start.clone());
        tokio::spawn(async move {
            let candidate = record();
            start.wait().await;
            store.create_company_item(&candidate).await
        })
    };
    let (a, b) = tokio::join!(race(), race());
    let (a, b) = (a.expect("first task"), b.expect("second task"));
    assert!(
        matches!(
            (&a, &b),
            (Ok(()), Err(StoreFault::QuotaExceeded(_)))
                | (Err(StoreFault::QuotaExceeded(_)), Ok(()))
        ),
        "{a:?} {b:?}"
    );
    assert_eq!(
        store
            .list_company_items()
            .await
            .expect("exact capacity")
            .len(),
        MAX_COMPANY_ITEMS
    );
    assert!(matches!(
        store.create_company_item(&record()).await,
        Err(StoreFault::QuotaExceeded(_))
    ));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn memory_transitions_compare_state_atomically() {
    use CompanyState::{Approved, Deprecated, Draft};
    let store = Arc::new(MemoryStore::new());
    let mut draft = record();
    let id = draft.summary.id;
    assert!(
        !store
            .transition_company_item(id, Draft, Approved)
            .await
            .expect("missing")
    );
    store.create_company_item(&draft).await.expect("create");
    assert!(
        !store
            .transition_company_item(id, Draft, Deprecated)
            .await
            .expect("skip")
    );
    assert!(
        !store
            .transition_company_item(id, Approved, Deprecated)
            .await
            .expect("stale")
    );
    let start = Arc::new(Barrier::new(2));
    let race = || {
        let (store, start) = (store.clone(), start.clone());
        tokio::spawn(async move {
            start.wait().await;
            store
                .transition_company_item(id, Draft, Approved)
                .await
                .expect("approve")
        })
    };
    let (a, b) = tokio::join!(race(), race());
    assert_ne!(a.expect("first task"), b.expect("second task"));
    draft.summary.state = Approved;
    assert_eq!(
        store.get_company_item(id).await.expect("get"),
        Some(draft.clone())
    );
    assert!(
        !store
            .transition_company_item(id, Approved, Draft)
            .await
            .expect("reverse")
    );
    assert!(
        store
            .transition_company_item(id, Approved, Deprecated)
            .await
            .expect("retire")
    );
    draft.summary.state = Deprecated;
    assert_eq!(
        store.list_company_items().await.expect("list"),
        vec![draft.summary]
    );
    assert!(
        !store
            .transition_company_item(id, Deprecated, Approved)
            .await
            .expect("retired")
    );
    assert!(
        !store
            .transition_company_item(id, Approved, Deprecated)
            .await
            .expect("stale")
    );
}
