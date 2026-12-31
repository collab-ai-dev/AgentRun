//! The library of AgentRun's benches: the head of a report with the authority it carries, what the
//! host is, and the levels bench a lab runs against one node.
//!
//! The binaries over it: `agentrun-bench` runs the levels ([`levels`]), `agentrun-bench-baseline`
//! compares a levels report with a stored baseline, `agentrun-bench-density` fills a node with
//! sandboxes that work ([`density`]), and `agentrun-bench-crc` runs the in-process codec cases.

#![forbid(unsafe_code)]

pub mod authority;
pub mod density;
pub mod head;
pub mod host;
pub mod levels;
pub mod origin;
pub mod soak;
pub mod stats;
pub mod steps;
