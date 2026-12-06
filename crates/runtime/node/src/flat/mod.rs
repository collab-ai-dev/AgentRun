//! Flat memory images: complete memory files the node holds for chains it serves, which a
//! restore maps with no serving process. An image is a serving form, never lineage: its removal
//! invalidates nothing.
//!
//! - [`entry`]: an image directory, its entry and the generations that name a chain's prefix,
//!   and `read_first`.
//! - [`reconcile`](FlatCatalog::reconcile): the catalog rebuilt from the files on disk, once in
//!   its life, deterministically.
//! - [`FlatCatalog`]: offers, leases, eviction and installs.
//! - [`guard`]: the disk guard's eviction of idle images under disk pressure.
//! - [`Builds`]: the chains the build wants, the most recently restored first.
//! - [`PartStore`]: the filled parts of chains' newer generations, which a restore lays over an
//!   image of the generations below them.

mod build;
mod catalog;
mod disk;
pub mod entry;
mod parts;
mod reconcile;

use std::path::PathBuf;

pub use build::{BuildEnd, Builds, CORRUPT_RETRY_AFTER, RETRY_AFTER, Wanted};
pub use catalog::{Evicted, FlatCatalog, FlatLease, ImageView, Installed, Offer, ReconcileReport};
pub(crate) use disk::eviction_need;
pub use disk::{DiskGuardReport, DiskMeter, DiskReading, DiskWatermarks, Unmeasured, guard};
pub use entry::{
    ENTRY_FILE, EntryFile, FlatEntry, GenerationNames, IMAGE_FILE, ImageId, ReadRun, STAGING_DIR,
    read_first_bound, read_first_of,
};
pub use parts::{FilledPart, PartLease, PartStore, PartsEvicted};

/// The prefix of the name a run links its mapped image under, in the VM's chain directory: the
/// image ID follows, so a restart finds what each adopted VMM maps.
const MAPPED_PREFIX: &str = "flat-memory-";

/// The image a restore maps as its memory with no device, under the lease its start holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MappedImage {
    /// The image.
    pub id: ImageId,
    /// Its file, in its image directory.
    pub image: PathBuf,
    /// The runs a restore of it reads first, which the driver reads ahead.
    pub read_first: Vec<ReadRun>,
    /// The filled part of the chain's newer generations a restore lays over the image, where
    /// the image holds a prefix of the chain.
    pub part: Option<FilledPart>,
}

impl MappedImage {
    /// The image an offer names.
    pub fn of(offer: &Offer) -> Self {
        MappedImage {
            id: offer.id,
            image: offer.image.clone(),
            read_first: offer.read_first.clone(),
            part: offer.part.clone(),
        }
    }

    /// The name a run links the image under.
    pub fn link_name(&self) -> String {
        format!("{MAPPED_PREFIX}{}", self.id)
    }

    /// The image a run's link of `name` maps; none for any other name.
    pub fn linked(name: &str) -> Option<ImageId> {
        name.strip_prefix(MAPPED_PREFIX).and_then(ImageId::parse)
    }

    /// The runs the driver reads ahead, as byte runs of the image.
    pub fn read_ahead_runs(&self) -> Vec<agentrun_vmm_driver::ByteRun> {
        self.read_first
            .iter()
            .map(|run| agentrun_vmm_driver::ByteRun {
                offset: run.offset,
                len: run.len,
            })
            .collect()
    }
}

#[cfg(test)]
#[path = "fixture.test.rs"]
mod fixture;
