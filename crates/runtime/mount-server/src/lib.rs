//! The live mount verification provider: one daemon of the node serves every live mount, each
//! session as a writable NFSv3 server on a loopback port over a prefix of an S3-compatible store.
//!
//! - [`protocol`]: the control socket's messages, one JSON object a line; a credential crosses
//!   it once, in the call that starts a session's server, and nothing else holds it.
//! - [`manifest`]: the daemon's manifest (its pid and start time) and each session's, which let
//!   a restarted node adopt the daemon and a restarted daemon adopt a session's cache.
//! - [`store`]: the store a session serves: its listing, reads, puts and deletes.
//! - [`stated`]: how an object's metadata say its file's kind, mode, owner and times.
//! - [`volume`]: a session's namespace and its cache: writes land in the cache before the guest
//!   is answered and reach the store after a quiet spell, and every one of them at the stop.
//! - [`journal`], [`nodes`]: what a session's cache owes the store, and what the store does not
//!   know of its files, for a daemon that starts again; each is a [`log`].
//! - [`rpc`], [`nfs`], [`replay`]: ONC RPC, the NFSv3 and MOUNT programs a session's server
//!   answers, and its last answers, for a call that comes again.
//! - [`daemon`]: the daemon: its control socket, its sessions, their start, status and stop.
//! - [`client`]: the node's client of the daemon, which starts the daemon where none runs.
//!
//! It is not a production provider: it holds every credential of the node's live mounts, runs
//! in the node's cgroup and has no fence.

#![forbid(unsafe_code)]

pub mod client;
pub mod daemon;
mod error;
pub mod journal;
pub mod log;
pub mod manifest;
pub mod nfs;
pub mod nodes;
pub mod protocol;
pub mod replay;
pub mod rpc;
pub mod stated;
pub mod store;
pub mod volume;

pub use error::{MountServerError, Result};

#[cfg(test)]
#[path = "fuzz.test.rs"]
mod fuzz;

/// A fake S3-compatible store, for the tests of this crate and of the node's provider.
#[cfg(any(test, feature = "test-support"))]
#[path = "../tests/support/s3.rs"]
pub mod fake_s3;

/// A small blocking NFSv3 client, for the tests of this crate and of the node's provider.
#[cfg(any(test, feature = "test-support"))]
#[path = "../tests/support/nfs.rs"]
pub mod test_nfs;
