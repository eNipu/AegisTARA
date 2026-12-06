//! Pure safe Rust implementation of **NIST FIPS 203 ML-KEM-768**
//! (`k = 3, q = 3329, n = 256, eta1 = 2, eta2 = 2, du = 10, dv = 4`).
//!
//! Used by [`super::hybrid_kx`] to provide IETF `X25519MLKEM768` (`0x11EC`)
//! hybrid post-quantum key exchange for TLS 1.3 without C/assembly bindings.

use ring::rand::{SecureRandom as _, SystemRandom};

use super::keccak::{Shake128, sha3_256, sha3_512, shake256_into};

/// Modulus $q = 3329$.
const Q: u16 = 3329;
const Q32: u32 = 3329;
/// Polynomial ring degree $n = 256$.
const N: usize = 256;
/// Module rank $k = 3$ (ML-KEM-768, NIST security category 3).
const K: usize = 3;
/// $128^{-1} \bmod 3329 = 3303$.
const INV_128: u32 = 3303;

/// ML-KEM-768 encapsulation (public) key length in bytes (`384 * 3 + 32`).
pub const EK_LEN: usize = 1184;
/// ML-KEM-768 decapsulation (secret) key length in bytes (`768 * 3 + 96`).
pub const DK_LEN: usize = 2400;
/// ML-KEM-768 ciphertext length in bytes (`32 * (10 * 3 + 4)`).
pub const CT_LEN: usize = 1088;
/// ML-KEM-768 shared secret length in bytes.
pub const SS_LEN: usize = 32;

/// Precomputed $\zeta^{\text{BitRev}_7(i)} \bmod 3329$ for $i \in 0..128$ ($\zeta = 17$).
const ZETAS: [u16; 128] = build_zetas();

const fn bit_rev_7(x: usize) -> usize {
    let mut r = 0;
    let mut i = 0;
    while i < 7 {
        r = (r << 1) | ((x >> i) & 1);
        i += 1;
    }
    r
}

const fn mod_pow(mut base: u32, mut exp: usize) -> u16 {
    let mut res = 1_u32;
    while exp > 0 {
        if exp & 1 == 1 {
            res = (res * base) % Q32;
        }
        base = (base * base) % Q32;
        exp >>= 1;
    }
    res as u16
}

const fn build_zetas() -> [u16; 128] {
    let mut out = [0_u16; 128];
    let mut i = 0;
    while i < 128 {
        out[i] = mod_pow(17, bit_rev_7(i));
        i += 1;
    }
    out
}

#[inline]
fn add_mod(a: u16, b: u16) -> u16 {
    let s = u32::from(a) + u32::from(b);
    if s >= Q32 { (s - Q32) as u16 } else { s as u16 }
}

#[inline]
fn sub_mod(a: u16, b: u16) -> u16 {
    if a >= b { a - b } else { a + Q - b }
}

#[inline]
fn mul_mod(a: u16, b: u16) -> u16 {
    ((u32::from(a) * u32::from(b)) % Q32) as u16
}

/// Polynomial in $R_q = \mathbb{Z}_{3329}[X]/(X^{256}+1)$ or its NTT image $T_q$.
#[derive(Clone, Copy)]
struct Poly([u16; N]);

impl Poly {
    const fn zero() -> Self {
        Self([0_u16; N])
    }

    /// Algorithm 9: `NTT(f)` (FIPS 203 Section 4.3).
    fn ntt(&mut self) {
        let mut i = 1_usize;
        let mut len = 128_usize;
        while len >= 2 {
            let mut start = 0_usize;
            while start < N {
                let zeta = ZETAS[i];
                i += 1;
                for j in start..(start + len) {
                    let t = mul_mod(zeta, self.0[j + len]);
                    self.0[j + len] = sub_mod(self.0[j], t);
                    self.0[j] = add_mod(self.0[j], t);
                }
                start += 2 * len;
            }
            len >>= 1;
        }
    }

    /// Algorithm 10: `NTT^{-1}(f_hat)` (FIPS 203 Section 4.3).
    fn inv_ntt(&mut self) {
        let mut i = 127_usize;
        let mut len = 2_usize;
        while len <= 128 {
            let mut start = 0_usize;
            while start < N {
                let zeta = ZETAS[i];
                i = i.wrapping_sub(1);
                for j in start..(start + len) {
                    let t = self.0[j];
                    self.0[j] = add_mod(t, self.0[j + len]);
                    self.0[j + len] = mul_mod(zeta, sub_mod(self.0[j + len], t));
                }
                start += 2 * len;
            }
            len <<= 1;
        }
        for c in &mut self.0 {
            *c = ((u32::from(*c) * INV_128) % Q32) as u16;
        }
    }

