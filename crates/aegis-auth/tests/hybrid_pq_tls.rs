//! End-to-end TLS 1.3 hybrid post-quantum handshake tests:
//! - `X25519MLKEM768` (`0x11EC`) negotiation between `aegis_auth::tls` client and hybrid server
//! - Seamless fallback to classical `X25519` under `PqTlsPolicy::HybridPreferred`
//! - Strict refusal of classical KEX and classical-only certs under `PqTlsPolicy::HybridRequired`
//! - Full TLS 1.3 handshake with an ITU-T X.509 Catalyst dual-signed certificate (`Ed25519 + SLH-DSA-SHA2-128f`)

use std::io::{Read as _, Write as _};
use std::sync::Arc;

use aegis_auth::pq::{PqTlsPolicy, hybrid_crypto_provider, slh_dsa};
use aegis_auth::tls::config_with_policy;
use ring::rand::SystemRandom;
use ring::signature::{Ed25519KeyPair, KeyPair as _};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName};
use rustls::{ClientConnection, NamedGroup, RootCertStore, ServerConfig, ServerConnection};

fn der_tlv(tag: u8, payload: &[u8]) -> Vec<u8> {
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

fn der_seq(parts: &[&[u8]]) -> Vec<u8> {
    let mut body = Vec::new();
    for p in parts {
        body.extend_from_slice(p);
    }
    der_tlv(0x30, &body)
}

fn der_bit_string(bytes: &[u8]) -> Vec<u8> {
    let mut body = Vec::with_capacity(1 + bytes.len());
    body.push(0);
    body.extend_from_slice(bytes);
    der_tlv(0x03, &body)
}

fn der_ext(oid: &[u8], critical: bool, value: &[u8]) -> Vec<u8> {
    let oid_tlv = der_tlv(0x06, oid);
    let val_tlv = der_tlv(0x04, value);
    if critical {
        let crit = der_tlv(0x01, &[0xFF]);
        der_seq(&[&oid_tlv, &crit, &val_tlv])
    } else {
        der_seq(&[&oid_tlv, &val_tlv])
    }
}

fn der_cn(cn: &str) -> Vec<u8> {
    let cn_oid = der_tlv(0x06, &[0x55, 0x04, 0x03]);
    let cn_val = der_tlv(0x0C, cn.as_bytes());
    let rdn = der_tlv(0x31, &der_seq(&[&cn_oid, &cn_val]));
    der_seq(&[&rdn])
}

/// Generates a real Ed25519 root CA certificate and a signed `localhost` leaf
/// certificate, optionally carrying ITU-T X.509 Catalyst dual-signature
/// extensions signed with NIST FIPS 205 `SLH-DSA-SHA2-128f`.
fn make_ca_and_leaf(
    catalyst_pq: Option<&slh_dsa::SigningKey>,
) -> (
    CertificateDer<'static>,
    CertificateDer<'static>,
    PrivateKeyDer<'static>,
) {
    let rng = SystemRandom::new();
    let ca_pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng).expect("ca ed25519");
    let ca_kp = Ed25519KeyPair::from_pkcs8(ca_pkcs8.as_ref()).expect("ca kp");
    let leaf_pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng).expect("leaf ed25519");
    let leaf_kp = Ed25519KeyPair::from_pkcs8(leaf_pkcs8.as_ref()).expect("leaf kp");

    let ed_oid = der_tlv(0x06, &[0x2B, 0x65, 0x70]);
    let ed_alg = der_seq(&[&ed_oid]);
    let version = der_tlv(0xA0, &der_tlv(0x02, &[0x02]));
    let not_before = der_tlv(0x17, b"200101000000Z");
    let not_after = der_tlv(0x17, b"400101000000Z");
    let validity = der_seq(&[&not_before, &not_after]);
    let ca_name = der_cn("AegisTARA Test Root CA");
    let leaf_name = der_cn("localhost");

    // 1. Root CA certificate (BasicConstraints CA=true)
    let ca_spki = der_seq(&[&ed_alg, &der_bit_string(ca_kp.public_key().as_ref())]);
    let ca_bc = der_ext(
        &[0x55, 0x1D, 0x13],
        true,
        &der_seq(&[&der_tlv(0x01, &[0xFF])]),
    );
    let ca_exts = der_tlv(0xA3, &der_tlv(0x30, &ca_bc));
    let ca_tbs = der_seq(&[
        &version,
        &der_tlv(0x02, &[0x01]),
        &ed_alg,
        &ca_name,
        &validity,
        &ca_name,
        &ca_spki,
        &ca_exts,
    ]);
    let ca_sig = ca_kp.sign(&ca_tbs);
    let ca_der = der_seq(&[&ca_tbs, &ed_alg, &der_bit_string(ca_sig.as_ref())]);

    // 2. Leaf certificate (BasicConstraints CA=false, SAN=localhost, optional Catalyst PQ)
    let leaf_spki = der_seq(&[&ed_alg, &der_bit_string(leaf_kp.public_key().as_ref())]);
    let leaf_bc = der_ext(&[0x55, 0x1D, 0x13], true, &der_seq(&[]));
    let leaf_san = der_ext(
        &[0x55, 0x1D, 0x11],
        false,
        &der_seq(&[&der_tlv(0x82, b"localhost")]),
    );
    let mut exts = vec![leaf_bc, leaf_san];

    if let Some(pq_sk) = catalyst_pq {
        let slh_oid = der_tlv(
            0x06,
            &[0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x03, 0x15],
        );
        let slh_alg = der_seq(&[&slh_oid]);
        let pq_pk = pq_sk.public_key();
        let alt_spki = der_seq(&[&slh_alg, &der_bit_string(&pq_pk)]);
        exts.push(der_ext(&[0x55, 0x1D, 0x48], false, &alt_spki)); // 2.5.29.72
        exts.push(der_ext(&[0x55, 0x1D, 0x49], false, &slh_alg)); // 2.5.29.73

        let mut exts_body = Vec::new();
        for e in &exts {
            exts_body.extend_from_slice(e);
        }
        let exts_wrap = der_tlv(0xA3, &der_tlv(0x30, &exts_body));
        let canon_tbs = der_seq(&[
            &version,
            &der_tlv(0x02, &[0x02]),
            &ed_alg,
            &ca_name,
            &validity,
            &leaf_name,
            &leaf_spki,
            &exts_wrap,
        ]);
        let pq_sig = pq_sk.sign(&canon_tbs);
        exts.push(der_ext(
            &[0x55, 0x1D, 0x4A],
            false,
            &der_bit_string(&pq_sig),
        )); // 2.5.29.74
    }

    let mut all_exts_body = Vec::new();
    for e in &exts {
        all_exts_body.extend_from_slice(e);
    }
    let leaf_exts = der_tlv(0xA3, &der_tlv(0x30, &all_exts_body));
    let leaf_tbs = der_seq(&[
        &version,
        &der_tlv(0x02, &[0x02]),
        &ed_alg,
        &ca_name,
        &validity,
        &leaf_name,
        &leaf_spki,
        &leaf_exts,
    ]);
    let leaf_sig = ca_kp.sign(&leaf_tbs);
    let leaf_der = der_seq(&[&leaf_tbs, &ed_alg, &der_bit_string(leaf_sig.as_ref())]);

    (
        CertificateDer::from(ca_der),
        CertificateDer::from(leaf_der),
        PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(leaf_pkcs8.as_ref().to_vec())),
    )
}

