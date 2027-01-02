//! The device backings' driver: a root backing serves its disk chain as one read-only block
//! device, and a memory backing its memory chain as a memory device; each device is brought up
//! by a [`DevicePlane`] (ublk on Linux, a fake in tests). The userfaultfd pager is built off by
//! default and no plan takes it, so a memory backing without a device is refused here.
//!
//! Every device is an instance in a table of the node ([`instances`]), which backings join and
//! leave. A new process takes the devices back by the records of the instances, a few at a time
//! ([`RECOVERY_THREADS`]), and the backings join theirs by name: no backing waits for a chain or
//! for another one's device.
//!
//! The bytes a device serves are read through a range broker over the process's sources: the
//! hydration store, the sparse cache, the durable origin and the peers. Every request the
//! device answers moves its backing's liveness count. A memory device of a whole chain keeps a
//! read record of its guests' first reads, which its founder's flush publishes as `pager.reads`.
//!
//! A root backing's disk is served by the node's shared base of its chain ([`disks`]): one device
//! for each chain and shape, which every execution over the chain joins. The base keeps a record
//! of its disk's blocks, in units of the disk's logical block and at least 4 KiB, which any
//! member's flush publishes as `worker.reads`, at most a disk chain's prefetch bound of runs.
//!
//! A root backing serves each of its lower images as a read-only device of its own beside the
//! root device ([`images`]): the node's shared device of the image, or one that nobody else joins
//! where it records the guest's first reads of the image or reads the image's decoded file. A
//! backing of the images alone (an empty manifest) presents no root device: its first image
//! stands in its place.

pub mod ahead;
pub mod disks;
pub mod hand;
pub mod images;
pub mod instances;
mod plane;
pub mod playback;
pub mod read_ahead;
pub mod reads;
pub mod shared;
pub mod stock;
pub mod stocked;
mod sweep;
#[cfg(target_os = "linux")]
pub mod ublk;

use std::collections::VecDeque;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use agentrun_artifact_format::{DiskChainDocument, MemoryChainDocument, ObjectName};
use agentrun_error::BoxError;
use agentrun_identity::CopyId;
use agentrun_layer_codec::ByteSource;
use agentrun_pager::{DecodedGeneration, DeviceKind, DeviceSource, PlaybackFetch, ReadRecord};
use agentrun_remote_reads::{
    BrokerConfig, BrokerKind, BrokerObject, BrokerSettings, CompleteDirectory, CompleteObjects,
    Naming, ObjectRef, RangeBroker, ReadKind, ReadTerms, RequestClass, SettlingHold,
};
use agentrun_ublk::{BlockBacking, BlockFile, DeviceShape};
use parking_lot::Mutex;
use snafu::ResultExt;
use tokio::runtime::Handle;

use crate::backing::{
    BackingDriver, ExpectedVmm, Liveness, OpenContext, PresentedDevice, ServedBacking,
};
use crate::chains::{
    Bootstrapped, ChainBacking, LowestLayers, WaitingReads, Wanted, open_disk_kept_with,
    open_memory_with,
};
use crate::error::{ReadSnafu, RemoteError, Result};
use crate::fill::FillSources;
use crate::generations::Generations;
use crate::metrics::{METRICS, WaitingKind};
use crate::records::backing::{
    BackingDevices, DevicePart, Grant, LowerSpec, MemoryBackingSpec, Playback, RootfsBackingSpec,
};
use crate::records::shared::{SharedSource, SharedSpec};
use instances::{
    Asked, Founded, IdleDevices, LeftInstance, Member, Served, SharedDevices, TakeBack,
};
use shared::{DeviceReads, Membership};

pub use plane::{DeviceIdentity, DevicePlane, LeftDevice, PlaneDevice, Stands, Unserved};

/// The threads on which a new process takes devices back: each opens a chain, waits for the
/// driver, and commands it.
pub const RECOVERY_THREADS: usize = 64;
/// The threads on which opens found the images of a root beside each other, for the process: an
/// open that finds none free founds its next image on its own.
pub const IMAGE_THREADS: usize = 64;
/// The wait before a device that was not taken back for a reason that may pass is tried again; it
/// doubles up to [`RECOVERY_AGAIN_MOST`].
const RECOVERY_AGAIN: Duration = Duration::from_secs(1);
/// The longest of those waits.
const RECOVERY_AGAIN_MOST: Duration = Duration::from_secs(30);

/// A device to be taken back, and when it is next tried.
struct Taking {
    devices: Arc<SharedDevices>,
    left: LeftInstance,
    due: std::time::Instant,
    wait: Duration,
}

/// What a device serves, which moves its members' liveness count with every request it answers,
/// and counts and logs every read it fails, whichever path answered it (the device answers them
/// `EIO`, which a guest mapping meets as a fault).
struct Counted {
    inner: Box<dyn BlockBacking>,
    served: Arc<Served>,
    /// The backing that founded the device.
    backing: u64,
    failed: Arc<std::sync::atomic::AtomicU64>,
}

impl Counted {
    fn new(inner: Box<dyn BlockBacking>, served: Arc<Served>, backing: u64) -> Self {
        Counted {
            inner,
            served,
            backing,
            failed: Arc::new(std::sync::atomic::AtomicU64::new(0)),
        }
    }

    fn failed_read(&self, offset: u64, length: usize, error: &BoxError) {
        failed_read(&self.failed, self.backing, offset, length, error);
    }
}

impl BlockBacking for Counted {
    fn size(&self) -> u64 {
        self.inner.size()
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> std::result::Result<(), BoxError> {
        let read = self.inner.read_at(offset, buf);
        match &read {
            Ok(()) => self.served.add(1),
            Err(error) => self.failed_read(offset, buf.len(), error),
        }
        read
    }

    fn read_now(&self, offset: u64, buf: &mut [u8]) -> std::result::Result<bool, BoxError> {
        let read = self.inner.read_now(offset, buf);
        match &read {
            Ok(true) => self.served.add(1),
            // The read waits: it is counted where it is read.
            Ok(false) => {}
            Err(error) => self.failed_read(offset, buf.len(), error),
        }
        read
    }

    fn read_detached(
        &self,
        offset: u64,
        length: usize,
        done: agentrun_ublk::Detached,
    ) -> agentrun_ublk::Handed {
        let (served, failed, backing) = (
            Arc::clone(&self.served),
            Arc::clone(&self.failed),
            self.backing,
        );
        // Counted as it is answered; a read its backing gives back is counted where it is read.
        let done = done.inspect(move |read| match read {
            Ok(()) => served.add(1),
            Err(error) => failed_read(&failed, backing, offset, length, error),
        });
        self.inner.read_detached(offset, length, done)
    }
}

/// Counts a backing's failed read, and logs the first and each one that doubles the count with
/// its whole error chain: a failing chain does not flood the log.
fn failed_read(
    count: &std::sync::atomic::AtomicU64,
    backing: u64,
    offset: u64,
    length: usize,
    error: &BoxError,
) {
    let failed = count.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
    crate::metrics::METRICS.device_read_failures_total.inc();
    if failed.is_power_of_two() {
        tracing::warn!(
            backing,
            offset,
            length,
            failed,
            error = %agentrun_pager::error_chain(error),
            "a device read failed"
        );
    }
}

/// A memory device's backing that records the image pages each read brought, as it is answered: a
/// read that failed brought none, and an outage would fill the record with them. A read of
/// zeros alone needs no object, so the next restore gains nothing by its pages.
struct Recorded {
    inner: Box<dyn BlockBacking>,
    source: Arc<DeviceSource<BrokerObject>>,
    reads: Arc<ReadRecord>,
}

impl Recorded {
    fn record(&self, offset: u64, length: usize) {
        Self::add(&self.reads, &self.source, offset, length);
    }

