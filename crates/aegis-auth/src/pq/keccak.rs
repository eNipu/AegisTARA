//! Minimal, `#![forbid(unsafe_code)]` NIST FIPS 202 Keccak-f\[1600\] sponge
//! implementing SHA3-256, SHA3-512, SHAKE128, and SHAKE256 for ML-KEM-768
//! (FIPS 203).

/// Keccak-f\[1600\] round constants (NIST FIPS 202 Section 3.2.5).
const RC: [u64; 24] = [
    0x0000_0000_0000_0001,
    0x0000_0000_0000_8082,
    0x8000_0000_0000_808a,
    0x8000_0000_8000_8000,
    0x0000_0000_0000_808b,
    0x0000_0000_8000_0001,
    0x8000_0000_8000_8081,
    0x8000_0000_0000_8009,
    0x0000_0000_0000_008a,
    0x0000_0000_0000_0088,
    0x0000_0000_8000_8009,
    0x0000_0000_8000_000a,
    0x0000_0000_8000_808b,
    0x8000_0000_0000_008b,
    0x8000_0000_0000_8089,
    0x8000_0000_0000_8003,
    0x8000_0000_0000_8002,
    0x8000_0000_0000_0080,
    0x0000_0000_0000_800a,
    0x8000_0000_8000_000a,
    0x8000_0000_8000_8081,
    0x8000_0000_0000_8080,
    0x0000_0000_8000_0001,
    0x8000_0000_8000_8008,
];

/// Rotation offsets for the rho step, indexed by lane `x + 5 * y`.
const RHO: [u32; 25] = [
    0, 1, 62, 28, 27, 36, 44, 6, 55, 20, 3, 10, 43, 25, 39, 41, 45, 15, 21, 8, 18, 2, 61, 56, 14,
];

/// Lane permutation for the pi step: `b[PI[i]] = a[i].rotate_left(RHO[i])`.
const PI: [usize; 25] = [
    0, 10, 20, 5, 15, 16, 1, 11, 21, 6, 7, 17, 2, 12, 22, 23, 8, 18, 3, 13, 14, 24, 9, 19, 4,
];

fn keccak_f1600(a: &mut [u64; 25]) {
    for &rc in &RC {
        // Theta
        let mut c = [0_u64; 5];
        for x in 0..5 {
            c[x] = a[x] ^ a[x + 5] ^ a[x + 10] ^ a[x + 15] ^ a[x + 20];
        }
        for x in 0..5 {
            let d = c[(x + 4) % 5] ^ c[(x + 1) % 5].rotate_left(1);
            for y in 0..5 {
                a[x + 5 * y] ^= d;
            }
        }
        // Rho and Pi
        let mut b = [0_u64; 25];
        for i in 0..25 {
            b[PI[i]] = a[i].rotate_left(RHO[i]);
        }
        // Chi
        for y in 0..5 {
            let row = 5 * y;
            for x in 0..5 {
                a[row + x] = b[row + x] ^ ((!b[row + (x + 1) % 5]) & b[row + (x + 2) % 5]);
            }
        }
        // Iota
        a[0] ^= rc;
    }
}

/// Incremental Keccak sponge with rate `RATE` bytes and domain separator `DS`.
#[derive(Clone)]
pub(crate) struct Sponge<const RATE: usize, const DS: u8> {
    state: [u64; 25],
    pos: usize,
    squeezing: bool,
}

impl<const RATE: usize, const DS: u8> Sponge<RATE, DS> {
    pub(crate) const fn new() -> Self {
        Self {
            state: [0_u64; 25],
            pos: 0,
            squeezing: false,
        }
    }

    pub(crate) fn absorb(&mut self, data: &[u8]) {
        debug_assert!(!self.squeezing);
        for &byte in data {
            let lane = self.pos / 8;
            let shift = (self.pos % 8) * 8;
            self.state[lane] ^= u64::from(byte) << shift;
            self.pos += 1;
            if self.pos == RATE {
                keccak_f1600(&mut self.state);
                self.pos = 0;
            }
        }
    }

