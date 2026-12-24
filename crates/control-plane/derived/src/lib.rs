//! Derived state: what can be rebuilt from the store, the nodes' fact streams and reconciliation,
//! and never decides ownership, termination or authorization.
//!
//! - [`directory`]: hints of where a sandbox runs, ordered by `(tenancy, owner, seq)`.
//! - [`local_view`]: each replica's copy-on-write view of the directory, read without a lock.
//! - [`writer`]: the directory writer's coalescing, bounded queue.
//! - [`deadlines`]: the reap owner's fenced mirror of every incarnation's deadlines, read fail-closed.
//! - [`quota`]: each tenant's approximate quota counter: charged and given back by API servers,
//!   overwritten under the tenure's fence by the reap owner.
//! - [`backend`]: the client behind a trait, with an in-memory implementation; the Redis one is
//!   built with the `redis` feature.

#![forbid(unsafe_code)]

pub mod backend;
pub mod config;
pub mod deadlines;
pub mod directory;
pub mod error;
pub mod local_view;
pub mod quota;
#[cfg(feature = "redis")]
pub mod redis;
pub mod state;
pub mod writer;

pub use backend::{DerivedBackend, MemoryBackend, QuotaAnswer, QuotaAsk, QuotaRecord, QuotaRound};
pub use config::DerivedConfig;
pub use deadlines::{DeadlineEntry, DeadlineMirror, DeadlineView};
pub use directory::{Answer, Change, Entry, HintState, Owner, Version, Warm};
pub use error::{DerivedError, Result};
pub use local_view::LocalView;
pub use quota::{Acquire, QuotaCounter};
pub use state::{DerivedState, Hint};
pub use writer::DirectoryWriter;
