//! The disk versions of one sandbox: the record of each version ([`record`]) and the store
//! object that joins the records with the files and counts that the chains keep ([`store`]), one
//! compaction of a store ([`compact`]), and the open stores of a node with the queue of those
//! that wait for a compaction ([`slots`]).
//!
//! A version that is to be durable waits for the origin: what its store keeps for that
//! ([`uploads`]), which of the waiting ones has its turn ([`schedule`]), what a turn does
//! ([`turn`]), and which stores have their turns at once ([`lanes`]). A version that comes the
//! other way, from the origin or another data directory, is an import ([`imports`]).
//!
//! A node of a cell tells it what changed of the lists of its stores ([`report`]).
//!
//! One process has one store object for a directory. A caller holds it under one lock, and
//! under that lock only names, counts, links, renames and small records are touched: whatever
//! leaves the store is renamed aside and handed back, to be unlinked with no lock held.

pub mod claim;
pub mod compact;
pub mod error;
pub mod imports;
pub mod lanes;
pub mod record;
pub mod report;
pub mod schedule;
pub mod slots;
pub mod store;
pub mod turn;
pub mod uploads;

pub use claim::{DiscardedVersions, claim_stores};
pub use compact::{Compaction, NoVm, Placement, compact, compact_turn, learn_present};
pub use error::{OverWhy, VersionError};
pub use imports::{
    IMPORT_KEPT, IMPORT_KEPT_SHORT, Import, ImportKey, ImportedFrom, Imports, import_kept,
};
pub use lanes::{LANES, Lanes, Work};
pub(crate) use record::is_zero;
pub use record::{
    CutRecord, Disk, Durability, DurableChain, DurableLayer, UploadRefused, VersionRecord,
};
pub use report::{
    EndedVersion, ListChange, ListNow, Listed, Lists, NoVersionIndex, Reporter, Reports,
    RosterPage, VersionIndex, sum_of,
};
pub use schedule::{Failure, Schedule, Turn};
pub use slots::{AfterTurn, COMPACT_THREADS, CompactQueue, Shared, Stores};
pub use store::{ChainView, CheckedOut, Policy, Take, TakeCut, VersionStore, unlink};
pub use turn::{
    CommitAnswer, CommitObject, Ended, NoVersionAuthority, Room, SendRefused, Turned, UploadState,
    Uploader, VersionAuthority, VersionCommit, VersionOrigin,
};
pub use uploads::{SentChain, UploadFiles, Uploaded};

#[cfg(test)]
#[path = "versions/testing.test.rs"]
pub(crate) mod testing;

#[cfg(test)]
#[path = "versions/model.test.rs"]
mod model;
