//! A sandbox's class, its disk and egress rate limits, and the limits of its flows.

use std::fmt;
use std::num::{NonZeroU32, NonZeroU64};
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

/// The most new flows a second that a sandbox may be allowed. A worker's listener queues 4,096
/// connections nobody accepted yet: the four seconds of the rate that may come at once, and four
/// more while the worker is busy.
pub const NEW_FLOWS_PER_SEC_MAX: u32 = 512;
/// The flows open at once that a class allows a sandbox to ask for, where nothing else is set.
pub const OPEN_FLOWS_CEILING: u32 = 4_096;

/// What the flows of one sandbox are held to: at least one value, and one it leaves out is the
/// node's own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "RawFlowLimits", into = "RawFlowLimits")]
pub struct FlowLimits {
    new_per_sec: Option<NonZeroU32>,
    open: Option<NonZeroU32>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawFlowLimits {
    new_per_sec: Option<u32>,
    open: Option<u32>,
}

impl FlowLimits {
    /// Limits of these values: at least one, each at least 1.
    pub fn new(new_per_sec: Option<u32>, open: Option<u32>) -> Result<Self> {
        if new_per_sec.is_none() && open.is_none() {
            return invalid("flows", "new_per_sec, open, or both");
        }
        let positive = |what, value: Option<u32>| match value.map(NonZeroU32::new) {
            None => Ok(None),
            Some(Some(value)) => Ok(Some(value)),
            Some(None) => invalid(what, "at least 1"),
        };
        Ok(FlowLimits {
            new_per_sec: positive("new_per_sec", new_per_sec)?,
            open: positive("open", open)?,
        })
    }

    /// New TCP connections a second, and apart from them new flows of any other protocol.
    pub fn new_per_sec(&self) -> Option<u32> {
        self.new_per_sec.map(NonZeroU32::get)
    }

    /// Flows open at once.
    pub fn open(&self) -> Option<u32> {
        self.open.map(NonZeroU32::get)
    }

    fn write_canonical(&self, out: &mut Vec<u8>) {
        out.push(b'{');
        let values = [("new_per_sec", self.new_per_sec()), ("open", self.open())];
        let given = values
            .iter()
            .filter_map(|(key, value)| Some((key, (*value)?)));
        for (at, (key, value)) in given.enumerate() {
            let comma = if at == 0 { "" } else { "," };
            out.extend_from_slice(format!("{comma}\"{key}\":{value}").as_bytes());
        }
        out.push(b'}');
    }
}

impl TryFrom<RawFlowLimits> for FlowLimits {
    type Error = DomainError;

    fn try_from(raw: RawFlowLimits) -> Result<Self> {
        FlowLimits::new(raw.new_per_sec, raw.open)
    }
}

impl From<FlowLimits> for RawFlowLimits {
    fn from(limits: FlowLimits) -> Self {
        RawFlowLimits {
            new_per_sec: limits.new_per_sec(),
            open: limits.open(),
        }
    }
}

/// A sandbox's disk and egress rates, each unlimited where it is absent, and the limits of its
/// flows, the node's own where they are absent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SandboxLimits {
    disk: Option<TokenRate>,
    egress: Option<TokenRate>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    flows: Option<FlowLimits>,
}

impl SandboxLimits {
    /// No rate, and the node's own limits of flows.
    pub const UNLIMITED: SandboxLimits = SandboxLimits {
        disk: None,
        egress: None,
        flows: None,
    };

    /// Limits of these rates, with the node's own limits of flows.
    pub const fn new(disk: Option<TokenRate>, egress: Option<TokenRate>) -> Self {
        SandboxLimits {
            disk,
            egress,
            flows: None,
        }
    }

    /// The same rates with these limits of flows.
    pub const fn with_flows(self, flows: Option<FlowLimits>) -> Self {
        SandboxLimits { flows, ..self }
    }

    /// The sandbox's own limits of flows, where it has any.
    pub const fn flows(&self) -> Option<FlowLimits> {
        self.flows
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
        if let Some(flows) = self.flows {
            out.extend_from_slice(if first { b"\"flows\":" } else { b",\"flows\":" });
            flows.write_canonical(&mut out);
        }
        out.push(b'}');
        out
    }
}

#[cfg(test)]
#[path = "class.test.rs"]
mod tests;
