//! The run's random choices. Each is a function of a key, never of a shared generator, so what is
//! drawn does not depend on which thread draws first.

use std::fmt;
use std::str::FromStr;

use agentrun_identity::Uuid;
use serde::Serialize;

/// The bits of `value`, mixed.
pub(crate) fn mix(value: u64) -> u64 {
    let value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    let value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    value ^ (value >> 31)
}

/// One number of the parts of a key.
pub(crate) fn key(parts: &[u64]) -> u64 {
    parts.iter().fold(0x9e37_79b9_7f4a_7c15, |key, part| {
        mix(key ^ part.wrapping_add(0x9e37_79b9_7f4a_7c15))
    })
}

/// The numbers a UUID of the run holds are below this.
const NUMBERS: u64 = 1 << 48;

/// The version 7 UUID of two numbers.
pub(crate) const fn uuid(of: u64, number: u64) -> Uuid {
    let value = ((of % NUMBERS) as u128) << 80
        | 0x7000_u128 << 64
        | 0x8000_u128 << 48
        | (number % NUMBERS) as u128;
    Uuid::from_bytes(value.to_be_bytes())
}

/// The second number of a UUID of the run.
pub(crate) fn number(uuid: Uuid) -> u64 {
    let [.., a, b, c, d, e, f] = *uuid.as_bytes();
    u64::from_be_bytes([0, 0, a, b, c, d, e, f])
}

/// Whether `per_mille` of the keys hold.
pub(crate) fn one_of(key: u64, per_mille: u64) -> bool {
    mix(key) % 1_000 < per_mille
}

/// An inclusive range of milliseconds: `5` or `5:20`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub(crate) struct Span {
    pub(crate) min: u64,
    pub(crate) max: u64,
}

impl Span {
    /// The value of a key.
    pub(crate) fn draw(self, key: u64) -> u64 {
        self.min + mix(key) % (self.max - self.min + 1)
    }
}

impl FromStr for Span {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let number = |text: &str| {
            text.trim()
                .parse::<u64>()
                .map_err(|_| format!("`{text}` is no number of milliseconds"))
        };
        let (min, max) = match text.split_once(':') {
            Some((min, max)) => (number(min)?, number(max)?),
            None => (number(text)?, number(text)?),
        };
        if min > max || max > 86_400_000 {
            return Err(format!("`{text}` is not MIN:MAX of at most one day"));
        }
        Ok(Span { min, max })
    }
}

impl fmt::Display for Span {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.min, self.max)
    }
}

/// Which tenant sends: tenant `k` of `n` in proportion to `1 / k^skew`.
#[derive(Clone, Debug)]
pub(crate) struct Skewed {
    /// The sum of the weights up to and with each tenant, over the sum of all.
    upto: Vec<f64>,
}

impl Skewed {
    pub(crate) fn new(tenants: usize, skew: f64) -> Self {
        let mut sum = 0.0;
        let mut upto: Vec<f64> = (1..=tenants.max(1))
            .map(|k| {
                sum += (k as f64).powf(-skew);
                sum
            })
            .collect();
        for part in &mut upto {
            *part /= sum;
        }
        Skewed { upto }
    }

    /// The tenant of a key.
    pub(crate) fn draw(&self, key: u64) -> usize {
        // The top 53 bits: a fraction every double represents.
        let at = (mix(key) >> 11) as f64 / (1u64 << 53) as f64;
        self.upto
            .partition_point(|upto| *upto <= at)
            .min(self.upto.len() - 1)
    }
}

#[cfg(test)]
#[path = "draw.test.rs"]
mod tests;
