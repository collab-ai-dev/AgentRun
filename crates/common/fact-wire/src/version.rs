//! The version rule every protobuf contract keeps: ends of one major talk at any minor; another
//! major is refused.

use snafu::{OptionExt, ensure};

use crate::common::v1::ContractVersion;
use crate::error::{Error, NoVersionSnafu, OtherMajorSnafu};

/// The fact plane's version this build speaks.
pub const FACT_PLANE: ContractVersion = ContractVersion { major: 1, minor: 0 };

impl ContractVersion {
    /// Admits the version a peer's opening message carries: the peer must speak this end's
    /// major; its minor may be any. Answers the peer's version.
    pub fn admit(&self, peer: Option<&ContractVersion>) -> Result<ContractVersion, Error> {
        let peer = *peer.context(NoVersionSnafu)?;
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

#[cfg(test)]
#[path = "version.test.rs"]
mod tests;
