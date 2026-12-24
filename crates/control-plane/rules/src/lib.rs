//! The decisions of a sandbox's life in a cell, each a pure function of what its caller found.
//!
//! The API server, the admin worker and the simulator act on the same anchor, the same nodes and
//! the same lost answers. What each does next is decided here, so that two of them never decide
//! differently, and so that every combination can be tested without a process. Nothing here
//! performs I/O, waits, or reads a clock: a time is an argument.

#![forbid(unsafe_code)]

pub mod error;
pub mod handoff;
pub mod kill;
pub mod operation;
pub mod pause;
pub mod runs;
pub mod settle;

pub use error::{Result, RuleError};

#[cfg(test)]
mod testkit;
