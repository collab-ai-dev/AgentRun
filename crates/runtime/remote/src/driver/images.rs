//! A root backing's lower images: one read-only device for each, in attach order.
//!
//! - **A shared device** serves an image that records nothing and that the node does not hold
//!   decoded: the node's one device of the image, keyed by [`image_key`], which every guest of
//!   the image on the node maps. The open that founds it plays it back; a later open joins it and
//!   plays nothing; the last member's close stops it.
//! - **A device that nobody else joins** serves an image the guest's first reads of which it
//!   records, or one the node holds decoded ([`HeldImage`]). A recording device would miss what
//!   other guests read first; it plays nothing back (it would record its own playback), and a
//!   new process does not take it back.
//! - **The record** of a recording device is published by the backing's flush as
//!   [`lower_reads`] of the image's index, at most [`MAX_IMAGE_READS`] runs.
//! - **The playback** of the images an open founded a device of, and of the backing's own disk
//!   where the open founded its base, starts once every device is up,
//!   and the open never waits for it. What it plays of an image is the image's record in the
//!   image-reads document the spec names, else the image's own prefetch list; of the disk its
//!   chain's prefetch list, the first reads its last cut recorded. At most the playback budget
//!   ([`PLAYED_BYTES`]) of each is played, and with a budget of nothing none is. The document is
//!   read ahead of every other playback: a few kilobytes
//!   decide what the rest is. The records are resolved to the bytes of the images' layers,
//!   widened to chunks and joined where they touch, and all images' requests are warmed into the
//!   sparse cache together, [`PLAYED_AT_ONCE`] at once, in the startup class: a guest's read of a
//!   range on its way joins that request. Nothing is decoded ahead and no device is read: the
//!   first guest that reads a block decodes it, once for the node.

use std::collections::VecDeque;
use std::fs::File;
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use agentrun_artifact_format::{
    DiskChainDocument, Extent, ImageReads, MAX_IMAGE_READS, ObjectName,
};
use agentrun_error::BoxError;
use agentrun_identity::{ChainIdentity, CopyId};
use agentrun_layer_codec::HeldDisk;
use agentrun_pager::{PrefaultStop, ReadRecord};
use agentrun_remote_reads::{ObjectRef, RangeBroker, ReadKind};
use agentrun_ublk::BlockBacking;
use sha2::{Digest, Sha256};
use tokio::runtime::Handle;
use tokio::task::JoinSet;

use super::shared::Membership;
use crate::chains::LowestLayers;
use crate::error::{RemoteError, Result};
use crate::hot::{DiskMap, Piece, pieces_of, requests};
use crate::metrics::{HeldBaseOutcome, METRICS};
use crate::records::backing::{DiskReadRecord, Grant, HeldBase, ImageReadsRef, lower_reads};
use crate::records::{RecordDir, RecordVersion};

/// The requests of one start's playback at once: what is on the wire is the scheduler's bound.
pub const PLAYED_AT_ONCE: usize = 128;

/// The most bytes played back of one disk or image, where the settings name no budget.
pub const PLAYED_BYTES: u64 = 1 << 30;

/// The flat file of an image the node holds decoded, read in place of its chain, or in place of the
/// lowest layers of a longer one.
#[derive(Debug)]
pub(super) struct HeldImage {
    file: File,
    path: PathBuf,
    size: u64,
}

impl HeldImage {
    /// Opens `path`, which must hold `size` bytes.
    pub(super) fn open(path: &Path, size: u64) -> Result<Self> {
        let image = HeldImage::of(path)?;
        if image.size != size {
            return Err(RemoteError::refused(
                format!(
                    "the decoded image {} holds {} bytes, not the {size} its chain holds",
                    path.display(),
                    image.size
                ),
                false,
            ));
        }
        Ok(image)
    }

    /// Opens `path`, whatever its size is.
    pub(super) fn of(path: &Path) -> Result<Self> {
        let refused = |error: std::io::Error| {
            RemoteError::refused(
                format!("the decoded image {}: {error}", path.display()),
                false,
            )
        };
        let file = File::open(path).map_err(refused)?;
        let size = file.metadata().map_err(refused)?.len();
        Ok(HeldImage {
            file,
            path: path.to_path_buf(),
            size,
        })
    }
}

