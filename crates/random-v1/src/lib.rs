//! Exact deterministic randomness from the imported JavaScript reference.
//! No entropy acquisition, path construction, normalization, I/O or shared state.
#![forbid(unsafe_code)]

use std::{error::Error, fmt};

pub const RANDOM_VERSION: &str = "cyrb128-xoshiro128ss-v1";
pub const TWO32: u64 = 1u64 << 32;
pub const ZERO_STATE_FALLBACK: [u32; 4] = [0x9e3779b9, 0x243f6a88, 0xb7e15162, 0x6a09e667];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RandomError {
    EmptySeed,
    InvalidBound,
}

impl fmt::Display for RandomError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptySeed => f.write_str("A stream seed/key is required."),
            Self::InvalidBound => f.write_str("uniformInt bound must be an integer in 1..2^32."),
        }
    }
}
impl Error for RandomError {}

/// Rust text wrapper. JavaScript charCodeAt sees UTF-16 code units, not UTF-8
/// bytes or Unicode scalar values. No Unicode normalization is performed.
pub fn cyrb128(text: &str) -> [u32; 4] {
    hash_units(text.encode_utf16())
}

/// Lossless JavaScript-string API, also representing unpaired UTF-16 surrogates
/// that cannot be represented by a Rust &str.
pub fn cyrb128_utf16(units: &[u16]) -> [u32; 4] {
    hash_units(units.iter().copied())
}

fn hash_units(units: impl IntoIterator<Item = u16>) -> [u32; 4] {
    let (mut h1, mut h2, mut h3, mut h4) =
        (1779033703u32, 3144134277u32, 1013904242u32, 2773480762u32);
    for unit in units {
        let k = u32::from(unit);
        h1 = h2 ^ (h1 ^ k).wrapping_mul(597399067);
        h2 = h3 ^ (h2 ^ k).wrapping_mul(2869860233);
        h3 = h4 ^ (h3 ^ k).wrapping_mul(951274213);
        h4 = h1 ^ (h4 ^ k).wrapping_mul(2716044179);
    }
    // Assignment order is part of the JavaScript contract, including the updated
    // h1/h2 reads in the last two mixes and updated h1 in the final XORs.
    h1 = (h3 ^ (h1 >> 18)).wrapping_mul(597399067);
    h2 = (h4 ^ (h2 >> 22)).wrapping_mul(2869860233);
    h3 = (h1 ^ (h3 >> 17)).wrapping_mul(951274213);
    h4 = (h2 ^ (h4 >> 19)).wrapping_mul(2716044179);
    h1 ^= h2 ^ h3 ^ h4;
    h2 ^= h1;
    h3 ^= h1;
    h4 ^= h1;
    [h1, h2, h3, h4]
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rng {
    state: [u32; 4],
}

impl Rng {
    pub fn new(state: [u32; 4]) -> Self {
        Self {
            state: if state == [0; 4] {
                ZERO_STATE_FALLBACK
            } else {
                state
            },
        }
    }

    /// Read-only diagnostic state. No file/checkpoint or engine lifecycle policy.
    pub fn state(&self) -> [u32; 4] {
        self.state
    }

    /// Corresponds exactly to reference Rng.next(), returning one unsigned word.
    pub fn next_u32(&mut self) -> u32 {
        let s = &mut self.state;
        let result = s[1].wrapping_mul(5).rotate_left(7).wrapping_mul(9);
        let t = s[1] << 9;
        s[2] ^= s[0];
        s[3] ^= s[1];
        s[1] ^= s[2];
        s[0] ^= s[3];
        s[2] ^= t;
        s[3] = s[3].rotate_left(11);
        result
    }

    /// Unbiased [0,n), including n=2^32. Reject x >= limit, with no draw for
    /// n=1 and no state change for invalid bounds. A u64 is needed for 2^32.
    pub fn uniform_int(&mut self, n: u64) -> Result<u32, RandomError> {
        if !(1..=TWO32).contains(&n) {
            return Err(RandomError::InvalidBound);
        }
        if n == 1 {
            return Ok(0);
        }
        let limit = TWO32 - (TWO32 % n);
        loop {
            let word = u64::from(self.next_u32());
            if word < limit {
                return Ok((word % n) as u32);
            }
        }
    }

    /// JavaScript-number boundary adapter. Preserves Number.isInteger/range
    /// rejection of fractions, NaN, infinities, negative/zero and oversized n.
    pub fn uniform_int_number(&mut self, n: f64) -> Result<u32, RandomError> {
        if !n.is_finite() || n.fract() != 0.0 || !(1.0..=TWO32 as f64).contains(&n) {
            return Err(RandomError::InvalidBound);
        }
        self.uniform_int(n as u64)
    }

    /// Exactly two words in reference order: 27 high bits, then 26 high bits.
    /// The integer numerator is <2^53, so conversion to f64 is lossless.
    pub fn unit53(&mut self) -> f64 {
        let a = u64::from(self.next_u32() >> 5);
        let b = u64::from(self.next_u32() >> 6);
        (a * 67108864 + b) as f64 / 9007199254740992.0
    }
}

/// Literal seed + "|" + path, with no escaping, seed-format restriction, path
/// canonicalization or global/shared RNG. The source requires only nonempty seed.
pub fn stream(seed: &str, path: &str) -> Result<Rng, RandomError> {
    if seed.is_empty() {
        return Err(RandomError::EmptySeed);
    }
    Ok(Rng::new(hash_units(
        seed.encode_utf16()
            .chain(std::iter::once(0x7c))
            .chain(path.encode_utf16()),
    )))
}

pub fn stream_utf16(seed: &[u16], path: &[u16]) -> Result<Rng, RandomError> {
    if seed.is_empty() {
        return Err(RandomError::EmptySeed);
    }
    Ok(Rng::new(hash_units(
        seed.iter()
            .copied()
            .chain(std::iter::once(0x7c))
            .chain(path.iter().copied()),
    )))
}
