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
        }
    }
}

#[cfg(test)]
#[path = "node_capability.test.rs"]
mod tests;