    fn add(reads: &ReadRecord, source: &DeviceSource<BrokerObject>, offset: u64, length: usize) {
        if reads.full() || !source.has_data(offset, length as u64) {
            return;
        }
        let page = agentrun_artifact_format::PAGE_SIZE;
        let end = offset.saturating_add(length as u64);
        reads.record(offset / page, end.div_ceil(page) - offset / page);
    }
}

impl BlockBacking for Recorded {
    fn size(&self) -> u64 {
        self.inner.size()
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> std::result::Result<(), BoxError> {
        self.inner.read_at(offset, buf)?;
        self.record(offset, buf.len());
        Ok(())
    }

    fn read_now(&self, offset: u64, buf: &mut [u8]) -> std::result::Result<bool, BoxError> {
        let read = self.inner.read_now(offset, buf);
        if matches!(read, Ok(true)) {
            self.record(offset, buf.len());
        }
        read
    }

    fn read_detached(
        &self,
        offset: u64,
        length: usize,
        done: agentrun_ublk::Detached,
    ) -> agentrun_ublk::Handed {
        let (reads, source) = (Arc::clone(&self.reads), Arc::clone(&self.source));
        let done = done.inspect(move |read| {
            if read.is_ok() {
                Self::add(&reads, &source, offset, length);
            }
        });
        self.inner.read_detached(offset, length, done)
    }
}

/// A root device's backing that records the disk blocks each read brought, as it is answered.
struct RecordedDisk {
    inner: Box<dyn BlockBacking>,
    reads: Arc<ReadRecord>,
    block_bytes: u64,
}

impl RecordedDisk {
    fn record(&self, offset: u64, length: usize) {
        Self::add(&self.reads, self.block_bytes, offset, length);
    }

    fn add(reads: &ReadRecord, block_bytes: u64, offset: u64, length: usize) {
        let end = offset.saturating_add(length as u64);
        let first = offset / block_bytes;
        reads.record(first, end.div_ceil(block_bytes) - first);
    }
}

impl BlockBacking for RecordedDisk {
    fn size(&self) -> u64 {
        self.inner.size()
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> std::result::Result<(), BoxError> {
        self.inner.read_at(offset, buf)?;
        self.record(offset, buf.len());
        Ok(())
    }

    fn read_now(&self, offset: u64, buf: &mut [u8]) -> std::result::Result<bool, BoxError> {
        let read = self.inner.read_now(offset, buf);
        if matches!(read, Ok(true)) {
            self.record(offset, buf.len());
        }
        read
    }

    fn read_detached(
        &self,
        offset: u64,
        length: usize,
        done: agentrun_ublk::Detached,
    ) -> agentrun_ublk::Handed {
        let (reads, unit) = (Arc::clone(&self.reads), self.block_bytes);
        let done = done.inspect(move |read| {
            if read.is_ok() {
                Self::add(&reads, unit, offset, length);
            }
        });
        self.inner.read_detached(offset, length, done)
    }
}

/// The unit a root device records its reads in: the disk's logical block, at least 4 KiB.
pub fn read_block_bytes(logical_block_size: u32) -> u64 {
    u64::from(logical_block_size).max(4096)
}

/// The shared image devices a node serves at once, where its settings name no other bound
/// (`remote_block.lower_device.max_devices`).
pub const MAX_IMAGE_DEVICES: usize = 256;

/// An image's device, with what was opened of the image where this open founded the device.
type JoinedImage = (images::LowerDevice, Option<images::FoundedImage>);

/// How the driver shapes its devices.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DriverSettings {
    /// A root backing's device (`remote_block.device`), and each of its images'.
    pub disk: DeviceShape,
    /// How every backing's broker reads (`remote_read`).
    pub reads: ReadTerms,
    /// The shared image devices the node serves at once
    /// (`remote_block.lower_device.max_devices`).
    pub max_image_devices: usize,
    /// The most bytes played back of a disk or an image whose device is founded
    /// (`remote_block.playback_budget_mib`); none is played back at 0 (`remote_block.playback`
    /// off).
    pub playback_bytes: u64,
    /// A memory device's read-ahead in KiB (`remote.memory_read_ahead_kib`; 0 means 128).
    pub memory_read_ahead_kib: u64,
    /// An image device's read-ahead in KiB (`remote.image_read_ahead_kib`; 0 means 4,096).
    pub image_read_ahead_kib: u64,
    /// The disk bases, and as many image devices, that stay started with nobody using them
    /// (`pool.ublk.disk.started_high_watermark`, `started_idle_secs`).
    pub idle: IdleDevices,
}

impl Default for DriverSettings {
    fn default() -> Self {
        DriverSettings {
            disk: DeviceShape::DEFAULT,
            reads: ReadTerms::default(),
            max_image_devices: MAX_IMAGE_DEVICES,
            playback_bytes: images::PLAYED_BYTES,
            memory_read_ahead_kib: agentrun_ublk::MEMORY_READ_AHEAD_KIB,
            image_read_ahead_kib: agentrun_ublk::IMAGE_READ_AHEAD_KIB,
            idle: IdleDevices::default(),
        }
    }
}

/// Device backings over a plane.
pub struct DeviceDriver<P> {
    plane: P,
    /// Notified as a device of the plane fails.
    failures: Arc<tokio::sync::Notify>,
    sources: FillSources,
    /// The complete stores: each backing's broker reads them beside the others.
    complete: Vec<CompleteDirectory>,
    settings: DriverSettings,
    runtime: Handle,
    /// The node's memory devices, keyed by [`shared::device_key`].
    memory: Arc<SharedDevices>,
    /// The node's image devices, keyed by [`images::image_key`].
    images: Arc<SharedDevices>,
    /// The node's disk bases, keyed by [`disks::disk_key`].
    disks: Arc<SharedDevices>,
    peers: Option<Arc<crate::peer::PeerClient>>,
    /// The node's prefault reads: a pool of `NODE_PREFAULT_READS` threads.
    prefault: Arc<agentrun_pager::PrefaultPool>,
    /// Where a device's guest reads that must fetch run, and nothing else: no playback fetch,
    /// warm, read-ahead setting or other background work is spawned on it, so a guest's read
    /// that waits never queues behind them.
    device_reads: Handle,
    /// The bytes those reads hold at once, shared by every device of the process.
    rooms: crate::rooms::ReadRooms,
    /// The threads on which opens found images beside each other.
    image_threads: tokio::sync::Semaphore,
    /// The process's decoded block cache, where it keeps one.
    decoded: Option<Arc<dyn agentrun_layer_codec::DecodedBlocks>>,
    /// The generations of the chains its memory devices serve, each decoded once.
    generations: Generations,
}

impl<P: fmt::Debug> fmt::Debug for DeviceDriver<P> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DeviceDriver")
            .field("plane", &self.plane)
            .field("settings", &self.settings)
            .finish_non_exhaustive()
    }
}

/// The copy each granted blob is stored under, by the object its grant names.
pub(crate) fn copies(grants: &[Grant]) -> Vec<(ObjectName, CopyId)> {
    grants
        .iter()
        .filter_map(|g| {
            let name = ObjectName::parse(&g.blob)
                .or_else(|_| ObjectName::parse_document(&g.blob))
                .ok()?;
            Some((name, g.copy))
        })
        .collect()
}

pub(crate) fn granted(object: ObjectRef, copies: &[(ObjectName, CopyId)]) -> ObjectRef {
    match copies.iter().find(|(name, _)| *name == object.name) {
        Some((_, copy)) => object.with_copy(*copy),
        None => object,
    }
}

/// Each layer's object of `document`, in chain order, under the copy its grant names: as its
/// reads name it.
pub(crate) fn layer_objects(
    document: &agentrun_artifact_format::DiskChainDocument,
    copies: &[(ObjectName, CopyId)],
) -> Vec<ObjectRef> {
    document
        .lowers
        .iter()
        .map(|layer| granted(ObjectRef::new(layer.name, layer.encoded_size), copies))
        .collect()
}

