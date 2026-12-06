//! Pure safe Rust **NIST FIPS 205 `SLH-DSA-SHA2-128f`** verifier (and signer
//! under feature `issuer`) for hybrid post-quantum license and update manifest
//! dual signatures (`Ed25519 + SLH-DSA-SHA2-128f`).

use ring::digest::{Context, SHA256};
#[cfg(any(feature = "issuer", test))]
use ring::hmac;
#[cfg(any(feature = "issuer", test))]
use ring::rand::{SecureRandom as _, SystemRandom};

const N: usize = 16;
const H: usize = 66;
const D: usize = 22;
const HP: usize = 3;
const A: usize = 6;
const K: usize = 33;
const W: usize = 16;
const LEN1: usize = 32;
const LEN2: usize = 3;
const WOTS_LEN: usize = LEN1 + LEN2;
const M_BYTES: usize = 34;

/// `SLH-DSA-SHA2-128f` public key length in bytes.
pub const PK_LEN: usize = 2 * N;
/// `SLH-DSA-SHA2-128f` secret key length in bytes.
pub const SK_LEN: usize = 4 * N;
/// `SLH-DSA-SHA2-128f` signature length in bytes (`17,088`).
pub const SIG_LEN: usize = N + K * (1 + A) * N + D * (WOTS_LEN + HP) * N;

const ADRS_WOTS_HASH: u32 = 0;
const ADRS_WOTS_PK: u32 = 1;
const ADRS_TREE: u32 = 2;
const ADRS_FORS_TREE: u32 = 3;
const ADRS_FORS_ROOTS: u32 = 4;
#[cfg(any(feature = "issuer", test))]
const ADRS_WOTS_PRF: u32 = 5;
#[cfg(any(feature = "issuer", test))]
const ADRS_FORS_PRF: u32 = 6;

#[derive(Clone, Copy)]
struct Adrs([u8; 32]);

impl Adrs {
    const fn new() -> Self {
        Self([0_u8; 32])
    }

    fn set_layer(&mut self, layer: u32) {
        self.0[0..4].copy_from_slice(&layer.to_be_bytes());
    }

    fn set_tree(&mut self, tree: u64) {
        self.0[4..8].fill(0);
        self.0[8..16].copy_from_slice(&tree.to_be_bytes());
    }

    fn set_type_and_clear(&mut self, ty: u32) {
        self.0[16..20].copy_from_slice(&ty.to_be_bytes());
        self.0[20..32].fill(0);
    }

    fn set_keypair(&mut self, kp: u32) {
        self.0[20..24].copy_from_slice(&kp.to_be_bytes());
    }

    fn set_chain(&mut self, chain: u32) {
        self.0[24..28].copy_from_slice(&chain.to_be_bytes());
    }

    fn set_tree_height(&mut self, height: u32) {
        self.0[24..28].copy_from_slice(&height.to_be_bytes());
    }

    fn set_hash(&mut self, hash: u32) {
        self.0[28..32].copy_from_slice(&hash.to_be_bytes());
    }

    fn set_tree_index(&mut self, idx: u32) {
        self.0[28..32].copy_from_slice(&idx.to_be_bytes());
    }

    fn keypair(&self) -> u32 {
        u32::from_be_bytes(self.0[20..24].try_into().expect("4"))
    }

    fn compressed(&self) -> [u8; 22] {
        let mut c = [0_u8; 22];
        c[0] = self.0[3];
        c[1..9].copy_from_slice(&self.0[8..16]);
        c[9] = self.0[19];
        c[10..22].copy_from_slice(&self.0[20..32]);
        c
    }
}

fn t_hash(pk_seed: &[u8; N], adrs: &Adrs, parts: &[&[u8]]) -> [u8; N] {
    let pad = [0_u8; 64 - N];
    let adrsc = adrs.compressed();
    let mut ctx = Context::new(&SHA256);
    ctx.update(pk_seed);
    ctx.update(&pad);
    ctx.update(&adrsc);
    for p in parts {
        ctx.update(p);
    }
    let d = ctx.finish();
    let mut out = [0_u8; N];
    out.copy_from_slice(&d.as_ref()[..N]);
    out
}

