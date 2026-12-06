//! Multilingual hybrid semantic + n-gram search over the attack tree library
//! and catalogs (AI-08, LIB-09, job 092).
//!
//! Combines deterministic in-memory dense `f32` vectors (bounded by an explicit
//! byte limit) with [`LibraryIndex`]'s n-gram score. Ships with a zero-dependency
//! multilingual feature-hashing + cross-lingual concept [`MultilingualHashEmbedder`]
//! covering English and Japanese TARA terminology, and accepts any pluggable
//! [`Embedder`] implementation for external neural embedding models.

use std::collections::{BTreeSet, HashMap};

use aegis_model::library::{Facet, FacetFilter, LibraryIndex, LibraryItem, LibraryPack};
use thiserror::Error;

/// Default dense vector dimension for [`MultilingualHashEmbedder`].
pub const VECTOR_DIM: usize = 256;

/// Default upper bound on in-memory vector storage (16 MiB).
pub const DEFAULT_MAX_INDEX_BYTES: usize = 16 * 1024 * 1024;

/// Default blend weight for semantic cosine similarity, in thousandths (45%).
pub const DEFAULT_SEMANTIC_WEIGHT_THOUSANDTHS: u16 = 450;

/// Minimum semantic cosine score (in thousandths) needed for a pure semantic
/// hit when the n-gram index found no match.
const MIN_SEMANTIC_ONLY_SCORE: u32 = 120;

/// Number of dedicated cross-lingual concept dimensions at the start of the
/// [`MultilingualHashEmbedder`] vector.
const CONCEPT_AXES: usize = 32;

/// Cross-lingual TARA and automotive cybersecurity concept table mapping
/// equivalent English and Japanese terms onto shared concept axes (`0..CONCEPT_AXES`).
const CONCEPT_GROUPS: &[&[&str]] = &[
    &["spoof", "impersonat", "なりすまし", "偽装", "詐称"],
    &["tamper", "modif", "alter", "改ざん", "改竄", "書き換え"],
    &["repudiat", "否認"],
    &[
        "disclosure",
        "leak",
        "exfiltrat",
        "eavesdrop",
        "sniff",
        "情報漏洩",
        "漏洩",
        "盗聴",
    ],
    &[
        "denial",
        "dos",
        "flood",
        "exhaust",
        "jam",
        "サービス拒否",
        "妨害",
        "過負荷",
    ],
    &["privilege", "escalat", "root", "admin", "権限昇格", "特権"],
    &[
        "firmware",
        "flash",
        "bootloader",
        "ファームウェア",
        "ブートローダ",
    ],
    &[
        "auth",
        "login",
        "credential",
        "password",
        "token",
        "認証",
        "パスワード",
        "資格情報",
    ],
    &[
        "encrypt", "decrypt", "crypto", "cipher", "tls", "暗号", "復号",
    ],
    &["key", "secret", "hsm", "keystore", "鍵", "秘密鍵", "暗号鍵"],
    &["cert", "pki", "signature", "sign", "証明書", "署名"],
    &[
        "gateway",
        "router",
        "firewall",
        "ゲートウェイ",
        "ルータ",
        "ファイアウォール",
    ],
    &[
        "telematics",
        "tcu",
        "cellular",
        "modem",
        "lte",
        "5g",
        "テレマティクス",
        "通信",
    ],
    &[
        "can",
        "bus",
        "lin",
        "flexray",
        "ethernet",
        "バス",
        "車載ネットワーク",
    ],
    &[
        "diagnostic",
        "uds",
        "obd",
        "jtag",
        "swd",
        "debug",
        "診断",
        "デバッグ",
    ],
    &[
        "ota",
        "update",
        "rollback",
        "downgrade",
        "更新",
        "アップデート",
        "ダウングレード",
    ],
    &["bluetooth", "ble", "ブルートゥース"],
    &["wifi", "wi-fi", "wireless", "rf", "無線"],
    &["ecu", "controller", "mcu", "車載", "制御器"],
    &[
        "sensor",
        "lidar",
        "radar",
        "camera",
        "gps",
        "gnss",
        "センサー",
        "カメラ",
        "レーダー",
    ],
    &["boundary", "zone", "isolation", "境界", "信頼境界", "分離"],
    &["replay", "retransmit", "リプレイ", "再送"],
    &[
        "inject",
        "malicious",
        "frame",
        "インジェクション",
        "注入",
        "不正",
    ],
    &["mitm", "man-in-the-middle", "intercept", "中間者", "傍受"],
    &["supply", "chain", "third-party", "サプライチェーン", "外部"],
    &[
        "physical",
        "probe",
        "side-channel",
        "fault",
        "物理",
        "サイドチャネル",
    ],
    &["memory", "buffer", "overflow", "heap", "メモリ", "バッファ"],
    &[
        "cloud",
        "backend",
        "server",
        "api",
        "クラウド",
        "サーバ",
        "バックエンド",
    ],
    &[
        "brake",
        "steer",
        "powertrain",
        "adas",
        "ブレーキ",
        "ステアリング",
        "自動運転",
    ],
    &[
        "infotainment",
        "ivi",
        "headunit",
        "usb",
        "インフォテインメント",
    ],
    &["keyless", "immobilizer", "relay", "スマートキー", "リレー"],
    &[
        "privacy",
        "location",
        "pii",
        "プライバシー",
        "位置情報",
        "個人情報",
    ],
];