/// Reads every extent of `wanted` through `broker` in one ask, each object under the copy its
/// grant names.
pub(crate) fn read_granted_at_once(
    broker: &RangeBroker,
    copies: &[(ObjectName, CopyId)],
    wanted: &[Wanted],
) -> Result<Vec<Vec<u8>>> {
    let granted: Vec<Wanted> = wanted
        .iter()
        .map(|(object, offset, length)| (granted(*object, copies), *offset, *length))
        .collect();
    broker
        .read_all_blocking(&granted, ReadKind::Guest)
        .context(ReadSnafu)
}

/// Whether `lower` is served by the node's shared device of its image: it records nothing and
/// names no decoded file.
fn shares(lower: &LowerSpec) -> bool {
    !lower.recording && lower.decoded.is_none()
}

impl<P: DevicePlane> DeviceDriver<P> {
    /// A driver bringing devices up on `plane`, their records under `run_dir`, reading through
    /// `sources` and the complete stores `complete`; brokers run on `runtime`.
    pub fn new(
        plane: P,
        run_dir: &Path,
        sources: FillSources,
        complete: Vec<PathBuf>,
        settings: DriverSettings,
        runtime: Handle,
        device_reads: Handle,
    ) -> Self {
        let failures = Arc::new(tokio::sync::Notify::new());
        let failed = Arc::clone(&failures);
        plane.tell_failures(Box::new(move || failed.notify_one()));
        DeviceDriver {
            plane,
            failures,
            sources,
            complete: (complete.iter())
                .map(|dir| CompleteDirectory::new(dir, Naming::Name))
                .collect(),
            settings,
            runtime,
            memory: SharedDevices::new(instances::shared_dir(run_dir, "memory")),
            images: SharedDevices::keeping(
                instances::shared_dir(run_dir, "images"),
                settings.max_image_devices,
                settings.idle,
            ),
            disks: SharedDevices::keeping(
                instances::shared_dir(run_dir, "disks"),
                usize::MAX,
                settings.idle,
            ),
            peers: None,
            prefault: agentrun_pager::PrefaultPool::new(
                agentrun_pager::NODE_PREFAULT_READS,
                agentrun_pager::POOL_IDLE,
            ),
            device_reads,
            rooms: crate::rooms::ReadRooms::default(),
            image_threads: tokio::sync::Semaphore::new(IMAGE_THREADS),
            decoded: None,
            generations: Generations::default(),
        }
    }

    /// Keeps the blocks its devices' compressed layers decode in `cache`.
    pub fn with_decoded(mut self, cache: Arc<dyn agentrun_layer_codec::DecodedBlocks>) -> Self {
        self.decoded = Some(cache);
        self
    }

    /// Keeps them in `cache` where the process has one.
    pub fn with_decoded_option(
        mut self,
        cache: Option<Arc<dyn agentrun_layer_codec::DecodedBlocks>>,
    ) -> Self {
        self.decoded = cache;
        self
    }

    /// The same driver reading the holders discovery and seeds name through `client`, after its
    /// local sources and its origins; none reads no peer.
    pub fn with_peers(mut self, client: Option<Arc<crate::peer::PeerClient>>) -> Self {
        self.peers = client;
        self
    }

    /// The plane.
    pub fn plane(&self) -> &P {
        &self.plane
    }

    /// The node's memory devices.
    pub fn memory_devices(&self) -> &Arc<SharedDevices> {
        &self.memory
    }

    /// The node's image devices.
    pub fn image_devices(&self) -> &Arc<SharedDevices> {
        &self.images
    }

    /// The node's disk bases.
    pub fn disk_bases(&self) -> &Arc<SharedDevices> {
        &self.disks
    }

    fn kinds(&self) -> [&Arc<SharedDevices>; 3] {
        [&self.memory, &self.disks, &self.images]
    }

    /// A broker of one backing's chain: its holders found by `source` (the manifest digest a
    /// seed names) and read for `tenant` and `artifact`.
    fn broker_for(
        &self,
        kind: BrokerKind,
        source: Option<&str>,
        tenant: Option<&agentrun_identity::TenantId>,
        artifact: Option<agentrun_identity::ArtifactId>,
    ) -> Result<RangeBroker> {
        let holder_source = source
            .and_then(|text| agentrun_identity::ContentDigest::parse(text).ok())
            .map(|digest| agentrun_identity::ObjectDigest::from_bytes(*digest.as_bytes()));
        let peers: Option<Arc<dyn agentrun_remote_reads::PeerSources>> =
            match (&self.peers, holder_source) {
                (Some(client), Some(digest)) => Some(Arc::new(crate::peer::client::PeerSet::new(
                    Arc::clone(client),
                    crate::peer::client::ReadContext {
                        artifact_id: artifact.map(|a| a.to_string()).unwrap_or_default(),
                        manifest_digest: *digest.as_bytes(),
                        blob: String::new(),
                        tenant: tenant.map(ToString::to_string).unwrap_or_default(),
                    },
                ))),
                _ => self.sources.peers.clone(),
            };
        let complete: Vec<Arc<dyn CompleteObjects>> = self
            .complete
            .iter()
            .map(|dir| Arc::new(dir.beside()) as Arc<dyn CompleteObjects>)
            .collect();
        RangeBroker::new(
            Arc::clone(&self.sources.engine),
            BrokerConfig {
                settings: BrokerSettings {
                    kind,
                    background_class: RequestClass::Startup,
                    holder_source,
                    tenant: tenant.copied(),
                    artifact,
                    ..BrokerSettings::under(&self.settings.reads)
                },
                complete,
                cache: self.sources.cache.clone(),
                sources: self.sources.sources.clone(),
                peers,
            },
            self.runtime.clone(),
        )
        .context(ReadSnafu)
    }

    fn member(ctx: &OpenContext) -> Member {
        Member {
            backing: ctx.backing,
            records: ctx.records.clone(),
            events: ctx.events.clone(),
            liveness: Arc::clone(&ctx.liveness),
            place: ctx.place.clone(),
        }
    }

    /// Starts a device of `shape` that serves `backing`, founded by the backing `founder`.
    fn start(
        &self,
        backing: Box<dyn BlockBacking>,
        shape: DeviceShape,
        served: Arc<Served>,
        founder: u64,
    ) -> std::result::Result<Founded, Box<Unserved>> {
        let size = backing.size();
        let counted = Box::new(Counted::new(backing, served, founder));
        let device = self.plane.bring_up(shape, size, counted)?;
        Ok(Founded {
            device,
            shape,
            size,
            reads: None,
            part_map: None,
        })
    }

    /// Opens the disk chain `manifest` under `grants`, over the disk that `lowest` holds of its
    /// lowest layers where there is one, its reads that wait counted as `kind`. The document
    /// answered is that of the layers it reads.
    fn open_chain(
        &self,
        manifest: &str,
        lowest: Option<LowestLayers>,
        grants: &[Grant],
        broker: &RangeBroker,
        kind: crate::metrics::WaitingKind,
    ) -> Result<(DiskChainDocument, ChainBacking<Bootstrapped<BrokerObject>>)> {
        let copies = copies(grants);
        let (document, reader, room) = open_disk_kept_with(
            manifest,
            lowest,
            self.decoded.as_ref(),
            &self.sources.indexes,
            |wanted| read_granted_at_once(broker, &copies, wanted),
            |object| broker.byte_source(granted(object, &copies), ReadKind::Guest),
        )?;
        let waiting = self.waiting_reads(broker, layer_objects(&document, &copies), kind);
        Ok((document, ChainBacking::waiting(reader, room, waiting)))
    }