    fn finalize_absorb(&mut self) {
        if self.squeezing {
            return;
        }
        self.state[self.pos / 8] ^= u64::from(DS) << ((self.pos % 8) * 8);
        self.state[(RATE - 1) / 8] ^= 0x80_u64 << (((RATE - 1) % 8) * 8);
        keccak_f1600(&mut self.state);
        self.pos = 0;
        self.squeezing = true;
    }

    pub(crate) fn squeeze(&mut self, out: &mut [u8]) {
        self.finalize_absorb();
        for byte in out.iter_mut() {
            if self.pos == RATE {
                keccak_f1600(&mut self.state);
                self.pos = 0;
            }
            let lane = self.pos / 8;
            let shift = (self.pos % 8) * 8;
            *byte = (self.state[lane] >> shift) as u8;
            self.pos += 1;
        }
    }
}

/// SHA3-256 (FIPS 202, rate = 136 bytes, domain separator = `0x06`).
pub(crate) fn sha3_256(data: &[u8]) -> [u8; 32] {
    let mut s = Sponge::<136, 0x06>::new();
    s.absorb(data);
    let mut out = [0_u8; 32];
    s.squeeze(&mut out);
    out
}

/// SHA3-512 (FIPS 202, rate = 72 bytes, domain separator = `0x06`).
pub(crate) fn sha3_512(parts: &[&[u8]]) -> [u8; 64] {
    let mut s = Sponge::<72, 0x06>::new();
    for p in parts {
        s.absorb(p);
    }
    let mut out = [0_u8; 64];
    s.squeeze(&mut out);
    out
}

/// SHAKE128 extendable-output function (FIPS 202, rate = 168 bytes, DS = `0x1F`).
pub(crate) type Shake128 = Sponge<168, 0x1F>;

/// SHAKE256 extendable-output function (FIPS 202, rate = 136 bytes, DS = `0x1F`).
pub(crate) type Shake256 = Sponge<136, 0x1F>;

/// One-shot SHAKE256 into `out`.
pub(crate) fn shake256_into(parts: &[&[u8]], out: &mut [u8]) {
    let mut s = Shake256::new();
    for p in parts {
        s.absorb(p);
    }
    s.squeeze(out);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(bytes: &[u8]) -> String {
        let mut s = String::with_capacity(bytes.len() * 2);
        for b in bytes {
            use std::fmt::Write as _;
            let _ = write!(s, "{b:02x}");
        }
        s
    }

    #[test]
    fn nist_fips202_known_answer_vectors() {
        // Empty string SHA3-256
        assert_eq!(
            hex(&sha3_256(b"")),
            "a7ffc6f8bf1ed76651c14756a061d662f580ff4de43b49fa82d80a4b80f8434a"
        );
        // "abc" SHA3-256
        assert_eq!(
            hex(&sha3_256(b"abc")),
            "3a985da74fe225b2045c172d6bd390bd855f086e3e9d525b46bfe24511431532"
        );
        // Empty string SHA3-512
        assert_eq!(
            hex(&sha3_512(&[b""])),
            "a69f73cca23a9ac5c8b567dc185a756e97c982164fe25859e0d1dcc1475c80a6\
             15b2123af1f5f94c11e3e9402c3ac558f500199d95b6d3e301758586281dcd26"
        );
        // Empty string SHAKE128 (32 bytes)
        let mut out128 = [0_u8; 32];
        let mut x128 = Shake128::new();
        x128.squeeze(&mut out128);
        assert_eq!(
            hex(&out128),
            "7f9c2ba4e88f827d616045507605853ed73b8093f6efbc88eb1a6eacfa66ef26"
        );
        // Empty string SHAKE256 (32 bytes)
        let mut out256 = [0_u8; 32];
        shake256_into(&[b""], &mut out256);
        assert_eq!(
            hex(&out256),
            "46b9dd2b0ba88d13233b3feb743eeb243fcd52ea62b81b82b50c27646ed5762f"
        );
    }
}
