//! The device backings' driver: a root backing serves its disk chain as one read-only block
//! device, and a memory backing its memory chain as a memory device; each device is brought up
//! by a [`DevicePlane`] (ublk on Linux, a fake in tests), and a replacement process takes a
//! started device back by the plane's recovery. The userfaultfd pager is built off by default
//! and no plan takes it, so a memory backing without a device is refused here.
//!
//! The bytes a device serves are read through a range broker over the process's sources: the
//! hydration store, the sparse cache, the durable origin and the peers. Every request the
//! device answers moves its backing's liveness count. A memory device of a whole chain keeps a
//! read record of its guests' first reads, which its founder's flush publishes as `pager.reads`.
//!
//! A root backing's disk is served by the node's shared base of its chain ([`disks`]): one device
//! for each chain and shape, which every execution over the chain joins. The base keeps a record
//! of its disk's blocks, in units of the disk's logical block and at least 4 KiB, which its
//! founder's flush publishes as `worker.reads`, at most a disk chain's prefetch bound of runs.
//!
//! A root backing serves each of its lower images as a read-only device of its own beside the
//! root device ([`images`]): the node's shared device of the image, or one of the backing's own
//! where it records the guest's first reads of the image or reads the image's decoded file. A
//! backing of the images alone (an empty manifest) presents no root device: its first image
//! stands in its place.

pub mod ahead;
pub mod disks;
pub mod images;
pub mod playback;
pub mod read_ahead;
pub mod reads;
pub mod shared;
pub mod stock;
#[cfg(target_os = "linux")]
pub mod ublk;

use std::fmt;
use std::os::fd::OwnedFd;
use std::path::PathBuf;
use std::sync::Arc;

use agentrun_artifact_format::ObjectName;
use agentrun_error::BoxError;
use agentrun_identity::CopyId;
use agentrun_layer_codec::ByteSource;
use agentrun_pager::{DeviceKind, DeviceSource, ReadRecord};
use agentrun_remote_reads::{
    BrokerConfig, BrokerKind, BrokerObject, BrokerSettings, CompleteDirectory, CompleteObjects,
    Naming, ObjectRef, RangeBroker, ReadKind, RequestClass,
};
use agentrun_ublk::{BlockBacking, DeviceShape};
use snafu::ResultExt;
use tokio::runtime::Handle;

use crate::backing::{
    BackingDriver, BackingEvents, ExpectedVmm, Liveness, OpenContext, PresentedDevice,
    ServedBacking,
};
use crate::chains::{ChainBacking, WaitingReads, Wanted, open_disk_kept_with, open_memory_with};
use crate::error::{ReadSnafu, RemoteError, Result};
use crate::fill::FillSources;
use crate::records::RecordVersion;
use crate::records::backing::{
    DeviceRecord, DeviceShapeRecord, Grant, MemoryBackingSpec, RootfsBackingSpec,
};

/// A device a plane brought up or took back.
pub trait PlaneDevice: Send + Sync + fmt::Debug {
    /// The device's ID.
    fn dev_id(&self) -> u32;

    /// Its block device.
    fn block_path(&self) -> PathBuf;

    /// Whether a queue failed or a read panicked.
    fn failed(&self) -> bool;

    /// Requests it holds unanswered.
    fn in_flight(&self) -> u64;

    /// Opens its block device for the control process.
    fn open_block(&self) -> Result<OwnedFd>;

    /// Gives the device the read-ahead of `sectors` 512-byte sectors on an open it keeps until
    /// it stops, set again at each of `again` on a task of `runtime`; answers whether it was
    /// set. A plane that serves no block device sets none.
    fn give_read_ahead(
        &self,
        sectors: u64,
        again: &'static [std::time::Duration],
        runtime: &Handle,
    ) -> bool {
        let _ = (sectors, again, runtime);
        false
    }

    /// Takes the device down: stop while every queue serves, join, delete. Blocking.
    fn take_down(self: Box<Self>) -> Result<()>;

    /// Leaves the device started for the next process. Blocking.
    fn leave(self: Box<Self>);
}

/// What brings devices up and takes them back.
pub trait DevicePlane: Send + Sync + fmt::Debug {
    /// The mark this process adds its devices under.
    fn mark(&self) -> u64;

    /// Adds and starts a device of `shape` presenting `size` read-only bytes of `backing`.
    /// Blocking.
    fn bring_up(
        &self,
        shape: DeviceShape,
        size: u64,
        backing: Box<dyn BlockBacking>,
    ) -> Result<Box<dyn PlaneDevice>>;

    /// Takes the started device `record` names back in this process, serving `backing`; a
    /// failed recovery leaves the device quiesced, never deleted. Blocking.
    fn recover(
        &self,
        record: &DeviceRecord,
        backing: Box<dyn BlockBacking>,
    ) -> Result<Box<dyn PlaneDevice>>;

    /// What a device does when its server dies.
    fn recovery(&self) -> agentrun_node_channel::remote::v1::DeviceRecovery;

