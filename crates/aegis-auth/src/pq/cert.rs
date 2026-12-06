//! Hybrid Post-Quantum X.509v3 Certificate inspection and ITU-T X.509
//! **Catalyst Dual-Signature** verification for `rustls`.
//!
//! Recognizes:
//! - NIST FIPS 204 (`ML-DSA-44/65/87`) and FIPS 205 (`SLH-DSA-SHA2-*`) OIDs
//! - IETF LAMPS Composite signature OIDs (`MLDSA*-Ed25519`, `MLDSA*-ECDSA-*`)
//! - ITU-T X.509 Catalyst extensions:
//!   - `2.5.29.72` (`subjectAltPublicKeyInfo`)
//!   - `2.5.29.73` (`altSignatureAlgorithm`)
//!   - `2.5.29.74` (`altSignatureValue`)
//!
//! [`HybridPqCertVerifier`] wraps [`rustls::client::WebPkiServerVerifier`]:
//! classical WebPKI verification is ALWAYS enforced first, then any Catalyst
//! post-quantum dual signature is cryptographically verified.

use std::sync::Arc;

use rustls::client::WebPkiServerVerifier;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{CertificateError, DigitallySignedStruct, Error, OtherError, SignatureScheme};

use super::slh_dsa;

/// Policy governing hybrid post-quantum TLS key exchange and certificates.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PqTlsPolicy {
    /// Prefer `X25519MLKEM768` hybrid key exchange (falling back to classical
    /// X25519/P-256/P-384 for legacy peers) and verify Catalyst PQ certificate
    /// extensions whenever present. This is the default.
    #[default]
    HybridPreferred,
    /// Require `X25519MLKEM768` (TLS 1.3 only, no classical KEX fallback) and
    /// require peer certificates to carry a verified Catalyst PQ dual signature
    /// or recognized PQ/composite algorithm OID.
    HybridRequired,
}

impl PqTlsPolicy {
    /// Parses `AEGIS_TLS_PQ_POLICY` (`"hybrid_preferred"` or `"hybrid_required"`).
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "hybrid_preferred" | "preferred" => Some(Self::HybridPreferred),
            "hybrid_required" | "required" => Some(Self::HybridRequired),
            _ => None,
        }
    }
}

/// DER-encoded OID bytes (value bytes without tag/length).
const OID_SUBJECT_ALT_PK: &[u8] = &[0x55, 0x1D, 0x48]; // 2.5.29.72
const OID_ALT_SIG_ALG: &[u8] = &[0x55, 0x1D, 0x49]; // 2.5.29.73
const OID_ALT_SIG_VAL: &[u8] = &[0x55, 0x1D, 0x4A]; // 2.5.29.74

// NIST FIPS 204 (ML-DSA) & FIPS 205 (SLH-DSA) OIDs: 2.16.840.1.101.3.4.3.{17..31}
const OID_NIST_SIG_PREFIX: &[u8] = &[0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x03];
const OID_SLH_DSA_SHA2_128F_BYTES: &[u8] = &[0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x03, 0x15]; // .21

// IETF LAMPS Composite signature prefix: 1.3.6.1.5.5.7.6.*
const OID_LAMPS_COMPOSITE_PREFIX: &[u8] = &[0x2B, 0x06, 0x01, 0x05, 0x05, 0x07, 0x06];

/// Post-quantum / hybrid metadata extracted from an X.509v3 certificate.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CertPqInfo {
    /// Human-readable primary signature algorithm if it is a PQ or composite OID.
    pub primary_pq_algorithm: Option<&'static str>,
    /// Extracted `subjectAltPublicKeyInfo` raw public key bytes (if Catalyst ext present).
    pub alt_public_key: Option<Vec<u8>>,
    /// Extracted `altSignatureAlgorithm` OID name (if Catalyst ext present).
    pub alt_signature_algorithm: Option<&'static str>,
    /// Whether `altSignatureAlgorithm` is `id-slh-dsa-sha2-128f`.
    pub alt_sig_is_slh_dsa_sha2_128f: bool,
    /// Extracted `altSignatureValue` raw signature bytes (if Catalyst ext present).
    pub alt_signature_value: Option<Vec<u8>>,
}

impl CertPqInfo {
    /// Whether the certificate declares any PQ/composite algorithm or Catalyst dual signature.
    #[must_use]
    pub fn has_pq_extension(&self) -> bool {
        self.primary_pq_algorithm.is_some()
            || self.alt_signature_value.is_some()
            || self.alt_public_key.is_some()
    }
}

