//! The simulator (`agentrun-sim`): the production state machines of a cell's control plane in
//! one process, under deterministic time and scheduling.
//!
//! A run is a cell: simulated nodes; scheduler replicas each running the production placement
//! engine (with its fairness, fault board and in-flight account); admin workers running the
//! production worker (tenure, reconciliation, master round, warm controller); the production
//! store's logic on in-memory SQLite, or on a PostgreSQL; the derived state's memory backend, alone
//! or beside a Redis that must answer the same. One seeded
//! [`Interleaving`] is the only scheduler and the only clock: no thread, no sleep, no wall clock,
//! so one seed is one run, to the digest of everything it did.
//!
//! - [`sim`]: the run, its faults (silent nodes whose channels hold their frames and end at the
//!   keepalive, crashes with new incarnations, drains, lost requests and replies, replica and
//!   admin crashes, store outages and errors, derived-state outages) and its report.
//! - [`node`]: a simulated node ([`SimActor::Node`]): its ledger decides admission; it answers
//!   the placement verbs, offers room to tickets, keeps warm stock and states its facts
//!   ([`facts`]).
//! - [`replica`], [`turns`], [`net`], [`client`]: a scheduler replica ([`SimActor::Replica`]),
//!   its turns, the worker's part around the engine (channels, dispatches, offer collection),
//!   and the API server's create boundary (take first, quota, placement, the caller's answer).
//! - [`admin`], [`admin_io`], [`store`], [`quota`], [`derived`], [`exec`]: the admin worker
//!   ([`SimActor::Admin`]), its in-process ports, and the deterministic polling of its futures.
//! - [`workload`]: the [`Workload`]s and the faults each meets.
//! - [`mobility`] and [`cell`]: the workloads over the production store's transactions alone:
//!   handoffs, replicas and host loss; and the cell's features (archived resume, fork across
//!   nodes, snapshot and rollback, templates and their distribution, warm stock with frozen
//!   takes, copies, policy synchronization and live updates, template publication).
//! - [`restore`]: archived resumes whose confirm is lost, against the production store and the
//!   production rule of how a pending restore ends: the search for a second owner.
//! - [`schedules`]: every order of the steps of a few actors, for a protocol short enough to be
//!   walked whole.
//! - [`invariants`] and [`report`]: what every step checks (no sandbox placed twice, quota within
//!   its margin, the fair order and maximum share, every create resolved, one tenure holder per
//!   fence, no tombstone silence alone wrote), and what a run reports.

#![forbid(unsafe_code)]

pub mod admin;
pub mod admin_io;
pub mod cell;
pub mod client;
pub mod derived;
pub mod error;
pub mod event;
pub mod exec;
pub mod facts;
pub mod interleaving;
pub mod invariants;
pub mod mobility;
pub mod net;
pub mod node;
pub mod quota;
pub mod reduce;
pub mod replica;
pub mod report;
pub mod restore;
pub mod rng;
pub mod schedules;
pub mod sim;
pub mod store;
pub mod time;
pub mod trouble;
pub mod turns;
pub mod workload;

pub use error::{Result, SimError};
pub use interleaving::Interleaving;
pub use report::Report;
pub use sim::Simulation;
pub use workload::{SimConfig, Workload};

/// The actors of a run, each a production state machine or a simulated peer of one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SimActor {
    /// A simulated node.
    Node(usize),
    /// A scheduler replica (the production placement engine).
    Replica(usize),
    /// An admin worker (the production worker).
    Admin(usize),
}

/// Runs `config` to its end and answers the report.
pub fn run(config: SimConfig) -> Result<Report> {
    Simulation::new(config)?.run()
}