    /// What lets a chain's device reads that wait on a fetch run as tasks of the device reads'
    /// runtime: `objects` warmed through `broker`, their buffers in the room every device's
    /// waiting reads share, a read that must block on the serving runtime's blocking threads.
    fn waiting_reads(
        &self,
        broker: &RangeBroker,
        objects: Vec<ObjectRef>,
        kind: crate::metrics::WaitingKind,
    ) -> WaitingReads {
        WaitingReads {
            broker: broker.clone(),
            objects,
            runtime: self.device_reads.clone(),
            rooms: self.rooms.clone(),
            blocking: self.runtime.clone(),
            kind,
        }
    }

    fn disk_broker(&self, spec: &RootfsBackingSpec) -> Result<RangeBroker> {
        self.broker_for(
            BrokerKind::Disk,
            Some(&spec.source),
            Some(&spec.tenant_id),
            spec.artifact,
        )
    }

    /// Opens what the shared base of `spec`'s disk serves: its chain, over the decoded image of its
    /// lowest layers that `spec` names, its reads recorded in units of the disk's logical block.
    fn open_base(
        &self,
        spec: &RootfsBackingSpec,
        broker: &RangeBroker,
    ) -> Result<(images::FoundedImage, Box<dyn BlockBacking>, DeviceReads)> {
        let kind = WaitingKind::Disk;
        let lowest = spec.held_base.as_ref().and_then(images::lowest_layers);
        let (document, backing) =
            self.open_chain(&spec.manifest, lowest, &spec.grants, broker, kind)?;
        if let Some(held) = &spec.held_base
            && tracing::enabled!(tracing::Level::DEBUG)
        {
            let first_reads = document.prefetch.iter();
            let (read, below) = first_reads.fold((0, 0), |(read, below), extent| {
                let held = backing.reader().unmapped(extent.offset, extent.length);
                (read + extent.length, below + held)
            });
            tracing::debug!(
                layers = held.layers,
                layers_read = document.lowers.len(),
                first_read_bytes = read,
                first_read_bytes_below = below,
                "a disk is opened whose chain's lowest layers are held as one image"
            );
        }
        let map: Arc<dyn crate::hot::DiskMap> = Arc::clone(backing.reader()) as _;
        let block_bytes = read_block_bytes(document.logical_block_size);
        let record = Arc::new(ReadRecord::new(backing.size().div_ceil(block_bytes)));
        let recorded = Box::new(RecordedDisk {
            inner: Box::new(backing),
            reads: Arc::clone(&record),
            block_bytes,
        });
        let reads = DeviceReads::Disk {
            record,
            block_bytes,
        };
        let map = Some(map);
        Ok((images::FoundedImage { document, map }, recorded, reads))
    }

    /// The key of the base that serves `spec`'s disk.
    fn base_key(&self, spec: &RootfsBackingSpec) -> String {
        disks::disk_key(
            &spec.source,
            &spec.manifest,
            spec.read_admission.as_ref(),
            self.settings.disk,
        )
    }

    /// Joins the node's shared base of the disk chain `spec` names, or founds it: only the
    /// founder opens the chain, under its grants and tenant. Answers what plays the disk back
    /// where the base was founded.
    fn join_disk(
        &self,
        spec: &RootfsBackingSpec,
        broker: &RangeBroker,
        ctx: &OpenContext,
    ) -> Result<(Membership, Option<images::Played>)> {
        let asked = Asked {
            key: self.base_key(spec),
            shares: true,
            source: SharedSource::Disk {
                spec: Box::new(RootfsBackingSpec {
                    lowers: Vec::new(),
                    ..kept_spec(spec)
                }),
            },
        };
        let mut opened_disk = None;
        let began = std::time::Instant::now();
        let member = Self::member(ctx);
        let joined = self.disks.found_or_join(asked, member, |served| {
            let (disk, backing, reads) = self.open_base(spec, broker)?;
            let opened = began.elapsed();
            let founded = self.start(backing, self.settings.disk, served, ctx.backing)?;
            log_founded("disk", ctx, &founded, opened, began.elapsed());
            opened_disk = Some(disk);
            Ok(Founded {
                reads: Some(reads),
                ..founded
            })
        })?;
        tracing::debug!(
            backing = ctx.backing,
            name = joined.name(),
            device = joined.record().device_id,
            "a disk is served by the node's shared base of its chain"
        );
        let played = opened_disk.and_then(|disk| {
            disk.played(images::Plays::Disk, &spec.manifest, &spec.grants, || {
                joined.played_back()
            })
        });
        Ok((joined, played))
    }

    /// Serves each lower image `spec` names, in attach order, reading through `broker`: a shared
    /// image joins or founds the node's device of its image, any other founds one that nobody
    /// joins. Answers with them what plays back the images this open founded a device of that
    /// records nothing and reads the image's chain. An open
    /// that fails leaves those it joined; one that would found more shared devices than the node
    /// serves at once is refused, retryable, before it joins any.
    fn serve_lowers(
        &self,
        spec: &RootfsBackingSpec,
        broker: &RangeBroker,
        ctx: &OpenContext,
    ) -> Result<(images::Lowers, Vec<images::Played>)> {
        let mut lowers = images::Lowers::new(ctx.records.clone());
        let mut played = Vec::new();
        if spec.lowers.is_empty() {
            return Ok((lowers, played));
        }
        self.admit_images(spec)?;
        for (index, joined) in self.join_images(spec, broker, ctx).into_iter().enumerate() {
            let (served, founded) = joined?;
            let lower = &spec.lowers[index];
            if let Some(image) = founded.filter(|_| !lower.recording) {
                let plays = images::Plays::Image(index);
                played.extend(image.played(plays, &lower.manifest, &lower.grants, || {
                    served.device.played_back()
                }));
            }
            lowers.devices.push(served);
        }
        Ok((lowers, played))
    }

    /// Plays back `played`, what an open of `spec` founded the devices of, behind the open.
    fn play_back(
        &self,
        spec: &RootfsBackingSpec,
        broker: &RangeBroker,
        backing: u64,
        played: Vec<images::Played>,
    ) {
        if self.settings.playback_bytes == 0 {
            return;
        }
        let grants = spec.lowers.iter().flat_map(|lower| &lower.grants);
        let grants: Vec<Grant> = grants.chain(&spec.grants).cloned().collect();
        images::start_playback(
            backing,
            broker.clone(),
            spec.image_reads.clone(),
            copies(&grants),
            (played, self.settings.playback_bytes),
            &self.runtime,
        );
    }

    /// Refuses, retryable, an open whose shared images would found more devices than the node
    /// serves at once: the images no device serves, each counted once.
    fn admit_images(&self, spec: &RootfsBackingSpec) -> Result<()> {
        let mut founding: Vec<String> = spec
            .lowers
            .iter()
            .filter(|lower| shares(lower))
            .map(|lower| images::image_key(&lower.manifest, spec.read_admission.as_ref()))
            .filter(|key| self.images.of_key(key).is_none())
            .collect();
        founding.sort();
        founding.dedup();
        let standing = self.images.joinable();
        let bound = self.settings.max_image_devices;
        if !founding.is_empty() && standing + founding.len() > bound {
            return Err(RemoteError::refused(
                format!(
                    "this node serves {standing} shared image devices of the {bound} it may, and this disk needs {} more",
                    founding.len()
                ),
                true,
            ));
        }
        Ok(())
    }

