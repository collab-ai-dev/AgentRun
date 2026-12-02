// Copyright © 2026 AgentRun contributors
//
// SPDX-License-Identifier: Apache-2.0
//

//! The configuration of virtio-input pointer devices.

use std::path::PathBuf;

use landlock::AccessFs;
use serde::{Deserialize, Serialize};

use super::{ApplyLandlock, LandlockResult, PciDeviceCommonConfig};
use crate::Landlock;

/// What a pointer device reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum InputKind {
    /// Absolute axes, buttons and touch.
    Tablet,
    /// Relative moves, buttons and a wheel.
    Mouse,
}

/// A virtio-input pointer that binds a datagram socket at `socket`, from
/// which it takes the host's events.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct InputConfig {
    #[serde(flatten)]
    pub pci_common: PciDeviceCommonConfig,
    pub kind: InputKind,
    pub socket: PathBuf,
}

impl ApplyLandlock for InputConfig {
    fn apply_landlock(&self, landlock: &mut Landlock) -> LandlockResult<()> {
        // The device removes a stale socket and binds its own.
        if let Some(parent) = self.socket.parent() {
            landlock.add_rule(parent, AccessFs::MakeSock | AccessFs::RemoveFile)?;
        }
        landlock.add_rule_with_access(&self.socket, "rw")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bodies_the_node_sends_are_taken() {
        let inputs: Vec<InputConfig> = serde_json::from_str(
            r#"[{"id": "pointer0", "kind": "Tablet", "socket": "/run/p.sock"},
                {"id": "pointer1", "kind": "Mouse", "socket": "/run/m.sock", "pci_segment": 1}]"#,
        )
        .unwrap();
        assert_eq!(inputs[0].pci_common.id.as_deref(), Some("pointer0"));
        assert_eq!(inputs[0].kind, InputKind::Tablet);
        assert_eq!(inputs[0].socket, PathBuf::from("/run/p.sock"));
        assert_eq!(inputs[0].pci_common.pci_segment, 0);
        assert_eq!(inputs[1].kind, InputKind::Mouse);
        assert_eq!(inputs[1].pci_common.pci_segment, 1);

        for body in [
            r#"{"id": "p", "kind": "Keyboard", "socket": "/s"}"#,
            r#"{"id": "p", "kind": "tablet", "socket": "/s"}"#,
            r#"{"id": "p", "socket": "/s"}"#,
            r#"{"id": "p", "kind": "Tablet"}"#,
        ] {
            serde_json::from_str::<InputConfig>(body).unwrap_err();
        }
    }
}
