//! A sandbox's class and its disk and egress rate limits.

use std::fmt;
use std::num::NonZeroU64;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::error::{DomainError, Result, invalid};

/// The longest burst of a token rate, in seconds.
pub const BURST_SECS_MAX: u32 = 3_600;

/// A sandbox's class.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SandboxClass {
    /// Served first.
    LatencySensitive,
    /// Served with what is left.
    BestEffort,
}

impl SandboxClass {
    /// Every class.
    pub const ALL: [SandboxClass; 2] = [SandboxClass::LatencySensitive, SandboxClass::BestEffort];

    /// The class's text on the wire.
    pub const fn as_str(self) -> &'static str {
        match self {
            SandboxClass::LatencySensitive => "latency_sensitive",
            SandboxClass::BestEffort => "best_effort",
        }
    }

    /// Parses a class's text.
    pub fn parse(text: &str) -> Result<Self> {
        match SandboxClass::ALL.into_iter().find(|c| c.as_str() == text) {
            Some(class) => Ok(class),
            None => invalid("class", "not latency_sensitive or best_effort"),
        }
    }
}

impl fmt::Display for SandboxClass {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for SandboxClass {
    type Err = DomainError;

    fn from_str(text: &str) -> Result<Self> {
        SandboxClass::parse(text)
    }
}

/// A token-bucket rate: bytes or operations a second, or both, each at least 1, with a burst of 1
/// to 3,600 seconds. A bucket holds the rate times the burst, which fits 64 bits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "RawTokenRate", into = "RawTokenRate")]
pub struct TokenRate {
    bytes_per_sec: Option<NonZeroU64>,
    operations_per_sec: Option<NonZeroU64>,
    burst_secs: u32,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTokenRate {
    bytes_per_sec: Option<u64>,
    operations_per_sec: Option<u64>,
    burst_secs: u32,
}

impl TokenRate {
    /// A rate of these fields: at least one of the two, with a bucket that fits 64 bits.
    pub fn new(
        bytes_per_sec: Option<u64>,
        operations_per_sec: Option<u64>,
        burst_secs: u32,
    ) -> Result<Self> {
        let rate = TokenRate::stored(bytes_per_sec, operations_per_sec, burst_secs)?;
        if bytes_per_sec.is_none() && operations_per_sec.is_none() {
            return invalid("a rate", "bytes_per_sec, operations_per_sec, or both");
        }
        for (what, rate) in [
            ("bytes_per_sec", bytes_per_sec),
            ("operations_per_sec", operations_per_sec),
        ] {
            if rate.is_some_and(|rate| rate.checked_mul(u64::from(burst_secs)).is_none()) {
                return invalid(what, "a rate whose burst fits 64 bits");
            }
        }
        Ok(rate)
    }

    /// A rate as a record holds it. A record outlives the version that wrote it, so a rate that
    /// limits nothing or whose bucket is too large still reads.
    fn stored(
        bytes_per_sec: Option<u64>,
        operations_per_sec: Option<u64>,
        burst_secs: u32,
    ) -> Result<Self> {
        let bytes_per_sec = positive("bytes_per_sec", bytes_per_sec)?;
        let operations_per_sec = positive("operations_per_sec", operations_per_sec)?;
        if !(1..=BURST_SECS_MAX).contains(&burst_secs) {
            return invalid("burst_secs", "1 to 3,600");
        }
        Ok(TokenRate {
            bytes_per_sec,
            operations_per_sec,
            burst_secs,
        })
    }

    /// Bytes a second, where limited.
    pub fn bytes_per_sec(&self) -> Option<u64> {
        self.bytes_per_sec.map(NonZeroU64::get)
    }

    /// Operations (packets for egress) a second, where limited.
    pub fn operations_per_sec(&self) -> Option<u64> {
        self.operations_per_sec.map(NonZeroU64::get)
    }

    /// The burst in seconds.
    pub const fn burst_secs(&self) -> u32 {
        self.burst_secs
    }

    fn write_canonical(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(b"{\"burst_secs\":");
        out.extend_from_slice(self.burst_secs.to_string().as_bytes());
        if let Some(bytes) = self.bytes_per_sec {
            out.extend_from_slice(b",\"bytes_per_sec\":");
            out.extend_from_slice(bytes.to_string().as_bytes());
        }
        if let Some(operations) = self.operations_per_sec {
            out.extend_from_slice(b",\"operations_per_sec\":");
            out.extend_from_slice(operations.to_string().as_bytes());
        }
        out.push(b'}');
    }
}

fn positive(what: &'static str, value: Option<u64>) -> Result<Option<NonZeroU64>> {
    match value {
        None => Ok(None),
        Some(value) => match NonZeroU64::new(value) {
            Some(value) => Ok(Some(value)),
            None => invalid(what, "at least 1"),
        },
    }
}

impl TryFrom<RawTokenRate> for TokenRate {
    type Error = DomainError;

    fn try_from(raw: RawTokenRate) -> Result<Self> {
        TokenRate::stored(raw.bytes_per_sec, raw.operations_per_sec, raw.burst_secs)
    }
}

impl From<TokenRate> for RawTokenRate {
    fn from(rate: TokenRate) -> Self {
        RawTokenRate {
            bytes_per_sec: rate.bytes_per_sec(),
            operations_per_sec: rate.operations_per_sec(),
            burst_secs: rate.burst_secs,
        }
    }
}

/// A sandbox's disk and egress rates; an absent rate is unlimited.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SandboxLimits {
    disk: Option<TokenRate>,
    egress: Option<TokenRate>,
}

impl SandboxLimits {
    /// No limit on either.
    pub const UNLIMITED: SandboxLimits = SandboxLimits {
        disk: None,
        egress: None,
    };

    /// Limits of these rates.
    pub const fn new(disk: Option<TokenRate>, egress: Option<TokenRate>) -> Self {
        SandboxLimits { disk, egress }
    }

    /// The disk rate, where limited.
    pub const fn disk(&self) -> Option<TokenRate> {
        self.disk
    }

    /// The egress rate, where limited.
    pub const fn egress(&self) -> Option<TokenRate> {
        self.egress
    }

    /// The canonical bytes of the limits: their JSON with keys in byte order, no whitespace, and
    /// no absent or null member.
    pub fn canonical_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(160);
        out.push(b'{');
        let mut first = true;
        for (key, rate) in [("disk", self.disk), ("egress", self.egress)] {
            let Some(rate) = rate else { continue };
            if !first {
                out.push(b',');
            }
            first = false;
            out.push(b'"');
            out.extend_from_slice(key.as_bytes());
            out.extend_from_slice(b"\":");
            rate.write_canonical(&mut out);
        }
        out.push(b'}');
        out
    }
}

#[cfg(test)]
#[path = "class.test.rs"]
mod tests;