    /// Opens what the device of the image `lower` serves: its decoded file where the spec names
    /// one, else its chain.
    fn open_image(
        &self,
        lower: &LowerSpec,
        broker: &RangeBroker,
    ) -> Result<(images::FoundedImage, Box<dyn BlockBacking>)> {
        let Some(path) = &lower.decoded else {
            let kind = WaitingKind::Image;
            let (document, backing) =
                self.open_chain(&lower.manifest, None, &lower.grants, broker, kind)?;
            let map: Arc<dyn crate::hot::DiskMap> = Arc::clone(backing.reader()) as _;
            let map = Some(map);
            return Ok((images::FoundedImage { document, map }, Box::new(backing)));
        };
        // A decoded image is read whole from its file: its chain's layers are never opened.
        let document = DiskChainDocument::decode(lower.manifest.as_bytes())
            .map(|document| document.into_parts().0)
            .map_err(|error| {
                RemoteError::refused(format!("an image's chain does not decode: {error}"), false)
            })?;
        let held = images::HeldImage::open(path, document.virtual_size)?;
        let map = None;
        Ok((images::FoundedImage { document, map }, Box::new(held)))
    }

    /// [`DeviceDriver::join_image`] of each image of `spec`, in their order. The devices that this
    /// open founds are started beside each other: each waits for its chain's first bytes and for
    /// the driver, and one after another an open would wait for the sum.
    fn join_images(
        &self,
        spec: &RootfsBackingSpec,
        broker: &RangeBroker,
        ctx: &OpenContext,
    ) -> Vec<Result<JoinedImage>> {
        let mut keys = ahash::AHashSet::new();
        // An image named twice is founded once: the second name joins the first's device.
        let founds: Vec<bool> = (spec.lowers.iter())
            .map(|lower| {
                let key = images::image_key(&lower.manifest, spec.read_admission.as_ref());
                !shares(lower) || (self.images.of_key(&key).is_none() && keys.insert(key))
            })
            .collect();
        let join = |lower: &LowerSpec| self.join_image(spec, lower, broker, ctx);
        let mut joined: Vec<Option<Result<JoinedImage>>> = Vec::new();
        joined.resize_with(spec.lowers.len(), || None);
        if founds.iter().filter(|founds| **founds).count() > 1 {
            std::thread::scope(|scope| {
                let started: Vec<_> = (spec.lowers.iter().enumerate())
                    .filter(|(index, _)| founds[*index])
                    .map_while(|(index, lower)| {
                        let place = self.image_threads.try_acquire().ok()?;
                        let join = &join;
                        let thread = std::thread::Builder::new()
                            .name(format!("image-{index}"))
                            .spawn_scoped(scope, move || {
                                let _place = place;
                                join(lower)
                            });
                        Some((index, thread))
                    })
                    .collect();
                for (index, thread) in started {
                    // With no thread to spare the image is joined below, on this one.
                    joined[index] = thread.ok().map(|thread| {
                        thread.join().unwrap_or_else(|_| {
                            Err(RemoteError::refused("the open of an image panicked", false))
                        })
                    });
                }
            });
        }
        (joined.into_iter().zip(&spec.lowers))
            .map(|(joined, lower)| joined.unwrap_or_else(|| join(lower)))
            .collect()
    }

    /// Joins the node's shared device of the image `lower` names, or founds it under this open's
    /// grants and tenant; one that records its reads or reads a decoded file is always founded,
    /// and nobody else joins it. Answers what was opened of the image where the device was
    /// founded.
    fn join_image(
        &self,
        spec: &RootfsBackingSpec,
        lower: &LowerSpec,
        broker: &RangeBroker,
        ctx: &OpenContext,
    ) -> Result<JoinedImage> {
        let asked = Asked {
            key: images::image_key(&lower.manifest, spec.read_admission.as_ref()),
            shares: shares(lower),
            source: SharedSource::Image {
                spec: Box::new(RootfsBackingSpec {
                    manifest: String::new(),
                    grants: Vec::new(),
                    lowers: vec![lower.clone()],
                    ..kept_spec(spec)
                }),
            },
        };
        let (mut founded, mut reads) = (None, None);
        let began = std::time::Instant::now();
        let member = Self::member(ctx);
        let device = self.images.found_or_join(asked, member, |served| {
            let (image, mut backing) = self.open_image(lower, broker)?;
            let opened = began.elapsed();
            if lower.recording {
                let block_bytes = read_block_bytes(image.document.logical_block_size);
                let record = Arc::new(ReadRecord::new(backing.size().div_ceil(block_bytes)));
                backing = Box::new(RecordedDisk {
                    inner: backing,
                    reads: Arc::clone(&record),
                    block_bytes,
                });
                reads = Some(images::ImageRecordOf {
                    record,
                    block_bytes,
                });
            }
            let started = self.start(backing, self.settings.disk, served, ctx.backing)?;
            log_founded("image", ctx, &started, opened, began.elapsed());
            // Every device that serves an image, a recording one too: a record then names what
            // a start's own device reads, its read-ahead with it.
            self.give_read_ahead(started.device.as_ref(), self.image_read_ahead_sectors());
            founded = Some(image);
            Ok(started)
        })?;
        tracing::debug!(
            backing = ctx.backing,
            name = device.name(),
            device = device.record().device_id,
            founded = founded.is_some(),
            "an image is served"
        );
        Ok((images::LowerDevice { device, reads }, founded))
    }

