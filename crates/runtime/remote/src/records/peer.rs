//! The records of reads from one named peer: an explicit import of a closure, a document or
//! objects fetched from a handoff's source, and the seed of holders a restore is told. These
//! cross the channel as JSON and carry no version of their own.
//!
//! The types are the channel's own, defined once in `agentrun-node-channel`.

pub use agentrun_node_channel::records::peer::*;

#[cfg(test)]
#[path = "peer.test.rs"]
mod tests;