    /// Algorithm 11 & 12: `MultiplyNTTs` (FIPS 203 Section 4.3).
    fn mul_ntt(&self, other: &Self) -> Self {
        let mut out = Self::zero();
        for i in 0..128 {
            let mut gamma = ZETAS[64 + (i >> 1)];
            if i & 1 == 1 {
                gamma = sub_mod(0, gamma);
            }
            let a0 = self.0[2 * i];
            let a1 = self.0[2 * i + 1];
            let b0 = other.0[2 * i];
            let b1 = other.0[2 * i + 1];
            out.0[2 * i] = add_mod(mul_mod(a0, b0), mul_mod(mul_mod(a1, b1), gamma));
            out.0[2 * i + 1] = add_mod(mul_mod(a0, b1), mul_mod(a1, b0));
        }
        out
    }

    fn add_assign(&mut self, other: &Self) {
        for (a, &b) in self.0.iter_mut().zip(&other.0) {
            *a = add_mod(*a, b);
        }
    }

    fn sub(&self, other: &Self) -> Self {
        let mut out = Self::zero();
        for (dst, (&a, &b)) in out.0.iter_mut().zip(self.0.iter().zip(&other.0)) {
            *dst = sub_mod(a, b);
        }
        out
    }
}

/// Algorithm 7: `SampleNTT(rho || j || i)` using SHAKE128.
fn sample_ntt(rho: &[u8; 32], j: u8, i: u8) -> Poly {
    let mut xof = Shake128::new();
    xof.absorb(rho);
    xof.absorb(&[j, i]);
    let mut out = Poly::zero();
    let mut idx = 0_usize;
    let mut buf = [0_u8; 3];
    while idx < N {
        xof.squeeze(&mut buf);
        let d1 = u16::from(buf[0]) | ((u16::from(buf[1]) & 0x0F) << 8);
        let d2 = (u16::from(buf[1]) >> 4) | (u16::from(buf[2]) << 4);
        if d1 < Q {
            out.0[idx] = d1;
            idx += 1;
        }
        if d2 < Q && idx < N {
            out.0[idx] = d2;
            idx += 1;
        }
    }
    out
}

/// ML-KEM-768 error.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum MlKemError {
    /// OS random source failed.
    #[error("random number generator failed")]
    Random,
    /// Invalid encapsulation key or ciphertext encoding.
    #[error("invalid ML-KEM-768 key or ciphertext")]
    InvalidInput,
}

/// Algorithm 8: `SamplePolyCBD_2(PRF_2(sigma, nonce))`.
fn sample_cbd2(sigma: &[u8; 32], nonce: u8) -> Poly {
    let mut buf = [0_u8; 128];
    shake256_into(&[sigma, &[nonce]], &mut buf);
    let mut out = Poly::zero();
    for (i, slot) in out.0.iter_mut().enumerate() {
        let bit_pos = 4 * i;
        let byte = buf[bit_pos / 8];
        let nib = (byte >> (bit_pos % 8)) & 0x0F;
        let x = u16::from((nib & 1) + ((nib >> 1) & 1));
        let y = u16::from(((nib >> 2) & 1) + ((nib >> 3) & 1));
        *slot = sub_mod(x, y);
    }
    out
}

/// `Compress_d(x) = round((2^d / q) * x) mod 2^d` (FIPS 203 Section 4.2.1).
#[inline]
fn compress(x: u16, d: u32) -> u16 {
    let num = (u64::from(x) << d) + u64::from(Q / 2);
    let q_res = num / u64::from(Q);
    (q_res & ((1_u64 << d) - 1)) as u16
}

/// `Decompress_d(y) = round((q / 2^d) * y)` (FIPS 203 Section 4.2.1).
#[inline]
fn decompress(y: u16, d: u32) -> u16 {
    let num = u64::from(y) * u64::from(Q) + (1_u64 << (d - 1));
    (num >> d) as u16
}

/// Algorithm 5: `ByteEncode_d` for $d \in \{1, 4, 10, 12\}$.
fn byte_encode(coeffs: &[u16; N], d: u32, out: &mut [u8]) {
    debug_assert_eq!(out.len(), 32 * d as usize);
    out.fill(0);
    let mut bit_idx = 0_usize;
    for &c in coeffs {
        for b in 0..d {
            if (c >> b) & 1 == 1 {
                out[bit_idx / 8] |= 1_u8 << (bit_idx % 8);
            }
            bit_idx += 1;
        }
    }
}

