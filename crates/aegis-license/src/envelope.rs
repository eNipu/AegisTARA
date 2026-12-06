//! The signed one-line file shared by licenses and update manifests:
//!
//! ```text
//! <TAG>.<payload>.<signature>
//! ```
//!
//! `payload` is bytes (JSON), `signature` is Ed25519 over `domain + payload`,
//! both in base64url without padding. Each file kind has its own tag and its
//! own domain prefix, so a signature made for one kind never verifies as
//! another.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ring::signature::{ED25519, UnparsedPublicKey};

use crate::error::LicenseError;

// Used by the issuer and by tests; verification only decodes.
#[cfg(any(feature = "issuer", test))]
pub(crate) fn b64_encode(bytes: impl AsRef<[u8]>) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

pub(crate) fn b64_decode(text: &str) -> Result<Vec<u8>, LicenseError> {
    URL_SAFE_NO_PAD
        .decode(text)
        .map_err(|_| LicenseError::Malformed)
}

/// Decoded parts of a signed envelope before signature verification.
pub(crate) struct SplitEnvelope {
    pub(crate) payload: Vec<u8>,
    pub(crate) signature: Vec<u8>,
    pub(crate) pq_signature: Option<Vec<u8>>,
}

/// Splits a file into payload, classical Ed25519 signature, and optional
/// post-quantum `SLH-DSA-SHA2-128f` signature bytes. Nothing is trusted yet.
pub(crate) fn split(
    file: &str,
    tag: &str,
    max_bytes: usize,
) -> Result<SplitEnvelope, LicenseError> {
    if file.len() > max_bytes {
        return Err(LicenseError::TooLarge);
    }
    let mut parts = file.trim().split('.');
    let (Some(prefix), Some(payload), Some(signature), fourth, None) = (
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
    ) else {
        return Err(LicenseError::Malformed);
    };
    if prefix != tag {
        return Err(LicenseError::Malformed);
    }
    let pq_signature = match fourth {
        Some(s) => Some(b64_decode(s)?),
        None => None,
    };
    Ok(SplitEnvelope {
        payload: b64_decode(payload)?,
        signature: b64_decode(signature)?,
        pq_signature,
    })
}

/// Checks an Ed25519 signature (and optional FIPS 205 `SLH-DSA-SHA2-128f`
/// post-quantum dual signature) over `domain + payload`.
pub(crate) fn verify(
    key: &[u8; 32],
    pq_key: Option<&[u8; crate::pq::PK_LEN]>,
    require_pq: bool,
    domain: &[u8],
    payload: &[u8],
    signature: &[u8],
    pq_signature: Option<&[u8]>,
) -> Result<(), LicenseError> {
    let mut signed = Vec::with_capacity(domain.len() + payload.len());
    signed.extend_from_slice(domain);
    signed.extend_from_slice(payload);
    UnparsedPublicKey::new(&ED25519, key)
        .verify(&signed, signature)
        .map_err(|_| LicenseError::BadSignature)?;

    match (pq_key, pq_signature) {
        (Some(pk), Some(pq_sig)) => {
            if !crate::pq::verify(pk, &signed, pq_sig) {
                return Err(LicenseError::BadSignature);
            }
        }
        (None, Some(_)) => {
            // Hybrid PQ signature attached, but no PQ public key is trusted for this key ID.
            return Err(LicenseError::BadSignature);
        }
        (_, None) if require_pq => {
            // Policy requires hybrid post-quantum dual signature.
            return Err(LicenseError::BadSignature);
        }
        (_, None) => {}
    }
    Ok(())
}

/// Signs `payload` with Ed25519 (and optional FIPS 205 `SLH-DSA-SHA2-128f`)
/// and builds the file text.
#[cfg(feature = "issuer")]
pub(crate) fn seal(
    pair: &ring::signature::Ed25519KeyPair,
    pq_key: Option<&crate::pq::PqSigningKey>,
    tag: &str,
    domain: &[u8],
    payload: &[u8],
) -> String {
    let mut signed = Vec::with_capacity(domain.len() + payload.len());
    signed.extend_from_slice(domain);
    signed.extend_from_slice(payload);
    let signature = pair.sign(&signed);
    match pq_key {
        Some(pq) => {
            let pq_sig = pq.sign(&signed);
            format!(
                "{tag}.{}.{}.{}",
                b64_encode(payload),
                b64_encode(signature.as_ref()),
                b64_encode(&pq_sig),
            )
        }
        None => format!(
            "{tag}.{}.{}",
            b64_encode(payload),
            b64_encode(signature.as_ref())
        ),
    }
}