fn drive_handshake(
    client: &mut ClientConnection,
    server: &mut ServerConnection,
) -> Result<(), rustls::Error> {
    let mut c2s = Vec::new();
    let mut s2c = Vec::new();
    for _ in 0..16 {
        c2s.clear();
        while client.wants_write() {
            let _ = client.write_tls(&mut c2s);
        }
        if !c2s.is_empty() {
            let mut slice = c2s.as_slice();
            while !slice.is_empty() {
                let n = server.read_tls(&mut slice).expect("server read_tls");
                if n == 0 {
                    break;
                }
                server.process_new_packets()?;
            }
        }
        s2c.clear();
        while server.wants_write() {
            let _ = server.write_tls(&mut s2c);
        }
        if !s2c.is_empty() {
            let mut slice = s2c.as_slice();
            while !slice.is_empty() {
                let n = client.read_tls(&mut slice).expect("client read_tls");
                if n == 0 {
                    break;
                }
                client.process_new_packets()?;
            }
        }
        if !client.is_handshaking()
            && !server.is_handshaking()
            && !client.wants_write()
            && !server.wants_write()
        {
            return Ok(());
        }
    }
    Ok(())
}

#[test]
fn tls13_negotiates_x25519mlkem768_and_verifies_catalyst_cert() {
    let (pq_sk, _) = slh_dsa::SigningKey::from_seeds([0x41; 16], [0x42; 16], [0x43; 16]);
    let (ca, leaf, key) = make_ca_and_leaf(Some(&pq_sk));

    let mut roots = RootCertStore::empty();
    roots.add(ca).expect("add root");

    let server_cfg = Arc::new(
        ServerConfig::builder_with_provider(hybrid_crypto_provider(PqTlsPolicy::HybridPreferred))
            .with_safe_default_protocol_versions()
            .expect("versions")
            .with_no_client_auth()
            .with_single_cert(vec![leaf], key)
            .expect("server cert"),
    );

    // HybridRequired client + hybrid server + Catalyst dual-signed cert -> succeeds with X25519MLKEM768!
    let client_cfg = config_with_policy(roots, PqTlsPolicy::HybridRequired).expect("client cfg");
    let mut client =
        ClientConnection::new(client_cfg, ServerName::try_from("localhost").expect("sni"))
            .expect("client");
    let mut server = ServerConnection::new(server_cfg).expect("server");

    drive_handshake(&mut client, &mut server).expect("hybrid PQ TLS 1.3 handshake");
    assert_eq!(
        client.negotiated_key_exchange_group().map(|g| g.name()),
        Some(NamedGroup::X25519MLKEM768)
    );

    // Exchange encrypted application data over the hybrid PQ TLS 1.3 tunnel.
    client.writer().write_all(b"ping-pq").expect("write");
    let mut buf = Vec::new();
    while client.wants_write() {
        let _ = client.write_tls(&mut buf);
    }
    let mut slice = buf.as_slice();
    while !slice.is_empty() {
        let _ = server.read_tls(&mut slice);
        server.process_new_packets().expect("decrypt");
    }
    let mut plain = [0_u8; 7];
    server.reader().read_exact(&mut plain).expect("read");
    assert_eq!(&plain, b"ping-pq");
}

