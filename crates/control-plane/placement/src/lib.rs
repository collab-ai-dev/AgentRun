//! The placement engine of a scheduler replica.
//!
//! - [`slot`] and [`view`]: what a channel's reader makes of its node's facts, and the node view
//!   that takes it: its live totals kept in place, and each node's snapshot.
//! - [`channel`] and [`client`]: the placement channel's protocol and the node calls, over the
//!   generated tonic client and a transport trait ([`client::TlsDialer`] in production).
//! - [`board`], [`claims`], [`acquisition`], [`sample`]: the fault board, the in-flight account,
//!   shape pressure, and the sample and census of a create.
//! - [`takes`]: which nodes hold idle stock of a key, and the takes that reserved some of it.
//! - [`planner`]: where a start that reads a checkpoint goes, and the children of a fork.
//! - [`create`] and [`choice`]: a create with what is worked out from it once, and the choice of
//!   where one dispatch of it goes; no I/O.
//! - [`engine`]: the operation table, turns and rounds, and what each answer does; no I/O.
//! - [`wait`] and [`redeem`]: the wait of one dispatch on its tickets, and what redeems the offer
//!   it takes; no I/O.
//! - [`delivered`]: a placed sandbox on its way to its caller, killed where none accepts it.
//! - [`worker`]: the supervisor, node channels, dispatch tasks and the create's placement step.

#![forbid(unsafe_code)]

pub mod acquisition;
mod applier;
pub mod board;
pub mod channel;
pub mod choice;
pub mod claims;
pub mod client;
pub mod create;
pub mod delivered;
mod dials;
mod door;
pub mod engine;
mod error;
pub mod metrics;
pub mod nodes;
pub mod planner;
pub mod redeem;
pub mod sample;
pub mod slot;
pub mod takes;
mod track;
pub mod view;
pub mod wait;
pub mod worker;

pub use error::{PlacementError, Result};

#[cfg(test)]
mod testkit;
