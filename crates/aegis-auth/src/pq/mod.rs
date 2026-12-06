//! Hybrid Post-Quantum Cryptography for AegisTARA (`#`!`[forbid(unsafe_code)]`,
//! zero additional dependencies).
//!
//! Provides:
//! - **NIST FIPS 203 ML-KEM-768** ([`ml_kem`]) + IETF **`X25519MLKEM768`**
//!   (`0x11EC`, [`X25519MLKEM768`]) hybrid key exchange for TLS 1.3
//! - **NIST FIPS 205 `SLH-DSA-SHA2-128f`** ([`slh_dsa`]) stateless hash-based
//!   post-quantum signatures built on SHA-256
//! - **ITU-T X.509 Catalyst Dual-Signature** certificate inspection and
//!   verification ([`cert`]) wrapped around `rustls`'s `WebPkiServerVerifier`

pub mod cert;
pub mod hybrid_kx;
mod keccak;
pub mod ml_kem;
pub mod slh_dsa;

use std::sync::Arc;

use rustls::crypto::CryptoProvider;

pub use cert::{
    CertPqInfo, HybridPqCertVerifier, PqCertError, PqTlsPolicy, inspect_x509_pq,
    verify_catalyst_certificate,
};
pub use hybrid_kx::X25519MLKEM768;

/// Builds a `rustls` [`CryptoProvider`] based on `ring` with
/// **`X25519MLKEM768`** (`0x11EC`) enabled as the highest-priority key exchange
/// group.
///
/// - Under [`PqTlsPolicy::HybridPreferred`]: offers `X25519MLKEM768` first,
///   followed by `ring`'s classical groups (`X25519`, `SECP256R1`, `SECP384R1`)
///   for seamless interoperability with legacy peers.
/// - Under [`PqTlsPolicy::HybridRequired`]: offers **only** `X25519MLKEM768`,
///   refusing any classical-only key exchange downgrade.
#[must_use]
pub fn hybrid_crypto_provider(policy: PqTlsPolicy) -> Arc<CryptoProvider> {
    let mut provider = rustls::crypto::ring::default_provider();
    let mut kx = vec![X25519MLKEM768];
    if policy == PqTlsPolicy::HybridPreferred {
        kx.extend(provider.kx_groups);
    }
    provider.kx_groups = kx;
    Arc::new(provider)
}
