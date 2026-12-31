//! The `agentrund` binary's composition root: the one crate that names every process crate and
//! every backend. One binary runs as three processes, each a systemd unit of its own that no
//! other process starts, supervises or ends, and as the egress workers' transient units.
//!
//! - [`command`]: the command forms and their strict parser.
//! - [`systemd`]: readiness, status, the watchdog, the descriptor store and the descriptors a
//!   start inherits, written by hand over `$NOTIFY_SOCKET`.
//! - [`start`]: each process's start order as data.
//! - [`control`]: the control process over the backend the node file names ([`backend`]).
//! - [`mounts`]: the control process's mount plane and its reconciliation at start.
//! - [`remote`]: the remote process.
//! - [`net`]: the network process.
//! - [`egress`]: an egress worker, and the transient unit the supervisor starts it as.
//! - [`cell`]: the node-to-cell calls of a managed node, and the engine's archive authority.
//! - [`topology`]: what the network topology tells the network plane of a bound slot.
//! - [`native`]: the control process's native network: the hub, the slot stock, the policy
//!   table, the gates, the egress workers' feeds, the sweep and the link to the network
//!   process.
//! - [`setup`]: `--setup-host`, the one-time root setup of a host, as a plan and its executor.
//! - [`units`]: the shipped systemd units, read back.
//! - [`dev`]: the control process's engine on the simulated backend, as the node's end-to-end
//!   tests compose it.

#![deny(unsafe_code)]

pub mod audit_files;
pub mod backend;
pub mod boot_stores;
pub mod cell;
pub mod children;
pub mod claims;
pub mod command;
pub mod control;
pub mod dev;
pub mod doctor;
pub mod egress;
pub mod error;
pub mod guest_firmware;
pub mod guest_kernel;
pub mod keepers;
pub mod mounts;
pub mod native;
pub mod net;
pub mod preemption;
pub mod probes;
pub mod publish_tools;
pub mod remote;
pub mod restrict;
pub mod setup;
pub mod start;
pub mod systemd;
pub mod toolkit_builds;
pub mod toolkit_zip;
pub mod topology;
pub mod units;
pub mod version_calls;
pub mod warmup;

pub use error::{DaemonError, Result};

#[cfg(test)]
#[path = "testkit.test.rs"]
mod testkit;
