//! Integration tests for hybrid post-quantum (`Ed25519 + NIST FIPS 205 SLH-DSA-SHA2-128f`)
//! offline license signing and verification.

use aegis_license::{Issuer, License, LicenseError, PqSigningKey, TrustedKeys};

fn sample_license(kid: &str) -> License {
    License {
        version: 1,
        kid: kid.to_owned(),
        id: "lic-pq-001".to_owned(),
        customer: "Acme Automotive GmbH".to_owned(),
        seats: 25,
        issued_at: 1_700_000_000,
        expires_at: 1_900_000_000,
        grace_days: 14,
        features: vec!["ai-gateway".to_owned(), "iso21434".to_owned()],
    }
}

#[test]
fn hybrid_pq_license_signs_verifies_and_enforces_pq_required_policy() {
    let (pkcs8, ed_pk) = Issuer::generate().expect("ed25519 keygen");
    let (pq_sk, pq_pk) = PqSigningKey::from_seeds([0x51; 16], [0x52; 16], [0x53; 16]);
    let hybrid_issuer = Issuer::from_pkcs8(&pkcs8)
        .expect("issuer")
        .with_pq_key(pq_sk);
    let classical_issuer = Issuer::from_pkcs8(&pkcs8).expect("classical issuer");

    let lic = sample_license("vendor-2026-pq");
    let hybrid_text = hybrid_issuer.sign(&lic).expect("sign hybrid");
    assert_eq!(
        hybrid_text.split('.').count(),
        4,
        "hybrid envelope has 4 dot-separated parts"
    );

    let classical_text = classical_issuer.sign(&lic).expect("sign classical");
    assert_eq!(classical_text.split('.').count(), 3);

    // Hybrid TrustedKeys (transition mode): accepts both hybrid and classical.
    let keys = TrustedKeys::single_hybrid("vendor-2026-pq", ed_pk, pq_pk).expect("keys");
    assert_eq!(
        License::verify(&hybrid_text, &keys).expect("verify hybrid"),
        lic
    );
    assert_eq!(
        License::verify(&classical_text, &keys).expect("verify classical"),
        lic
    );

    // Hybrid TrustedKeys (strict PQ-required mode): accepts hybrid, refuses classical-only.
    let strict_keys = keys.clone().with_pq_required(true);
    assert_eq!(
        License::verify(&hybrid_text, &strict_keys).expect("verify hybrid strict"),
        lic
    );
    assert_eq!(
        License::verify(&classical_text, &strict_keys).unwrap_err(),
        LicenseError::BadSignature
    );

    // Tampering with the SLH-DSA signature part must fail verification.
    let mut parts: Vec<String> = hybrid_text.split('.').map(str::to_owned).collect();
    let last_char = parts[3].pop().expect("sig char");
    parts[3].push(if last_char == 'A' { 'B' } else { 'A' });
    let tampered_pq = parts.join(".");
    assert_eq!(
        License::verify(&tampered_pq, &keys).unwrap_err(),
        LicenseError::BadSignature
    );

    // Parsing a hybrid key line from text works cleanly.
    use base64::Engine as _;
    let ed_b64 = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(ed_pk);
    let pq_b64 = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(pq_pk);
    let parsed = TrustedKeys::parse(&format!(
        "vendor-2026-pq {ed_b64} slh-dsa-sha2-128f:{pq_b64}\n"
    ))
    .expect("parse hybrid key line")
    .with_pq_required(true);
    assert_eq!(
        License::verify(&hybrid_text, &parsed).expect("parsed verify"),
        lic
    );
}