/// Algorithm 6: `ByteDecode_d` for $d \in \{1, 4, 10, 12\}$.
fn byte_decode(bytes: &[u8], d: u32) -> [u16; N] {
    debug_assert_eq!(bytes.len(), 32 * d as usize);
    let mut out = [0_u16; N];
    let mut bit_idx = 0_usize;
    for slot in &mut out {
        let mut val = 0_u16;
        for b in 0..d {
            if (bytes[bit_idx / 8] >> (bit_idx % 8)) & 1 == 1 {
                val |= 1_u16 << b;
            }
            bit_idx += 1;
        }
        *slot = val;
    }
    out
}

/// Decodes a 12-bit polynomial and checks FIPS 203 Section 7.2 range ($< q$).
fn byte_decode_12_checked(bytes: &[u8]) -> Option<Poly> {
    let coeffs = byte_decode(bytes, 12);
    if coeffs.iter().any(|&c| c >= Q) {
        return None;
    }
    Some(Poly(coeffs))
}

fn kpke_keygen(d_seed: &[u8; 32]) -> ([u8; EK_LEN], [u8; 384 * K]) {
    let g = sha3_512(&[d_seed, &[K as u8]]);
    let rho: [u8; 32] = g[0..32].try_into().expect("32");
    let sigma: [u8; 32] = g[32..64].try_into().expect("32");

    let mut a_hat = [[Poly::zero(); K]; K];
    for (i, row) in a_hat.iter_mut().enumerate() {
        for (j, entry) in row.iter_mut().enumerate() {
            *entry = sample_ntt(&rho, j as u8, i as u8);
        }
    }

    let mut nonce = 0_u8;
    let mut s_hat = [Poly::zero(); K];
    for s in &mut s_hat {
        *s = sample_cbd2(&sigma, nonce);
        s.ntt();
        nonce += 1;
    }
    let mut e_hat = [Poly::zero(); K];
    for e in &mut e_hat {
        *e = sample_cbd2(&sigma, nonce);
        e.ntt();
        nonce += 1;
    }

    let mut ek = [0_u8; EK_LEN];
    let mut dk_pke = [0_u8; 384 * K];
    for i in 0..K {
        let mut t = e_hat[i];
        for j in 0..K {
            t.add_assign(&a_hat[i][j].mul_ntt(&s_hat[j]));
        }
        byte_encode(&t.0, 12, &mut ek[i * 384..(i + 1) * 384]);
        byte_encode(&s_hat[i].0, 12, &mut dk_pke[i * 384..(i + 1) * 384]);
    }
    ek[384 * K..].copy_from_slice(&rho);
    (ek, dk_pke)
}

fn kpke_encrypt(ek: &[u8; EK_LEN], msg: &[u8; 32], r_seed: &[u8; 32]) -> Option<[u8; CT_LEN]> {
    let mut t_hat = [Poly::zero(); K];
    for (i, slot) in t_hat.iter_mut().enumerate() {
        *slot = byte_decode_12_checked(&ek[i * 384..(i + 1) * 384])?;
    }
    let rho: [u8; 32] = ek[384 * K..].try_into().expect("32");

    let mut a_hat = [[Poly::zero(); K]; K];
    for (i, row) in a_hat.iter_mut().enumerate() {
        for (j, entry) in row.iter_mut().enumerate() {
            *entry = sample_ntt(&rho, j as u8, i as u8);
        }
    }

    let mut nonce = 0_u8;
    let mut y_hat = [Poly::zero(); K];
    for y in &mut y_hat {
        *y = sample_cbd2(r_seed, nonce);
        y.ntt();
        nonce += 1;
    }
    let mut e1 = [Poly::zero(); K];
    for e in &mut e1 {
        *e = sample_cbd2(r_seed, nonce);
        nonce += 1;
    }
    let e2 = sample_cbd2(r_seed, nonce);

    // u = NTT^{-1}(A^T * y_hat) + e1
    let mut ct = [0_u8; CT_LEN];
    for i in 0..K {
        let mut u_i = Poly::zero();
        for j in 0..K {
            u_i.add_assign(&a_hat[j][i].mul_ntt(&y_hat[j]));
        }
        u_i.inv_ntt();
        u_i.add_assign(&e1[i]);
        let mut comp = [0_u16; N];
        for (dst, &src) in comp.iter_mut().zip(&u_i.0) {
            *dst = compress(src, 10);
        }
        byte_encode(&comp, 10, &mut ct[i * 320..(i + 1) * 320]);
    }

    // v = NTT^{-1}(t_hat^T * y_hat) + e2 + Decompress_1(ByteDecode_1(m))
    let mut v = Poly::zero();
    for i in 0..K {
        v.add_assign(&t_hat[i].mul_ntt(&y_hat[i]));
    }
    v.inv_ntt();
    v.add_assign(&e2);
    let m_bits = byte_decode(msg, 1);
    for (dst, &bit) in v.0.iter_mut().zip(&m_bits) {
        *dst = add_mod(*dst, decompress(bit, 1));
    }
    let mut v_comp = [0_u16; N];
    for (dst, &src) in v_comp.iter_mut().zip(&v.0) {
        *dst = compress(src, 4);
    }
    byte_encode(&v_comp, 4, &mut ct[320 * K..]);
    Some(ct)
}

