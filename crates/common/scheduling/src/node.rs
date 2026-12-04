//! Kinds of node, a tenant's kind requirement, and the host pressure a node reports.

use std::fmt;

use serde::{Deserialize, Serialize};

/// The kind of virtualization a node offers, from its host probe. A node lists exactly one as a
/// capability (`virt.hardware` or `virt.pvm`); a checkpoint's restore format names one, and only
/// nodes of that kind read it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NodeKind {
    /// Hardware virtualization.
    Hardware,
    /// Paravirtualized memory (PVM).
    Pvm,
}

impl NodeKind {
    /// Every kind.
    pub const ALL: [NodeKind; 2] = [NodeKind::Hardware, NodeKind::Pvm];

    /// The kind's text.
    pub const fn as_str(self) -> &'static str {
        match self {
            NodeKind::Hardware => "hardware",
            NodeKind::Pvm => "pvm",
        }
    }

    /// The capability a node lists for the kind.
    pub const fn capability(self) -> &'static str {
        match self {
            NodeKind::Hardware => "virt.hardware",
            NodeKind::Pvm => "virt.pvm",
        }
    }

    /// The kind a capability names, if it names one.
    pub fn from_capability(capability: &str) -> Option<Self> {
        NodeKind::ALL
            .into_iter()
            .find(|kind| kind.capability() == capability)
    }

    /// The one kind a node's capabilities name: `None` when they name none or both.
    pub fn of_capabilities<'a>(capabilities: impl IntoIterator<Item = &'a str>) -> Option<Self> {
        let mut found = None;
        for kind in capabilities
            .into_iter()
            .filter_map(NodeKind::from_capability)
        {
            match found {
                None => found = Some(kind),
                Some(previous) if previous == kind => {}
                Some(_) => return None,
            }
        }
        found
    }
}

impl fmt::Display for NodeKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A tenant policy's kind requirement: other than `any`, every placement of the tenant's
/// sandboxes requires that kind.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum VirtRequirement {
    /// Any kind.
    #[default]
    Any,
    /// Hardware virtualization only.
    Hardware,
    /// PVM only.
    Pvm,
}

impl VirtRequirement {
    /// Whether a node of `kind` meets the requirement.
    pub const fn admits(self, kind: NodeKind) -> bool {
        matches!(
            (self, kind),
            (VirtRequirement::Any, _)
                | (VirtRequirement::Hardware, NodeKind::Hardware)
                | (VirtRequirement::Pvm, NodeKind::Pvm)
        )
    }

    /// The requirement's text.
    pub const fn as_str(self) -> &'static str {
        match self {
            VirtRequirement::Any => "any",
            VirtRequirement::Hardware => "hardware",
            VirtRequirement::Pvm => "pvm",
        }
    }
}

impl From<NodeKind> for VirtRequirement {
    fn from(kind: NodeKind) -> Self {
        match kind {
            NodeKind::Hardware => VirtRequirement::Hardware,
            NodeKind::Pvm => VirtRequirement::Pvm,
        }
    }
}

/// Whether the view can place a create of some kind requirement.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum KindAvailability {
    /// A live, placeable node of the kind exists.
    Available,
    /// The view holds no node of the kind: `unsupported_combination`.
    NoNodeOfKind,
    /// Nodes of the kind exist and none is live and placeable: `capacity_unavailable`,
    /// retryable.
    NoneLive,
}

impl KindAvailability {
    /// The availability from the view's count of nodes of the kind, and of those live and
    /// placeable.
    pub const fn of(nodes_of_kind: usize, live_placeable_of_kind: usize) -> Self {
        if nodes_of_kind == 0 {
            KindAvailability::NoNodeOfKind
        } else if live_placeable_of_kind == 0 {
            KindAvailability::NoneLive
        } else {
            KindAvailability::Available
        }
    }
}

/// A node's host pressure, the worst of its readings. It ranks a node and never excludes one;
/// levels order from `normal` (best) to `critical`.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum PressureLevel {
    /// No reading is elevated.
    #[default]
    Normal,
    /// The node builds no warm stock.
    Elevated,
    /// The node also refuses best-effort starts.
    High,
    /// The node refuses every admission that adds.
    Critical,
}

#[cfg(test)]
#[path = "node.test.rs"]
mod tests;