    /// The memory device that `asked` names, joined or founded: its chain opened under the
    /// founder's grants and tenant, its device started, given its read-ahead, and played back.
    fn join_memory(
        &self,
        spec: &MemoryBackingSpec,
        (key, presents): (String, Presents<'_>),
        shape: DeviceShape,
        ctx: &OpenContext,
        kept: &mut Vec<DecodedGeneration>,
    ) -> Result<Membership> {
        let asked = Asked {
            key,
            shares: true,
            source: SharedSource::Memory {
                spec: Box::new(MemoryBackingSpec {
                    playback: Playback::Off,
                    first_reads: Vec::new(),
                    ..spec.clone()
                }),
                below: match presents {
                    Presents::Below(first) => Some(first),
                    Presents::Whole | Presents::Part(_) => None,
                },
            },
        };
        let began = std::time::Instant::now();
        let member = Self::member(ctx);
        self.memory.found_or_join(asked, member, |served| {
            let opened = self.open_generations(spec, presents)?;
            kept.extend(opened.decoded);
            let opened_in = began.elapsed();
            let founded = self.start(opened.backing, shape, served, ctx.backing)?;
            log_founded("memory", ctx, &founded, opened_in, began.elapsed());
            // Before the prefault opens it.
            self.give_read_ahead(founded.device.as_ref(), self.memory_read_ahead_sectors());
            self.prefault(ctx, founded.device.as_ref(), shape, opened.playback);
            Ok(Founded {
                reads: opened.reads,
                part_map: opened.part_map,
                ..founded
            })
        })
    }

    /// Gives the started `device` the read-ahead `sectors`, before any VMM is told of it. It is
    /// set again later, because a host's tuning may set a new disk's: a timed write of the
    /// device's queue, not a guest read.
    fn give_read_ahead(&self, device: &dyn PlaneDevice, sectors: u64) {
        device.give_read_ahead(sectors, &agentrun_ublk::READ_AHEAD_AGAIN, &self.runtime);
    }

    fn device_settings(&self) -> agentrun_ublk::DeviceSettings {
        agentrun_ublk::DeviceSettings {
            memory_read_ahead_kib: self.settings.memory_read_ahead_kib,
            image_read_ahead_kib: self.settings.image_read_ahead_kib,
            ..agentrun_ublk::DeviceSettings::default()
        }
    }

    fn memory_read_ahead_sectors(&self) -> u64 {
        self.device_settings().memory_read_ahead_sectors()
    }

    fn image_read_ahead_sectors(&self) -> u64 {
        self.device_settings().image_read_ahead_sectors()
    }

    /// Reads what `playback` plans of the started `device` on a thread of its own.
    fn prefault(
        &self,
        ctx: &OpenContext,
        device: &dyn PlaneDevice,
        shape: DeviceShape,
        playback: MemoryPlayback,
    ) {
        let MemoryPlayback {
            order,
            reads,
            fetch,
            hold,
        } = playback;
        if reads.is_empty() {
            return;
        }
        match device.open_block() {
            Ok(block) => {
                let stop = playback::start(
                    ctx.backing,
                    order,
                    block.read_through(device.dev_id()),
                    reads,
                    agentrun_pager::PrefaultLimit::new(
                        playback::PREFAULT_THREADS,
                        u32::from(shape.queues),
                        u32::from(shape.queue_depth),
                        shape.max_io_bytes,
                        agentrun_pager::NODE_PREFAULT_READS,
                    ),
                    Arc::clone(&self.prefault),
                    // The prefault waits for the fetch on the runtime it was spawned on.
                    fetch.map(|fetch| (fetch, self.runtime.clone())),
                    hold,
                );
                if let Some(stop) = stop {
                    device.plays_back(stop);
                }
            }
            Err(error) => {
                tracing::warn!(backing = ctx.backing, %error, "a memory device is not prefaulted");
                // Its warms still land in the cache the guest's faults read.
                if let Some(fetch) = fetch {
                    fetch.detach();
                }
            }
        }
    }

    /// Opens what a memory device of `spec`'s chain serves. A device of the whole chain records
    /// its reads; a part's device pages are not the image's, and it records none.
    fn open_generations(
        &self,
        spec: &MemoryBackingSpec,
        presents: Presents<'_>,
    ) -> Result<OpenedGenerations> {
        let broker = self.broker_for(
            BrokerKind::Memory,
            Some(&spec.source),
            Some(&spec.tenant_id),
            spec.artifact,
        )?;
        let copies = copies(&spec.grants);
        let opened = open_memory_with(
            &spec.manifest,
            Some(&self.generations),
            |objects| {
                let wanted: Vec<Wanted> = objects
                    .iter()
                    .map(|object| (*object, 0, object.size as usize))
                    .collect();
                read_granted_at_once(&broker, &copies, &wanted)
            },
            // Each generation's data object is named under its grant's copy once, here: every
            // read and warm of it after (waiting reads, the playback's warms) carries the copy,
            // so bytes only the durable origin holds can be fetched.
            |object| granted(object, &copies),
            |object| broker.byte_source(object, ReadKind::Guest),
        )?;
        let pager = |source| RemoteError::Pager {
            source,
            location: snafu::location!(),
        };
        let window = |first: u32, last: u32| {
            let window = opened.chain.window(first as usize, last as usize);
            window.map_err(pager)
        };
        let mut above = None;
        let (kind, chain) = match presents {
            Presents::Part(part) => (DeviceKind::Part, window(part.first, part.last)?),
            Presents::Below(first) => {
                let newest = opened.chain.generations().end.saturating_sub(1);
                above = opened.chain.window(first as usize, newest).ok();
                (DeviceKind::Whole, window(0, first.saturating_sub(1))?)
            }
            Presents::Whole => (DeviceKind::Whole, opened.chain),
        };
        let part_map = match kind {
            DeviceKind::Part => Some(Arc::new(part_map(&chain)?)),
            DeviceKind::Whole => None,
        };
        // A pager's take-over plays nothing back, and neither does a device taken back, whose
        // specification says so.
        let plays_back = spec.take_over.is_none();
        let plan = playback::plan(spec, &opened.document, &chain, above.as_ref(), plays_back);
        let order = playback::order(spec, &opened.document);
        let source: Arc<DeviceSource<BrokerObject>> =
            Arc::new(DeviceSource::new(kind, chain, opened.readers).map_err(pager)?);
        if source.is_empty() {
            return Err(RemoteError::refused("a memory device of no page", false));
        }
        let prefault = playback::reads(&plan, source.packed());
        // The fetch starts before the device is up; a device that does not come up drops it.
        // The chain's objects are held from now until the prefault ends: a fill of one waits.
        let hold =
            (!prefault.is_empty()).then(|| broker.engine().settling().hold(source.objects()));
        // The fetch and its warms run on the serving runtime: the device reads' runtime is
        // left to guest reads that wait.
        let fetch = playback::fetch(
            &source,
            Arc::new(broker.clone()),
            &prefault,
            broker.engine().scheduler().settings().background_budget,
            &self.runtime,
        );
        let reads = (kind == DeviceKind::Whole).then(|| {
            let pages = source.len() / agentrun_artifact_format::PAGE_SIZE;
            Arc::new(ReadRecord::behind(pages, &plan))
        });
        // A read the node holds is answered on the ring thread; one that must fetch runs as a
        // task of the device reads' runtime, holding no thread while it waits.
        let waiting = Arc::new(agentrun_pager::WaitingSource::new(
            Arc::clone(&source),
            Arc::new(broker.clone()),
            ReadKind::Guest,
        ));
        let served = reads::MemoryReads::new(
            Arc::clone(&source),
            waiting,
            self.device_reads.clone(),
            (self.rooms.clone(), broker.guest_deadline()),
        );
        let backing: Box<dyn BlockBacking> = match &reads {
            Some(reads) => Box::new(Recorded {
                inner: Box::new(served),
                source: Arc::clone(&source),
                reads: Arc::clone(reads),
            }),
            None => Box::new(served),
        };
        Ok(OpenedGenerations {
            backing,
            reads: reads.map(|record| DeviceReads::Memory {
                record,
                plays_recorded: order == playback::RECORDED,
            }),
            part_map,
            decoded: opened.decoded,
            playback: MemoryPlayback {
                order,
                reads: prefault,
                fetch,
                hold,
            },
        })
    }
}

/// A shared device's specification of what `spec` names, without what the founder alone needs.
fn kept_spec(spec: &RootfsBackingSpec) -> RootfsBackingSpec {
    RootfsBackingSpec {
        image_reads: None,
        ..spec.clone()
    }
}

fn log_founded(
    what: &'static str,
    ctx: &OpenContext,
    founded: &Founded,
    opened: std::time::Duration,
    all: std::time::Duration,
) {
    tracing::debug!(
        backing = ctx.backing,
        device = founded.device.dev_id(),
        open_ms = opened.as_millis() as u64,
        bring_ms = all.saturating_sub(opened).as_millis() as u64,
        traded = ctx.place.traded(),
        "a {what} device was founded"
    );
}

/// What a memory device serves, and what is read of it ahead of its guest.
struct OpenedGenerations {
    backing: Box<dyn BlockBacking>,
    reads: Option<DeviceReads>,
    part_map: Option<Arc<agentrun_cow::OwnershipMap>>,
    /// Every generation of its chain, those the device does not present among them.
    decoded: Vec<DecodedGeneration>,
    playback: MemoryPlayback,
}

/// The device ranges that a playback reads, the fetch of their bytes, and the objects it holds.
struct MemoryPlayback {
    order: &'static str,
    reads: Vec<std::ops::Range<u64>>,
    fetch: Option<PlaybackFetch>,
    hold: Option<SettlingHold>,
}

fn shape_of(device: &crate::records::backing::MemoryDeviceSpec) -> Result<DeviceShape> {
    let shape = DeviceShape {
        queues: device.queues,
        queue_depth: device.queue_depth,
        max_io_bytes: device.max_io_bytes,
    };
    shape.validate().map_err(|source| RemoteError::Device {
        source,
        location: snafu::location!(),
    })?;
    Ok(shape)
}

impl<P: DevicePlane + 'static> BackingDriver for DeviceDriver<P> {
    fn device_room_low(&self) -> bool {
        self.plane.room_low()
    }

    fn is_lost(&self) -> bool {
        self.plane.is_lost()
    }