#[test]
fn hybrid_preferred_falls_back_to_classical_while_hybrid_required_rejects() {
    let (ca, leaf, key) = make_ca_and_leaf(None);
    let mut roots = RootCertStore::empty();
    roots.add(ca).expect("add root");

    // Classical-only ring server (no ML-KEM, classical-only cert)
    let classical_server_cfg = Arc::new(
        ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_safe_default_protocol_versions()
            .expect("versions")
            .with_no_client_auth()
            .with_single_cert(vec![leaf], key)
            .expect("server cert"),
    );

    // 1. HybridPreferred falls back cleanly to classical X25519.
    let pref_cfg =
        config_with_policy(roots.clone(), PqTlsPolicy::HybridPreferred).expect("pref cfg");
    let mut client =
        ClientConnection::new(pref_cfg, ServerName::try_from("localhost").expect("sni"))
            .expect("client");
    let mut server = ServerConnection::new(Arc::clone(&classical_server_cfg)).expect("server");
    drive_handshake(&mut client, &mut server).expect("classical fallback");
    assert_eq!(
        client.negotiated_key_exchange_group().map(|g| g.name()),
        Some(NamedGroup::X25519)
    );

    // 2. HybridRequired refuses classical-only server.
    let req_cfg = config_with_policy(roots, PqTlsPolicy::HybridRequired).expect("req cfg");
    let mut strict_client =
        ClientConnection::new(req_cfg, ServerName::try_from("localhost").expect("sni"))
            .expect("client");
    let mut server2 = ServerConnection::new(classical_server_cfg).expect("server2");
    assert!(
        drive_handshake(&mut strict_client, &mut server2).is_err(),
        "HybridRequired must reject classical-only server"
    );
}