#[cfg(any(feature = "issuer", test))]
fn prf(pk_seed: &[u8; N], sk_seed: &[u8; N], adrs: &Adrs) -> [u8; N] {
    t_hash(pk_seed, adrs, &[sk_seed])
}

#[cfg(any(feature = "issuer", test))]
fn prf_msg(sk_prf: &[u8; N], opt_rand: &[u8; N], msg: &[u8]) -> [u8; N] {
    let key = hmac::Key::new(hmac::HMAC_SHA256, sk_prf);
    let mut ctx = hmac::Context::with_key(&key);
    ctx.update(opt_rand);
    ctx.update(msg);
    let tag = ctx.sign();
    let mut out = [0_u8; N];
    out.copy_from_slice(&tag.as_ref()[..N]);
    out
}

fn h_msg(r: &[u8; N], pk_seed: &[u8; N], pk_root: &[u8; N], msg: &[u8]) -> [u8; M_BYTES] {
    let mut inner = Context::new(&SHA256);
    inner.update(r);
    inner.update(pk_seed);
    inner.update(pk_root);
    inner.update(msg);
    let inner_digest = inner.finish();

    let mut out = [0_u8; M_BYTES];
    let mut written = 0_usize;
    let mut counter = 0_u32;
    while written < M_BYTES {
        let mut mgf = Context::new(&SHA256);
        mgf.update(r);
        mgf.update(pk_seed);
        mgf.update(inner_digest.as_ref());
        mgf.update(&counter.to_be_bytes());
        let block = mgf.finish();
        let take = (M_BYTES - written).min(32);
        out[written..written + take].copy_from_slice(&block.as_ref()[..take]);
        written += take;
        counter += 1;
    }
    out
}

fn wots_chain(
    mut x: [u8; N],
    start: usize,
    steps: usize,
    pk_seed: &[u8; N],
    adrs: &mut Adrs,
) -> [u8; N] {
    for j in start..(start + steps) {
        adrs.set_hash(j as u32);
        x = t_hash(pk_seed, adrs, &[&x]);
    }
    x
}

fn wots_msg_digits(msg: &[u8; N]) -> [usize; WOTS_LEN] {
    let mut digits = [0_usize; WOTS_LEN];
    let mut csum = 0_usize;
    for (i, &b) in msg.iter().enumerate() {
        let hi = usize::from(b >> 4);
        let lo = usize::from(b & 0x0F);
        digits[2 * i] = hi;
        digits[2 * i + 1] = lo;
        csum += (W - 1 - hi) + (W - 1 - lo);
    }
    digits[LEN1] = (csum >> 8) & 0x0F;
    digits[LEN1 + 1] = (csum >> 4) & 0x0F;
    digits[LEN1 + 2] = csum & 0x0F;
    digits
}

#[cfg(any(feature = "issuer", test))]
fn wots_pk_gen(sk_seed: &[u8; N], pk_seed: &[u8; N], adrs: &Adrs) -> [u8; N] {
    let mut sk_adrs = *adrs;
    sk_adrs.set_type_and_clear(ADRS_WOTS_PRF);
    sk_adrs.set_keypair(adrs.keypair());
    let mut chain_adrs = *adrs;
    let mut flat = Vec::with_capacity(WOTS_LEN * N);
    for i in 0..WOTS_LEN {
        sk_adrs.set_chain(i as u32);
        let sk = prf(pk_seed, sk_seed, &sk_adrs);
        chain_adrs.set_chain(i as u32);
        flat.extend_from_slice(&wots_chain(sk, 0, W - 1, pk_seed, &mut chain_adrs));
    }
    let mut pk_adrs = *adrs;
    pk_adrs.set_type_and_clear(ADRS_WOTS_PK);
    pk_adrs.set_keypair(adrs.keypair());
    t_hash(pk_seed, &pk_adrs, &[&flat])
}

