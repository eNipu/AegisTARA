# ADR 0077: Hybrid Post-Quantum Cryptography and Certificates

- **Status:** Accepted
- **Date:** 2026-12-06
- **Scope:** `aegis-auth`, `aegis-license`, `aegis-server`

## Context

Automotive vehicle programs span 10–15 years of production and field life under ISO/SAE 21434 and UN R155. Confidential TARA data in transit (gRPC, OIDC, PostgreSQL TLS, Jira/AI connectors) is exposed to *harvest-now, decrypt-later* threats, and offline signed license/update artifacts (`aegis-license`) serve as long-lived trust anchors.

At the same time, AegisTARA enforces strict dependency governance (decision D5 / `deny.toml`), `#![forbid(unsafe_code)]`, and zero OpenSSL or `aws-lc` C/assembly dependencies in the core auth/license crates.

## Decision

Adopt **hybrid post-quantum cryptography** across transport, certificates, offline signing, and key derivation — pairing classical primitives with NIST FIPS 203/205 post-quantum algorithms so security holds as long as *either* primitive remains unbroken:

1. **TLS 1.3 Hybrid Key Exchange (`aegis-auth::pq::hybrid_kx`, `aegis-auth::tls`)**
   - Implement **NIST FIPS 203 ML-KEM-768** and **NIST FIPS 202 SHA-3/SHAKE** in pure `#![forbid(unsafe_code)]` Rust.
   - Combine ML-KEM-768 with `ring`'s `X25519` into **`X25519MLKEM768`** (`NamedGroup::X25519MLKEM768`, `0x11EC`) following IETF `draft-ietf-tls-ecdhe-mlkem` (`ML-KEM-768 || X25519`).
   - Install `X25519MLKEM768` as the highest-priority key-exchange group in `aegis_auth::tls`.
   - Controlled by `AEGIS_TLS_PQ_POLICY`:
     - `hybrid_preferred` (default): offers `X25519MLKEM768` first with seamless classical `X25519`/`P-256`/`P-384` fallback for legacy peers.
     - `hybrid_required`: TLS 1.3 only, `X25519MLKEM768` only, refusing any classical downgrade.

2. **Hybrid Post-Quantum X.509v3 Certificate Verification (`aegis-auth::pq::cert`)**
   - Wrap `rustls::client::WebPkiServerVerifier` in `HybridPqCertVerifier` so classical WebPKI chain, hostname, and validity checks are always enforced first.
   - Inspect X.509v3 certificates for NIST FIPS 204/205 (`ML-DSA-44/65/87`, `SLH-DSA-*`), IETF LAMPS Composite OIDs, and **ITU-T X.509 Catalyst Dual-Signature Extensions** (`2.5.29.72` `subjectAltPublicKeyInfo`, `2.5.29.73` `altSignatureAlgorithm`, `2.5.29.74` `altSignatureValue`).
   - Cryptographically verify `SLH-DSA-SHA2-128f` (`2.16.840.1.101.3.4.3.21`) Catalyst dual signatures over canonical `TBSCertificate` (with `altSignatureValue` omitted per ITU-T X.509 §9.8) whenever present; under `hybrid_required`, reject classical-only peer certificates.

3. **Hybrid Dual-Signed Offline Licenses & Update Manifests (`aegis-license`)**
   - Support 4-part hybrid envelopes (`<TAG>.<payload>.<ed25519_sig>.<slh_dsa_sig>`) combining **Ed25519** and **NIST FIPS 205 `SLH-DSA-SHA2-128f`** (SHA-256 based, 128-bit PQ security).
   - Extend `TrustedKeys` to parse optional `slh-dsa-sha2-128f:<b64>` paired public keys and support strict `with_pq_required(true)` enforcement while preserving full backward compatibility with v1 Ed25519 files.
   - Keep `PqSigningKey` behind the `issuer` feature so shipped client and server binaries remain verifier-only.

4. **Symmetric At-Rest Encryption & Domain Separation (`aegis-server`, `aegis-model`)**
   - Retain **AES-256-GCM**, **SHA-256** audit/op hash chains, and **Argon2id** (all providing ≥128-bit post-quantum security against Grover's algorithm).
   - Derive distinct 256-bit AES-256-GCM subkeys from `AEGIS_SECRET_KEY` using **HKDF-SHA-256** with explicit domain strings (`aegis-tara/v1/connectors-aes256gcm`, `aegis-tara/v1/ai-gateway-aes256gcm`).

## Consequences

- Zero new third-party dependencies (`Cargo.lock` and `deny.toml` remain unchanged).
- Every outgoing TLS connection from `aegis-client` and `aegis-server` automatically negotiates `X25519MLKEM768` with PQ-capable servers and proxies (Cloudflare, modern Envoy/Nginx/Rustls, etc.) today without breaking legacy peers.
- Customers operating under CNSA 2.0 / BSI TR-02102 / NIST IR 8547 transition mandates can opt into strict `AEGIS_TLS_PQ_POLICY=hybrid_required` and hybrid dual-signed licenses.
