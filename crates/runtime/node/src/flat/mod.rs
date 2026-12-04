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

mod catalog;
mod disk;
pub mod entry;
mod reconcile;

use std::path::PathBuf;

pub use catalog::{Evicted, FlatCatalog, FlatLease, ImageView, Installed, Offer, ReconcileReport};
pub use disk::{DiskGuardReport, DiskMeter, DiskReading, DiskWatermarks, Unmeasured, guard};
pub use entry::{
    ENTRY_FILE, EntryFile, FlatEntry, GenerationNames, IMAGE_FILE, ImageId, ReadRun, STAGING_DIR,
    read_first_bound, read_first_of,
};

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
}

impl MappedImage {
    /// The image an offer names.
    pub fn of(offer: &Offer) -> Self {
        MappedImage {
            id: offer.id,
            image: offer.image.clone(),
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
}

#[cfg(test)]
#[path = "fixture.test.rs"]
mod fixture;
