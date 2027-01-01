//! What a node states that it can do, by names that the node writes and a sender compares: a
//! node that does not state what a start or a call needs is not asked.

use std::fmt;

/// One capability of a node.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NodeCapability<'a> {
    /// `backend.<vmm>`: it runs this VMM.
    Backend(&'a str),
    /// `guest.<system>`: it boots guests of this system.
    GuestSystem(&'a str),
    /// `guest.<system>.<architecture>`: it boots guests of this system and architecture.
    Guest(&'a str, &'a str),
    /// `capture.disk`: it takes the disk of a guest that runs on, apart from its memory. A
    /// template is published from such a cut.
    DiskCapture,
    /// `disk.versions`: its backend cuts a disk of a running guest under a name that stays, so
    /// a data disk there keeps versions.
    DiskVersions,
    /// `guest-link.<name>`: it gives its guests this network link. The memory of a guest holds the
    /// link it booted with.
    GuestLink(&'a str),
    /// `build.toolkit`: it builds toolkit images and stores them in the cell's durable origin.
    ToolkitBuild,
}

const GUEST_LINK: &str = "guest-link.";

impl NodeCapability<'_> {
    /// Whether `name` is that of a guest link.
    pub fn is_guest_link(name: &str) -> bool {
        name.starts_with(GUEST_LINK)
    }
}

/// The turn of the node `node` for the piece of work `work`: of the nodes that can do it, the one
/// with the highest does. Who asks for the same work among the same nodes finds the same one, and
/// many works spread over them; when a node leaves, only its own works move.
pub fn turn_of(work: &[u8], node: &str) -> u64 {
    // FNV-1a over both, then a finalizer, since names of nodes differ in their last bytes alone.
    let mut turn = 0xcbf2_9ce4_8422_2325u64;
    for byte in work.iter().chain(&[0]).chain(node.as_bytes()) {
        turn = (turn ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01b3);
    }
    turn = (turn ^ (turn >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    turn = (turn ^ (turn >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    turn ^ (turn >> 31)
}

impl fmt::Display for NodeCapability<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NodeCapability::Backend(vmm) => write!(f, "backend.{vmm}"),
            NodeCapability::GuestSystem(system) => write!(f, "guest.{system}"),
            NodeCapability::Guest(system, architecture) => {
                write!(f, "guest.{system}.{architecture}")
            }
            NodeCapability::DiskCapture => f.write_str("capture.disk"),
            NodeCapability::DiskVersions => f.write_str("disk.versions"),
            NodeCapability::GuestLink(name) => write!(f, "{GUEST_LINK}{name}"),
            NodeCapability::ToolkitBuild => f.write_str("build.toolkit"),
        }
    }
}

#[cfg(test)]
#[path = "node_capability.test.rs"]
mod tests;
