//! The constant descriptor of a family: its name, help text and raw scale.

use std::time::Duration;

/// Nanoseconds in one second: the raw scale of a family measured in seconds.
pub const NANOS_PER_SECOND: u64 = 1_000_000_000;

/// The prefix every family name starts with.
const PREFIX: &[u8] = b"agentrun_";

/// What a family is: its name, its help text, and how many raw units make one rendered unit.
///
/// A descriptor is built in a constant context, so a bad name fails the build:
///
/// ```
/// use agentrun_metrics::{Counter, Descriptor};
///
/// static READS: Counter = Counter::new(Descriptor::new("agentrun_demo_reads_total", "Reads."));
/// ```
///
/// ```compile_fail
/// use agentrun_metrics::{Counter, Descriptor};
///
/// static READS: Counter = Counter::new(Descriptor::new("Demo-Reads", "Reads."));
/// ```
///
/// Instruments hold integers and every update is one atomic add, so a family measured in a
/// fractional unit counts raw units and renders `raw / scale`. A family whose name ends in
/// `_seconds` or `_seconds_total` counts nanoseconds (scale 10^9) unless [`Descriptor::with_scale`]
/// says otherwise; any other family has scale 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Descriptor {
    name: &'static str,
    help: &'static str,
    scale: u64,
}

impl Descriptor {
    /// A descriptor. The name is `agentrun_` followed by `[a-z0-9_]`, not ending in `_`; the help
    /// text is not empty. A violation fails the build when the descriptor is built in a constant
    /// context, as every family's is.
    pub const fn new(name: &'static str, help: &'static str) -> Self {
        check_family_name(name);
        assert!(!help.is_empty(), "a family has help text");
        let scale = if ends_with(name, "_seconds") || ends_with(name, "_seconds_total") {
            NANOS_PER_SECOND
        } else {
            1
        };
        Self { name, help, scale }
    }

    /// The same descriptor whose rendered unit is `scale` raw units, 1 to 10^9.
    pub const fn with_scale(self, scale: u64) -> Self {
        assert!(
            scale >= 1 && scale <= NANOS_PER_SECOND,
            "a family's scale is 1 to 1,000,000,000 raw units per unit"
        );
        Self { scale, ..self }
    }

    /// The family's name.
    pub const fn name(&self) -> &'static str {
        self.name
    }

    /// The family's help text, as written; the encoder escapes it.
    pub const fn help(&self) -> &'static str {
        self.help
    }

    /// The raw units in one rendered unit.
    pub const fn scale(&self) -> u64 {
        self.scale
    }

    /// The raw units of a duration, for a family in seconds or a fraction of one. Saturates.
    #[inline]
    pub fn raw_from_duration(&self, duration: Duration) -> u64 {
        if self.scale == NANOS_PER_SECOND {
            return u64::try_from(duration.as_nanos()).unwrap_or(u64::MAX);
        }
        // `subsec_nanos * scale` stays below 10^18, so the product fits in u64.
        let whole = duration.as_secs().saturating_mul(self.scale);
        let part = u64::from(duration.subsec_nanos()) * self.scale / NANOS_PER_SECOND;
        whole.saturating_add(part)
    }
}

/// Fails (at compile time, in a constant context) unless `name` is a valid family name.
const fn check_family_name(name: &str) {
    let bytes = name.as_bytes();
    assert!(
        bytes.len() > PREFIX.len(),
        "a family name is agentrun_ followed by its area and its name"
    );
    let mut i = 0;
    while i < PREFIX.len() {
        assert!(bytes[i] == PREFIX[i], "a family name starts with agentrun_");
        i += 1;
    }
    while i < bytes.len() {
        let b = bytes[i];
        assert!(
            b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_',
            "a family name holds only a-z, 0-9 and _"
        );
        i += 1;
    }
    assert!(
        bytes[bytes.len() - 1] != b'_',
        "a family name does not end with _"
    );
}

const fn ends_with(text: &str, suffix: &str) -> bool {
    let text = text.as_bytes();
    let suffix = suffix.as_bytes();
    if suffix.len() > text.len() {
        return false;
    }
    let offset = text.len() - suffix.len();
    let mut i = 0;
    while i < suffix.len() {
        if text[offset + i] != suffix[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// Whether two strings are equal, in a constant context.
pub(crate) const fn str_eq(a: &str, b: &str) -> bool {
    let a = a.as_bytes();
    let b = b.as_bytes();
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

#[cfg(test)]
#[path = "descriptor.test.rs"]
mod tests;
