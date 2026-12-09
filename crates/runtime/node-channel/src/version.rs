//! A node channel's version, `major.minor`: two ends of one major talk whatever their minors;
//! another major is refused and nothing is served until both run one major.

use snafu::{OptionExt, ensure};

use crate::error::{Error, NoVersionSnafu, OtherMajorSnafu};
use crate::{net, remote};

/// A node channel's version.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ContractVersion {
    pub major: u32,
    pub minor: u32,
}

impl ContractVersion {
    /// The remote channel's version this build speaks: minor 1 adds a root backing's recording
    /// and decoded lower images, its image-reads document and a backing of images alone.
    pub const REMOTE: ContractVersion = ContractVersion { major: 1, minor: 1 };

    /// The network channel's version this build speaks: minor 1 adds a route's `auto_resume`
    /// and its desktop devices.
    pub const NET: ContractVersion = ContractVersion { major: 1, minor: 1 };

    /// Admits the version a peer's message carries in field 1: the peer must speak this end's
    /// major; its minor may be any. Answers the peer's version.
    pub fn admit(self, peer: Option<ContractVersion>) -> Result<ContractVersion, Error> {
        let peer = peer.context(NoVersionSnafu)?;
        ensure!(
            peer.major == self.major,
            OtherMajorSnafu {
                ours: self.major,
                peer: peer.major,
            }
        );
        Ok(peer)
    }
}

impl From<remote::v1::Version> for ContractVersion {
    fn from(version: remote::v1::Version) -> Self {
        Self {
            major: version.major,
            minor: version.minor,
        }
    }
}

impl From<ContractVersion> for remote::v1::Version {
    fn from(version: ContractVersion) -> Self {
        Self {
            major: version.major,
            minor: version.minor,
        }
    }
}

impl From<net::v1::Version> for ContractVersion {
    fn from(version: net::v1::Version) -> Self {
        Self {
            major: version.major,
            minor: version.minor,
        }
    }
}

impl From<ContractVersion> for net::v1::Version {
    fn from(version: ContractVersion) -> Self {
        Self {
            major: version.major,
            minor: version.minor,
        }
    }
}

#[cfg(test)]
#[path = "version.test.rs"]
mod tests;