/// Embedding provider for [`SemanticIndex`].
pub trait Embedder: Send + Sync {
    /// Fixed output vector dimension for this embedder.
    fn dim(&self) -> usize;

    /// Embeds `text` into a vector of length [`Self::dim`].
    ///
    /// # Errors
    ///
    /// Returns an error string if embedding generation fails.
    fn embed(&self, text: &str) -> Result<Vec<f32>, String>;
}

/// Deterministic, offline, zero-dependency multilingual embedder combining
/// cross-lingual security concept projection with signed character n-gram
/// feature hashing (supporting English, Japanese/CJK, and other Unicode scripts).
#[derive(Clone, Copy, Debug, Default)]
pub struct MultilingualHashEmbedder;

impl MultilingualHashEmbedder {
    /// Embeds `text` directly into a [`VECTOR_DIM`]-dimensional L2-normalized vector.
    #[must_use]
    pub fn embed_vec(text: &str) -> Vec<f32> {
        let mut vec = vec![0.0_f32; VECTOR_DIM];
        let lower = text.to_lowercase();

        // 1. Cross-lingual concept projection (axes 0..CONCEPT_AXES).
        for (axis, terms) in CONCEPT_GROUPS.iter().enumerate() {
            if axis >= CONCEPT_AXES {
                break;
            }
            for &term in *terms {
                if lower.contains(term) {
                    vec[axis] += 6.0;
                    break;
                }
            }
        }

        // 2. Signed feature-hashing of multilingual word tokens & char n-grams
        //    into remaining axes (CONCEPT_AXES..VECTOR_DIM).
        let hash_span = VECTOR_DIM - CONCEPT_AXES;
        let mut add_feature = |feat: &str, weight: f32| {
            let h = fnv1a_64(feat.as_bytes());
            let idx = CONCEPT_AXES + (usize::try_from(h).unwrap_or(0) % hash_span);
            let sign = if (h >> 63) == 0 { 1.0_f32 } else { -1.0_f32 };
            vec[idx] += sign * weight;
        };

        for token in lower.split(|c: char| !c.is_alphanumeric()) {
            if token.is_empty() {
                continue;
            }
            let chars: Vec<char> = token.chars().collect();
            if chars.len() >= 2 {
                add_feature(token, 1.5);
            }
            for n in [2usize, 3] {
                for win in chars.windows(n) {
                    let g: String = win.iter().collect();
                    add_feature(&g, 1.0);
                }
            }
        }

        // Normalize concept and n-gram hash subspaces separately so cross-lingual
        // concept similarity is invariant to document length, then unit-normalize.
        l2_normalize(&mut vec[..CONCEPT_AXES]);
        l2_normalize(&mut vec[CONCEPT_AXES..]);
        l2_normalize(&mut vec);
        vec
    }
}

impl Embedder for MultilingualHashEmbedder {
    fn dim(&self) -> usize {
        VECTOR_DIM
    }

    fn embed(&self, text: &str) -> Result<Vec<f32>, String> {
        Ok(Self::embed_vec(text))
    }
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

fn l2_normalize(v: &mut [f32]) {
    let norm_sq: f32 = v.iter().map(|x| x * x).sum();
    if norm_sq > f32::EPSILON {
        let inv = norm_sq.sqrt().recip();
        for x in v {
            *x *= inv;
        }
    }
}

fn dot(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b.iter()).map(|(x, y)| x * y).sum()
}