/// Errors returned when inspecting or verifying a hybrid PQ X.509 certificate.
#[derive(Clone, Debug, thiserror::Error, PartialEq, Eq)]
pub enum PqCertError {
    /// Malformed or truncated ASN.1 DER structure.
    #[error("malformed X.509 DER structure")]
    MalformedDer,
    /// Catalyst `altSignatureValue` failed cryptographic verification.
    #[error("Catalyst post-quantum dual signature verification failed")]
    InvalidCatalystSignature,
    /// Policy required a PQ/hybrid certificate, but the peer presented classical-only.
    #[error("peer certificate does not satisfy hybrid post-quantum policy")]
    PqCertificateRequired,
}

/// Minimal DER TLV reader (zero allocations, strict bounds).
struct DerReader<'a>(&'a [u8]);

impl<'a> DerReader<'a> {
    fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Reads one DER TLV, returning `(tag, full_tlv_bytes, value_bytes)`.
    fn read_tlv(&mut self) -> Result<(u8, &'a [u8], &'a [u8]), PqCertError> {
        if self.0.len() < 2 {
            return Err(PqCertError::MalformedDer);
        }
        let tag = self.0[0];
        let (len, hdr_len) = if self.0[1] < 0x80 {
            (usize::from(self.0[1]), 2)
        } else {
            let num_bytes = usize::from(self.0[1] & 0x7F);
            if num_bytes == 0 || num_bytes > 4 || self.0.len() < 2 + num_bytes {
                return Err(PqCertError::MalformedDer);
            }
            let mut len = 0_usize;
            for &b in &self.0[2..2 + num_bytes] {
                len = (len << 8) | usize::from(b);
            }
            (len, 2 + num_bytes)
        };
        let total = hdr_len.checked_add(len).ok_or(PqCertError::MalformedDer)?;
        if total > self.0.len() {
            return Err(PqCertError::MalformedDer);
        }
        let full = &self.0[..total];
        let val = &self.0[hdr_len..total];
        self.0 = &self.0[total..];
        Ok((tag, full, val))
    }

    fn read_seq(&mut self) -> Result<(&'a [u8], Self), PqCertError> {
        let (tag, full, val) = self.read_tlv()?;
        if tag != 0x30 {
            return Err(PqCertError::MalformedDer);
        }
        Ok((full, Self(val)))
    }
}

fn classify_pq_oid(oid: &[u8]) -> Option<&'static str> {
    if oid.len() == OID_NIST_SIG_PREFIX.len() + 1 && oid.starts_with(OID_NIST_SIG_PREFIX) {
        return match oid[oid.len() - 1] {
            17 => Some("ML-DSA-44"),
            18 => Some("ML-DSA-65"),
            19 => Some("ML-DSA-87"),
            20 => Some("SLH-DSA-SHA2-128s"),
            21 => Some("SLH-DSA-SHA2-128f"),
            22 => Some("SLH-DSA-SHA2-192s"),
            23 => Some("SLH-DSA-SHA2-192f"),
            24 => Some("SLH-DSA-SHA2-256s"),
            25 => Some("SLH-DSA-SHA2-256f"),
            26..=31 => Some("SLH-DSA-SHAKE"),
            _ => None,
        };
    }
    if oid.len() == OID_LAMPS_COMPOSITE_PREFIX.len() + 1
        && oid.starts_with(OID_LAMPS_COMPOSITE_PREFIX)
    {
        return match oid[oid.len() - 1] {
            37..=56 => Some("IETF-LAMPS-Composite"),
            _ => None,
        };
    }
    None
}

fn read_alg_id_oid(der: &[u8]) -> Result<&[u8], PqCertError> {
    let mut r = DerReader(der);
    let (_, mut seq) = r.read_seq()?;
    let (tag, _, oid) = seq.read_tlv()?;
    if tag != 0x06 {
        return Err(PqCertError::MalformedDer);
    }
    Ok(oid)
}

fn read_bit_string_bytes(der: &[u8]) -> Result<&[u8], PqCertError> {
    let mut r = DerReader(der);
    let (tag, _, val) = r.read_tlv()?;
    if tag != 0x03 || val.is_empty() || val[0] != 0 {
        return Err(PqCertError::MalformedDer);
    }
    Ok(&val[1..])
}

