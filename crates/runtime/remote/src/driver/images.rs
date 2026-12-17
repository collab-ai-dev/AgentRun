//! A root backing's lower images: one read-only device for each, in attach order.
//!
//! - **A shared device** serves an image that records nothing and that the node does not hold
//!   decoded: the node's one device of the image, keyed by [`image_key`], which every guest of
//!   the image on the node maps. The open that founds it plays it back; a later open joins it and
//!   plays nothing; the last member's close stops it.
//! - **A device of the backing's own** serves an image the guest's first reads of which it
//!   records, or one the node holds decoded ([`HeldImage`]): a recording device is never shared
//!   (a shared device misses what other guests read first), plays nothing back (it would record
//!   its own playback), and is never taken back by a replacement process.
//! - **The record** of a recording device is published by the backing's flush as
//!   [`lower_reads`] of the image's index, at most [`MAX_IMAGE_READS`] runs.
//! - **The playback** of the devices an open founded runs on a thread of its own once every
//!   device is up, so the open never waits: each image's record in the image-reads document the
//!   spec names, read through the broker, else the image's own prefetch list, prefaulted through
//!   the device into its page cache.

use std::fs::File;
use std::ops::Range;
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use agentrun_artifact_format::{
    DiskChainDocument, Extent, ImageReads, MAX_IMAGE_READS, ObjectName, PAGE_SIZE,
};
use agentrun_error::BoxError;
use agentrun_identity::{ChainIdentity, CopyId};
use agentrun_layer_codec::ByteSource;
use agentrun_pager::{PrefaultLimit, PrefaultPool, ReadRecord, prefault_reads};
use agentrun_remote_reads::{ObjectRef, RangeBroker, ReadKind};
use agentrun_ublk::{BlockBacking, DeviceShape};
use sha2::{Digest, Sha256};

use super::{PlaneDevice, playback};
use crate::backing::ServedBacking;
use crate::error::{RemoteError, Result};
use crate::records::backing::{DeviceRecord, DiskReadRecord, ImageReadsRef, lower_reads};
use crate::records::{RecordDir, RecordVersion};

/// The flat file of an image the node holds decoded, read in place of its chain.
#[derive(Debug)]
pub(super) struct HeldImage {
    file: File,
    path: PathBuf,
    size: u64,
}

impl HeldImage {
    /// Opens `path`, which must hold `size` bytes.
    pub(super) fn open(path: &Path, size: u64) -> Result<Self> {
        let refused = |reason: String| RemoteError::refused(reason, false);
        let file = File::open(path)
            .map_err(|error| refused(format!("the decoded image {}: {error}", path.display())))?;
        let held = file
            .metadata()
            .map_err(|error| refused(format!("the decoded image {}: {error}", path.display())))?
            .len();
        if held != size {
            return Err(refused(format!(
                "the decoded image {} holds {held} bytes, not the {size} its chain holds",
                path.display()
            )));
        }
        Ok(HeldImage {
            file,
            path: path.to_path_buf(),
            size,
        })
    }
}

