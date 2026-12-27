//! Review notes in the stores that need no database (REV-01, REV-02).

use crate::common;

use aegis_server::{FolderStore, MemoryStore};

#[tokio::test]
async fn memory_store_keeps_the_review_record() {
    common::review_record_is_kept(&MemoryStore::new()).await;
}

#[tokio::test]
async fn folder_store_keeps_the_review_record_across_a_reopen() {
    use aegis_server::ProjectStore as _;
    let dir = std::env::temp_dir().join(format!("aegis-review-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).expect("directory");
    let store = FolderStore::open(&dir).expect("open");
    common::review_record_is_kept(&store).await;

    let meta = aegis_server::store::ProjectMeta {
        id: aegis_server::ProjectId::new_v7(),
        name: "Again".into(),
        methodology_key: "iso21434-r155".into(),
        methodology_version: "0.1.0".into(),
        created_ms: 1,
    };
    store.create(&meta, b"snap").await.expect("create");
    let id = uuid::Uuid::now_v7();
    let kept = store
        .append_review(aegis_server::store::ReviewDraft {
            project: meta.id,
            id,
            thread: id,
            kind: aegis_server::store::ReviewKind::Note,
            target: "project".into(),
            op_seq: 0,
            author: "rika".into(),
            created_ms: 1,
            text: "Check the scope.".into(),
        })
        .await
        .expect("note");
    drop(store);
    let reopened = FolderStore::open(&dir).expect("reopen");
    assert_eq!(
        reopened.review_entries(meta.id).await.expect("list"),
        [kept]
    );
    drop(reopened);
    std::fs::remove_dir_all(&dir).expect("cleanup");
}
