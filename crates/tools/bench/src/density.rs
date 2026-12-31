//! The density bench: a host full of sandboxes that work, rest, end and are replaced, and what
//! each of them costs. The binary `agentrun-bench-density` runs one load against a node that is
//! up, and compares the commands of two runs call by call.

pub mod args;
pub mod beside;
pub mod calls;
pub mod compare;
pub mod draw;
pub mod error;
pub mod guest;
pub mod kept;
pub mod lives;
pub mod mix;
pub mod parts;
pub mod pauses;
pub mod place;
pub mod replay;
pub mod report;
pub mod restless;
pub mod run;
pub mod sample;
pub mod windows;