    /// The device stock the plane's starts take from, if it keeps one.
    fn stock(&self) -> Option<Arc<dyn crate::service::StockRelease>> {
        None
    }
}

/// A backing that moves its unit's liveness count with every request it answers, and counts and
/// logs every read it fails, whichever path answered it (the device answers them `EIO`, which a
/// guest mapping meets as a fault).
struct Counted {
    inner: Box<dyn BlockBacking>,
    liveness: Arc<Liveness>,
    backing: u64,
    failed: Arc<std::sync::atomic::AtomicU64>,
}

impl Counted {
    fn new(inner: Box<dyn BlockBacking>, liveness: Arc<Liveness>, backing: u64) -> Self {
        Counted {
            inner,
            liveness,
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
            Ok(()) => self.liveness.add(1),
            Err(error) => self.failed_read(offset, buf.len(), error),
        }
        read
    }

    fn read_now(&self, offset: u64, buf: &mut [u8]) -> std::result::Result<bool, BoxError> {
        let read = self.inner.read_now(offset, buf);
        match &read {
            Ok(true) => self.liveness.add(1),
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
        let (liveness, failed, backing) = (
            Arc::clone(&self.liveness),
            Arc::clone(&self.failed),
            self.backing,
        );
        // Counted as it is answered; a read its backing gives back is counted where it is read.
        let done = done.inspect(move |read| match read {
            Ok(()) => liveness.add(1),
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

/// A memory device's backing that records the image pages each read names: as it is read, or
/// as it is handed off; a read its backing gives back is recorded where it is read.
struct Recorded {
    inner: Box<dyn BlockBacking>,
    reads: Arc<ReadRecord>,
}

impl Recorded {
    fn record(&self, offset: u64, length: usize) {
        let page = agentrun_artifact_format::PAGE_SIZE;
        let end = offset.saturating_add(length as u64);
        self.reads
            .record(offset / page, end.div_ceil(page) - offset / page);
    }
}

impl BlockBacking for Recorded {
    fn size(&self) -> u64 {
        self.inner.size()
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> std::result::Result<(), BoxError> {
        self.record(offset, buf.len());
        self.inner.read_at(offset, buf)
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
        let handed = self.inner.read_detached(offset, length, done);
        if matches!(handed, agentrun_ublk::Handed::Started) {
            self.record(offset, length);
        }
        handed
    }
}

/// A root device's backing that records the disk blocks each read names: as it is read, or as
/// it is handed off; a read its backing gives back is recorded where it is read.
struct RecordedDisk {
    inner: Box<dyn BlockBacking>,
    reads: Arc<ReadRecord>,
    block_bytes: u64,
}

impl RecordedDisk {
    fn record(&self, offset: u64, length: usize) {
        let end = offset.saturating_add(length as u64);
        let first = offset / self.block_bytes;
        self.reads
            .record(first, end.div_ceil(self.block_bytes) - first);
    }
}

impl BlockBacking for RecordedDisk {
    fn size(&self) -> u64 {
        self.inner.size()
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> std::result::Result<(), BoxError> {
        self.record(offset, buf.len());
        self.inner.read_at(offset, buf)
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
        let handed = self.inner.read_detached(offset, length, done);
        if matches!(handed, agentrun_ublk::Handed::Started) {
            self.record(offset, length);
        }
        handed
    }
}

/// The unit a root device records its reads in: the disk's logical block, at least 4 KiB.
pub fn read_block_bytes(logical_block_size: u32) -> u64 {
    u64::from(logical_block_size).max(4096)
}

/// The shared image devices a node serves at once, where its settings name no other bound
/// (`remote_block.lower_device.max_devices`).
pub const MAX_IMAGE_DEVICES: usize = 256;

/// How the driver shapes its devices.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DriverSettings {
    /// A root backing's device (`remote_block.device`), and each of its images'.
    pub disk: DeviceShape,
    /// A background read of an object a peer is known to hold leads with the peer
    /// (`remote_read.background_peer_first`).
    pub background_peer_first: bool,
    /// The shared image devices the node serves at once
    /// (`remote_block.lower_device.max_devices`).
    pub max_image_devices: usize,
    /// A memory device's read-ahead in KiB (`remote.memory_read_ahead_kib`; 0 means 128).
    pub memory_read_ahead_kib: u64,
}

impl Default for DriverSettings {
    fn default() -> Self {
        DriverSettings {
            disk: DeviceShape::DEFAULT,
            background_peer_first: false,
            max_image_devices: MAX_IMAGE_DEVICES,
            memory_read_ahead_kib: 128,
        }
    }
}

/// Device backings over a plane.
pub struct DeviceDriver<P> {
    plane: P,
    sources: FillSources,
    complete: Vec<PathBuf>,
    settings: DriverSettings,
    runtime: Handle,
    shared: Arc<shared::SharedDevices>,
    /// The node's shared image devices, keyed by [`images::image_key`].
    images: Arc<shared::SharedDevices>,
    /// The node's shared disk bases, keyed by [`disks::disk_key`].
    disks: Arc<shared::SharedDevices>,
    peers: Option<Arc<crate::peer::PeerClient>>,
    /// The node's prefault reads: a pool of `remote.prefault_threads_node` threads.
    prefault: Arc<agentrun_pager::PrefaultPool>,
    /// Where a device's guest reads that must fetch run, and nothing else: no playback fetch,
    /// warm, read-ahead setting or other background work is spawned on it, so a guest's read
    /// that waits never queues behind them.
    device_reads: Handle,
    /// The bytes those reads hold at once, shared by every device of the process.
    room: agentrun_remote_reads::ByteRoom,
    /// The process's decoded block cache, where it keeps one.
    decoded: Option<Arc<dyn agentrun_layer_codec::DecodedBlocks>>,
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
fn layer_objects(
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
fn shares(lower: &crate::records::backing::LowerSpec) -> bool {
    !lower.recording && lower.decoded.is_none()
}

/// The chain document of an image, from its canonical text.
fn image_document(manifest: &str) -> Result<agentrun_artifact_format::DiskChainDocument> {
    agentrun_artifact_format::DiskChainDocument::decode(manifest.as_bytes())
        .map(|document| document.into_parts().0)
        .map_err(|error| {
            RemoteError::refused(format!("an image's chain does not decode: {error}"), false)
        })
}

impl<P: DevicePlane> DeviceDriver<P> {
    /// A driver bringing devices up on `plane`, reading through `sources` and the complete
    /// stores `complete`; brokers run on `runtime`.
    pub fn new(
        plane: P,
        sources: FillSources,
        complete: Vec<PathBuf>,
        settings: DriverSettings,
        runtime: Handle,
        device_reads: Handle,
    ) -> Self {
        DeviceDriver {
            plane,
            sources,
            complete,
            settings,
            runtime,
            shared: Arc::new(shared::SharedDevices::default()),
            images: Arc::new(shared::SharedDevices::default()),
            disks: Arc::new(shared::SharedDevices::default()),
            peers: None,
            prefault: agentrun_pager::PrefaultPool::new(
                agentrun_pager::NODE_PREFAULT_READS,
                agentrun_pager::POOL_IDLE,
            ),
            device_reads,
            room: reads::detached_room(),
            decoded: None,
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
    /// local sources and its origins.
    pub fn with_peers(mut self, client: Arc<crate::peer::PeerClient>) -> Self {
        self.peers = Some(client);
        self
    }

    /// The plane.
    pub fn plane(&self) -> &P {
        &self.plane
    }

    /// The shared memory devices.
    pub fn shared(&self) -> &Arc<shared::SharedDevices> {
        &self.shared
    }

    /// The shared image devices.
    pub fn image_devices(&self) -> &Arc<shared::SharedDevices> {
        &self.images
    }

    /// The shared disk bases.
    pub fn disk_bases(&self) -> &Arc<shared::SharedDevices> {
        &self.disks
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
            .map(|dir| {
                Arc::new(CompleteDirectory::new(dir, Naming::Name)) as Arc<dyn CompleteObjects>
            })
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
                    background_peer_first: self.settings.background_peer_first,
                    ..BrokerSettings::default()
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

    /// Joins the node's shared base of the disk chain `spec` names, or founds it: only the
    /// founder opens the chain, under its grants and tenant, records the base's reads in units of
    /// the disk's logical block, and brings the device up (or takes back the one `ctx` resumes).
    /// A replacement's first reopen takes the base back by its record and later reopens join it.
    fn join_disk(
        &self,
        spec: &RootfsBackingSpec,
        broker: &RangeBroker,
        ctx: &OpenContext,
    ) -> Result<Box<dyn ServedBacking>> {
        let shape = self.settings.disk;
        let key = disks::disk_key(
            &spec.source,
            &spec.manifest,
            spec.read_admission.as_ref(),
            shape,
        );
        let member = shared::Member {
            backing: ctx.backing,
            records: ctx.records.clone(),
            events: ctx.events.clone(),
            liveness: Arc::clone(&ctx.liveness),
            place: ctx.place.clone(),
            first: ctx.resume.is_none(),
        };
        let mut founded = false;
        let membership = self.disks.found_or_join(
            &key,
            member,
            ctx.resume.as_ref().map(|record| record.device_id),
            || {
                let copies = copies(&spec.grants);
                let began = std::time::Instant::now();
                let (document, reader) = open_disk_kept_with(
                    &spec.manifest,
                    self.decoded.as_ref(),
                    |wanted| read_granted_at_once(broker, &copies, wanted),
                    |object| broker.byte_source(granted(object, &copies), ReadKind::Guest),
                )?;
                let opened = began.elapsed();
                let waiting = self.waiting_reads(
                    broker,
                    layer_objects(&document, &copies),
                    crate::metrics::WaitingKind::Disk,
                );
                let backing = ChainBacking::waiting(reader, waiting);
                let block_bytes = read_block_bytes(document.logical_block_size);
                let record = Arc::new(ReadRecord::new(backing.size().div_ceil(block_bytes)));
                let recorded: Box<dyn BlockBacking> = Box::new(RecordedDisk {
                    inner: Box::new(backing),
                    reads: Arc::clone(&record),
                    block_bytes,
                });
                let (device, device_record) = self.bring(recorded, shape, ctx)?;
                founded = true;
                tracing::debug!(
                    backing = ctx.backing,
                    device = device_record.device_id,
                    open_ms = opened.as_millis() as u64,
                    bring_ms = began.elapsed().saturating_sub(opened).as_millis() as u64,
                    traded = ctx.place.traded(),
                    "a disk device was founded"
                );
                Ok(shared::Founded {
                    device,
                    record: device_record,
                    reads: Some(shared::DeviceReads::Disk {
                        record,
                        block_bytes,
                    }),
                    part_map: None,
                })
            },
        )?;
        tracing::debug!(
            backing = ctx.backing,
            key,
            founded,
            "a disk is served by the node's shared base of its chain"
        );
        Ok(membership)
    }

    /// Serves each lower image `spec` names, in attach order, reading through `broker`: a shared
    /// image joins or founds the node's device of its image, any other gets a device of its own.
    /// A replacement takes each back by the record `ctx` names for it. Starts the playback of the
    /// devices this open founded that record nothing. A device that fails takes those before it
    /// down; an open that would found more shared devices than the node serves at once is
    /// refused, retryable, before it joins any.
    fn serve_lowers(
        &self,
        spec: &RootfsBackingSpec,
        broker: &RangeBroker,
        ctx: &OpenContext,
    ) -> Result<images::Lowers> {
        let mut lowers = images::Lowers {
            devices: Vec::with_capacity(spec.lowers.len()),
            records: ctx.records.clone(),
        };
        if spec.lowers.is_empty() {
            return Ok(lowers);
        }
        let resumed = ctx.resume.is_some();
        if resumed {
            if spec.lowers.iter().any(|lower| lower.recording) {
                return Err(RemoteError::refused(
                    "a recording image device is not taken back",
                    false,
                ));
            }
            if ctx.lowers.len() != spec.lowers.len() {
                return Err(RemoteError::refused(
                    format!(
                        "a root backing of {} images keeps the records of {} devices",
                        spec.lowers.len(),
                        ctx.lowers.len()
                    ),
                    false,
                ));
            }
        } else {
            self.admit_images(spec)?;
        }
        for (index, lower) in spec.lowers.iter().enumerate() {
            match self.serve_lower(spec, lower, broker, ctx, ctx.lowers.get(index)) {
                Ok(device) => lowers.devices.push(device),
                Err(error) => {
                    if let Err(down) = lowers.take_down() {
                        tracing::warn!(backing = ctx.backing, %down, "an image device was not taken down");
                    }
                    return Err(error);
                }
            }
        }
        let mut played = Vec::new();
        for (index, lower) in lowers.devices.iter().enumerate() {
            if !lower.plays {
                continue;
            }
            match lower.device.open_block() {
                Ok(block) => played.push(images::Played {
                    index,
                    image: lower.image,
                    document: lower.document.clone(),
                    device: Arc::new(std::fs::File::from(block)),
                }),
                Err(error) => {
                    tracing::warn!(backing = ctx.backing, image = index, %error, "an image device is not played back");
                }
            }
        }
        images::start_playback(
            ctx.backing,
            broker.clone(),
            spec.image_reads.clone(),
            spec.lowers
                .iter()
                .flat_map(|lower| copies(&lower.grants))
                .chain(copies(&spec.grants))
                .collect(),
            played,
            self.settings.disk,
            Arc::clone(&self.prefault),
        );
        Ok(lowers)
    }

    /// Refuses, retryable, an open whose shared images would found more devices than the node
    /// serves at once: the images no presented device serves, each counted once.
    fn admit_images(&self, spec: &RootfsBackingSpec) -> Result<()> {
        let mut founding: Vec<String> = spec
            .lowers
            .iter()
            .filter(|lower| shares(lower))
            .map(|lower| images::image_key(&lower.manifest, spec.read_admission.as_ref()))
            .filter(|key| self.images.presented(key).is_none())
            .collect();
        founding.sort();
        founding.dedup();
        let standing = self.images.standing().len();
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

    /// Serves one lower image as a read-only device: the node's shared device of the image where
    /// it shares one, else a device of its own reading its decoded file where the spec names one,
    /// else its chain; recording its reads where the spec asks. A replacement takes the device
    /// `resume` names back.
    fn serve_lower(
        &self,
        spec: &RootfsBackingSpec,
        lower: &crate::records::backing::LowerSpec,
        broker: &RangeBroker,
        ctx: &OpenContext,
        resume: Option<&DeviceRecord>,
    ) -> Result<images::LowerDevice> {
        let image = agentrun_identity::ChainIdentity::of_bytes(lower.manifest.as_bytes());
        if shares(lower) {
            return self.join_image(spec, lower, broker, ctx, resume, image);
        }
        let copies = copies(&lower.grants);
        // A decoded image is read whole from its file: its chain's layers are never opened.
        let (document, backing): (_, Box<dyn BlockBacking>) = match &lower.decoded {
            Some(path) => {
                let document = image_document(&lower.manifest)?;
                let held = images::HeldImage::open(path, document.virtual_size)?;
                (document, Box::new(held))
            }
            None => {
                let (document, reader) = open_disk_kept_with(
                    &lower.manifest,
                    self.decoded.as_ref(),
                    |wanted| read_granted_at_once(broker, &copies, wanted),
                    |object| broker.byte_source(granted(object, &copies), ReadKind::Guest),
                )?;
                let waiting = self.waiting_reads(
                    broker,
                    layer_objects(&document, &copies),
                    crate::metrics::WaitingKind::Image,
                );
                (document, Box::new(ChainBacking::waiting(reader, waiting)))
            }
        };
        let block_bytes = read_block_bytes(document.logical_block_size);
        let size = backing.size();
        let reads = lower.recording.then(|| images::ImageRecordOf {
            record: Arc::new(ReadRecord::new(size.div_ceil(block_bytes))),
            block_bytes,
        });
        let backing: Box<dyn BlockBacking> = match &reads {
            Some(reads) => Box::new(RecordedDisk {
                inner: backing,
                reads: Arc::clone(&reads.record),
                block_bytes,
            }),
            None => backing,
        };
        let (device, record) = self.bring_image(backing, ctx, resume)?;
        let plays = reads.is_none() && resume.is_none();
        Ok(images::LowerDevice {
            device: images::ImageDevice::Own(device),
            record,
            image,
            document,
            reads,
            plays,
        })
    }

    /// Joins the node's shared device of the image `lower` names, or founds it under this open's
    /// grants and tenant; a replacement joins the device `resume` names, or takes it back.
    fn join_image(
        &self,
        spec: &RootfsBackingSpec,
        lower: &crate::records::backing::LowerSpec,
        broker: &RangeBroker,
        ctx: &OpenContext,
        resume: Option<&DeviceRecord>,
        image: agentrun_identity::ChainIdentity,
    ) -> Result<images::LowerDevice> {
        let key = images::image_key(&lower.manifest, spec.read_admission.as_ref());
        let member = shared::Member {
            backing: ctx.backing,
            records: ctx.records.clone(),
            events: ctx.events.clone(),
            liveness: Arc::clone(&ctx.liveness),
            place: ctx.place.clone(),
            first: ctx.resume.is_none(),
        };
        let mut founded = None;
        let membership = self.images.found_or_join(
            &key,
            member,
            resume.map(|record| record.device_id),
            || {
                let copies = copies(&lower.grants);
                let (document, reader) = open_disk_kept_with(
                    &lower.manifest,
                    self.decoded.as_ref(),
                    |wanted| read_granted_at_once(broker, &copies, wanted),
                    |object| broker.byte_source(granted(object, &copies), ReadKind::Guest),
                )?;
                let waiting = self.waiting_reads(
                    broker,
                    layer_objects(&document, &copies),
                    crate::metrics::WaitingKind::Image,
                );
                let (device, record) = self.bring_image(
                    Box::new(ChainBacking::waiting(reader, waiting)),
                    ctx,
                    resume,
                )?;
                founded = Some(document);
                Ok(shared::Founded {
                    device,
                    record,
                    reads: None,
                    part_map: None,
                })
            },
        )?;
        let record = match membership.device() {
            Some(device) => device.record,
            None => {
                let _ = membership.close();
                return Err(RemoteError::refused(
                    "a shared image device presents nothing",
                    true,
                ));
            }
        };
        let plays = founded.is_some() && resume.is_none();
        let document = match founded {
            Some(document) => document,
            None => match image_document(&lower.manifest) {
                Ok(document) => document,
                Err(error) => {
                    let _ = membership.close();
                    return Err(error);
                }
            },
        };
        tracing::debug!(
            backing = ctx.backing,
            key,
            device = record.device_id,
            founded = plays,
            "an image is served by the node's shared device of it"
        );
        Ok(images::LowerDevice {
            device: images::ImageDevice::Shared(membership),
            record,
            image,
            document,
            reads: None,
            plays,
        })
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
            room: self.room.clone(),
            blocking: self.runtime.clone(),
            kind,
        }
    }

    /// Brings an image's device serving `backing` up in the disk's shape, or takes the one
    /// `resume` names back.
    fn bring_image(
        &self,
        backing: Box<dyn BlockBacking>,
        ctx: &OpenContext,
        resume: Option<&DeviceRecord>,
    ) -> Result<(Box<dyn PlaneDevice>, DeviceRecord)> {
        let size = backing.size();
        let counted: Box<dyn BlockBacking> = Box::new(Counted::new(
            backing,
            Arc::clone(&ctx.liveness),
            ctx.backing,
        ));
        match resume {
            Some(record) => {
                if record.size != size {
                    return Err(RemoteError::refused(
                        format!(
                            "image device {} serves {} bytes, not the {size} its chain holds",
                            record.device_id, record.size
                        ),
                        false,
                    ));
                }
                let device = self.plane.recover(record, counted)?;
                Ok((device, record.clone()))
            }
            None => {
                let shape = self.settings.disk;
                let device = self.plane.bring_up(shape, size, counted)?;
                let record = DeviceRecord {
                    version: RecordVersion::CURRENT,
                    device_id: device.dev_id(),
                    shape: DeviceShapeRecord {
                        queues: shape.queues,
                        queue_depth: shape.queue_depth,
                        max_io_bytes: shape.max_io_bytes,
                    },
                    size,
                    mark: self.plane.mark(),
                };
                Ok((device, record))
            }
        }
    }

    /// Brings a device of `shape` serving `backing` up, or takes the one `ctx` resumes back.
    fn bring(
        &self,
        backing: Box<dyn BlockBacking>,
        shape: DeviceShape,
        ctx: &OpenContext,
    ) -> Result<(Box<dyn PlaneDevice>, DeviceRecord)> {
        let size = backing.size();
        let counted: Box<dyn BlockBacking> = Box::new(Counted::new(
            backing,
            Arc::clone(&ctx.liveness),
            ctx.backing,
        ));
        let device = match &ctx.resume {
            Some(record) => {
                if record.size != size {
                    return Err(RemoteError::refused(
                        format!(
                            "device {} serves {} bytes, not the {size} its chain holds",
                            record.device_id, record.size
                        ),
                        false,
                    ));
                }
                self.plane.recover(record, counted)?
            }
            None => self.plane.bring_up(shape, size, counted)?,
        };
        let shape = match &ctx.resume {
            Some(record) => record.shape,
            None => DeviceShapeRecord {
                queues: shape.queues,
                queue_depth: shape.queue_depth,
                max_io_bytes: shape.max_io_bytes,
            },
        };
        let record = DeviceRecord {
            version: RecordVersion::CURRENT,
            device_id: device.dev_id(),
            shape,
            size,
            mark: ctx.resume.as_ref().map_or(self.plane.mark(), |r| r.mark),
        };
        Ok((device, record))
    }
}

impl<P: DevicePlane> BackingDriver for DeviceDriver<P> {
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
        let shape = DeviceShape {
            queues: device.queues,
            queue_depth: device.queue_depth,
            max_io_bytes: device.max_io_bytes,
        };
        shape.validate().map_err(|source| RemoteError::Device {
            source,
            location: snafu::location!(),
        })?;
        // A start of a set of generations a presented device serves joins it.
        let document =
            agentrun_artifact_format::MemoryChainDocument::decode(spec.manifest.as_bytes())
                .map_err(|error| {
                    RemoteError::refused(
                        format!("the memory chain does not decode: {error}"),
                        false,
                    )
                })?;
        let key = shared::device_key(&document, device.part.as_ref(), shape);
        let resumed = ctx.resume.as_ref().map(|record| record.device_id);
        // A first open whose device another open founds now waits for it holding no thread; a
        // reopen waits in place.
        if resumed.is_none() {
            self.shared.not_founding(&key)?;
            if let Some(part) = device.part.as_ref().filter(|part| part.first > 0)
                && device.base.is_none()
            {
                self.shared
                    .not_founding(&shared::below_key(&document, part.first, shape))?;
            }
        }
        let member = shared::Member {
            backing: ctx.backing,
            records: ctx.records.clone(),
            events: ctx.events.clone(),
            liveness: Arc::clone(&ctx.liveness),
            place: ctx.place.clone(),
            first: ctx.resume.is_none(),
        };
        let shared = Arc::clone(&self.shared);
        // A part over no base the opener maps presents its base too: the generations below the
        // part as a whole chain of their own, joined first, which every part above them shares.
        if let Some(part) = device.part.as_ref().filter(|part| part.first > 0)
            && device.base.is_none()
        {
            let below = shared::below_key(&document, part.first, shape);
            let base = shared.found_or_join(&below, member.clone(), None, || {
                self.found_memory(spec, Presents::Below(part.first), shape, &ctx)
            })?;
            let part = match shared.found_or_join(&key, member, resumed, || {
                self.found_memory(spec, Presents::Part(part), shape, &ctx)
            }) {
                Ok(part) => part,
                Err(error) => {
                    if let Err(closed) = base.close() {
                        tracing::warn!(backing = ctx.backing, %closed, "a part's base device was not left");
                    }
                    return Err(error);
                }
            };
            return Ok(Box::new(shared::Paired { part, base }));
        }
        let presents = match &device.part {
            Some(part) => Presents::Part(part),
            None => Presents::Whole,
        };
        shared.found_or_join(&key, member, resumed, || {
            self.found_memory(spec, presents, shape, &ctx)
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
        // A first open asks after its disk base and each shared image before it joins any.
        if ctx.resume.is_none() {
            if !spec.manifest.is_empty() {
                self.disks.not_founding(&disks::disk_key(
                    &spec.source,
                    &spec.manifest,
                    spec.read_admission.as_ref(),
                    self.settings.disk,
                ))?;
            }
            for lower in spec.lowers.iter().filter(|lower| shares(lower)) {
                self.images.not_founding(&images::image_key(
                    &lower.manifest,
                    spec.read_admission.as_ref(),
                ))?;
            }
        }
        let broker = self.broker_for(
            BrokerKind::Disk,
            Some(&spec.source),
            Some(&spec.tenant_id),
            spec.artifact,
        )?;
        let lowers = self.serve_lowers(spec, &broker, &ctx)?;
        // A backing of the images alone presents no root device: its first image stands in its
        // place, which its owner names and its answer's descriptor opens.
        if spec.manifest.is_empty() {
            let record = match lowers.devices.first() {
                Some(first) => first.record.clone(),
                None => {
                    return Err(RemoteError::refused("a root backing of no image", false));
                }
            };
            return Ok(Box::new(DeviceBacking {
                base: None,
                record,
                events: ctx.events,
                liveness: ctx.liveness,
                lowers: Some(lowers),
            }));
        }
        let take_down = |lowers: images::Lowers| {
            if let Err(down) = lowers.take_down() {
                tracing::warn!(backing = ctx.backing, %down, "an image device was not taken down");
            }
        };
        let base = match self.join_disk(spec, &broker, &ctx) {
            Ok(base) => base,
            Err(error) => {
                take_down(lowers);
                return Err(error);
            }
        };
        let Some(presented) = base.device() else {
            if let Err(closed) = base.close() {
                tracing::warn!(backing = ctx.backing, %closed, "a disk base was not left");
            }
            take_down(lowers);
            return Err(RemoteError::refused(
                "a shared disk base presents nothing",
                true,
            ));
        };
        Ok(Box::new(DeviceBacking {
            base: Some(base),
            record: presented.record,
            events: ctx.events,
            liveness: ctx.liveness,
            lowers: Some(lowers),
        }))
    }

    fn device_recovery(&self) -> Option<agentrun_node_channel::remote::v1::DeviceRecovery> {
        Some(self.plane.recovery())
    }

    fn check_devices(&self) {
        self.shared.check();
        self.images.check();
        self.disks.check();
    }
}

impl<P: DevicePlane> DeviceDriver<P> {
    /// Founds the memory device `spec` names: its chain opened under the founder's grants and
    /// tenant, its device brought up (or taken back). A device of the whole chain records its
    /// reads; a part's device pages are not the image's, and it records none.
    fn found_memory(
        &self,
        spec: &MemoryBackingSpec,
        presents: Presents<'_>,
        shape: DeviceShape,
        ctx: &OpenContext,
    ) -> Result<shared::Founded> {
        let broker = self.broker_for(
            BrokerKind::Memory,
            Some(&spec.source),
            Some(&spec.tenant_id),
            spec.artifact,
        )?;
        let copies = copies(&spec.grants);
        let began = std::time::Instant::now();
        let opened = open_memory_with(
            &spec.manifest,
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
        let opened_in = began.elapsed();
        // A replacement that takes the device back, and a pager's take-over, play nothing back.
        let plays_back = ctx.resume.is_none() && spec.take_over.is_none();
        let window = |first: u32, last: u32| {
            opened
                .chain
                .window(first as usize, last as usize)
                .map_err(|source| RemoteError::Pager {
                    source,
                    location: snafu::location!(),
                })
        };
        let (kind, chain) = match presents {
            Presents::Part(part) => (DeviceKind::Part, window(part.first, part.last)?),
            Presents::Below(first) => (DeviceKind::Whole, window(0, first.saturating_sub(1))?),
            Presents::Whole => (DeviceKind::Whole, opened.chain),
        };
        let part_map = match kind {
            DeviceKind::Part => Some(Arc::new(part_map(&chain)?)),
            DeviceKind::Whole => None,
        };
        let plan = playback::plan(spec, &opened.document, &chain, plays_back);
        let order = playback::order(spec, &opened.document);
        let source: Arc<DeviceSource<BrokerObject>> = Arc::new(
            DeviceSource::new(kind, chain, opened.readers).map_err(|source| {
                RemoteError::Pager {
                    source,
                    location: snafu::location!(),
                }
            })?,
        );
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
            Arc::new(ReadRecord::new(
                source.len() / agentrun_artifact_format::PAGE_SIZE,
            ))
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
            self.room.clone(),
        );
        let backing: Box<dyn BlockBacking> = match &reads {
            Some(reads) => Box::new(Recorded {
                inner: Box::new(served),
                reads: Arc::clone(reads),
            }),
            None => Box::new(served),
        };
        let (device, record) = self.bring(backing, shape, ctx)?;
        tracing::debug!(
            backing = ctx.backing,
            device = record.device_id,
            open_ms = opened_in.as_millis() as u64,
            bring_ms = began.elapsed().saturating_sub(opened_in).as_millis() as u64,
            traded = ctx.place.traded(),
            "a memory device was founded"
        );
        // Before any VMM is told of the device, and before the prefault opens it.
        let settings = agentrun_ublk::DeviceSettings {
            memory_read_ahead_kib: self.settings.memory_read_ahead_kib,
            ..agentrun_ublk::DeviceSettings::default()
        };
        // A device taken back by a replacement is set once; one started for this restore is set
        // again, because a host tuning rule may raise a new disk's read-ahead.
        let again: &'static [std::time::Duration] = if ctx.resume.is_some() {
            &[]
        } else {
            &agentrun_ublk::READ_AHEAD_AGAIN
        };
        // Setting read-ahead again is a timed write of the device's queue, not a guest read.
        device.give_read_ahead(settings.memory_read_ahead_sectors(), again, &self.runtime);
        if !prefault.is_empty() {
            match device.open_block() {
                Ok(block) => playback::start(
                    ctx.backing,
                    order,
                    std::fs::File::from(block),
                    prefault,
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
                ),
                Err(error) => {
                    tracing::warn!(backing = ctx.backing, %error, "a memory device is not prefaulted");
                    // Its warms still land in the cache the guest's faults read.
                    if let Some(fetch) = fetch {
                        fetch.detach();
                    }
                }
            }
        }
        Ok(shared::Founded {
            device,
            record,
            reads: reads.map(shared::DeviceReads::Memory),
            part_map,
        })
    }
}

/// What a memory device presents of its chain.
#[derive(Clone, Copy, Debug)]
enum Presents<'a> {
    /// Every generation.
    Whole,
    /// A part's generations, packed.
    Part(&'a crate::records::backing::DevicePart),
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
/// each of its lower images.
#[derive(Debug)]
pub struct DeviceBacking {
    /// Its membership of the shared base of its disk, where it serves a disk: a base that fails
    /// ends every member, and the last member's close deletes it.
    base: Option<Box<dyn ServedBacking>>,
    /// The base's record, or the first image's where it serves the images alone.
    record: DeviceRecord,
    events: BackingEvents,
    liveness: Arc<Liveness>,
    /// Its lower images' devices.
    lowers: Option<images::Lowers>,
}

impl DeviceBacking {
    /// Its first image's device, where it presents no root device.
    fn first_image(&self) -> Option<&images::ImageDevice> {
        self.lowers
            .as_ref()
            .and_then(|lowers| lowers.devices.first())
            .map(|lower| &lower.device)
    }
}

impl ServedBacking for DeviceBacking {
    fn device(&self) -> Option<PresentedDevice> {
        // A look at a failed base ends it, which tells every member.
        let block_device = match &self.base {
            Some(base) => base.device()?.block_device,
            None => self.first_image()?.block_path(),
        };
        let failed = self
            .lowers
            .as_ref()
            .is_some_and(|lowers| lowers.devices.iter().any(|lower| lower.device.failed()));
        if failed {
            self.events.end("the device failed");
        }
        Some(PresentedDevice {
            record: self.record.clone(),
            block_device,
            part_map: None,
            base_device: None,
        })
    }

    fn lowers(&self) -> Vec<(u32, PathBuf)> {
        self.lowers
            .as_ref()
            .map(images::presented)
            .unwrap_or_default()
    }

    fn lower_records(&self) -> Vec<DeviceRecord> {
        self.lowers
            .as_ref()
            .map(images::records)
            .unwrap_or_default()
    }

    fn descriptor(&self) -> Result<Option<OwnedFd>> {
        match (&self.base, self.first_image()) {
            (Some(base), _) => base.descriptor(),
            (None, Some(image)) => image.open_block().map(Some),
            (None, None) => Ok(None),
        }
    }

    fn expect_vmm(&self, _vmm: ExpectedVmm) -> Result<()> {
        Ok(())
    }

    /// Publishes each recording image's read record, and the base's as `worker.reads` where this
    /// backing founded it.
    fn flush_reads(&self) -> Result<()> {
        if let Some(lowers) = &self.lowers {
            lowers.flush()?;
        }
        match &self.base {
            Some(base) => base.flush_reads(),
            None => Ok(()),
        }
    }

    fn in_flight(&self) -> u64 {
        let lowers = self.lowers.as_ref().map_or(0, |lowers| {
            lowers
                .devices
                .iter()
                .map(|lower| lower.device.in_flight())
                .sum()
        });
        let base = self.base.as_ref().map_or(0, |base| base.in_flight());
        base + lowers
    }

    fn close(mut self: Box<Self>) -> Result<()> {
        self.liveness.end();
        let lowers = match self.lowers.take() {
            Some(lowers) => lowers.take_down(),
            None => Ok(()),
        };
        let base = match self.base.take() {
            Some(base) => base.close(),
            None => Ok(()),
        };
        base.and(lowers)
    }

    fn leave(mut self: Box<Self>) {
        self.liveness.end();
        if let Some(lowers) = self.lowers.take() {
            lowers.leave();
        }
        if let Some(base) = self.base.take() {
            base.leave();
        }
    }
}

#[cfg(test)]
#[path = "mod.test.rs"]
mod tests;