/// Encodes a DER tag + length + payload (used to rebuild canonical TBS without `altSignatureValue`).
fn encode_der_tlv(tag: u8, payload: &[u8]) -> Vec<u8> {
    let len = payload.len();
    let mut out = Vec::with_capacity(len + 6);
    out.push(tag);
    if len < 0x80 {
        out.push(len as u8);
    } else if len <= 0xFF {
        out.push(0x81);
        out.push(len as u8);
    } else if len <= 0xFFFF {
        out.push(0x82);
        out.extend_from_slice(&(len as u16).to_be_bytes());
    } else {
        out.push(0x84);
        out.extend_from_slice(&(len as u32).to_be_bytes());
    }
    out.extend_from_slice(payload);
    out
}

/// Inspects a DER-encoded X.509v3 certificate for post-quantum / composite
/// algorithms and ITU-T X.509 Catalyst dual-signature extensions.
///
/// Also returns the canonical `TBSCertificate` bytes with any `altSignatureValue`
/// extension stripped (ready for ITU-T X.509 §9.8 dual-signature verification).
///
/// # Errors
///
/// Returns [`PqCertError::MalformedDer`] if the certificate is not valid DER.
pub fn inspect_x509_pq(der: &[u8]) -> Result<(CertPqInfo, Vec<u8>), PqCertError> {
    let mut top = DerReader(der);
    let (_, mut cert) = top.read_seq()?;
    let (_tbs_full, mut tbs) = cert.read_seq()?;
    let (sig_alg_full, _) = cert.read_seq()?;

    let mut info = CertPqInfo {
        primary_pq_algorithm: read_alg_id_oid(sig_alg_full).ok().and_then(classify_pq_oid),
        ..CertPqInfo::default()
    };

    // Walk TBSCertificate fields, rebuilding TBS with `altSignatureValue` omitted.
    let mut rebuilt_tbs_body = Vec::new();
    while !tbs.is_empty() {
        let (tag, full, val) = tbs.read_tlv()?;
        if tag == 0xA3 {
            // [3] EXPLICIT Extensions ::= SEQUENCE OF Extension
            let mut ext_wrap = DerReader(val);
            let (_, mut exts) = ext_wrap.read_seq()?;
            let mut kept_exts = Vec::new();
            while !exts.is_empty() {
                let (_etag, ext_full, ext_val) = exts.read_tlv()?;
                let mut er = DerReader(ext_val);
                let (oid_tag, _, oid) = er.read_tlv()?;
                if oid_tag != 0x06 {
                    return Err(PqCertError::MalformedDer);
                }
                // Optional critical BOOLEAN (0x01)
                let (mut next_tag, _, mut next_val) = er.read_tlv()?;
                if next_tag == 0x01 {
                    let (t, _, v) = er.read_tlv()?;
                    next_tag = t;
                    next_val = v;
                }
                if next_tag != 0x04 {
                    return Err(PqCertError::MalformedDer);
                }
                let extn_value = next_val;
                if oid == OID_SUBJECT_ALT_PK {
                    // SubjectAltPublicKeyInfo ::= SEQUENCE { algorithm AlgorithmIdentifier, subjectPublicKey BIT STRING }
                    let mut spki = DerReader(extn_value);
                    let (_, mut seq) = spki.read_seq()?;
                    let _ = seq.read_seq()?;
                    let (_, bs_full, _) = seq.read_tlv()?;
                    info.alt_public_key = Some(read_bit_string_bytes(bs_full)?.to_vec());
                    kept_exts.extend_from_slice(ext_full);
                } else if oid == OID_ALT_SIG_ALG {
                    let alg_oid = read_alg_id_oid(extn_value)?;
                    info.alt_signature_algorithm = classify_pq_oid(alg_oid);
                    info.alt_sig_is_slh_dsa_sha2_128f = alg_oid == OID_SLH_DSA_SHA2_128F_BYTES;
                    kept_exts.extend_from_slice(ext_full);
                } else if oid == OID_ALT_SIG_VAL {
                    // AltSignatureValue ::= BIT STRING — omitted from canonical TBS!
                    info.alt_signature_value = Some(read_bit_string_bytes(extn_value)?.to_vec());
                } else {
                    kept_exts.extend_from_slice(ext_full);
                }
            }
            let exts_seq = encode_der_tlv(0x30, &kept_exts);
            rebuilt_tbs_body.extend_from_slice(&encode_der_tlv(0xA3, &exts_seq));
        } else {
            rebuilt_tbs_body.extend_from_slice(full);
        }
    }
    let canonical_tbs = encode_der_tlv(0x30, &rebuilt_tbs_body);
    Ok((info, canonical_tbs))
}