/// The disk that the layers of a chain lie on, its reads counted.
impl HeldDisk for HeldImage {
    fn size(&self) -> u64 {
        self.size
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> std::result::Result<(), BoxError> {
        BlockBacking::read_at(self, offset, buf)?;
        METRICS.held_base_read_bytes_total.add(buf.len() as u64);
        Ok(())
    }

    fn read_now(&self, offset: u64, buf: &mut [u8]) -> std::result::Result<bool, BoxError> {
        let read = BlockBacking::read_now(self, offset, buf)?;
        if read {
            METRICS.held_base_read_bytes_total.add(buf.len() as u64);
        }
        Ok(read)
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

/// The disk of a chain's lowest layers that `named` says this node holds, opened. None, counted,
/// where its file does not open: whoever reads the chain then reads it whole.
pub(super) fn lowest_layers(named: &HeldBase) -> Option<LowestLayers> {
    match HeldImage::of(&named.image) {
        Ok(image) => Some(LowestLayers {
            disk: Arc::new(image),
            layers: usize::try_from(named.layers).unwrap_or(usize::MAX),
        }),
        Err(error) => {
            METRICS.held_bases_total.with(HeldBaseOutcome::Gone).inc();
            tracing::warn!(%error, "the held image of a chain's lowest layers does not open: the whole chain is read");
            None
        }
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

/// One lower image as a backing serves it.
#[derive(Debug)]
pub(super) struct LowerDevice {
    /// Its membership of the image's device.
    pub device: Membership,
    /// The record of its guest's first reads, where it keeps one.
    pub reads: Option<ImageRecordOf>,
}

/// A root backing's lower images, in attach order, and where their records are published.
#[derive(Debug)]
pub(super) struct Lowers {
    pub devices: Vec<LowerDevice>,
    pub records: RecordDir,
}

impl Lowers {
    /// None yet, their records published into `records`.
    pub(super) fn new(records: RecordDir) -> Self {
        Lowers {
            devices: Vec::new(),
            records,
        }
    }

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
}

/// What an open that founded the device of an image, or of a backing's disk, opened of it.
pub(super) struct FoundedImage {
    pub document: DiskChainDocument,
    /// Where its bytes lie in its layers; none for a decoded file.
    pub map: Option<Arc<dyn DiskMap>>,
}

impl FoundedImage {
    /// What plays it back as `plays`: the chain `manifest`, read under `grants`, until the device
    /// that `stop` asks stops. None for a decoded file, which has nothing to fetch.
    pub(super) fn played(
        self,
        plays: Plays,
        manifest: &str,
        grants: &[Grant],
        stop: impl FnOnce() -> PrefaultStop,
    ) -> Option<Played> {
        Some(Played {
            plays,
            chain: ChainIdentity::of_bytes(manifest.as_bytes()),
            objects: super::layer_objects(&self.document, &super::copies(grants)),
            document: self.document,
            map: self.map?,
            stop: stop(),
        })
    }
}

/// What of a backing a playback plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Plays {
    /// Its own disk.
    Disk,
    /// Its lower image of this index.
    Image(usize),
}

impl std::fmt::Display for Plays {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Plays::Disk => f.write_str("disk"),
            Plays::Image(index) => write!(f, "image {index}"),
        }
    }
}

/// What a playback of `image` (its chain `document`) plays: its record in `recorded` where that
/// holds one, else the image's own prefetch list; with the order's name.
pub(super) fn plan_of<'a>(
    recorded: Option<&'a ImageReads>,
    image: ChainIdentity,
    document: &'a DiskChainDocument,
) -> (&'static str, &'a [Extent]) {
    match recorded.and_then(|reads| reads.reads_of(image, document)) {
        Some(reads) => ("recorded", reads),
        None => ("prefetch", &document.prefetch),
    }
}

/// Reads the image-reads document `named` whole through `broker`, under its copy in `copies`. A
/// start's playback waits for it, so it goes ahead of its class's queue.
pub(super) async fn read_document(
    broker: &RangeBroker,
    named: &ImageReadsRef,
    copies: &[(ObjectName, CopyId)],
) -> std::result::Result<ImageReads, String> {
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
        .read(&object, 0, &mut bytes, ReadKind::Startup { urgent: true })
        .await
        .map_err(|error| error.to_string())?;
    let decoded = tokio::task::spawn_blocking(move || ImageReads::decode(&bytes)).await;
    match decoded {
        Ok(Ok(frozen)) => Ok(frozen.into_parts().0),
        Ok(Err(error)) => Err(format!("it does not decode: {error}")),
        Err(error) => Err(error.to_string()),
    }
}

/// One disk or image a playback plays.
pub(super) struct Played {
    pub plays: Plays,
    pub chain: ChainIdentity,
    pub document: DiskChainDocument,
    /// Its layers' objects, in chain order.
    pub objects: Vec<ObjectRef>,
    pub map: Arc<dyn DiskMap>,
    /// Told once its device stops: nothing more of it is asked for.
    pub stop: PrefaultStop,
}

/// The playback of a disk or an image, resolved to its requests, and what came of them.
struct Playing {
    plays: Plays,
    chain: ChainIdentity,
    order: &'static str,
    stop: PrefaultStop,
    requests: Vec<Piece>,
    cut_bytes: u64,
    ended: usize,
    bytes: u64,
    failed: Option<String>,
}

/// Resolves at most `budget` bytes of each of `played`, in order; one whose plan is empty or
/// cannot be resolved is left out.
fn resolved(
    backing: u64,
    played: &[Played],
    budget: u64,
    recorded: Option<&ImageReads>,
) -> Vec<Playing> {
    let mut playing = Vec::with_capacity(played.len());
    for image in played {
        let (order, reads) = plan_of(recorded, image.chain, &image.document);
        let plan = reads.iter().map(|read| (read.offset, read.length));
        let size = image.document.virtual_size;
        let resolved = pieces_of(plan, size, budget, &image.objects, image.map.as_ref());
        match resolved {
            Ok(resolved) if resolved.pieces.is_empty() => {}
            Ok(resolved) => playing.push(Playing {
                plays: image.plays,
                chain: image.chain,
                order,
                stop: image.stop.clone(),
                requests: requests(&resolved.pieces),
                cut_bytes: resolved.cut_bytes,
                ended: 0,
                bytes: 0,
                failed: None,
            }),
            Err(error) => {
                tracing::warn!(backing, plays = %image.plays, %error, "a disk or image is not played back");
            }
        }
    }
    playing
}

/// Plays back `played` on `runtime`, at most `budget` bytes of each: the record that the document
/// `named` holds of each image, read through `broker`, else the chain's own prefetch list. Logs
/// how each ended.
pub(super) fn start_playback(
    backing: u64,
    broker: RangeBroker,
    named: Option<ImageReadsRef>,
    copies: Vec<(ObjectName, CopyId)>,
    (played, budget): (Vec<Played>, u64),
    runtime: &Handle,
) {
    if played.is_empty() {
        return;
    }
    // Fills of the images' layers wait while the playback brings them in.
    let hold = broker.engine().settling().hold(
        played
            .iter()
            .flat_map(|image| image.objects.iter().map(|object| object.name)),
    );
    runtime.spawn(async move {
        let _hold = hold;
        let mut recorded = None;
        let of_images = |image: &Played| matches!(image.plays, Plays::Image(_));
        if let Some(named) = named.as_ref().filter(|_| played.iter().any(of_images)) {
            match read_document(&broker, named, &copies).await {
                Ok(reads) => recorded = Some(reads),
                Err(reason) => tracing::warn!(
                    backing,
                    document = %named.digest,
                    %reason,
                    "an image-reads document is not read: each image plays its own prefetch list"
                ),
            }
        }
        let planned = tokio::task::spawn_blocking(move || {
            resolved(backing, &played, budget, recorded.as_ref())
        });
        match planned.await {
            Ok(playing) => play(backing, &broker, playing).await,
            Err(error) => tracing::warn!(backing, %error, "nothing is played back"),
        }
    });
}

/// Warms the requests of `playing`, one image's after another's, [`PLAYED_AT_ONCE`] at once.
/// An image whose request failed, or whose device stopped, asks for nothing more; the others go
/// on.
async fn play(backing: u64, broker: &RangeBroker, mut playing: Vec<Playing>) {
    let started = std::time::Instant::now();
    let mut left: VecDeque<(usize, Piece)> = playing
        .iter()
        .enumerate()
        .flat_map(|(at, image)| image.requests.iter().map(move |piece| (at, piece.clone())))
        .collect();
    let mut running: JoinSet<(usize, u64, std::result::Result<(), String>)> = JoinSet::new();
    loop {
        while running.len() < PLAYED_AT_ONCE {
            let Some((at, (object, range))) = left.pop_front() else {
                break;
            };
            let goes_on = |image: &Playing| image.failed.is_none() && !image.stop.stopped();
            if !playing.get(at).is_some_and(goes_on) {
                continue;
            }
            let broker = broker.clone();
            running.spawn(async move {
                let length = range.end - range.start;
                let kind = ReadKind::Startup { urgent: false };
                let warmed = broker.warm_as(&object, range.start, length, kind).await;
                (at, length, warmed.map_err(|error| error.to_string()))
            });
        }
        let Some(ended) = running.join_next().await else {
            break;
        };
        let Ok((at, length, warmed)) = ended else {
            continue;
        };
        let Some(image) = playing.get_mut(at) else {
            continue;
        };
        match warmed {
            Ok(()) => {
                image.ended += 1;
                image.bytes += length;
                METRICS.disk_playback_requests_total.inc();
                METRICS.disk_playback_bytes_total.add(length);
            }
            Err(reason) => {
                image.failed.get_or_insert(reason);
                METRICS.disk_playback_failures_total.inc();
            }
        }
        if image.ended == image.requests.len() {
            image.done(backing, started);
        }
    }
    for image in playing {
        if image.ended < image.requests.len() {
            image.done(backing, started);
        }
    }
}

impl Playing {
    /// Logs how the playback, which began at `started`, ended.
    fn done(&self, backing: u64, started: std::time::Instant) {
        let took_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        let of = self.requests.len();
        match &self.failed {
            None if self.ended < of => tracing::debug!(
                backing,
                plays = %self.plays,
                requests = self.ended,
                of,
                took_ms,
                "a playback ended with its device"
            ),
            None => tracing::info!(
                backing,
                plays = %self.plays,
                chain = %self.chain,
                order = self.order,
                requests = self.ended,
                bytes = self.bytes,
                cut_bytes = self.cut_bytes,
                took_ms,
                "a playback ended"
            ),
            Some(reason) => tracing::warn!(
                backing,
                plays = %self.plays,
                chain = %self.chain,
                order = self.order,
                requests = self.ended,
                of,
                %reason,
                took_ms,
                "a playback stopped: the guest reads the rest"
            ),
        }
    }
}

#[cfg(test)]
#[path = "images.test.rs"]
mod tests;
