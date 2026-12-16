//! The cold-cell bench: a producer node's checkpoints, published to the origin, pushed to a
//! consumer node and restored there in a burst sent at once, straight to its `:restore` route.
//! The binary `agentrun-bench-origin-restore` drives these steps; the acceptance's cold
//! restores drive them too.

pub mod args;
pub mod beside;
pub mod error;
pub mod http;
pub mod metrics;
pub mod placed;
pub mod report;
pub mod restart;
pub mod sample;
pub mod steps;
