//! The local COW engine both VMMs link: the delta format, the engine that serves a writable
//! drive over a chain of deltas, and the memory run table format.
//!
//! Every format is encoded and decoded over byte slices; only [`file`] and [`engine`] do I/O.
//!
//! - [`delta`]: the local delta file (header, ownership map and its CRCs, payload layout), and a
//!   reader that resolves each block of sealed deltas through their parent.
//! - [`chain_index`]: the chain index, the owner of each block of a chain.
//! - [`device`]: the read-only device descriptor and the device record.
//! - [`run_table`]: the memory run table a restore maps.
//! - [`dirty_set`]: the dirty set file of a dirty page round.
//! - [`file`]: delta files on disk: the header, the rebuilt writer map, the sealed map loaded
//!   page by page, the creation, seal and unseal of a writer no engine holds, the writer's lock.
//! - [`probe`](fn@probe): whether a file system can hold deltas at all.
//! - [`engine`]: the engine a VMM runs over a writer ([`CowEngine`]), its requests
//!   ([`EngineRequest`]), its drive updates, and allocate-ahead ([`AllocateAhead`]).
//!
//! A decoder refuses bytes that break a rule with a [`FormatError`] that names the field.

#![deny(unsafe_code)]

mod codec;
mod error;

pub mod chain_index;
pub mod delta;
pub mod device;
pub mod dirty_set;
pub mod engine;
pub mod file;
mod page_set;
mod probe;
pub mod run_table;
#[cfg(test)]
#[path = "testkit.test.rs"]
mod testkit;

pub use chain_index::{ChainIndex, IndexHeader, IndexLayout, Owner};
pub use delta::{
    BlockSource, Chain, DeltaHeader, DeltaLayout, Ownership, OwnershipMap, Packing, RawFile,
    Resolved, SealedDelta, part_device_name,
};
pub use device::{DeviceDescriptor, DeviceRecord};
pub use dirty_set::{DirtySet, DirtySlot};
pub use engine::{
    AllocateAhead, CowEngine, DriveUpdate, EngineError, EngineOptions, EngineRequest, FileIo,
    FileRole, IoFactory, PositionalFactory, PositionalIo, UpdateOutcome,
};
pub use error::{Format, FormatError, Result};
pub use page_set::PageSet;
pub use probe::probe;
pub use run_table::{Run, RunSource, RunTable};
