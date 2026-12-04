//! The jail shape: what a VMM process is bound to when it is spawned, and so which pool
//! partition can serve a VM.
//!
//! A pooled process serves only the shape it was spawned into: its network (none, in the node's
//! empty namespace; or a jail's TAP queues) and whether it carries a resizable VM's vCPU cgroup.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::error::{Result, VmmIrError, invalid};
use crate::spec::VmDescription;

/// A VMM's network at its spawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum JailNetwork {
    /// No NIC: the node's empty namespace only.
    Isolated,
    /// A jail's TAP queues, inherited at the spawn.
    Jailed,
}

/// The shape of the jail a VMM process is spawned into.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct JailShape {
    pub network: JailNetwork,
    /// The process carries a `vcpus` child leaf and its descriptor.
    pub resizable: bool,
}

impl JailShape {
    /// Every shape, in partition order.
    pub const ALL: [JailShape; 4] = [
        JailShape::new(JailNetwork::Isolated, false),
        JailShape::new(JailNetwork::Isolated, true),
        JailShape::new(JailNetwork::Jailed, false),
        JailShape::new(JailNetwork::Jailed, true),
    ];

    /// A shape of these parts.
    pub const fn new(network: JailNetwork, resizable: bool) -> Self {
        JailShape { network, resizable }
    }

    /// The shape a VM needs.
    pub fn of(description: &VmDescription) -> Self {
        let network = if description.networked() {
            JailNetwork::Jailed
        } else {
            JailNetwork::Isolated
        };
        JailShape::new(network, description.spec().boot.resizable())
    }

    /// The shape's text.
    pub const fn as_str(self) -> &'static str {
        match (self.network, self.resizable) {
            (JailNetwork::Isolated, false) => "isolated",
            (JailNetwork::Isolated, true) => "isolated_resizable",
            (JailNetwork::Jailed, false) => "jailed",
            (JailNetwork::Jailed, true) => "jailed_resizable",
        }
    }

    /// Parses a shape's text.
    pub fn parse(text: &str) -> Result<Self> {
        match JailShape::ALL
            .into_iter()
            .find(|shape| shape.as_str() == text)
        {
            Some(shape) => Ok(shape),
            None => invalid("a jail shape", format!("unknown shape `{text}`")),
        }
    }
}

impl fmt::Display for JailShape {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl TryFrom<String> for JailShape {
    type Error = VmmIrError;

    fn try_from(text: String) -> Result<Self> {
        JailShape::parse(&text)
    }
}

impl From<JailShape> for String {
    fn from(shape: JailShape) -> Self {
        shape.as_str().to_string()
    }
}

#[cfg(test)]
#[path = "jail_shape.test.rs"]
mod tests;
