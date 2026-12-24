//! The admin worker (`agentrun-admin`): its loops under the cell tenure.
//!
//! - [`tenure`]: the cell tenure every replica claims; only its holder runs the master round
//!   and the warm controller, and every write it makes carries its fence.
//! - [`reconcile`]: operation reconciliation on every replica: deadlines, and one pass per
//!   coordinated operation under its own lease (the fork coordinator, startup checkpoints,
//!   template publication, toolkit builds).
//! - [`master`]: the master round: adopt, contact and deadlines, template targets, tombstones,
//!   quota, the lost-node reap, the pending-resume settler, node notices, replica restores, the
//!   handoff round and the evacuation sweep.
//! - [`warm`]: the warm controller.
//! - [`store`], [`nodes`], [`api`], [`facts`], [`quota`]: every peer behind a trait; a node is
//!   called with its own control token ([`keyring`]).
//! - [`worker`]: the loops and their schedule.

#![forbid(unsafe_code)]

pub mod api;
pub mod clock;
pub mod config;
pub mod context;
pub mod directory;
mod error;
pub mod facts;
pub mod http;
pub mod join;
pub mod keyring;
pub mod master;
pub mod metrics;
pub mod nodes;
pub mod production;
pub mod quota;
pub mod reconcile;
pub mod registry;
pub mod store;
pub mod tenure;
pub mod warm;
pub mod worker;

pub use error::{AdminError, CallError, CallResult, Result};

#[cfg(test)]
mod testkit;
