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
mod checkpoints;
mod disk;
pub mod entry;
mod parts;
mod reconcile;

use std::path::PathBuf;

pub use build::{BuildEnd, Builds, CORRUPT_RETRY_AFTER, RETRY_AFTER, Wanted};
pub use catalog::{Evicted, FlatCatalog, FlatLease, ImageView, Installed, Offer, ReconcileReport};
pub(crate) use checkpoints::CheckpointChains;
pub(crate) use disk::eviction_need;
pub use disk::{
    DiskGuardReport, DiskMeter, DiskReading, DiskReadings, DiskRoom, DiskWatermarks, Unmeasured,
    guard, percent,
};
pub use entry::{
    ENTRY_FILE, EntryFile, FlatEntry, GenerationNames, IMAGE_FILE, ImageId, ReadRun, STAGING_DIR,
    read_first_bound, read_first_of,
};
pub use parts::{FilledPart, PartLease, PartStore, PartsEvicted, RemotePart, part_name};

/// The prefix of the name a run links its mapped image under, in the VM's chain directory: the
/// image ID follows, so a restart finds what each adopted VMM maps.
const MAPPED_PREFIX: &str = "flat-memory-";

/// The root of `roots`, each a directory right in its data directory, of the data directory holding
/// `path`: the only one there is; else the innermost whose data directory is a prefix of `path`,
/// by name and then by canonical path; else the first. None only where there is no root.
pub(crate) fn root_holding<'a>(
    roots: &'a [PathBuf],
    path: &std::path::Path,
) -> Option<&'a std::path::Path> {
    if let [only] = roots {
        return Some(only.as_path());
    }
    let innermost = |path: &std::path::Path, canonical: bool| {
        roots
            .iter()
            .filter_map(|root| {
                let dir = root.parent()?;
                let dir = if canonical {
                    dir.canonicalize().ok()?
                } else {
                    dir.to_path_buf()
                };
                path.starts_with(&dir)
                    .then(|| (dir.as_os_str().len(), root.as_path()))
            })
            .max_by_key(|(length, _)| *length)
            .map(|(_, root)| root)
    };
    innermost(path, false)
        .or_else(|| innermost(&path.canonicalize().ok()?, true))
        .or_else(|| roots.first().map(PathBuf::as_path))
}

/// What a restore's plan chose to map as its memory in place of the checkpoint's own.
#[derive(Clone, Copy, Debug, Default)]
pub struct PlannedMemory<'a> {
    /// A flat memory image, under the lease the start holds.
    pub image: Option<&'a MappedImage>,
    /// The remote part of the closure's chain above a template pushed here, which the run maps
    /// from its device over the template's generations.
    pub part: Option<&'a RemotePart>,
    /// The chain that a pager serves in place of the one that the checkpoint's record names: that
    /// chain with the layers of the checkpoint's hold as its newest generation.
    pub paged: Option<&'a crate::subsystems::ServedChain>,
}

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
    /// The remote part of the chain's newer generations a restore maps from its device over
    /// the image, where the image holds a prefix of the chain and the node holds no filled copy.
    pub remote: Option<RemotePart>,
    /// The image is of the generations below the remote part the checkpoint's held chain lies
    /// over, which the restore lays over it: `part` is that part's filled copy, where held.
    pub under_hold: bool,
}

impl MappedImage {
    /// The image an offer names.
    pub fn of(offer: &Offer) -> Self {
        MappedImage {
            id: offer.id,
            image: offer.image.clone(),
            read_first: offer.read_first.clone(),
            part: offer.part.clone(),
            remote: offer.remote,
            under_hold: offer.under_hold,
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
pub(crate) mod fixture;
