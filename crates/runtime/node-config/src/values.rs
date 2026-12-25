//! Value types of the node file, and the collector of rule violations.

use std::fmt;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use serde::{Deserialize, Deserializer};

use crate::error::{Violation, Violations};

/// The choice of an optional host capability: probe and use it where present, require it, or
/// leave it off.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Choice {
    /// Use it where the probe finds it.
    #[default]
    Auto,
    /// Require it: a host without it is refused.
    On,
    /// Never use it.
    Off,
}

/// The transport a listener that carries a bearer token, a ticket or forwarded metadata names.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Transport {
    /// Cleartext, refused where the listen address is not loopback.
    #[default]
    LoopbackCleartext,
    /// Cleartext that something in front encrypts.
    TrustedProxy,
    /// Mutual TLS or cleartext, told apart by the first byte; needs an identity.
    Permissive,
    /// Mutual TLS only; needs an identity.
    Tls,
}

impl Transport {
    /// Whether the transport serves TLS, so the process must name an identity.
    pub const fn needs_identity(self) -> bool {
        matches!(self, Transport::Permissive | Transport::Tls)
    }
}

/// A listen address: TCP, or a Unix socket path.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Listen {
    /// A TCP address.
    Tcp(SocketAddr),
    /// A Unix socket path (`unix:/path`, or an absolute path).
    Unix(PathBuf),
}

impl Listen {
    /// Whether the address is loopback (a Unix socket is).
    pub fn is_loopback(&self) -> bool {
        match self {
            Listen::Tcp(address) => address.ip().is_loopback(),
            Listen::Unix(_) => true,
        }
    }

    /// Whether the address listens on every interface.
    pub fn is_wildcard(&self) -> bool {
        match self {
            Listen::Tcp(address) => address.ip().is_unspecified(),
            Listen::Unix(_) => false,
        }
    }
}

impl FromStr for Listen {
    type Err = &'static str;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        if let Some(path) = text.strip_prefix("unix:") {
            if !path.starts_with('/') {
                return Err("a Unix socket path must be absolute");
            }
            return Ok(Listen::Unix(PathBuf::from(path)));
        }
        if text.starts_with('/') {
            return Ok(Listen::Unix(PathBuf::from(text)));
        }
        text.parse::<SocketAddr>()
            .map(Listen::Tcp)
            .map_err(|_| "not an IP address and port, nor a Unix socket path")
    }
}

impl fmt::Display for Listen {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Listen::Tcp(address) => write!(f, "{address}"),
            Listen::Unix(path) => write!(f, "unix:{}", path.display()),
        }
    }
}

impl<'de> Deserialize<'de> for Listen {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        text.parse().map_err(serde::de::Error::custom)
    }
}

/// A TCP address given as an IP address and port.
pub(crate) fn socket_address<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<SocketAddr, D::Error> {
    let text = String::deserialize(deserializer)?;
    text.parse()
        .map_err(|_| serde::de::Error::custom("not an IP address and port"))
}

/// An optional TCP address given as an IP address and port.
pub(crate) fn optional_socket_address<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<SocketAddr>, D::Error> {
    socket_address(deserializer).map(Some)
}

/// A duration given as text: a whole number and a unit, `s`, `m`, `h` or `d` (`90s`, `30m`,
/// `24h`, `7d`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TextDuration {
    secs: u64,
}

impl TextDuration {
    /// A duration of `secs` seconds.
    pub const fn from_secs(secs: u64) -> Self {
        TextDuration { secs }
    }

    /// The duration in seconds.
    pub const fn secs(&self) -> u64 {
        self.secs
    }
}

impl FromStr for TextDuration {
    type Err = &'static str;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let split = text
            .find(|c: char| !c.is_ascii_digit())
            .ok_or("a duration needs a unit: s, m, h or d")?;
        let (digits, unit) = text.split_at(split);
        if digits.is_empty() {
            return Err("a duration starts with a whole number");
        }
        let value: u64 = digits.parse().map_err(|_| "the duration is too long")?;
        let scale = match unit {
            "s" => 1,
            "m" => 60,
            "h" => 3_600,
            "d" => 86_400,
            _ => return Err("a duration's unit is s, m, h or d"),
        };
        value
            .checked_mul(scale)
            .map(TextDuration::from_secs)
            .ok_or("the duration is too long")
    }
}

impl fmt::Display for TextDuration {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}s", self.secs)
    }
}

impl<'de> Deserialize<'de> for TextDuration {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        text.parse().map_err(serde::de::Error::custom)
    }
}

/// A number given as a TOML integer or float.
pub(crate) fn number<'de, D: Deserializer<'de>>(deserializer: D) -> Result<f64, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Number {
        Integer(i64),
        Float(f64),
    }
    Ok(match Number::deserialize(deserializer)? {
        // A configuration's integers are small: the conversion is exact.
        Number::Integer(value) => value as f64,
        Number::Float(value) => value,
    })
}

/// Collects every rule a configuration breaks.
#[derive(Debug, Default)]
pub(crate) struct Check {
    violations: Vec<Violation>,
}

impl Check {
    pub(crate) fn fail(&mut self, key: impl Into<String>, rule: impl Into<String>) {
        self.violations.push(Violation {
            key: key.into(),
            rule: rule.into(),
        });
    }

    pub(crate) fn rule(&mut self, holds: bool, key: &str, rule: &str) {
        if !holds {
            self.fail(key, rule);
        }
    }

    pub(crate) fn range<T: PartialOrd + fmt::Display + Copy>(
        &mut self,
        key: &str,
        value: T,
        low: T,
        high: T,
    ) {
        if value < low || value > high {
            self.fail(key, format!("{value} is not from {low} to {high}"));
        }
    }

    pub(crate) fn at_least<T: PartialOrd + fmt::Display + Copy>(
        &mut self,
        key: &str,
        value: T,
        low: T,
    ) {
        if value < low {
            self.fail(key, format!("{value} is below {low}"));
        }
    }

    pub(crate) fn at_most<T: PartialOrd + fmt::Display + Copy>(
        &mut self,
        key: &str,
        value: T,
        high: T,
    ) {
        if value > high {
            self.fail(key, format!("{value} is above {high}"));
        }
    }

    pub(crate) fn absolute(&mut self, key: &str, path: &Path) {
        if !path.is_absolute() {
            self.fail(key, format!("{} is not absolute", path.display()));
        }
    }

    pub(crate) fn not_empty(&mut self, key: &str, text: &str) {
        if text.trim().is_empty() {
            self.fail(key, "is empty");
        }
    }

    /// The keys of every violation, in order.
    #[cfg(test)]
    pub(crate) fn keys(self) -> Vec<String> {
        self.violations
            .into_iter()
            .map(|violation| violation.key)
            .collect()
    }

    pub(crate) fn finish(self) -> Result<(), Violations> {
        if self.violations.is_empty() {
            Ok(())
        } else {
            Err(Violations(self.violations))
        }
    }
}

#[cfg(test)]
#[path = "values.test.rs"]
mod tests;
