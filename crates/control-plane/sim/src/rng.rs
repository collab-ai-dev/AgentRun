//! The run's one source of chance: xoshiro256** seeded through SplitMix64 from the run's seed.
//! Every draw a run makes comes from here, in the order the run makes it, so one seed is one run.

/// A seeded pseudo-random generator; never seeded from the clock or the operating system.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SimRng {
    state: [u64; 4],
}

fn splitmix(seed: &mut u64) -> u64 {
    *seed = seed.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut z = *seed;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

impl SimRng {
    /// The generator of `seed`.
    pub fn new(seed: u64) -> Self {
        let mut s = seed;
        let state = [
            splitmix(&mut s),
            splitmix(&mut s),
            splitmix(&mut s),
            splitmix(&mut s),
        ];
        SimRng { state }
    }

    /// A generator of its own for one part of the run, so a part's draws do not move another's.
    pub fn fork(&mut self, stream: u64) -> SimRng {
        SimRng::new(self.next_u64() ^ stream.wrapping_mul(0xd1b5_4a32_d192_ed03))
    }

    /// The next 64 bits.
    pub fn next_u64(&mut self) -> u64 {
        let s = &mut self.state;
        let result = s[1].wrapping_mul(5).rotate_left(7).wrapping_mul(9);
        let t = s[1] << 17;
        s[2] ^= s[0];
        s[3] ^= s[1];
        s[1] ^= s[2];
        s[0] ^= s[3];
        s[2] ^= t;
        s[3] = s[3].rotate_left(45);
        result
    }

    /// A value in `[0, bound)`; 0 for a bound of 0. Unbiased (Lemire's rejection).
    pub fn below(&mut self, bound: u64) -> u64 {
        if bound == 0 {
            return 0;
        }
        loop {
            let m = u128::from(self.next_u64()) * u128::from(bound);
            let low = m as u64;
            if low >= bound.wrapping_neg() % bound {
                return (m >> 64) as u64;
            }
        }
    }

    /// A value in `[low, high]`.
    pub fn between(&mut self, low: u64, high: u64) -> u64 {
        if high <= low {
            return low;
        }
        low + self.below(high - low + 1)
    }

    /// Whether an event of `ppm` parts per million happens.
    pub fn chance(&mut self, ppm: u32) -> bool {
        ppm > 0 && self.below(1_000_000) < u64::from(ppm)
    }

    /// An index into a slice of `len`, or `None` for an empty one.
    pub fn pick(&mut self, len: usize) -> Option<usize> {
        if len == 0 {
            return None;
        }
        usize::try_from(self.below(len as u64)).ok()
    }

    /// 16 bytes.
    pub fn bytes16(&mut self) -> [u8; 16] {
        let mut out = [0u8; 16];
        out[..8].copy_from_slice(&self.next_u64().to_be_bytes());
        out[8..].copy_from_slice(&self.next_u64().to_be_bytes());
        out
    }

    /// An exponentially distributed wait of mean `mean`, at least 1, at most 20 means, in the
    /// mean's own unit.
    pub fn exponential(&mut self, mean: u64) -> u64 {
        if mean == 0 {
            return 0;
        }
        // The inverse of the distribution over a uniform value in (0, 1], in parts per 2^32.
        let u = (self.next_u64() >> 32).max(1);
        let ln = ln_ratio(u);
        let wait = (mean as f64 * ln).round();
        (wait as u64).clamp(1, mean.saturating_mul(20))
    }
}

/// `-ln(u / 2^32)` for `u` in `[1, 2^32)`, from IEEE additions, products and quotients only, so
/// every platform draws the same waits (a library logarithm may differ in its last bit).
fn ln_ratio(u: u64) -> f64 {
    // u = m * 2^e with m in [1, 2): ln(u / 2^32) = (e - 32) ln 2 + ln m.
    let e = 63 - i64::from(u.leading_zeros());
    let m = u as f64 / (1u64 << e) as f64;
    // ln m = 2 atanh((m - 1) / (m + 1)), the series converging fast for y below 1/3.
    let y = (m - 1.0) / (m + 1.0);
    let y2 = y * y;
    let mut term = y;
    let mut sum = 0.0;
    let mut k = 1.0;
    for _ in 0..24 {
        sum += term / k;
        term *= y2;
        k += 2.0;
    }
    const LN_2: f64 = std::f64::consts::LN_2;
    -((e - 32) as f64 * LN_2 + 2.0 * sum)
}

#[cfg(test)]
#[path = "rng.test.rs"]
mod tests;
