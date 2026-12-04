//! The records the core writes. The binary's sink renders them (a JSON line, or text for errors
//! alone), rate-limits each limit kind and never blocks; the test host's sink keeps them.

use std::fmt;

/// A record's level.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Info,
    Warn,
    Error,
}

/// The rate limit a record falls under.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Limit {
    /// Written at once.
    None,
    /// Refused calls and requests.
    Refused,
    /// The control channel's records.
    Control,
    /// The watchdog's records and the kick's.
    Watchdog,
}

/// A field's value: a number is a JSON number, anything else a string.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Value<'a> {
    Int(i64),
    Uint(u64),
    Str(&'a str),
}

impl fmt::Display for Value<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Int(v) => write!(f, "{v}"),
            Value::Uint(v) => write!(f, "{v}"),
            Value::Str(v) => f.write_str(v),
        }
    }
}

/// Where the core's records go. A sink takes no lock a caller might hold and allocates nothing
/// it cannot do without, so any thread writes through it.
pub trait LogSink: Send + Sync + fmt::Debug {
    fn record(&self, level: Level, limit: Limit, event: &str, fields: &[(&str, Value<'_>)]);
}

/// A sink that drops every record.
#[derive(Clone, Copy, Debug, Default)]
pub struct Silent;

impl LogSink for Silent {
    fn record(&self, _: Level, _: Limit, _: &str, _: &[(&str, Value<'_>)]) {}
}
