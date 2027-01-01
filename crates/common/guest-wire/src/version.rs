//! The wire's version, `major.minor`, and its rules.
//!
//! One major talks at any minor, and each end sends only what the lower minor of the two
//! defines; an operation that needs a minor is refused before it is sent where the peer's minor
//! is lower. A node speaks the majors whose host side it carries and advertises them; placement
//! compares majors; a checkpoint records its agent's wire and a node refuses one of a major it
//! does not speak before anything is fetched. A change raises the minor where it only adds a
//! frame, a field or a value, and the major otherwise.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use snafu::ensure;

use crate::error::{Error, WireMismatchSnafu, WireTooOldSnafu};

/// A guest wire version, written `major.minor` (one to five digits each).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GuestWireVersion {
    pub major: u32,
    pub minor: u32,
}

/// The text before the version in the line an agent's binary carries.
pub const VERSION_LINE_PREFIX: &str = "agentrun-agent-wire-version=";

/// The end of the line an agent's binary carries.
pub const VERSION_LINE_END: char = ';';

impl GuestWireVersion {
    /// The wire this build speaks: minor 3 adds the reclaim step `stop_reclaim`; minor 4 a
    /// cached NFS mount's bounds, `cache_secs` and `cache_lookups`; minor 5 the write-back of
    /// one disk, `write_back_block`; minor 6 one without a name, which means the root; minor 7
    /// what a hello says of a resting guest, `trim_free_lists_secs` and `idle_reclaim`; minor 8
    /// the credit of a process's input and output, an attach for the exit alone, the word to a
    /// connection that another one took a process from, and the end of a transfer that its client
    /// gives up.
    pub const CURRENT: GuestWireVersion = GuestWireVersion { major: 1, minor: 8 };

    /// The first wire whose hello names what a resting guest gives back. An agent below it
    /// refuses a hello that does.
    pub const RESTING_SETTINGS: GuestWireVersion = GuestWireVersion { major: 1, minor: 7 };

    /// The first wire that keeps a process's input and output within credit.
    pub const PROCESS_CREDIT: GuestWireVersion = GuestWireVersion { major: 1, minor: 8 };

    /// The majors whose host side this build carries, which a node advertises.
    pub const SPOKEN_MAJORS: [u32; 1] = [1];

    /// Whether this build carries the host side of `major`.
    pub fn speaks_major(major: u32) -> bool {
        Self::SPOKEN_MAJORS.contains(&major)
    }

    /// Admits a peer's version: one major talks at any minor. Answers the version both ends
    /// speak, the lower minor of the two.
    pub fn admit(self, peer: GuestWireVersion) -> Result<GuestWireVersion, Error> {
        ensure!(
            peer.major == self.major,
            WireMismatchSnafu {
                ours: self.to_string(),
                peer: peer.to_string(),
            }
        );
        Ok(self.min(peer))
    }

    /// Refuses `what`, which needs wire `needs`, where this version (the one a connection
    /// speaks) is of another major or a lower minor: such an operation is refused before it is
    /// sent.
    pub fn require(self, needs: GuestWireVersion, what: &str) -> Result<(), Error> {
        ensure!(
            needs.major == self.major && needs.minor <= self.minor,
            WireTooOldSnafu {
                what,
                needs: needs.to_string(),
                spoken: self.to_string(),
            }
        );
        Ok(())
    }

    /// Refuses a checkpoint, or a tools image, whose agent speaks a major this build does not.
    pub fn check_recorded(recorded: GuestWireVersion) -> Result<(), Error> {
        ensure!(
            Self::speaks_major(recorded.major),
            WireMismatchSnafu {
                ours: Self::CURRENT.to_string(),
                peer: recorded.to_string(),
            }
        );
        Ok(())
    }

    /// The line an agent's binary carries and `--wire-version` prints:
    /// `agentrun-agent-wire-version=<major>.<minor>;`.
    pub fn version_line(self) -> String {
        format!("{VERSION_LINE_PREFIX}{self}{VERSION_LINE_END}")
    }

    /// The version of the first well-formed version line in an agent's bytes, which works for
    /// a binary of any architecture; `None` when it carries none.
    pub fn find_in_binary(bytes: &[u8]) -> Option<GuestWireVersion> {
        let prefix = VERSION_LINE_PREFIX.as_bytes();
        memchr::memmem::find_iter(bytes, prefix).find_map(|at| {
            let rest = bytes.get(at + prefix.len()..)?;
            let end = rest
                .iter()
                .take(12)
                .position(|&b| b == VERSION_LINE_END as u8)?;
            std::str::from_utf8(rest.get(..end)?).ok()?.parse().ok()
        })
    }
}

impl fmt::Display for GuestWireVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}", self.major, self.minor)
    }
}

/// The text of a version is not `major.minor`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InvalidVersion;

impl fmt::Display for InvalidVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a wire version is `major.minor`, one to five digits each and no leading zero")
    }
}

impl FromStr for GuestWireVersion {
    type Err = InvalidVersion;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let part = |text: &str| -> Result<u32, InvalidVersion> {
            let one_spelling = text == "0" || !text.starts_with('0');
            if (1..=5).contains(&text.len())
                && text.bytes().all(|b| b.is_ascii_digit())
                && one_spelling
            {
                text.parse().map_err(|_| InvalidVersion)
            } else {
                Err(InvalidVersion)
            }
        };
        let (major, minor) = text.split_once('.').ok_or(InvalidVersion)?;
        Ok(Self {
            major: part(major)?,
            minor: part(minor)?,
        })
    }
}

impl Serialize for GuestWireVersion {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for GuestWireVersion {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        text.parse().map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
#[path = "version.test.rs"]
mod tests;