    fn open_memory(
        &self,
        spec: &MemoryBackingSpec,
        ctx: OpenContext,
    ) -> Result<Box<dyn ServedBacking>> {
        let Some(device) = &spec.device else {
            return Err(RemoteError::refused(
                "the userfaultfd pager is off: a memory backing needs a memory device",
                false,
            ));
        };
        if let Some(devices) = &ctx.resume {
            let enter = |name: &String| self.memory.enter(name, Self::member(&ctx));
            let part = devices.device.as_ref().map(enter).transpose()?;
            let base = devices.base.as_ref().map(enter).transpose()?;
            return match (part, base) {
                (Some(part), Some(base)) => Ok(Box::new(shared::Paired { part, base })),
                (Some(device), None) => Ok(Box::new(device)),
                (None, _) => Err(RemoteError::refused("its records name no device", false)),
            };
        }
        let shape = shape_of(device)?;
        // A start of a set of generations a presented device serves joins it.
        let document = MemoryChainDocument::decode(spec.manifest.as_bytes()).map_err(|error| {
            RemoteError::refused(format!("the memory chain does not decode: {error}"), false)
        })?;
        let key = shared::device_key(&document, device.part.as_ref(), shape);
        let presents = match &device.part {
            Some(part) => Presents::Part(part),
            None => Presents::Whole,
        };
        // A part over no base the opener maps presents its base too: the generations below the
        // part as a whole chain of their own, joined first, which every part above them shares.
        let below = device
            .part
            .as_ref()
            .filter(|part| part.first > 0 && device.base.is_none())
            .map(|part| part.first);
        let below = below.map(|first| {
            let key = shared::below_key(&document, first, shape);
            (key, Presents::Below(first))
        });
        // A device that another open founds now is waited for holding no thread.
        self.memory.not_founding(&key)?;
        if let Some((below, _)) = &below {
            self.memory.not_founding(below)?;
        }
        // What the base's opening decoded of the part is there for the part's.
        let mut kept = Vec::new();
        let base = below
            .map(|below| self.join_memory(spec, below, shape, &ctx, &mut kept))
            .transpose()?;
        let part = self.join_memory(spec, (key, presents), shape, &ctx, &mut kept)?;
        Ok(match base {
            Some(base) => Box::new(shared::Paired { part, base }),
            None => Box::new(part),
        })
    }

    fn open_rootfs(
        &self,
        spec: &RootfsBackingSpec,
        ctx: OpenContext,
    ) -> Result<Box<dyn ServedBacking>> {
        if spec.manifest.is_empty() && spec.lowers.is_empty() {
            return Err(RemoteError::refused(
                "a root backing of no disk and no image",
                false,
            ));
        }
        let has_disk = !spec.manifest.is_empty();
        if let Some(devices) = &ctx.resume {
            if devices.device.is_some() != has_disk || devices.images.len() != spec.lowers.len() {
                return Err(RemoteError::refused(
                    "its records do not name a device for its disk and each of its images",
                    false,
                ));
            }
            let mut lowers = images::Lowers::new(ctx.records.clone());
            for name in &devices.images {
                let device = self.images.enter(name, Self::member(&ctx))?;
                lowers.devices.push(images::LowerDevice {
                    device,
                    reads: None,
                });
            }
            let enter = |name: &String| self.disks.enter(name, Self::member(&ctx));
            return Ok(Box::new(DeviceBacking {
                base: devices.device.as_ref().map(enter).transpose()?,
                liveness: ctx.liveness,
                lowers,
            }));
        }
        // An open asks after its disk base and each shared image before it joins any.
        if has_disk {
            self.disks.not_founding(&self.base_key(spec))?;
        }
        for lower in spec.lowers.iter().filter(|lower| shares(lower)) {
            let key = images::image_key(&lower.manifest, spec.read_admission.as_ref());
            self.images.not_founding(&key)?;
        }
        let broker = self.disk_broker(spec)?;
        // A backing of the images alone presents no root device: its first image stands in its
        // place, which its owner names and its answer's descriptor opens.
        let (lowers, mut played) = self.serve_lowers(spec, &broker, &ctx)?;
        let mut base = None;
        if has_disk {
            let (disk, plays) = self.join_disk(spec, &broker, &ctx)?;
            // A disk's own blocks are few beside its images': they go first.
            if let Some(plays) = plays {
                played.insert(0, plays);
            }
            base = Some(disk);
        }
        self.play_back(spec, &broker, ctx.backing, played);
        Ok(Box::new(DeviceBacking {
            base,
            liveness: ctx.liveness,
            lowers,
        }))
    }

    fn device_recovery(&self) -> Option<agentrun_node_channel::remote::v1::DeviceRecovery> {
        Some(self.plane.recovery())
    }

    fn failures(&self) -> Option<Arc<tokio::sync::Notify>> {
        Some(Arc::clone(&self.failures))
    }

    fn check_devices(&self) {
        self.generations.sweep();
        let is_full = self.plane.room_low();
        let mut idle = 0;
        for devices in self.kinds() {
            devices.check();
            if is_full {
                devices.end_all_idle();
            }
            idle += devices.idle();
        }
        METRICS
            .idle_devices
            .set(i64::try_from(idle).unwrap_or(i64::MAX));
        for (kind, devices) in [
            (WaitingKind::Memory, &self.memory),
            (WaitingKind::Disk, &self.disks),
            (WaitingKind::Image, &self.images),
        ] {
            let answered = devices.answered_since();
            METRICS.device_requests_total.with(kind).add(answered);
        }
    }

    fn release_idle(&self) -> u64 {
        let deadline = std::time::Instant::now() + shared::CLOSE_DEVICES;
        let kinds = self.kinds().into_iter();
        let ends: Vec<_> = kinds.flat_map(SharedDevices::end_all_idle).collect();
        let gone = ends.iter().filter(|end| end.wait(deadline).is_ok());
        gone.count() as u64
    }

    /// Takes every device that a gone process left in hand, then takes them back on threads of
    /// their own.
    fn begin_reopen(self: Arc<Self>) {
        for devices in self.kinds() {
            devices.begin_reopen();
        }
        let mut queue = VecDeque::new();
        let due = std::time::Instant::now();
        for devices in self.kinds() {
            for (name, record) in devices.left() {
                match self.plane.stands(&record) {
                    Stands::Yes(left) => {
                        let is_unfinished = left.unfinished();
                        let refuse = |spec: &SharedSpec| self.refuses(spec, is_unfinished);
                        let entered = devices.enter_left(&name, &record, left, refuse);
                        queue.extend(entered.map(|left| Taking {
                            devices: Arc::clone(devices),
                            left,
                            due,
                            wait: RECOVERY_AGAIN,
                        }));
                    }
                    Stands::No => devices.is_gone(&name),
                    Stands::Unknown(reason) => {
                        tracing::warn!(
                            name,
                            dev_id = record.device_id,
                            reason,
                            "it is not known whether a gone process's device stands; it is left alone"
                        );
                    }
                }
            }
        }
        let threads = queue.len().min(RECOVERY_THREADS);
        let queue = Arc::new(Mutex::new(queue));
        for _ in 0..threads {
            let (driver, queue) = (Arc::clone(&self), Arc::clone(&queue));
            let spawned = std::thread::Builder::new()
                .name("device-recovery".to_owned())
                .spawn(move || driver.take_all_back(&queue));
            if let Err(error) = spawned {
                // Where no thread could be had the devices end at their deadline.
                tracing::warn!(%error, "a thread that takes devices back cannot start");
            }
        }
    }

    fn end_reopen(&self, members_unknown: bool) {
        for devices in self.kinds() {
            devices.end_reopen(members_unknown);
        }
        self.plane.reopened();
    }

    fn stopping(&self) {
        for devices in self.kinds() {
            devices.stopping();
        }
    }

    fn leave_devices(&self) {
        for devices in self.kinds() {
            devices.leave_devices();
        }
    }
}

