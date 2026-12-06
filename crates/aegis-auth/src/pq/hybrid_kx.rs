//! IETF `X25519MLKEM768` (`0x11EC`) hybrid post-quantum key exchange for
//! `rustls` (combining NIST FIPS 203 ML-KEM-768 with `ring`'s X25519).
//!
//! Wire layout per `draft-ietf-tls-ecdhe-mlkem`:
//! - Client key share (1216 bytes): `ML-KEM-768 ek (1184) || X25519 pk (32)`
//! - Server key share (1120 bytes): `ML-KEM-768 ct (1088) || X25519 pk (32)`
//! - Shared secret (64 bytes): `ML-KEM-768 ss (32) || X25519 ss (32)`

use rustls::crypto::{ActiveKeyExchange, CompletedKeyExchange, SharedSecret, SupportedKxGroup};
use rustls::{Error, NamedGroup, PeerMisbehaved, ProtocolVersion};

use super::ml_kem::{self, CT_LEN, DecapsulationKey, EK_LEN};

const X25519_SHARE_LEN: usize = 32;
const CLIENT_SHARE_LEN: usize = EK_LEN + X25519_SHARE_LEN;
const SERVER_SHARE_LEN: usize = CT_LEN + X25519_SHARE_LEN;

/// The `X25519MLKEM768` (`0x11EC`) hybrid post-quantum key exchange group.
pub static X25519MLKEM768: &dyn SupportedKxGroup = &X25519MlKem768;

#[derive(Debug)]
struct X25519MlKem768;

impl SupportedKxGroup for X25519MlKem768 {
    fn start(&self) -> Result<Box<dyn ActiveKeyExchange>, Error> {
        let classical = rustls::crypto::ring::kx_group::X25519.start()?;
        let (ek, dk) =
            ml_kem::keygen().map_err(|_| Error::General("ML-KEM-768 keygen RNG failure".into()))?;
        let mut combined_pub_key = Vec::with_capacity(CLIENT_SHARE_LEN);
        combined_pub_key.extend_from_slice(&ek);
        combined_pub_key.extend_from_slice(classical.pub_key());
        Ok(Box::new(ActiveX25519MlKem768 {
            classical,
            dk,
            combined_pub_key,
        }))
    }

    fn start_and_complete(&self, client_share: &[u8]) -> Result<CompletedKeyExchange, Error> {
        if client_share.len() != CLIENT_SHARE_LEN {
            return Err(Error::PeerMisbehaved(PeerMisbehaved::InvalidKeyShare));
        }
        let (pq_ek, cl_pk) = client_share.split_at(EK_LEN);
        let cl = rustls::crypto::ring::kx_group::X25519.start_and_complete(cl_pk)?;
        let (ct, pq_ss) = ml_kem::encaps(pq_ek)
            .map_err(|_| Error::PeerMisbehaved(PeerMisbehaved::InvalidKeyShare))?;

        let mut pub_key = Vec::with_capacity(SERVER_SHARE_LEN);
        pub_key.extend_from_slice(&ct);
        pub_key.extend_from_slice(&cl.pub_key);

        let mut secret = Vec::with_capacity(pq_ss.len() + cl.secret.secret_bytes().len());
        secret.extend_from_slice(&pq_ss);
        secret.extend_from_slice(cl.secret.secret_bytes());

        Ok(CompletedKeyExchange {
            group: NamedGroup::X25519MLKEM768,
            pub_key,
            secret: SharedSecret::from(secret),
        })
    }

    fn ffdhe_group(&self) -> Option<rustls::ffdhe_groups::FfdheGroup<'static>> {
        None
    }

    fn name(&self) -> NamedGroup {
        NamedGroup::X25519MLKEM768
    }

    fn usable_for_version(&self, version: ProtocolVersion) -> bool {
        version == ProtocolVersion::TLSv1_3
    }
}

struct ActiveX25519MlKem768 {
    classical: Box<dyn ActiveKeyExchange>,
    dk: DecapsulationKey,
    combined_pub_key: Vec<u8>,
}

impl ActiveKeyExchange for ActiveX25519MlKem768 {
    fn complete(self: Box<Self>, peer_pub_key: &[u8]) -> Result<SharedSecret, Error> {
        if peer_pub_key.len() != SERVER_SHARE_LEN {
            return Err(Error::PeerMisbehaved(PeerMisbehaved::InvalidKeyShare));
        }
        let (pq_ct, cl_pk) = peer_pub_key.split_at(CT_LEN);
        let cl_secret = self.classical.complete(cl_pk)?;
        let pq_secret = ml_kem::decaps(&self.dk, pq_ct)
            .map_err(|_| Error::PeerMisbehaved(PeerMisbehaved::InvalidKeyShare))?;

        let mut secret = Vec::with_capacity(pq_secret.len() + cl_secret.secret_bytes().len());
        secret.extend_from_slice(&pq_secret);
        secret.extend_from_slice(cl_secret.secret_bytes());
        Ok(SharedSecret::from(secret))
    }

    fn hybrid_component(&self) -> Option<(NamedGroup, &[u8])> {
        Some((self.classical.group(), self.classical.pub_key()))
    }

    fn complete_hybrid_component(
        self: Box<Self>,
        peer_pub_key: &[u8],
    ) -> Result<SharedSecret, Error> {
        self.classical.complete(peer_pub_key)
    }

    fn pub_key(&self) -> &[u8] {
        &self.combined_pub_key
    }

    fn ffdhe_group(&self) -> Option<rustls::ffdhe_groups::FfdheGroup<'static>> {
        None
    }

    fn group(&self) -> NamedGroup {
        NamedGroup::X25519MLKEM768
    }
}