/// Verifies a Catalyst dual-signature extension on `leaf_der` if present.
///
/// Returns `Ok(true)` if a Catalyst `SLH-DSA-SHA2-128f` dual signature was
/// present and cryptographically verified, `Ok(false)` if no Catalyst signature
/// extension is present, or `Err(...)` if a Catalyst signature is present but
/// invalid.
///
/// # Errors
///
/// Returns [`PqCertError::InvalidCatalystSignature`] on a forged/invalid PQ signature.
pub fn verify_catalyst_certificate(
    leaf_der: &[u8],
    issuer_alt_pk: Option<&[u8]>,
) -> Result<(CertPqInfo, bool), PqCertError> {
    let (info, canonical_tbs) = inspect_x509_pq(leaf_der)?;
    if let Some(alt_sig) = &info.alt_signature_value {
        if !info.alt_sig_is_slh_dsa_sha2_128f {
            return Err(PqCertError::InvalidCatalystSignature);
        }
        let pk = issuer_alt_pk
            .or(info.alt_public_key.as_deref())
            .ok_or(PqCertError::InvalidCatalystSignature)?;
        if !slh_dsa::verify(pk, &canonical_tbs, alt_sig) {
            return Err(PqCertError::InvalidCatalystSignature);
        }
        return Ok((info, true));
    }
    Ok((info, false))
}

/// Builds a synthetic Catalyst X.509v3 certificate extension block (`[3]`)
/// containing `subjectAltPublicKeyInfo`, `altSignatureAlgorithm` (`SLH-DSA-SHA2-128f`),
/// and `altSignatureValue` for testing and tooling.
#[must_use]
pub fn build_catalyst_signed_der(tbs_prefix_fields: &[u8], pq_sk: &slh_dsa::SigningKey) -> Vec<u8> {
    let pk = pq_sk.public_key();
    let oid_alg = encode_der_tlv(0x06, OID_SLH_DSA_SHA2_128F_BYTES);
    let alg_id = encode_der_tlv(0x30, &oid_alg);

    // subjectAltPublicKeyInfo extension (2.5.29.72)
    let mut pk_bs_body = Vec::with_capacity(1 + pk.len());
    pk_bs_body.push(0);
    pk_bs_body.extend_from_slice(&pk);
    let mut spki_body = alg_id.clone();
    spki_body.extend_from_slice(&encode_der_tlv(0x03, &pk_bs_body));
    let spki_der = encode_der_tlv(0x30, &spki_body);
    let ext_spki = make_ext(OID_SUBJECT_ALT_PK, &spki_der);

    // altSignatureAlgorithm extension (2.5.29.73)
    let ext_alg = make_ext(OID_ALT_SIG_ALG, &alg_id);

    // Canonical TBS without altSignatureValue -> sign with SLH-DSA-SHA2-128f
    let mut exts_without_sig = Vec::new();
    exts_without_sig.extend_from_slice(&ext_spki);
    exts_without_sig.extend_from_slice(&ext_alg);
    let mut tbs_body_canon = tbs_prefix_fields.to_vec();
    tbs_body_canon.extend_from_slice(&encode_der_tlv(
        0xA3,
        &encode_der_tlv(0x30, &exts_without_sig),
    ));
    let canonical_tbs = encode_der_tlv(0x30, &tbs_body_canon);
    let pq_sig = pq_sk.sign(&canonical_tbs);

    // altSignatureValue extension (2.5.29.74)
    let mut sig_bs_body = Vec::with_capacity(1 + pq_sig.len());
    sig_bs_body.push(0);
    sig_bs_body.extend_from_slice(&pq_sig);
    let ext_sig = make_ext(OID_ALT_SIG_VAL, &encode_der_tlv(0x03, &sig_bs_body));

    let mut all_exts = exts_without_sig;
    all_exts.extend_from_slice(&ext_sig);
    let mut full_tbs_body = tbs_prefix_fields.to_vec();
    full_tbs_body.extend_from_slice(&encode_der_tlv(0xA3, &encode_der_tlv(0x30, &all_exts)));
    let full_tbs = encode_der_tlv(0x30, &full_tbs_body);

    // Wrap as X.509 Certificate SEQUENCE { tbs, sigAlg, sigValue }
    let mut cert_body = full_tbs;
    cert_body.extend_from_slice(&alg_id);
    cert_body.extend_from_slice(&encode_der_tlv(0x03, &[0x00, 0x00]));
    encode_der_tlv(0x30, &cert_body)
}

