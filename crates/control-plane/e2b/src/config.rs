//! The facade's configuration: where it is mounted, the SDK domain it answers, and how long it waits for a
//! sandbox in a transition.

use std::fmt;
use std::time::Duration;

use crate::error::{ConfigSnafu, Result};

/// The most bytes of a request body on every route. It bounds a create's whole body, so a facade create
/// carries less environment than a native one may.
pub const BODY_LIMIT: usize = 65_536;

/// The guest port the SDK daemon listens on; each ticket the facade issues is for it.
pub const ENVD_PORT: u32 = 49_983;

/// The lifetime of a ticket the facade issues for the SDK daemon: the SDK calls `connect` again for a fresh
/// one.
pub const ENVD_TICKET_TTL_SECS: u64 = 86_400;

/// The TTL of a create that names no `timeout`, in seconds.
pub const DEFAULT_TIMEOUT_SECS: u64 = 15;

/// The facade's configuration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FacadeConfig {
    /// The domain the SDK reaches a sandbox's daemon under, as `{port}-{sandbox_id}.{sdk_domain}`.
    pub sdk_domain: SdkDomain,
    /// How long the facade waits for a sandbox or an operation in a transition.
    pub wait: WaitPolicy,
}

impl FacadeConfig {
    /// The configuration of a deployment whose SDK domain is `sdk_domain`, with the default waits.
    pub fn new(sdk_domain: SdkDomain) -> Self {
        FacadeConfig {
            sdk_domain,
            wait: WaitPolicy::default(),
        }
    }
}

/// How long the facade polls a sandbox that is pausing or archiving, and an archived pause's operation:
/// with a backoff that doubles from `first` up to `max`, until `deadline` has passed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WaitPolicy {
    /// The longest wait, after which the call answers `503`.
    pub deadline: Duration,
    /// The first pause between two polls.
    pub first: Duration,
    /// The longest pause between two polls.
    pub max: Duration,
}

impl Default for WaitPolicy {
    fn default() -> Self {
        WaitPolicy {
            deadline: Duration::from_secs(50),
            first: Duration::from_millis(50),
            max: Duration::from_secs(1),
        }
    }
}

/// The path an API server mounts the facade under: `/` and one or more lower-case segments, the first of
/// which is not `v1`, `internal`, `healthz` or `readyz`.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct PathPrefix(Box<str>);

/// First segments a prefix may not take: the native API's and the probes' own paths.
const RESERVED_SEGMENTS: [&str; 4] = ["v1", "internal", "healthz", "readyz"];

impl PathPrefix {
    /// Parses a prefix.
    pub fn parse(text: &str) -> Result<Self> {
        const WHAT: &str = "e2b.path_prefix";
        let Some(rest) = text.strip_prefix('/') else {
            return ConfigSnafu {
                what: WHAT,
                reason: "does not start with /",
            }
            .fail();
        };
        if rest.is_empty() {
            return ConfigSnafu {
                what: WHAT,
                reason: "names no segment",
            }
            .fail();
        }
        for segment in rest.split('/') {
            let lower = !segment.is_empty()
                && segment.bytes().all(|c| {
                    c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'-' | b'_' | b'.')
                })
                && segment.bytes().any(|c| c != b'.');
            if !lower {
                return ConfigSnafu {
                    what: WHAT,
                    reason: "a segment is empty, `.` or `..`, or holds a character other than [a-z0-9._-]",
                }
                .fail();
            }
        }
        let first = rest.split('/').next().unwrap_or_default();
        if RESERVED_SEGMENTS.contains(&first) {
            return ConfigSnafu {
                what: WHAT,
                reason: "lies under v1, internal, healthz or readyz",
            }
            .fail();
        }
        Ok(PathPrefix(text.into()))
    }

    /// The prefix as text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for PathPrefix {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl fmt::Debug for PathPrefix {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "PathPrefix({})", self.0)
    }
}

/// The SDK domain: a lower-case DNS name of labels of 1 to 63 letters, digits and interior hyphens, at most
/// 253 bytes. The public ingress serves `*.{sdk_domain}` on port 443.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct SdkDomain(Box<str>);

impl SdkDomain {
    /// Parses a domain.
    pub fn parse(text: &str) -> Result<Self> {
        const WHAT: &str = "e2b.sdk_domain";
        if text.is_empty() || text.len() > 253 {
            return ConfigSnafu {
                what: WHAT,
                reason: "is not 1 to 253 bytes",
            }
            .fail();
        }
        for label in text.split('.') {
            let b = label.as_bytes();
            let ok = !b.is_empty()
                && b.len() <= 63
                && b.iter()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-')
                && b.first() != Some(&b'-')
                && b.last() != Some(&b'-');
            if !ok {
                return ConfigSnafu {
                    what: WHAT,
                    reason: "a label is not 1 to 63 of [a-z0-9-] with interior hyphens",
                }
                .fail();
            }
        }
        Ok(SdkDomain(text.into()))
    }

    /// The domain as text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for SdkDomain {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl fmt::Debug for SdkDomain {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "SdkDomain({})", self.0)
    }
}

#[cfg(test)]
#[path = "config.test.rs"]
mod tests;
