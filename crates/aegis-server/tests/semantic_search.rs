//! Integration tests for multilingual hybrid semantic + n-gram library search (AI-08, 092).

use aegis_model::library::{FacetFilter, LibraryPack};
use aegis_server::semantic_search::{
    Embedder, MultilingualHashEmbedder, SemanticConfig, SemanticError, SemanticIndex, VECTOR_DIM,
};

#[test]
fn english_and_japanese_cross_lingual_queries_retrieve_library_items() {
    let pack = LibraryPack::builtin_demo();
    let index = SemanticIndex::build_default(&pack).expect("build default semantic index");
    assert_eq!(index.item_count(), pack.items().len());
    assert_eq!(
        index.memory_bytes(),
        pack.items().len() * VECTOR_DIM * std::mem::size_of::<f32>()
    );

    let filter = FacetFilter::default();

    // English query matches via both n-gram and semantic vector similarity.
    let en_hits = index
        .search(
            "firmware update spoofing",
            &filter,
            &MultilingualHashEmbedder,
        )
        .expect("english search");
    assert!(!en_hits.is_empty(), "english query should find hits");
    assert!(en_hits[0].semantic_score > 0);
    assert!(en_hits[0].combined_score > 0);

    // Pure Japanese query has zero Latin n-gram overlap with English items yet
    // retrieves relevant items through the cross-lingual concept projection.
    let ja_hits = index
        .search(
            "ファームウェア 改ざん なりすまし",
            &filter,
            &MultilingualHashEmbedder,
        )
        .expect("japanese cross-lingual search");
    assert!(
        !ja_hits.is_empty(),
        "japanese cross-lingual query should retrieve relevant library items"
    );
    assert!(ja_hits[0].semantic_score >= 120);
}

#[test]
fn memory_limit_is_measured_and_enforced() {
    let pack = LibraryPack::builtin_demo();
    let tiny = SemanticConfig {
        max_bytes: 64,
        semantic_weight_thousandths: 500,
    };
    let err = SemanticIndex::build(&pack, &MultilingualHashEmbedder, tiny)
        .expect_err("64-byte cap must reject full vector index");
    match err {
        SemanticError::MemoryLimitExceeded { needed, limit } => {
            assert_eq!(limit, 64);
            assert!(needed > 64);
        }
        other => panic!("expected MemoryLimitExceeded, got {other:?}"),
    }
}

struct StubNeuralEmbedder;

impl Embedder for StubNeuralEmbedder {
    fn dim(&self) -> usize {
        4
    }

    fn embed(&self, text: &str) -> Result<Vec<f32>, String> {
        let lower = text.to_lowercase();
        Ok(vec![
            if lower.contains("can") || lower.contains("bus") {
                1.0
            } else {
                0.1
            },
            if lower.contains("ota") || lower.contains("update") {
                1.0
            } else {
                0.1
            },
            if lower.contains("key") || lower.contains("crypto") {
                1.0
            } else {
                0.1
            },
            0.2,
        ])
    }
}

#[test]
fn pluggable_custom_embedder_works_with_hybrid_scoring() {
    let pack = LibraryPack::builtin_demo();
    let index = SemanticIndex::build(&pack, &StubNeuralEmbedder, SemanticConfig::default())
        .expect("custom embedder index builds");
    assert_eq!(index.dim(), 4);
    assert_eq!(
        index.memory_bytes(),
        pack.items().len() * 4 * std::mem::size_of::<f32>()
    );
    let hits = index
        .search("can bus", &FacetFilter::default(), &StubNeuralEmbedder)
        .expect("custom embedder search");
    assert!(!hits.is_empty());
}
