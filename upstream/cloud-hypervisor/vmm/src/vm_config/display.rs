// Copyright © 2026 AgentRun contributors
//
// SPDX-License-Identifier: Apache-2.0
//

//! The configuration of a bochs-display compatible framebuffer device.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::{ApplyLandlock, LandlockResult, PciDeviceCommonConfig};
use crate::Landlock;

/// A framebuffer display: `path` is an existing regular file of exactly
/// `size` bytes (a power of two from 1 MiB to 256 MiB), mapped shared into
/// the guest as the device's BAR 0. The host reads the pixels from the file.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct DisplayConfig {
    #[serde(flatten)]
    pub pci_common: PciDeviceCommonConfig,
    pub path: PathBuf,
    pub size: u64,
}

impl ApplyLandlock for DisplayConfig {
    fn apply_landlock(&self, landlock: &mut Landlock) -> LandlockResult<()> {
        landlock.add_rule_with_access(&self.path, "rw")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_body_the_node_sends_is_taken() {
        let config: DisplayConfig =
            serde_json::from_str(r#"{"id": "display0", "path": "/run/fb", "size": 8388608}"#)
                .unwrap();
        assert_eq!(config.pci_common.id.as_deref(), Some("display0"));
        assert_eq!(config.pci_common.pci_segment, 0);
        assert_eq!(config.pci_common.pci_device_id, None);
        assert_eq!(config.path, PathBuf::from("/run/fb"));
        assert_eq!(config.size, 8 << 20);

        let config: DisplayConfig = serde_json::from_str(
            r#"{"id": "d", "pci_segment": 1, "pci_device_id": 5, "path": "/f", "size": 1048576}"#,
        )
        .unwrap();
        assert_eq!(config.pci_common.pci_segment, 1);
        assert_eq!(config.pci_common.pci_device_id, Some(5));

        serde_json::from_str::<DisplayConfig>(r#"{"id": "d", "size": 1048576}"#).unwrap_err();
        serde_json::from_str::<DisplayConfig>(r#"{"id": "d", "path": "/f"}"#).unwrap_err();
    }
}