impl<P: DevicePlane> DeviceDriver<P> {
    /// Why the device of `spec` is not taken back; none where it is.
    fn refuses(&self, spec: &SharedSpec, is_unfinished: bool) -> Option<&'static str> {
        use agentrun_node_channel::remote::v1::DeviceRecovery;
        if is_unfinished {
            return Some("an earlier process had begun to take the device back, or to stop it");
        }
        if self.plane.recovery() != DeviceRecovery::ReattachWorker {
            return Some("this host's driver gives no device to another process");
        }
        let records = matches!(&spec.source, SharedSource::Image { spec }
            if spec.lowers.iter().any(|lower| lower.recording));
        records.then_some("the first reads of a recording device are lost with its process")
    }

    fn take_all_back(&self, queue: &Mutex<VecDeque<Taking>>) {
        loop {
            // The one due first; of those due together, the one that stands first.
            let next = {
                let mut queue = queue.lock();
                let first = (0..queue.len()).min_by_key(|at| queue[*at].due);
                first.and_then(|at| queue.remove(at))
            };
            let Some(mut taking) = next else {
                return;
            };
            std::thread::sleep((taking.due).saturating_duration_since(std::time::Instant::now()));
            if !self.take_back(&taking) {
                taking.due = std::time::Instant::now() + taking.wait;
                taking.wait = (taking.wait * 2).min(RECOVERY_AGAIN_MOST);
                queue.lock().push_back(taking);
            }
        }
    }

    /// Whether the device of `taking` is through; one that is not is tried again.
    fn take_back(&self, taking: &Taking) -> bool {
        let Taking {
            devices,
            left,
            wait,
            ..
        } = taking;
        let began = std::time::Instant::now();
        let is_through = devices.take_back(
            left,
            *wait,
            |served| self.open_again(&left.spec, served),
            || self.plane.settled(&left.record),
        );
        tracing::debug!(
            name = left.name,
            device = left.record.device_id,
            took_ms = began.elapsed().as_millis() as u64,
            standing = ?devices.standing(&left.name),
            "a recovery of a shared device ended"
        );
        is_through
    }

    /// Opens what the device of `spec` serves, for the process that takes it back.
    fn open_again(&self, spec: &SharedSpec, served: Arc<Served>) -> Result<TakeBack> {
        let (backing, reads, part_map, read_ahead) = match &spec.source {
            SharedSource::Memory { spec, below } => {
                let part = spec.device.as_ref().and_then(|device| device.part.as_ref());
                let presents = match (below, part) {
                    (Some(first), _) => Presents::Below(*first),
                    (None, Some(part)) => Presents::Part(part),
                    (None, None) => Presents::Whole,
                };
                let opened = self.open_generations(spec, presents)?;
                let read_ahead = (self.memory_read_ahead_sectors(), self.runtime.clone());
                (
                    opened.backing,
                    opened.reads,
                    opened.part_map,
                    Some(read_ahead),
                )
            }
            SharedSource::Disk { spec } => {
                let (_, backing, reads) = self.open_base(spec, &self.disk_broker(spec)?)?;
                (backing, Some(reads), None, None)
            }
            SharedSource::Image { spec } => {
                let lower = spec.lowers.first().ok_or_else(|| {
                    RemoteError::refused("an image device's records name no image", false)
                })?;
                let (_, backing) = self.open_image(lower, &self.disk_broker(spec)?)?;
                let read_ahead = (self.image_read_ahead_sectors(), self.runtime.clone());
                (backing, None, None, Some(read_ahead))
            }
        };
        Ok(TakeBack {
            backing: Box::new(Counted::new(backing, served, spec.founder)),
            reads,
            part_map,
            read_ahead,
        })
    }
}

/// What a memory device presents of its chain.
#[derive(Clone, Copy, Debug)]
enum Presents<'a> {
    /// Every generation.
    Whole,
    /// A part's generations, packed.
    Part(&'a DevicePart),
    /// The generations below a part's first, as a whole chain of their own.
    Below(u32),
}

/// The map of the part `part`, a chain seen through the part's generations: each page they own,
/// data or zero.
fn part_map(part: &agentrun_pager::GenerationChain) -> Result<agentrun_cow::OwnershipMap> {
    let refused = |error: agentrun_cow::FormatError| {
        RemoteError::refused(format!("a part's map: {error}"), false)
    };
    let mut map = agentrun_cow::OwnershipMap::new(part.bytes()).map_err(refused)?;
    let mut page = 0;
    while page < part.pages() {
        let (source, n) = part.run_from(page, u64::MAX);
        let ownership = match source {
            agentrun_pager::PageSource::Unowned => None,
            agentrun_pager::PageSource::Zero { .. } => Some(agentrun_cow::Ownership::Zero),
            agentrun_pager::PageSource::Data { .. } => Some(agentrun_cow::Ownership::Data),
        };
        if let Some(ownership) = ownership {
            map.set_range(page..page + n, ownership).map_err(refused)?;
        }
        page += n.max(1);
    }
    Ok(map)
}

/// A backing served by its membership of its disk chain's shared base, and by one device for
/// each of its lower images. A device that fails ends every member of it.
#[derive(Debug)]
pub struct DeviceBacking {
    /// Its membership of the shared base of its disk, where it serves a disk.
    base: Option<Membership>,
    liveness: Arc<Liveness>,
    /// Its lower images' devices, in attach order.
    lowers: images::Lowers,
}

impl DeviceBacking {
    /// The device its owner names: the base, or its first image's where it serves the images
    /// alone.
    fn presented(&self) -> Option<&Membership> {
        let first = || self.lowers.devices.first().map(|lower| &lower.device);
        self.base.as_ref().or_else(first)
    }

    fn memberships(&self) -> impl Iterator<Item = &Membership> {
        let lowers = self.lowers.devices.iter().map(|lower| &lower.device);
        self.base.iter().chain(lowers)
    }
}

impl ServedBacking for DeviceBacking {
    fn device(&self) -> Option<PresentedDevice> {
        self.memberships().for_each(Membership::check);
        self.presented().and_then(ServedBacking::device)
    }

    fn lowers(&self) -> Vec<(u32, PathBuf)> {
        let devices = self.lowers.devices.iter().map(|lower| &lower.device);
        devices
            .map(|device| (device.record().device_id, device.block_path().to_owned()))
            .collect()
    }

    fn devices(&self) -> BackingDevices {
        let name = |device: &Membership| device.name().to_owned();
        let images = self.lowers.devices.iter();
        BackingDevices {
            device: self.base.as_ref().map(name),
            images: images.map(|lower| name(&lower.device)).collect(),
            ..BackingDevices::default()
        }
    }

    fn descriptor(&self) -> Result<Option<BlockFile>> {
        self.presented().map(Membership::open_block).transpose()
    }

    fn expect_vmm(&self, _vmm: ExpectedVmm) -> Result<()> {
        Ok(())
    }

    /// Publishes each recording image's read record, and the base's as `worker.reads` where this
    /// backing founded it.
    fn flush_reads(&self) -> Result<()> {
        self.lowers.flush()?;
        self.base
            .as_ref()
            .map_or(Ok(()), ServedBacking::flush_reads)
    }

    /// Each device once: two images of one shared device are judged as one.
    fn progress(&self) -> Vec<agentrun_node_channel::remote::v1::DeviceProgress> {
        let mut devices: Vec<_> = self.memberships().map(Membership::answered).collect();
        devices.sort_by_key(|device| (device.device_id, device.disk_sequence));
        devices.dedup();
        devices
    }

    fn close(self: Box<Self>) -> Result<()> {
        self.liveness.end();
        let lowers = self.lowers.devices.into_iter().map(|lower| lower.device);
        shared::close_all(self.base.into_iter().chain(lowers).collect())
    }

    fn leave(self: Box<Self>) {
        // Its memberships leave as they are dropped.
        self.liveness.end();
    }
}

#[cfg(test)]
#[path = "mod.test.rs"]
mod tests;
