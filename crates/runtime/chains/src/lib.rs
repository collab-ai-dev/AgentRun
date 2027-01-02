//! Every local disk chain a node keeps, and where.
//!
//! - [`root`]: data directories ([`DataDirectory`]), their delta roots ([`DeltaRoot`]) and the
//!   VMs' chain directories ([`VmDir`]).
//! - [`chain`]: a chain walked by the names its headers give ([`DiskChain`], [`SealedDelta`]),
//!   and a reader of its blocks ([`ChainReader`]).
//! - [`writer`]: a writer's creation, and the node's seal and unseal of a writer no engine holds
//!   ([`Writer`]).
//! - [`cut`]: drives ([`Drive`]), the seal of a paused disk, and the cut that seals a disk's
//!   writer and switches the guest to a new one ([`Cut`]), through a [`DriveUpdater`].
//! - [`hold`]: holds ([`Hold`]) and pins ([`Pin`]), and the layout of a restore over a hold.
//! - [`index`]: chain indexes, built from the index below or from every map.
//! - [`fold`]: the fold tiers ([`FoldPolicy`]) and the fold of a run of deltas ([`Fold`]).
//! - [`capture`]: a capture's disk steps, and the rebase of a running chain ([`Rebase`]).
//! - [`copy`]: the copy of a base across disks, counted ([`METRICS`]).
//! - [`recovery`]: the sweeps of the driver's start and of the lifecycle.
//! - [`round_owned`]: the pages a running handoff's round copied, beside the round's file.
//! - [`versions`]: the store of a sandbox's disk versions: its files, its counts and the pure
//!   rules over them.
//!
//! Nothing here merges in the background or decides when to cut or fold: the caller does.

#![forbid(unsafe_code)]

mod error;
mod metrics;

pub mod capture;
pub mod chain;
pub mod claim;
pub mod content;
pub mod copy;
pub mod cut;
pub mod device;
pub mod fold;
pub mod hold;
pub mod index;
pub mod names;
pub mod recovery;
pub mod root;
pub mod round_owned;
pub mod shards;
pub mod versions;
pub mod writer;

pub use agentrun_block_sys::ExpectedDevice;
pub use capture::{ParentIndex, Rebase, Taking, ensure_parent_index, take_into};
pub use chain::{ChainReader, DiskChain, SealedDelta, WriterEntry, data_blocks};
pub use claim::{
    BOOT_FILE, Claimed, boot_of, claim_for_boot, claim_in_use, name_boot, remove_discarded,
};
pub use content::{ChainContent, Owner, owned_blocks};
pub use copy::{LinkOutcome, copy_apart, link_or_copy, link_within};
pub use cut::{
    BaseSource, Cut, Drive, DriveUpdater, PendingCut, Served, Settled, base_link, not_taken,
    served_by_process, served_by_seal, settle,
};
pub use device::{
    MEMORY_DEVICE_ALIAS, bind_device, bind_memory_device, bind_paged_memory, device_alias,
    device_descriptor_name, device_stands, identify_device, open_present, paged_memory,
};
pub use error::{ChainError, Result};
pub use fold::{FOLD_FANIN, Fold, FoldPolicy, FoldWindow, Folding, fold_apart, place_kept_fold};
pub use hold::{HOLD_MOST, Hold, LAY_OUT_MOST, Pin, lay_out};
pub use index::Owners;
pub use metrics::{ChainMetrics, METRICS};
pub use root::{DataDirectory, DeltaRoot, VmDir};
pub use shards::{Shards, Tie, Unplaced};
pub use writer::{Writer, WriterOptions, make_uncached, mark_zero};

#[cfg(test)]
#[path = "testing.test.rs"]
mod testing;