/// Configuration for [`SemanticIndex`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SemanticConfig {
    /// Maximum allowed vector storage in bytes.
    pub max_bytes: usize,
    /// Blend weight for semantic similarity in thousandths (`0..=1000`).
    /// The n-gram score receives `1000 - semantic_weight_thousandths`.
    pub semantic_weight_thousandths: u16,
}

impl Default for SemanticConfig {
    fn default() -> Self {
        Self {
            max_bytes: DEFAULT_MAX_INDEX_BYTES,
            semantic_weight_thousandths: DEFAULT_SEMANTIC_WEIGHT_THOUSANDTHS,
        }
    }
}

/// Errors produced when building or querying a [`SemanticIndex`].
#[derive(Clone, Debug, Error, PartialEq, Eq)]
pub enum SemanticError {
    /// Vector storage would exceed the configured byte budget.
    #[error("semantic index requires {needed} bytes, exceeding limit of {limit} bytes")]
    MemoryLimitExceeded {
        /// Bytes required for the pack's vectors.
        needed: usize,
        /// Configured byte cap.
        limit: usize,
    },
    /// Underlying embedder returned an error.
    #[error("embedder failed: {0}")]
    Embedder(String),
    /// Embedder returned a vector whose length disagreed with [`Embedder::dim`].
    #[error("embedder returned dimension {got}, expected {expected}")]
    DimensionMismatch {
        /// Expected dimension.
        expected: usize,
        /// Actual vector length returned.
        got: usize,
    },
}

/// One hybrid search hit combining n-gram and semantic scores.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HybridHit {
    /// Zero-based index into [`LibraryPack::items`].
    pub index: usize,
    /// Blended hybrid score (`0..=1000`), higher is better.
    pub combined_score: u32,
    /// Exact n-gram score from [`LibraryIndex`] (`0..=1000`).
    pub ngram_score: u32,
    /// Cosine similarity score scaled to `0..=1000`.
    pub semantic_score: u32,
}

/// Hybrid in-memory multilingual semantic + n-gram search index over a [`LibraryPack`].
#[derive(Clone, Debug)]
pub struct SemanticIndex {
    ngram: LibraryIndex,
    vectors: Vec<f32>,
    dim: usize,
    item_facets: Vec<BTreeSet<(Facet, String)>>,
    item_count: usize,
    config: SemanticConfig,
}

fn item_document(item: &LibraryItem) -> String {
    let mut parts = Vec::new();
    parts.push(item.name.clone());
    parts.extend(item.aliases.iter().cloned());
    parts.extend(item.tags.iter().cloned());
    for vals in item.facets.values() {
        parts.extend(vals.iter().cloned());
    }
    if !item.notes.is_empty() {
        parts.push(item.notes.clone());
    }
    let mut stack = vec![&item.tree];
    while let Some(node) = stack.pop() {
        parts.push(node.label.clone());
        stack.extend(node.children.iter());
    }
    parts.join(" ")
}

impl SemanticIndex {
    /// Builds a bounded hybrid index over `pack` using `embedder` and `config`.
    ///
    /// # Errors
    ///
    /// Returns [`SemanticError::MemoryLimitExceeded`] before allocating if the
    /// vector table exceeds `config.max_bytes`, or propagates embedder errors.
    pub fn build(
        pack: &LibraryPack,
        embedder: &dyn Embedder,
        config: SemanticConfig,
    ) -> Result<Self, SemanticError> {
        let dim = embedder.dim();
        if dim == 0 {
            return Err(SemanticError::DimensionMismatch {
                expected: 1,
                got: 0,
            });
        }
        let items = pack.items();
        let total_floats =
            items
                .len()
                .checked_mul(dim)
                .ok_or(SemanticError::MemoryLimitExceeded {
                    needed: usize::MAX,
                    limit: config.max_bytes,
                })?;
        let needed_bytes = total_floats.checked_mul(std::mem::size_of::<f32>()).ok_or(
            SemanticError::MemoryLimitExceeded {
                needed: usize::MAX,
                limit: config.max_bytes,
            },
        )?;
        if needed_bytes > config.max_bytes {
            return Err(SemanticError::MemoryLimitExceeded {
                needed: needed_bytes,
                limit: config.max_bytes,
            });
        }

        let ngram = LibraryIndex::new(pack);
        let mut vectors = Vec::with_capacity(total_floats);
        let mut item_facets = Vec::with_capacity(items.len());
        for item in items {
            let doc = item_document(item);
            let mut v = embedder.embed(&doc).map_err(SemanticError::Embedder)?;
            if v.len() != dim {
                return Err(SemanticError::DimensionMismatch {
                    expected: dim,
                    got: v.len(),
                });
            }
            l2_normalize(&mut v);
            vectors.extend_from_slice(&v);

            let facets: BTreeSet<(Facet, String)> = item
                .facets
                .iter()
                .flat_map(|(f, vs)| vs.iter().map(move |val| (*f, val.clone())))
                .collect();
            item_facets.push(facets);
        }

        Ok(Self {
            ngram,
            vectors,
            dim,
            item_facets,
            item_count: items.len(),
            config,
        })
    }

