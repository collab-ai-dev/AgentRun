//! The cold-cell bench: a producer node's checkpoints, published to the origin, pushed to a
//! consumer node and restored there in a burst sent at once, straight to its `:restore` route.
//! The binary `agentrun-bench-origin-restore` drives these steps; [`warm`] takes the burst from
//! the consumer's warm stock instead.

pub mod args;
pub mod beside;
pub mod error;
pub mod grpc;
pub mod http;
pub mod metrics;
pub mod placed;
pub mod report;
pub mod restart;
pub mod sample;
pub mod steps;
pub mod warm;