#[cfg(any(feature = "issuer", test))]
fn wots_sign(msg: &[u8; N], sk_seed: &[u8; N], pk_seed: &[u8; N], adrs: &Adrs) -> Vec<u8> {
    let digits = wots_msg_digits(msg);
    let mut sk_adrs = *adrs;
    sk_adrs.set_type_and_clear(ADRS_WOTS_PRF);
    sk_adrs.set_keypair(adrs.keypair());
    let mut chain_adrs = *adrs;
    let mut sig = Vec::with_capacity(WOTS_LEN * N);
    for (i, &d) in digits.iter().enumerate() {
        sk_adrs.set_chain(i as u32);
        let sk = prf(pk_seed, sk_seed, &sk_adrs);
        chain_adrs.set_chain(i as u32);
        sig.extend_from_slice(&wots_chain(sk, 0, d, pk_seed, &mut chain_adrs));
    }
    sig
}

fn wots_pk_from_sig(sig: &[u8], msg: &[u8; N], pk_seed: &[u8; N], adrs: &Adrs) -> [u8; N] {
    let digits = wots_msg_digits(msg);
    let mut chain_adrs = *adrs;
    let mut flat = Vec::with_capacity(WOTS_LEN * N);
    for (i, &d) in digits.iter().enumerate() {
        chain_adrs.set_chain(i as u32);
        let chunk: [u8; N] = sig[i * N..(i + 1) * N].try_into().expect("N");
        flat.extend_from_slice(&wots_chain(chunk, d, W - 1 - d, pk_seed, &mut chain_adrs));
    }
    let mut pk_adrs = *adrs;
    pk_adrs.set_type_and_clear(ADRS_WOTS_PK);
    pk_adrs.set_keypair(adrs.keypair());
    t_hash(pk_seed, &pk_adrs, &[&flat])
}

#[cfg(any(feature = "issuer", test))]
fn xmss_node(
    sk_seed: &[u8; N],
    idx: u32,
    height: u32,
    pk_seed: &[u8; N],
    adrs: &mut Adrs,
) -> [u8; N] {
    if height == 0 {
        adrs.set_type_and_clear(ADRS_WOTS_HASH);
        adrs.set_keypair(idx);
        wots_pk_gen(sk_seed, pk_seed, adrs)
    } else {
        let left = xmss_node(sk_seed, 2 * idx, height - 1, pk_seed, adrs);
        let right = xmss_node(sk_seed, 2 * idx + 1, height - 1, pk_seed, adrs);
        adrs.set_type_and_clear(ADRS_TREE);
        adrs.set_tree_height(height);
        adrs.set_tree_index(idx);
        t_hash(pk_seed, adrs, &[&left, &right])
    }
}

#[cfg(any(feature = "issuer", test))]
fn xmss_sign(
    msg: &[u8; N],
    sk_seed: &[u8; N],
    idx: u32,
    pk_seed: &[u8; N],
    adrs: &mut Adrs,
) -> Vec<u8> {
    let mut auth = Vec::with_capacity(HP * N);
    for j in 0..HP {
        let sibling = (idx >> j) ^ 1;
        auth.extend_from_slice(&xmss_node(sk_seed, sibling, j as u32, pk_seed, adrs));
    }
    adrs.set_type_and_clear(ADRS_WOTS_HASH);
    adrs.set_keypair(idx);
    let mut out = wots_sign(msg, sk_seed, pk_seed, adrs);
    out.extend_from_slice(&auth);
    out
}

fn xmss_pk_from_sig(
    idx: u32,
    sig_xmss: &[u8],
    msg: &[u8; N],
    pk_seed: &[u8; N],
    adrs: &mut Adrs,
) -> [u8; N] {
    adrs.set_type_and_clear(ADRS_WOTS_HASH);
    adrs.set_keypair(idx);
    let mut node = wots_pk_from_sig(&sig_xmss[..WOTS_LEN * N], msg, pk_seed, adrs);
    let auth = &sig_xmss[WOTS_LEN * N..];
    adrs.set_type_and_clear(ADRS_TREE);
    let mut cur_idx = idx;
    for j in 0..HP {
        adrs.set_tree_height((j + 1) as u32);
        let sib = &auth[j * N..(j + 1) * N];
        if cur_idx & 1 == 0 {
            cur_idx >>= 1;
            adrs.set_tree_index(cur_idx);
            node = t_hash(pk_seed, adrs, &[&node, sib]);
        } else {
            cur_idx >>= 1;
            adrs.set_tree_index(cur_idx);
            node = t_hash(pk_seed, adrs, &[sib, &node]);
        }
    }
    node
}