fn kpke_decrypt(dk_pke: &[u8], ct: &[u8; CT_LEN]) -> [u8; 32] {
    let mut u_hat = [Poly::zero(); K];
    for (i, slot) in u_hat.iter_mut().enumerate() {
        let comp = byte_decode(&ct[i * 320..(i + 1) * 320], 10);
        for (dst, &src) in slot.0.iter_mut().zip(&comp) {
            *dst = decompress(src, 10);
        }
        slot.ntt();
    }
    let v_comp = byte_decode(&ct[320 * K..], 4);
    let mut v = Poly::zero();
    for (dst, &src) in v.0.iter_mut().zip(&v_comp) {
        *dst = decompress(src, 4);
    }
    let mut s_hat = [Poly::zero(); K];
    for (i, slot) in s_hat.iter_mut().enumerate() {
        slot.0 = byte_decode(&dk_pke[i * 384..(i + 1) * 384], 12);
    }
    let mut acc = Poly::zero();
    for i in 0..K {
        acc.add_assign(&s_hat[i].mul_ntt(&u_hat[i]));
    }
    acc.inv_ntt();
    let w = v.sub(&acc);
    let mut bits = [0_u16; N];
    for (dst, &src) in bits.iter_mut().zip(&w.0) {
        *dst = compress(src, 1);
    }
    let mut out = [0_u8; 32];
    byte_encode(&bits, 1, &mut out);
    out
}

/// ML-KEM-768 decapsulation key (zeroized on drop).
pub struct DecapsulationKey([u8; DK_LEN]);

impl Drop for DecapsulationKey {
    fn drop(&mut self) {
        self.0.fill(0);
    }
}

/// Generates a fresh ML-KEM-768 `(ek, dk)` key pair from OS CSPRNG.
///
/// # Errors
///
/// Returns [`MlKemError::Random`] if the OS CSPRNG fails.
pub fn keygen() -> Result<([u8; EK_LEN], DecapsulationKey), MlKemError> {
    let rng = SystemRandom::new();
    let mut d = [0_u8; 32];
    let mut z = [0_u8; 32];
    rng.fill(&mut d).map_err(|_| MlKemError::Random)?;
    rng.fill(&mut z).map_err(|_| MlKemError::Random)?;
    Ok(keygen_deterministic(&d, &z))
}

/// Deterministic FIPS 203 `ML-KEM.KeyGen_internal(d, z)`.
#[must_use]
pub fn keygen_deterministic(d: &[u8; 32], z: &[u8; 32]) -> ([u8; EK_LEN], DecapsulationKey) {
    let (ek, dk_pke) = kpke_keygen(d);
    let h_ek = sha3_256(&ek);
    let mut dk = [0_u8; DK_LEN];
    dk[0..1152].copy_from_slice(&dk_pke);
    dk[1152..2336].copy_from_slice(&ek);
    dk[2336..2368].copy_from_slice(&h_ek);
    dk[2368..2400].copy_from_slice(z);
    (ek, DecapsulationKey(dk))
}

/// Encapsulates a fresh 32-byte shared secret to `ek`, returning `(ct, ss)`.
///
/// # Errors
///
/// Returns [`MlKemError`] if `ek` fails FIPS 203 validation or CSPRNG fails.
pub fn encaps(ek: &[u8]) -> Result<([u8; CT_LEN], [u8; SS_LEN]), MlKemError> {
    let ek_arr: &[u8; EK_LEN] = ek.try_into().map_err(|_| MlKemError::InvalidInput)?;
    let mut m = [0_u8; 32];
    SystemRandom::new()
        .fill(&mut m)
        .map_err(|_| MlKemError::Random)?;
    encaps_deterministic(ek_arr, &m).ok_or(MlKemError::InvalidInput)
}

