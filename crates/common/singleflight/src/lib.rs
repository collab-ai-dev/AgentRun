//! One question in flight per key; followers share the leader's answer.
//!
//! A [`FlightGroup`] holds the questions in flight, one per key. The first caller to ask about a
//! key becomes its [`Leader`] and asks; a caller that finds the key in flight becomes a
//! [`Follower`] and waits for the leader's answer. [`FlightGroup::join`] answers which of the two
//! a caller is, as a [`Flight`].
//!
//! - A leader answers with [`Leader::complete`]: every follower receives a clone of the answer,
//!   the last one the answer itself, and the key leaves the group, so the next caller asks again.
//!   A failure is an answer like any other: a leader whose question failed completes with its
//!   error (`V` is then a `Result`), and its followers share the failure.
//! - A leader that goes without answering (dropped, cancelled, or unwound by a panic)
//!   **abandons** its flight: its followers wake with no answer and none of them hangs.
//!   [`FlightGroup::run`] and [`FlightGroup::run_blocking`] then ask again, so one of the
//!   followers leads the next flight.
//! - A follower waits as a future or on its thread; a follower that is dropped while waiting
//!   leaves the flight and holds nothing of it.
//! - Work that must go on without its callers is joined with [`FlightGroup::attend`]: each caller
//!   follows, and the first one hands the leader to the task that does the work.
//!
//! The crate knows nothing of what the question is.
//!
//! ```
//! use agentrun_singleflight::{Flight, FlightGroup};
//!
//! let group: FlightGroup<&str, u32> = FlightGroup::new();
//! let Flight::Leader(leader) = group.join("sandbox") else { unreachable!() };
//! let Flight::Follower(follower) = group.join("sandbox") else { unreachable!() };
//! assert_eq!(leader.complete(7), 7);
//! assert_eq!(follower.wait(), Some(7));
//! assert_eq!(group.in_flight(), 0);
//! ```

#![forbid(unsafe_code)]

mod group;

pub use group::{Flight, FlightGroup, Follower, Leader};
