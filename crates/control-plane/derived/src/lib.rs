//! Derived state: what can be rebuilt from the store, the nodes' fact streams and reconciliation,
//! and never decides ownership, termination or authorization.
//!
//! - [`directory`]: hints of where a sandbox runs, ordered by `(tenancy, owner, seq)`.
//! - [`local_view`]: each replica's copy-on-write view of the directory, read without a lock: a
//!   packed row for each sandbox, its owner kept once.
//! - [`writer`]: the directory writer's coalescing, bounded queue.
//! - [`deadlines`]: the reap owner's fenced mirror of every incarnation's deadlines, read fail-closed.
//! - [`quota`]: each tenant's approximate quota counter: charged and given back by API servers,
//!   overwritten under the tenure's fence by the reap owner.
//! - [`backend`]: the client behind a trait, with one for a replica without a shared store and one
//!   in memory for tests; the Redis one is built with the `redis` feature.

#![forbid(unsafe_code)]

mod any;
pub mod backend;
pub mod config;
pub mod deadlines;
pub mod directory;
pub mod error;
#[cfg(feature = "redis")]
mod link;
pub mod local_view;
pub mod metrics;
mod packed;
pub mod quota;
#[cfg(feature = "redis")]
pub mod redis;
pub mod state;
pub mod writer;

pub use any::AnyBackend;
pub use backend::{
    DeadlineAnswer, DeadlineWrite, DerivedBackend, MemoryBackend, NoBackend, QuotaAnswer, QuotaAsk,
    QuotaRecord, QuotaRound,
};
pub use config::DerivedConfig;
pub use deadlines::{DeadlineEntry, DeadlineMirror, DeadlineView};
pub use directory::{Answer, Change, Entry, HintState, Owner, Version, Warm};
pub use error::{DerivedError, Result};
pub use local_view::LocalView;
pub use quota::{Acquire, QuotaCounter};
pub use state::{DerivedState, Hint};
pub use writer::DirectoryWriter;
