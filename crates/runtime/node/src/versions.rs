//! The disk versions of one sandbox: the record of each version ([`record`]) and the store
//! object that joins the records with the files and counts that the chains keep ([`store`]), one compaction of a store ([`compact`]), and the open stores of a node with
//! the queue of those that wait for a compaction ([`slots`]).
//!
//! One process has one store object for a directory. A caller holds it under one lock, and
//! under that lock only names, counts, links, renames and small records are touched: whatever
//! leaves the store is renamed aside and handed back, to be unlinked with no lock held.

pub mod claim;
pub mod compact;
pub mod error;
pub mod record;
pub mod slots;
pub mod store;

pub use claim::{DiscardedVersions, claim_stores};
pub use compact::{Compaction, NoVm, Placement, compact};
pub use error::{OverWhy, VersionError};
pub(crate) use record::is_zero;
pub use record::{
    CutRecord, Disk, Durability, DurableChain, DurableLayer, UploadRefused, VersionRecord,
};
pub use slots::{CompactQueue, Shared, Stores};
pub use store::{ChainView, CheckedOut, Policy, Take, TakeCut, VersionStore, unlink};

#[cfg(test)]
#[path = "versions/testing.test.rs"]
mod testing;

#[cfg(test)]
#[path = "versions/model.test.rs"]
mod model;