fn make_ext(oid: &[u8], value: &[u8]) -> Vec<u8> {
    let mut body = encode_der_tlv(0x06, oid);
    body.extend_from_slice(&encode_der_tlv(0x04, value));
    encode_der_tlv(0x30, &body)
}

/// `rustls` [`ServerCertVerifier`] wrapping [`WebPkiServerVerifier`] with
/// Catalyst hybrid post-quantum certificate verification and [`PqTlsPolicy`]
/// enforcement.
#[derive(Debug)]
pub struct HybridPqCertVerifier {
    inner: Arc<WebPkiServerVerifier>,
    policy: PqTlsPolicy,
}

impl HybridPqCertVerifier {
    /// Creates a hybrid PQ certificate verifier backed by `inner`.
    #[must_use]
    pub fn new(inner: Arc<WebPkiServerVerifier>, policy: PqTlsPolicy) -> Self {
        Self { inner, policy }
    }
}

impl ServerCertVerifier for HybridPqCertVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        server_name: &ServerName<'_>,
        ocsp_response: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        // 1. Always enforce full classical WebPKI verification first.
        let verified = self.inner.verify_server_cert(
            end_entity,
            intermediates,
            server_name,
            ocsp_response,
            now,
        )?;

        // 2. Extract issuer's subjectAltPublicKeyInfo if an intermediate provides one.
        let issuer_alt_pk = intermediates
            .first()
            .and_then(|ic| inspect_x509_pq(ic.as_ref()).ok())
            .and_then(|(info, _)| info.alt_public_key);

        // 3. Verify Catalyst PQ dual-signature extension if present; enforce policy.
        let (info, catalyst_verified) =
            verify_catalyst_certificate(end_entity.as_ref(), issuer_alt_pk.as_deref()).map_err(
                |e| match e {
                    PqCertError::InvalidCatalystSignature => {
                        Error::InvalidCertificate(CertificateError::BadSignature)
                    }
                    other => Error::InvalidCertificate(CertificateError::Other(OtherError(
                        Arc::new(other),
                    ))),
                },
            )?;

        if self.policy == PqTlsPolicy::HybridRequired
            && !catalyst_verified
            && info.primary_pq_algorithm.is_none()
        {
            return Err(Error::InvalidCertificate(CertificateError::Other(
                OtherError(Arc::new(PqCertError::PqCertificateRequired)),
            )));
        }
        Ok(verified)
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        self.inner.verify_tls12_signature(message, cert, dss)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        self.inner.verify_tls13_signature(message, cert, dss)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.inner.supported_verify_schemes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalyst_dual_signed_certificate_verifies_and_detects_tampering() {
        let (sk, _pk) = slh_dsa::SigningKey::from_seeds([0xA1; 16], [0xB2; 16], [0xC3; 16]);
        // Minimal TBS prefix: version [0] v3 + serialNumber INTEGER 1
        let tbs_prefix = [0xA0, 0x03, 0x02, 0x01, 0x02, 0x02, 0x01, 0x01];
        let der = build_catalyst_signed_der(&tbs_prefix, &sk);

        let (info, verified) = verify_catalyst_certificate(&der, None).expect("verify catalyst");
        assert!(verified);
        assert_eq!(info.alt_signature_algorithm, Some("SLH-DSA-SHA2-128f"));
        assert!(info.has_pq_extension());

        // Tampering with serialNumber inside TBS must fail Catalyst verification.
        let mut tampered = der.clone();
        // Find serialNumber byte sequence [0x02, 0x01, 0x01] and flip it to 0x02
        let pos = tampered
            .windows(3)
            .position(|w| w == [0x02, 0x01, 0x01])
            .expect("serial");
        tampered[pos + 2] = 0x02;
        assert_eq!(
            verify_catalyst_certificate(&tampered, None).unwrap_err(),
            PqCertError::InvalidCatalystSignature
        );
    }
}
