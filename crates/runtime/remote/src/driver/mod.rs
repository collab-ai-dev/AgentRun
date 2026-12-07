//! The device backings' driver: a root backing serves its disk chain as one read-only block
//! device, and a memory backing its memory chain as a memory device; each device is brought up
//! by a [`DevicePlane`] (ublk on Linux, a fake in tests), and a replacement process takes a
//! started device back by the plane's recovery. The userfaultfd pager is built off by default
//! and no plan takes it, so a memory backing without a device is refused here.
//!
//! The bytes a device serves are read through a range broker over the process's sources: the
//! hydration store, the sparse cache, the durable origin and the peers. Every request the
//! device answers moves its backing's liveness count. A memory device of a whole chain keeps a
//! read record of its guests' first reads, which a member's flush publishes as `pager.reads`; a
//! root device keeps one of its disk's blocks, in units of the disk's logical block and at least
//! 4 KiB, which its flush publishes as `worker.reads`, at most a disk chain's prefetch bound of
//! runs.

pub mod playback;
pub mod shared;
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
use agentrun_ublk::{BlockBacking, DeviceShape, SourceBacking};
use snafu::ResultExt;
use tokio::runtime::Handle;

use crate::backing::{
    BackingDriver, BackingEvents, ExpectedVmm, Liveness, OpenContext, PresentedDevice,
    ServedBacking,
};
use crate::chains::{ChainBacking, open_disk, open_memory};
use crate::error::{ReadSnafu, RemoteError, Result};
use crate::fill::FillSources;
use crate::records::backing::{
    DeviceRecord, DeviceShapeRecord, DiskReadRecord, Grant, MemoryBackingSpec, ROOT_READS,
    RootfsBackingSpec,
};
use crate::records::{RecordDir, RecordVersion};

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
}

/// A backing that moves its unit's liveness count with every request it answers, and logs the
/// reads it fails (the device answers them `EIO`, which a guest mapping meets as a fault).
struct Counted {
    inner: Box<dyn BlockBacking>,
    liveness: Arc<Liveness>,
    backing: u64,
    failed: std::sync::atomic::AtomicU64,
}

