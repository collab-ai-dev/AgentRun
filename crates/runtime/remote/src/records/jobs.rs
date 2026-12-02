//! The records of background work: a fill's job and outcome, the ranges a hot fill brought in,
//! a flatten's job and outcome. Each crosses the remote channel as its JSON bytes.
//!
//! The types are the channel's own, defined once in `agentrun-node-channel`.

pub use agentrun_node_channel::records::jobs::*;

#[cfg(test)]
#[path = "jobs.test.rs"]
mod tests;
