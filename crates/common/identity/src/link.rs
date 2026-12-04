//! Digests that name a node's host-wide network objects: the hub tag every link name of a node
//! carries, and the TAP devices of its slots. The network plane formats them into interface
//! names; it never hashes a name itself.

use crate::hash::SharedHash;
use crate::names::NodeId;
use crate::sandbox::SandboxId;

/// The digest of a node's hub tag: two nodes on one host whose tags agree cannot share the host.
pub fn hub_tag(node: &NodeId) -> [u8; 32] {
    SharedHash::new("agentrun-net-hub-tag")
        .text(node.as_str())
        .finish()
}

/// The digest of the TAP of a stocked slot, from its stock name.
pub fn stock_tap(node: &NodeId, stock_name: &str) -> [u8; 32] {
    SharedHash::new("agentrun-net-stock-tap")
        .text(node.as_str())
        .text(stock_name)
        .finish()
}

/// The digest of the TAP of a create's own slot, from the sandbox and its slot generation.
pub fn sandbox_tap(node: &NodeId, sandbox: &SandboxId, generation: u64) -> [u8; 32] {
    SharedHash::new("agentrun-net-sandbox-tap")
        .text(node.as_str())
        .bytes(&sandbox.to_binary())
        .u64(generation)
        .finish()
}

#[cfg(test)]
#[path = "link.test.rs"]
mod tests;
