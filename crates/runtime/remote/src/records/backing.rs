//! A backing's records: its specification (what the control process opened it with), its owner
//! (who serves it), the device it presents, its liveness, and the records of the devices it
//! shares. A replacement process reads them to take the backing back.
//!
//! The types are the channel's own, defined once in `agentrun-node-channel`.

pub use agentrun_node_channel::records::backing::*;

#[cfg(test)]
#[path = "backing.test.rs"]
mod tests;
