//! The generator every draw comes from: xorshift64 with the shifts 13, 7 and 17, so a seed means
//! the same run on every host.

/// A xorshift64 generator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rng {
    state: u64,
}

impl Rng {
    /// A generator seeded with `seed | 1`: a state of 0 would stay 0.
    pub const fn new(seed: u64) -> Rng {
        Rng { state: seed | 1 }
    }

    /// The next word.
    pub fn word(&mut self) -> u64 {
        let mut x = self.state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.state = x;
        x
    }

    /// `word() % n`; 0 for an `n` of 0.
    pub fn below(&mut self, n: u64) -> u64 {
        self.word().checked_rem(n).unwrap_or(0)
    }
}

#[cfg(test)]
#[path = "rng.test.rs"]
mod tests;