impl BlockBacking for HeldImage {
    fn size(&self) -> u64 {
        self.size
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> std::result::Result<(), BoxError> {
        self.file
            .read_exact_at(buf, offset)
            .map_err(|error| self.read_failed(error))
    }

    /// Answers on the ring thread where the page cache holds the bytes, without waiting on the
    /// disk; a read that would wait goes to the pool.
    fn read_now(&self, offset: u64, buf: &mut [u8]) -> std::result::Result<bool, BoxError> {
        agentrun_remote_reads::read_exact_nowait(&self.file, offset, buf)
            .map_err(|error| self.read_failed(error))
    }
}

impl HeldImage {
    fn read_failed(&self, error: std::io::Error) -> BoxError {
        BoxError::new(RemoteError::Io {
            what: "read the decoded image",
            path: self.path.clone(),
            error,
            location: snafu::location!(),
        })
    }
}

/// What an image's device records of its reads.
#[derive(Debug)]
pub(super) struct ImageRecordOf {
    pub record: Arc<ReadRecord>,
    pub block_bytes: u64,
}

/// The key of the shared device of the image whose chain document is `manifest`, read under
/// `read_admission`: the first 16 bytes, in lowercase hex, of a SHA-256 over the JSON of the two.
/// The founder's grants and tenant are not in it: every checkpoint over the image shares it.
pub fn image_key(manifest: &str, read_admission: Option<&serde_json::Value>) -> String {
    let json = serde_json::to_vec(&(manifest, read_admission)).unwrap_or_default();
    Sha256::digest(&json)
        .iter()
        .take(16)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// The device of one lower image: the backing's own, or its membership of the node's shared
/// device of the image.
#[derive(Debug)]
pub(super) enum ImageDevice {
    Own(Box<dyn PlaneDevice>),
    Shared(Box<dyn ServedBacking>),
}

impl ImageDevice {
    /// Its block device.
    pub(super) fn block_path(&self) -> PathBuf {
        match self {
            ImageDevice::Own(device) => device.block_path(),
            ImageDevice::Shared(membership) => membership
                .device()
                .map(|device| device.block_device)
                .unwrap_or_default(),
        }
    }

    /// Whether its own device failed. A shared device that failed is ended by the look, which
    /// tells every member's backing.
    pub(super) fn failed(&self) -> bool {
        match self {
            ImageDevice::Own(device) => device.failed(),
            ImageDevice::Shared(membership) => {
                let _ = membership.device();
                false
            }
        }
    }

    /// Requests it holds unanswered now: a shared device's are every member's.
    pub(super) fn in_flight(&self) -> u64 {
        match self {
            ImageDevice::Own(device) => device.in_flight(),
            ImageDevice::Shared(membership) => membership.in_flight(),
        }
    }

    /// Opens its block device.
    pub(super) fn open_block(&self) -> Result<std::os::fd::OwnedFd> {
        match self {
            ImageDevice::Own(device) => device.open_block(),
            ImageDevice::Shared(membership) => membership.descriptor()?.ok_or_else(|| {
                RemoteError::refused("a shared image device hands no descriptor over", true)
            }),
        }
    }

    /// Takes its own device down, or leaves the shared one (the last member stops it).
    fn take_down(self) -> Result<()> {
        match self {
            ImageDevice::Own(device) => device.take_down(),
            ImageDevice::Shared(membership) => membership.close(),
        }
    }

    /// Leaves it started for the next process.
    fn leave(self) {
        match self {
            ImageDevice::Own(device) => device.leave(),
            ImageDevice::Shared(membership) => membership.leave(),
        }
    }
}

/// One lower image as a backing serves it.
#[derive(Debug)]
pub(super) struct LowerDevice {
    /// Its device.
    pub device: ImageDevice,
    /// The device's record, which a replacement takes it back by.
    pub record: DeviceRecord,
    /// The image: its chain document's identity.
    pub image: ChainIdentity,
    /// Its chain document.
    pub document: DiskChainDocument,
    /// The record of its guest's first reads, where it keeps one.
    pub reads: Option<ImageRecordOf>,
    /// Whether this open plays it back.
    pub plays: bool,
}

/// A root backing's lower images, in attach order, and where their records are published.
#[derive(Debug)]
pub(super) struct Lowers {
    pub devices: Vec<LowerDevice>,
    pub records: RecordDir,
}

impl Lowers {
    /// Publishes each recording image's record as [`lower_reads`] of its index.
    pub(super) fn flush(&self) -> Result<()> {
        for (index, lower) in self.devices.iter().enumerate() {
            let Some(reads) = &lower.reads else {
                continue;
            };
            let record = DiskReadRecord {
                version: RecordVersion::CURRENT,
                reads: u64::try_from(reads.record.reads()).unwrap_or(u64::MAX),
                full: reads.record.full(),
                block_bytes: reads.block_bytes,
                runs: reads
                    .record
                    .runs_at_most(MAX_IMAGE_READS)
                    .iter()
                    .map(|run| [run.first_page, run.pages])
                    .collect(),
            };
            tracing::debug!(
                image = index,
                reads = record.reads,
                runs = record.runs.len(),
                full = record.full,
                "an image device's read record is published"
            );
            self.records.publish(&lower_reads(index), &record)?;
        }
        Ok(())
    }

    /// Takes every device down; answers the first failure.
    pub(super) fn take_down(self) -> Result<()> {
        let mut first = Ok(());
        for lower in self.devices {
            if let Err(error) = lower.device.take_down()
                && first.is_ok()
            {
                first = Err(error);
            }
        }
        first
    }

    /// Leaves every device for the next process.
    pub(super) fn leave(self) {
        for lower in self.devices {
            lower.device.leave();
        }
    }
}

/// Each image's device and block device, in attach order: what the backing's owner names.
pub(super) fn presented(lowers: &Lowers) -> Vec<(u32, PathBuf)> {
    lowers
        .devices
        .iter()
        .map(|lower| (lower.record.device_id, lower.device.block_path()))
        .collect()
}

/// Each image's device record, in attach order: what a replacement takes them back by.
pub(super) fn records(lowers: &Lowers) -> Vec<DeviceRecord> {
    lowers
        .devices
        .iter()
        .map(|lower| lower.record.clone())
        .collect()
}

/// The device byte ranges a playback of `reads` (byte extents of the image) reads, in their
/// order, each at most a prefault read.
pub(super) fn plan_reads(reads: &[Extent], size: u64) -> Vec<Range<u64>> {
    let pages: Vec<Range<u64>> = reads
        .iter()
        .filter_map(|read| {
            let end = read.end()?.min(size);
            let first = read.offset / PAGE_SIZE;
            let last = end.div_ceil(PAGE_SIZE);
            (first < last).then_some(first..last)
        })
        .collect();
    prefault_reads(&pages, None)
}

/// The record of `image` in the document `bytes`, checked against its chain `document`.
pub(super) fn record_in(
    bytes: &[u8],
    image: ChainIdentity,
    document: &DiskChainDocument,
) -> std::result::Result<Option<Vec<Extent>>, String> {
    let reads = ImageReads::decode(bytes).map_err(|error| error.to_string())?;
    Ok(reads.reads_of(image, document).map(<[Extent]>::to_vec))
}

/// What a device of `image` (its chain `document`) plays back: its record in the image-reads
/// document `bytes` where that holds one, else the image's own prefetch list; with the order's
/// name.
pub(super) fn plan_of(
    backing: u64,
    bytes: Option<&[u8]>,
    image: ChainIdentity,
    document: &DiskChainDocument,
) -> (&'static str, Vec<Range<u64>>) {
    let recorded = bytes.and_then(|bytes| match record_in(bytes, image, document) {
        Ok(found) => found,
        Err(reason) => {
            tracing::warn!(backing, %reason, "an image-reads document does not decode");
            None
        }
    });
    match recorded {
        Some(reads) => ("recorded", plan_reads(&reads, document.virtual_size)),
        None => (
            "prefetch",
            plan_reads(&document.prefetch, document.virtual_size),
        ),
    }
}

/// Reads the image-reads document `named` whole through `broker`, under its copy in `copies`.
pub(super) fn read_document(
    broker: &RangeBroker,
    named: &ImageReadsRef,
    copies: &[(ObjectName, CopyId)],
) -> std::result::Result<Vec<u8>, String> {
    let name = ObjectName::parse(&named.digest).map_err(|error| error.to_string())?;
    if name.content().is_none() {
        return Err("an image-reads document not named by its content".to_owned());
    }
    let limit = agentrun_artifact_format::MAX_IMAGE_READS_BYTES as u64;
    if named.size == 0 || named.size > limit {
        return Err(format!("an image-reads document of {} bytes", named.size));
    }
    let object = super::granted(ObjectRef::new(name, named.size), copies);
    let mut bytes = vec![0u8; usize::try_from(named.size).map_err(|error| error.to_string())?];
    broker
        .byte_source(object, ReadKind::Fill)
        .read_exact_at(0, &mut bytes)
        .map_err(|error| error.to_string())?;
    Ok(bytes)
}

/// One image a playback reads: its index, its identity and document, and its open device.
#[derive(Debug)]
pub(super) struct Played {
    pub index: usize,
    pub image: ChainIdentity,
    pub document: DiskChainDocument,
    pub device: Arc<File>,
}

/// Plays back each of `played` on a thread of its own: the record `named` holds for its image,
/// read through `broker`, else the image's own prefetch list. Logs how each ended.
pub(super) fn start_playback(
    backing: u64,
    broker: RangeBroker,
    named: Option<ImageReadsRef>,
    copies: Vec<(ObjectName, CopyId)>,
    played: Vec<Played>,
    shape: DeviceShape,
    node: Arc<PrefaultPool>,
) {
    if played.is_empty() {
        return;
    }
    // Fills of the images' layers wait while the playback brings them in.
    let hold = broker.engine().settling().hold(
        played
            .iter()
            .flat_map(|image| image.document.lowers.iter().map(|layer| layer.name)),
    );
    let spawned = std::thread::Builder::new()
        .name("image-playback".into())
        .spawn(move || {
            let _hold = hold;
            let document = named.as_ref().map(|named| {
                read_document(&broker, named, &copies).inspect_err(|reason| {
                    tracing::warn!(
                        backing,
                        document = %named.digest,
                        %reason,
                        "an image-reads document is not read: each image plays its own prefetch list"
                    );
                })
            });
            let limit = PrefaultLimit::new(
                playback::PREFAULT_THREADS,
                u32::from(shape.queues),
                u32::from(shape.queue_depth),
                shape.max_io_bytes,
                agentrun_pager::NODE_PREFAULT_READS,
            );
            for image in played {
                let (order, plan) = plan_of(
                    backing,
                    document.as_ref().and_then(|read| read.as_deref().ok()),
                    image.image,
                    &image.document,
                );
                if plan.is_empty() {
                    continue;
                }
                let started = std::time::Instant::now();
                let done = playback::prefault(&image.device, &plan, limit, &node, None);
                let took_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
                match done.failed {
                    None => tracing::info!(
                        backing,
                        image = image.index,
                        chain = %image.image,
                        order,
                        reads = done.reads,
                        bytes = done.bytes,
                        took_ms,
                        "an image device's playback ended"
                    ),
                    Some(error) => tracing::warn!(
                        backing,
                        image = image.index,
                        chain = %image.image,
                        order,
                        reads = done.reads,
                        of = plan.len(),
                        %error,
                        took_ms,
                        "an image device's playback stopped: the guest reads the rest"
                    ),
                }
            }
        });
    if let Err(error) = spawned {
        tracing::warn!(backing, %error, "no thread plays an image device back");
    }
}

#[cfg(test)]
#[path = "images.test.rs"]
mod tests;