#[cfg(any(feature = "issuer", test))]
fn fors_sk_gen(sk_seed: &[u8; N], pk_seed: &[u8; N], adrs: &Adrs, idx: u32) -> [u8; N] {
    let mut sk_adrs = *adrs;
    sk_adrs.set_type_and_clear(ADRS_FORS_PRF);
    sk_adrs.set_keypair(adrs.keypair());
    sk_adrs.set_tree_index(idx);
    prf(pk_seed, sk_seed, &sk_adrs)
}

#[cfg(any(feature = "issuer", test))]
fn fors_node(
    sk_seed: &[u8; N],
    idx: u32,
    height: u32,
    pk_seed: &[u8; N],
    adrs: &mut Adrs,
) -> [u8; N] {
    if height == 0 {
        let sk = fors_sk_gen(sk_seed, pk_seed, adrs, idx);
        adrs.set_tree_height(0);
        adrs.set_tree_index(idx);
        t_hash(pk_seed, adrs, &[&sk])
    } else {
        let left = fors_node(sk_seed, 2 * idx, height - 1, pk_seed, adrs);
        let right = fors_node(sk_seed, 2 * idx + 1, height - 1, pk_seed, adrs);
        adrs.set_tree_height(height);
        adrs.set_tree_index(idx);
        t_hash(pk_seed, adrs, &[&left, &right])
    }
}

fn extract_fors_indices(md: &[u8]) -> [u32; K] {
    let mut indices = [0_u32; K];
    for (i, slot) in indices.iter_mut().enumerate() {
        let mut val = 0_u32;
        for b in 0..A {
            let bit_pos = i * A + b;
            let bit = (md[bit_pos / 8] >> (7 - (bit_pos % 8))) & 1;
            val = (val << 1) | u32::from(bit);
        }
        *slot = val;
    }
    indices
}

#[cfg(any(feature = "issuer", test))]
fn fors_sign(md: &[u8], sk_seed: &[u8; N], pk_seed: &[u8; N], adrs: &mut Adrs) -> Vec<u8> {
    let indices = extract_fors_indices(md);
    let mut sig = Vec::with_capacity(K * (1 + A) * N);
    for (i, &idx) in indices.iter().enumerate() {
        let offset = (i as u32) << A;
        let sk = fors_sk_gen(sk_seed, pk_seed, adrs, offset + idx);
        sig.extend_from_slice(&sk);
        for j in 0..A {
            let sibling = (idx >> j) ^ 1;
            sig.extend_from_slice(&fors_node(
                sk_seed,
                (offset >> j) + sibling,
                j as u32,
                pk_seed,
                adrs,
            ));
        }
    }
    sig
}

fn fors_pk_from_sig(sig_fors: &[u8], md: &[u8], pk_seed: &[u8; N], adrs: &mut Adrs) -> [u8; N] {
    let indices = extract_fors_indices(md);
    let mut roots = Vec::with_capacity(K * N);
    let tree_stride = (1 + A) * N;
    for (i, &idx) in indices.iter().enumerate() {
        let chunk = &sig_fors[i * tree_stride..(i + 1) * tree_stride];
        let sk = &chunk[..N];
        let auth = &chunk[N..];
        let mut node_idx = ((i as u32) << A) + idx;
        adrs.set_tree_height(0);
        adrs.set_tree_index(node_idx);
        let mut node = t_hash(pk_seed, adrs, &[sk]);
        for j in 0..A {
            adrs.set_tree_height((j + 1) as u32);
            let sib = &auth[j * N..(j + 1) * N];
            if (idx >> j) & 1 == 0 {
                node_idx >>= 1;
                adrs.set_tree_index(node_idx);
                node = t_hash(pk_seed, adrs, &[&node, sib]);
            } else {
                node_idx >>= 1;
                adrs.set_tree_index(node_idx);
                node = t_hash(pk_seed, adrs, &[sib, &node]);
            }
        }
        roots.extend_from_slice(&node);
    }
    let mut pk_adrs = *adrs;
    pk_adrs.set_type_and_clear(ADRS_FORS_ROOTS);
    pk_adrs.set_keypair(adrs.keypair());
    t_hash(pk_seed, &pk_adrs, &[&roots])
}