/// Deterministic FIPS 203 `ML-KEM.Encaps_internal(ek, m)`.
#[must_use]
pub fn encaps_deterministic(
    ek: &[u8; EK_LEN],
    m: &[u8; 32],
) -> Option<([u8; CT_LEN], [u8; SS_LEN])> {
    let h_ek = sha3_256(ek);
    let kr = sha3_512(&[m, &h_ek]);
    let ss: [u8; 32] = kr[0..32].try_into().expect("32");
    let r: [u8; 32] = kr[32..64].try_into().expect("32");
    let ct = kpke_encrypt(ek, m, &r)?;
    Some((ct, ss))
}

/// FIPS 203 `ML-KEM.Decaps(dk, c)` with constant-time implicit rejection.
///
/// # Errors
///
/// Returns [`MlKemError::InvalidInput`] only if `ct.len() != CT_LEN`.
pub fn decaps(dk: &DecapsulationKey, ct: &[u8]) -> Result<[u8; SS_LEN], MlKemError> {
    let ct_arr: &[u8; CT_LEN] = ct.try_into().map_err(|_| MlKemError::InvalidInput)?;
    let dk_pke = &dk.0[0..1152];
    let ek: &[u8; EK_LEN] = dk.0[1152..2336].try_into().expect("ek");
    let h_ek = &dk.0[2336..2368];
    let z = &dk.0[2368..2400];

    let m_prime = kpke_decrypt(dk_pke, ct_arr);
    let kr = sha3_512(&[&m_prime, h_ek]);
    let k_prime: [u8; 32] = kr[0..32].try_into().expect("32");
    let r_prime: [u8; 32] = kr[32..64].try_into().expect("32");

    let mut k_bar = [0_u8; 32];
    shake256_into(&[z, ct_arr], &mut k_bar);

    let c_prime = kpke_encrypt(ek, &m_prime, &r_prime).unwrap_or([0_u8; CT_LEN]);
    // Constant-time equality check over all 1088 ciphertext bytes.
    let mut diff = 0_u8;
    for (&a, &b) in ct_arr.iter().zip(&c_prime) {
        diff |= a ^ b;
    }
    // mask = 0xFF if diff == 0 (valid), else 0x00 (implicit reject -> k_bar).
    let is_zero = u8::from(diff == 0);
    let mask = 0_u8.wrapping_sub(is_zero);
    let mut out = [0_u8; 32];
    for i in 0..32 {
        out[i] = (k_prime[i] & mask) | (k_bar[i] & !mask);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ml_kem_768_round_trip_and_implicit_rejection() {
        let (ek, dk) = keygen().expect("keygen");
        let (ct, ss_enc) = encaps(&ek).expect("encaps");
        let ss_dec = decaps(&dk, &ct).expect("decaps");
        assert_eq!(
            ss_enc, ss_dec,
            "encapsulated and decapsulated secrets must match"
        );

        // Tampering with any ciphertext byte triggers implicit rejection (different secret).
        let mut tampered = ct;
        tampered[42] ^= 0x01;
        let ss_bad = decaps(&dk, &tampered).expect("implicit reject");
        assert_ne!(ss_enc, ss_bad);
    }

    #[test]
    fn ml_kem_768_rejects_out_of_range_encapsulation_key() {
        let (mut ek, _) = keygen().expect("keygen");
        // Set first 12-bit coefficient to 0xFFF = 4095 >= 3329.
        ek[0] = 0xFF;
        ek[1] |= 0x0F;
        assert!(encaps(&ek).is_err());
    }

    #[test]
    fn ml_kem_768_deterministic_vectors_are_reproducible() {
        let d = [0x11_u8; 32];
        let z = [0x22_u8; 32];
        let m = [0x33_u8; 32];
        let (ek1, dk1) = keygen_deterministic(&d, &z);
        let (ek2, _dk2) = keygen_deterministic(&d, &z);
        assert_eq!(ek1, ek2);
        let (ct, ss1) = encaps_deterministic(&ek1, &m).expect("encaps");
        let ss2 = decaps(&dk1, &ct).expect("decaps");
        assert_eq!(ss1, ss2);
    }
}