impl BlockBacking for Counted {
    fn size(&self) -> u64 {
        self.inner.size()
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> std::result::Result<(), BoxError> {
        let read = self.inner.read_at(offset, buf);
        match &read {
            Ok(()) => self.liveness.add(1),
            Err(error) => {
                let failed = self
                    .failed
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
                    + 1;
                // The first failure and each one that doubles the count: a failing chain does
                // not flood the log.
                if failed.is_power_of_two() {
                    tracing::warn!(
                        backing = self.backing,
                        offset,
                        length = buf.len(),
                        failed,
                        ?error,
                        "a device read failed"
                    );
                }
            }
        }
        read
    }
}

/// A memory device's backing that records the image pages each read names before it reads them.
struct Recorded {
    inner: Box<dyn BlockBacking>,
    reads: Arc<ReadRecord>,
}

impl BlockBacking for Recorded {
    fn size(&self) -> u64 {
        self.inner.size()
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> std::result::Result<(), BoxError> {
        let page = agentrun_artifact_format::PAGE_SIZE;
        let end = offset.saturating_add(buf.len() as u64);
        self.reads
            .record(offset / page, end.div_ceil(page) - offset / page);
        self.inner.read_at(offset, buf)
    }
}

/// A root device's backing that records the disk blocks each read names before it reads them.
struct RecordedDisk {
    inner: Box<dyn BlockBacking>,
    reads: Arc<ReadRecord>,
    block_bytes: u64,
}

impl BlockBacking for RecordedDisk {
    fn size(&self) -> u64 {
        self.inner.size()
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> std::result::Result<(), BoxError> {
        let end = offset.saturating_add(buf.len() as u64);
        let first = offset / self.block_bytes;
        self.reads
            .record(first, end.div_ceil(self.block_bytes) - first);
        self.inner.read_at(offset, buf)
    }
}

/// The unit a root device records its reads in: the disk's logical block, at least 4 KiB.
pub fn read_block_bytes(logical_block_size: u32) -> u64 {
    u64::from(logical_block_size).max(4096)
}

/// What a root device records of its reads, and where its flush publishes them.
#[derive(Debug)]
struct DiskReads {
    record: Arc<ReadRecord>,
    block_bytes: u64,
    records: RecordDir,
}

/// How the driver shapes its devices.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DriverSettings {
    /// A root backing's device (`remote_block.device`).
    pub disk: DeviceShape,
    /// A background read of an object a peer is known to hold leads with the peer
    /// (`remote_read.background_peer_first`).
    pub background_peer_first: bool,
}

impl Default for DriverSettings {
    fn default() -> Self {
        DriverSettings {
            disk: DeviceShape::DEFAULT,
            background_peer_first: false,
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
    peers: Option<Arc<crate::peer::PeerClient>>,
    /// The node's prefault reads in flight (`remote.prefault_threads_node`).
    prefault: Arc<agentrun_pager::FairPermits>,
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

impl<P: DevicePlane> DeviceDriver<P> {
    /// A driver bringing devices up on `plane`, reading through `sources` and the complete
    /// stores `complete`; brokers run on `runtime`.
    pub fn new(
        plane: P,
        sources: FillSources,
        complete: Vec<PathBuf>,
        settings: DriverSettings,
        runtime: Handle,
    ) -> Self {
        DeviceDriver {
            plane,
            sources,
            complete,
            settings,
            runtime,
            shared: Arc::new(shared::SharedDevices::default()),
            peers: None,
            prefault: agentrun_pager::FairPermits::new(agentrun_pager::NODE_PREFAULT_READS),
        }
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

    /// Serves `backing` as a root device of `shape`, recording its reads in units of
    /// `block_bytes`.
    fn serve(
        &self,
        backing: Box<dyn BlockBacking>,
        shape: DeviceShape,
        block_bytes: u64,
        ctx: OpenContext,
    ) -> Result<Box<dyn ServedBacking>> {
        let record = Arc::new(ReadRecord::new(backing.size().div_ceil(block_bytes)));
        let recorded: Box<dyn BlockBacking> = Box::new(RecordedDisk {
            inner: backing,
            reads: Arc::clone(&record),
            block_bytes,
        });
        let (device, device_record) = self.bring(recorded, shape, &ctx)?;
        Ok(Box::new(DeviceBacking {
            device: Some(device),
            record: device_record,
            events: ctx.events,
            liveness: ctx.liveness,
            reads: Some(DiskReads {
                record,
                block_bytes,
                records: ctx.records,
            }),
        }))
    }

    /// Brings a device of `shape` serving `backing` up, or takes the one `ctx` resumes back.
    fn bring(
        &self,
        backing: Box<dyn BlockBacking>,
        shape: DeviceShape,
        ctx: &OpenContext,
    ) -> Result<(Box<dyn PlaneDevice>, DeviceRecord)> {
        let size = backing.size();
        let counted: Box<dyn BlockBacking> = Box::new(Counted {
            inner: backing,
            liveness: Arc::clone(&ctx.liveness),
            backing: ctx.backing,
            failed: std::sync::atomic::AtomicU64::new(0),
        });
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
        let member = shared::Member {
            backing: ctx.backing,
            records: ctx.records.clone(),
            events: ctx.events.clone(),
            liveness: Arc::clone(&ctx.liveness),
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
        if !spec.lowers.is_empty() {
            return Err(RemoteError::refused(
                "an overlay root's lower images are not served by this remote process",
                false,
            ));
        }
        let broker = self.broker_for(
            BrokerKind::Disk,
            Some(&spec.source),
            Some(&spec.tenant_id),
            spec.artifact,
        )?;
        let copies = copies(&spec.grants);
        let (document, reader) = open_disk(&spec.manifest, |object| {
            broker.byte_source(granted(object, &copies), ReadKind::Guest)
        })?;
        self.serve(
            Box::new(ChainBacking::new(reader)),
            self.settings.disk,
            read_block_bytes(document.logical_block_size),
            ctx,
        )
    }

    fn device_recovery(&self) -> Option<agentrun_node_channel::remote::v1::DeviceRecovery> {
        Some(self.plane.recovery())
    }

    fn check_devices(&self) {
        self.shared.check();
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
        let opened = open_memory(&spec.manifest, |object| {
            broker.byte_source(granted(object, &copies), ReadKind::Guest)
        })?;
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
        let source: DeviceSource<BrokerObject> = DeviceSource::new(kind, chain, opened.readers)
            .map_err(|source| RemoteError::Pager {
                source,
                location: snafu::location!(),
            })?;
        if source.is_empty() {
            return Err(RemoteError::refused("a memory device of no page", false));
        }
        let prefault = playback::reads(&plan, source.packed());
        let reads = (kind == DeviceKind::Whole).then(|| {
            Arc::new(ReadRecord::new(
                source.len() / agentrun_artifact_format::PAGE_SIZE,
            ))
        });
        let backing: Box<dyn BlockBacking> = match &reads {
            Some(reads) => Box::new(Recorded {
                inner: Box::new(SourceBacking::new(source)),
                reads: Arc::clone(reads),
            }),
            None => Box::new(SourceBacking::new(source)),
        };
        let (device, record) = self.bring(backing, shape, ctx)?;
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
                ),
                Err(error) => {
                    tracing::warn!(backing = ctx.backing, %error, "a memory device is not prefaulted");
                }
            }
        }
        Ok(shared::Founded {
            device,
            record,
            reads,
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

/// A backing served by one device.
#[derive(Debug)]
pub struct DeviceBacking {
    device: Option<Box<dyn PlaneDevice>>,
    record: DeviceRecord,
    events: BackingEvents,
    liveness: Arc<Liveness>,
    /// The record of its reads, where it keeps one.
    reads: Option<DiskReads>,
}

impl ServedBacking for DeviceBacking {
    fn device(&self) -> Option<PresentedDevice> {
        let device = self.device.as_ref()?;
        if device.failed() {
            self.events.end("the device failed");
        }
        Some(PresentedDevice {
            record: self.record.clone(),
            block_device: device.block_path(),
            part_map: None,
            base_device: None,
        })
    }

    fn descriptor(&self) -> Result<Option<OwnedFd>> {
        match &self.device {
            Some(device) => device.open_block().map(Some),
            None => Ok(None),
        }
    }

    fn expect_vmm(&self, _vmm: ExpectedVmm) -> Result<()> {
        Ok(())
    }

    /// Publishes the device's read record as `worker.reads`.
    fn flush_reads(&self) -> Result<()> {
        let Some(reads) = &self.reads else {
            return Ok(());
        };
        let record = DiskReadRecord {
            version: RecordVersion::CURRENT,
            reads: u64::try_from(reads.record.reads()).unwrap_or(u64::MAX),
            full: reads.record.full(),
            block_bytes: reads.block_bytes,
            runs: reads
                .record
                .runs_at_most(agentrun_artifact_format::MAX_DISK_PREFETCH)
                .iter()
                .map(|run| [run.first_page, run.pages])
                .collect(),
        };
        reads.records.publish(ROOT_READS, &record)
    }

    fn in_flight(&self) -> u64 {
        let Some(device) = &self.device else {
            return 0;
        };
        if device.failed() {
            self.events.end("the device failed");
        }
        device.in_flight()
    }

    fn close(mut self: Box<Self>) -> Result<()> {
        self.liveness.end();
        match self.device.take() {
            Some(device) => device.take_down(),
            None => Ok(()),
        }
    }

    fn leave(mut self: Box<Self>) {
        self.liveness.end();
        if let Some(device) = self.device.take() {
            device.leave();
        }
    }
}

#[cfg(test)]
#[path = "mod.test.rs"]
mod tests;