fn split_digest(digest: &[u8; M_BYTES]) -> (&[u8], u64, u32) {
    let md = &digest[0..25];
    let idx_tree_raw = u64::from_be_bytes(digest[25..33].try_into().expect("8"));
    let idx_tree = idx_tree_raw & ((1_u64 << (H - HP)) - 1);
    let idx_leaf = u32::from(digest[33]) & ((1_u32 << HP) - 1);
    (md, idx_tree, idx_leaf)
}

/// `SLH-DSA-SHA2-128f` secret signing key (issuer-only, zeroized on drop).
#[cfg(any(feature = "issuer", test))]
pub struct PqSigningKey([u8; SK_LEN]);

#[cfg(any(feature = "issuer", test))]
impl Drop for PqSigningKey {
    fn drop(&mut self) {
        self.0.fill(0);
    }
}

#[cfg(any(feature = "issuer", test))]
impl PqSigningKey {
    /// Generates a fresh `SLH-DSA-SHA2-128f` key pair.
    ///
    /// # Errors
    ///
    /// Returns [`crate::LicenseError::Signing`] if OS CSPRNG fails.
    pub fn generate() -> Result<(Self, [u8; PK_LEN]), crate::LicenseError> {
        let rng = SystemRandom::new();
        let mut sk_seed = [0_u8; N];
        let mut sk_prf = [0_u8; N];
        let mut pk_seed = [0_u8; N];
        rng.fill(&mut sk_seed)
            .map_err(|_| crate::LicenseError::Signing)?;
        rng.fill(&mut sk_prf)
            .map_err(|_| crate::LicenseError::Signing)?;
        rng.fill(&mut pk_seed)
            .map_err(|_| crate::LicenseError::Signing)?;
        Ok(Self::from_seeds(sk_seed, sk_prf, pk_seed))
    }

    /// Deterministic key generation from 3 seeds.
    #[must_use]
    pub fn from_seeds(sk_seed: [u8; N], sk_prf: [u8; N], pk_seed: [u8; N]) -> (Self, [u8; PK_LEN]) {
        let mut adrs = Adrs::new();
        adrs.set_layer((D - 1) as u32);
        let pk_root = xmss_node(&sk_seed, 0, HP as u32, &pk_seed, &mut adrs);
        let mut sk = [0_u8; SK_LEN];
        sk[0..N].copy_from_slice(&sk_seed);
        sk[N..2 * N].copy_from_slice(&sk_prf);
        sk[2 * N..3 * N].copy_from_slice(&pk_seed);
        sk[3 * N..4 * N].copy_from_slice(&pk_root);
        let mut pk = [0_u8; PK_LEN];
        pk[0..N].copy_from_slice(&pk_seed);
        pk[N..2 * N].copy_from_slice(&pk_root);
        (Self(sk), pk)
    }

    /// Reconstructs from the 64-byte raw secret key encoding.
    #[must_use]
    pub fn from_bytes(bytes: [u8; SK_LEN]) -> Self {
        Self(bytes)
    }

    /// Returns the raw 64-byte secret key encoding.
    #[must_use]
    pub fn to_bytes(&self) -> &[u8; SK_LEN] {
        &self.0
    }

    /// Returns the 32-byte public key.
    #[must_use]
    pub fn public_key(&self) -> [u8; PK_LEN] {
        self.0[2 * N..4 * N].try_into().expect("32")
    }