    /// Builds a hybrid index with [`MultilingualHashEmbedder`] and [`SemanticConfig::default`].
    ///
    /// # Errors
    ///
    /// Returns [`SemanticError`] if the pack exceeds the default 16 MiB vector cap.
    pub fn build_default(pack: &LibraryPack) -> Result<Self, SemanticError> {
        Self::build(pack, &MultilingualHashEmbedder, SemanticConfig::default())
    }

    /// Measured in-memory size of the dense vector table, in bytes.
    #[must_use]
    pub fn memory_bytes(&self) -> usize {
        self.vectors.len() * std::mem::size_of::<f32>()
    }

    /// Vector dimension stored in this index.
    #[must_use]
    pub fn dim(&self) -> usize {
        self.dim
    }

    /// Number of indexed library items.
    #[must_use]
    pub fn item_count(&self) -> usize {
        self.item_count
    }

    fn passes(&self, i: usize, filter: &FacetFilter) -> bool {
        filter.iter().all(|f| self.item_facets[i].contains(f))
    }

    /// Searches the index with a hybrid of n-gram and semantic cosine similarity,
    /// enforcing `filter` identically to [`LibraryIndex::search`].
    ///
    /// # Errors
    ///
    /// Returns [`SemanticError`] if embedding `query` fails or mismatches dimension.
    pub fn search(
        &self,
        query: &str,
        filter: &FacetFilter,
        embedder: &dyn Embedder,
    ) -> Result<Vec<HybridHit>, SemanticError> {
        if query.trim().is_empty() {
            return Ok((0..self.item_count)
                .filter(|&i| self.passes(i, filter))
                .map(|index| HybridHit {
                    index,
                    combined_score: 0,
                    ngram_score: 0,
                    semantic_score: 0,
                })
                .collect());
        }

        let mut qvec = embedder.embed(query).map_err(SemanticError::Embedder)?;
        if qvec.len() != self.dim {
            return Err(SemanticError::DimensionMismatch {
                expected: self.dim,
                got: qvec.len(),
            });
        }
        l2_normalize(&mut qvec);

        let ngram_map: HashMap<usize, u32> = self
            .ngram
            .search(query, filter)
            .into_iter()
            .map(|h| (h.index, h.score))
            .collect();

        let w_sem = u32::from(self.config.semantic_weight_thousandths.min(1000));
        let w_ng = 1000 - w_sem;

        let mut hits = Vec::new();
        for i in 0..self.item_count {
            if !self.passes(i, filter) {
                continue;
            }
            let ngram_score = ngram_map.get(&i).copied().unwrap_or(0);
            let start = i * self.dim;
            let cos = dot(&qvec, &self.vectors[start..start + self.dim]).clamp(0.0, 1.0);
            let semantic_score = (cos * 1000.0).round() as u32;
            if ngram_score == 0 && semantic_score < MIN_SEMANTIC_ONLY_SCORE {
                continue;
            }
            let combined_score = (w_sem * semantic_score + w_ng * ngram_score) / 1000;
            hits.push(HybridHit {
                index: i,
                combined_score,
                ngram_score,
                semantic_score,
            });
        }
        // Stable sort preserves pack order on ties.
        hits.sort_by_key(|h| std::cmp::Reverse(h.combined_score));
        Ok(hits)
    }
}