    /// Signs `message` with FIPS 205 `SLH-DSA-SHA2-128f`.
    #[must_use]
    pub fn sign(&self, message: &[u8]) -> Vec<u8> {
        let sk_seed: [u8; N] = self.0[0..N].try_into().expect("N");
        let sk_prf: [u8; N] = self.0[N..2 * N].try_into().expect("N");
        let pk_seed: [u8; N] = self.0[2 * N..3 * N].try_into().expect("N");
        let pk_root: [u8; N] = self.0[3 * N..4 * N].try_into().expect("N");

        let mut m_prime = Vec::with_capacity(2 + message.len());
        m_prime.push(0);
        m_prime.push(0);
        m_prime.extend_from_slice(message);

        let r = prf_msg(&sk_prf, &pk_seed, &m_prime);
        let digest = h_msg(&r, &pk_seed, &pk_root, &m_prime);
        let (md, mut idx_tree, mut idx_leaf) = split_digest(&digest);

        let mut adrs = Adrs::new();
        adrs.set_tree(idx_tree);
        adrs.set_type_and_clear(ADRS_FORS_TREE);
        adrs.set_keypair(idx_leaf);
        let sig_fors = fors_sign(md, &sk_seed, &pk_seed, &mut adrs);
        let mut cur_root = fors_pk_from_sig(&sig_fors, md, &pk_seed, &mut adrs);

        let mut sig = Vec::with_capacity(SIG_LEN);
        sig.extend_from_slice(&r);
        sig.extend_from_slice(&sig_fors);

        for layer in 0..D {
            let mut ht_adrs = Adrs::new();
            ht_adrs.set_layer(layer as u32);
            ht_adrs.set_tree(idx_tree);
            let sig_xmss = xmss_sign(&cur_root, &sk_seed, idx_leaf, &pk_seed, &mut ht_adrs);
            cur_root = xmss_pk_from_sig(idx_leaf, &sig_xmss, &cur_root, &pk_seed, &mut ht_adrs);
            sig.extend_from_slice(&sig_xmss);
            idx_leaf = (idx_tree & ((1_u64 << HP) - 1)) as u32;
            idx_tree >>= HP;
        }
        sig
    }
}

/// Verifies a FIPS 205 `SLH-DSA-SHA2-128f` signature over `message`.
#[must_use]
pub fn verify(pk: &[u8; PK_LEN], message: &[u8], signature: &[u8]) -> bool {
    if signature.len() != SIG_LEN {
        return false;
    }
    let pk_seed: [u8; N] = pk[0..N].try_into().expect("N");
    let pk_root: [u8; N] = pk[N..2 * N].try_into().expect("N");

    let mut m_prime = Vec::with_capacity(2 + message.len());
    m_prime.push(0);
    m_prime.push(0);
    m_prime.extend_from_slice(message);

    let r: [u8; N] = signature[0..N].try_into().expect("N");
    let digest = h_msg(&r, &pk_seed, &pk_root, &m_prime);
    let (md, mut idx_tree, mut idx_leaf) = split_digest(&digest);

    let fors_len = K * (1 + A) * N;
    let sig_fors = &signature[N..N + fors_len];
    let mut adrs = Adrs::new();
    adrs.set_tree(idx_tree);
    adrs.set_type_and_clear(ADRS_FORS_TREE);
    adrs.set_keypair(idx_leaf);
    let mut cur_root = fors_pk_from_sig(sig_fors, md, &pk_seed, &mut adrs);

    let xmss_stride = (WOTS_LEN + HP) * N;
    let mut off = N + fors_len;
    for layer in 0..D {
        let sig_xmss = &signature[off..off + xmss_stride];
        off += xmss_stride;
        let mut ht_adrs = Adrs::new();
        ht_adrs.set_layer(layer as u32);
        ht_adrs.set_tree(idx_tree);
        cur_root = xmss_pk_from_sig(idx_leaf, sig_xmss, &cur_root, &pk_seed, &mut ht_adrs);
        idx_leaf = (idx_tree & ((1_u64 << HP) - 1)) as u32;
        idx_tree >>= HP;
    }

    let mut diff = 0_u8;
    for (&a, &b) in cur_root.iter().zip(&pk_root) {
        diff |= a ^ b;
    }
    diff == 0
}
