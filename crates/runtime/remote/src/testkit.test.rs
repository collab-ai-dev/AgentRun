//! What the unit tests share: identities, a memory chain written as objects, a source of bytes
//! in memory, and drivers and planes that serve nothing real.

use agentrun_ublk::BlockFile;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use agentrun_artifact_format::{
    ChainObject, Generation, GenerationBitmap, GenerationData, MemoryChainDocument, ObjectName,
    PAGE_SIZE, PageRun, Region, VmmIdentity,
};
use agentrun_identity::{ArtifactId, CopyId, ObjectDigest, SandboxId, TenantId};
use agentrun_remote_reads::{
    BoxFuture, FetchRequest, RemoteSource, SourceBody, SourceFailure, SourceFault, SourceKind,
};
use bytes::Bytes;
use parking_lot::Mutex;

use crate::backing::{BackingDriver, ExpectedVmm, OpenContext, PresentedDevice, ServedBacking};
use crate::error::{RemoteError, Result};
use crate::records::RecordVersion;
use crate::records::backing::{
    BackingDevices, DeviceRecord, DeviceShapeRecord, MemoryBackingSpec, Playback, RootfsBackingSpec,
};

pub(crate) fn sandbox() -> SandboxId {
    SandboxId::parse("ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6").unwrap()
}

pub(crate) fn tenant() -> TenantId {
    TenantId::parse("t0a1b2c3").unwrap()
}

pub(crate) fn artifact() -> ArtifactId {
    ArtifactId::parse("art1-t0a1b2c3-0190f1e2d3c47a5b8c6d7e8f90a1b2c3").unwrap()
}

pub(crate) fn copy() -> CopyId {
    CopyId::parse("0190f1e2d3c47a5b8c6d7e8f90a1b2c3").unwrap()
}

pub(crate) fn content(bytes: &[u8]) -> ObjectName {
    ObjectName::Content(ObjectDigest::of_bytes(bytes))
}

/// A temporary directory whose file system can refuse to wait for a read, so a ring thread's
/// read of a file in it may answer: the system's temporary directory where it can (a tmpfs may
/// not), else `/var/tmp`, else the running test binary's directory. Off Linux, the system's.
pub(crate) fn nowait_tempdir() -> tempfile::TempDir {
    #[cfg(target_os = "linux")]
    {
        let beside_binary = std::env::current_exe()
            .ok()
            .and_then(|binary| binary.parent().map(Path::to_path_buf));
        let candidates = [
            Some(std::env::temp_dir()),
            Some(PathBuf::from("/var/tmp")),
            beside_binary,
        ];
        for base in candidates.into_iter().flatten() {
            let Ok(dir) = tempfile::tempdir_in(&base) else {
                continue;
            };
            let probe = dir.path().join("probe");
            let refuses = std::fs::write(&probe, b"probe")
                .and_then(|()| std::fs::File::open(&probe))
                .and_then(|file| agentrun_remote_reads::refuses_waits(&file));
            if matches!(refuses, Ok(true)) {
                return dir;
            }
        }
        panic!(
            "no file system here can refuse to wait for a read: set TMPDIR to a directory of a \
             disk file system"
        );
    }
    #[cfg(not(target_os = "linux"))]
    tempfile::tempdir().unwrap()
}

pub(crate) fn chain_object(bytes: &[u8]) -> ChainObject {
    ChainObject {
        media_type: "application/octet-stream".to_owned(),
        name: content(bytes),
        size: bytes.len() as u64,
    }
}

/// A memory chain of two raw generations, as objects and the image they read as.
pub(crate) struct BuiltChain {
    pub text: String,
    pub image: Vec<u8>,
    pub objects: Vec<(ObjectName, Vec<u8>)>,
    /// The data objects, base first.
    pub data: Vec<ObjectName>,
}

impl BuiltChain {
    /// Writes every object into `dir`, named as a hydration store names them.
    pub fn write_to(&self, dir: &Path) {
        std::fs::create_dir_all(dir).unwrap();
        for (name, bytes) in &self.objects {
            std::fs::write(dir.join(name.to_string()), bytes).unwrap();
        }
    }
}

pub(crate) fn page_bytes(generation: u8, page: u64) -> Vec<u8> {
    vec![generation.wrapping_mul(31).wrapping_add(page as u8).max(1); PAGE_SIZE as usize]
}

/// A chain of `pages` pages: the base owns every page (each fourth reads as zero); the top owns
/// pages 1 and 2 as data and page 5 as zero.
pub(crate) fn memory_chain(pages: u64) -> BuiltChain {
    let mut image = vec![0u8; (pages * PAGE_SIZE) as usize];
    let mut objects = Vec::new();
    let mut generations = Vec::new();
    let mut data_names = Vec::new();
    let tops: [(u64, bool); 3] = [(1, false), (2, false), (5, true)];
    for g in 0..2u8 {
        let mut owned = GenerationBitmap::new(pages);
        let mut zero = GenerationBitmap::new(pages);
        let mut data = Vec::new();
        let (mut owned_pages, mut zero_pages) = (0, 0);
        for page in 0..pages {
            let (owns, is_zero) = if g == 0 {
                (true, page % 4 == 0)
            } else {
                match tops.iter().find(|(p, _)| *p == page) {
                    Some((_, z)) => (true, *z),
                    None => (false, false),
                }
            };
            if !owns {
                continue;
            }
            owned.set(page);
            owned_pages += 1;
            let at = (page * PAGE_SIZE) as usize;
            if is_zero {
                zero.set(page);
                zero_pages += 1;
                image[at..at + PAGE_SIZE as usize].fill(0);
            } else {
                let bytes = page_bytes(g, page);
                image[at..at + PAGE_SIZE as usize].copy_from_slice(&bytes);
                data.extend_from_slice(&bytes);
            }
        }
        let owned = owned.encode();
        let zero = zero.encode();
        let generation = Generation {
            owned: chain_object(&owned),
            zero: chain_object(&zero),
            data: match data.is_empty() {
                true => GenerationData::Empty,
                false => GenerationData::Raw {
                    object: chain_object(&data),
                },
            },
            owned_pages,
            zero_pages,
        };
        objects.push((content(&owned), owned));
        objects.push((content(&zero), zero));
        if !data.is_empty() {
            data_names.push(content(&data));
            objects.push((content(&data), data));
        }
        generations.push(generation);
    }
    let state = b"vmm state".to_vec();
    let document = MemoryChainDocument {
        minimum_reader_major: 2,
        subject: artifact(),
        regions: vec![Region {
            guest_base: 0,
            len: pages * PAGE_SIZE,
        }],
        vmm: VmmIdentity {
            backend: "firecracker".into(),
            snapshot_format: "v1".into(),
            cpu_template: "none".into(),
        },
        generations,
        state: chain_object(&state),
        max_generation_depth: 8,
        producer: "test".into(),
        prefetch: vec![PageRun {
            first_page: 0,
            pages: 1,
        }],
    };
    objects.push((content(&state), state));
    let frozen = document.freeze().unwrap();
    BuiltChain {
        text: String::from_utf8(frozen.bytes().to_vec()).unwrap(),
        image,
        objects,
        data: data_names,
    }
}

/// A disk chain of two layers over a disk of `size` bytes, as its canonical text and its layer
/// objects: the base holds 64 KiB of `0x11` at 0 and 64 KiB of `0x22` at 1 MiB; the top writes
/// 4 KiB of `0x33` at 8 KiB and zeroes 4 KiB at 32 KiB. Its prefetch list names `prefetch`.
pub(crate) fn disk_chain(
    size: u64,
    prefetch: &[(u64, u64)],
) -> (String, Vec<(ObjectName, Vec<u8>)>) {
    use agentrun_layer_codec::LayerEncoder;

    let mut lower = LayerEncoder::new(Vec::new(), size).unwrap();
    lower.data(0, &vec![0x11u8; 64 << 10]).unwrap();
    lower.data(1 << 20, &vec![0x22u8; 64 << 10]).unwrap();
    let lower = lower.finish().unwrap().0;
    let mut upper = LayerEncoder::new(Vec::new(), size).unwrap();
    upper.data(8 << 10, &vec![0x33u8; 4 << 10]).unwrap();
    upper.zero(32 << 10, 4 << 10).unwrap();
    let upper = upper.finish().unwrap().0;
    disk_chain_of(size, vec![lower, upper], prefetch)
}

/// The disk chain of `layers` (LSMT layer files, stored whole or as ZFiles, base first) for a disk of
/// `size` bytes, with `prefetch` as its prefetch hint: its canonical text and its objects.
pub(crate) fn disk_chain_of(
    size: u64,
    layers: Vec<Vec<u8>>,
    prefetch: &[(u64, u64)],
) -> (String, Vec<(ObjectName, Vec<u8>)>) {
    use agentrun_artifact_format::{
        BootstrapExtent, DiskChainDocument, DiskLayer, Extent, FilesystemProfile, RootRole,
    };
    use agentrun_layer_codec::OpenLayer;

    let mut lowers = Vec::new();
    let mut objects = Vec::new();
    for bytes in layers {
        let open = OpenLayer::open(bytes.as_slice()).unwrap();
        lowers.push(DiskLayer {
            media_type: "application/vnd.oci.image.layer.v1.tar".to_owned(),
            name: content(&bytes),
            encoded_size: bytes.len() as u64,
            payload: Extent {
                offset: 0,
                length: bytes.len() as u64,
            },
            layer_size: open.layer_size(),
            index: open.lsmt().index(),
            index_entries: open.lsmt().index_entries(),
        });
        objects.push((content(&bytes), bytes));
    }
    let document = DiskChainDocument {
        minimum_reader_major: 2,
        subject: ObjectDigest::of_bytes(b"image"),
        logical_block_size: 4_096,
        virtual_size: size,
        filesystem: FilesystemProfile::Ext4 {
            block_size: 4_096,
            incompat_features: 0x2c2,
            ro_compat_features: 0x46b,
        },
        root: RootRole::Disk,
        bootstrap: vec![BootstrapExtent {
            object: lowers[0].name,
            extent: Extent {
                offset: 0,
                length: 4,
            },
            bytes: None,
        }],
        lowers,
        writable_upper_alignment: 4_096,
        max_layer_depth: 16,
        producer: "agentrun test".to_owned(),
        prefetch: prefetch
            .iter()
            .map(|&(offset, length)| Extent { offset, length })
            .collect(),
    };
    let frozen = document.freeze().unwrap();
    (String::from_utf8(frozen.bytes().to_vec()).unwrap(), objects)
}

/// Bytes in memory as a remote source.
#[derive(Debug, Default)]
pub(crate) struct MemorySource {
    objects: Mutex<HashMap<ObjectName, Bytes>>,
    pub fetches: AtomicU32,
    /// The copy a request must name, as the durable origin's: a request with none is not here.
    copy: Option<CopyId>,
    /// The copy each request named, in order.
    pub copies: Mutex<Vec<Option<CopyId>>>,
    /// While set, a fetch never answers, as an origin that hangs.
    pub stalled: std::sync::atomic::AtomicBool,
    /// How long each fetch takes to its first byte, in milliseconds.
    pub delay_ms: std::sync::atomic::AtomicU64,
    /// The fetches that wait for their first byte now, and the most at once.
    pub waiting: Mutex<(usize, usize)>,
    /// The object and the bytes that each fetch asked for, in order.
    pub asked: Mutex<Vec<(ObjectName, std::ops::Range<u64>)>>,
    /// The offset whose fetch is refused at once, and how many times still.
    pub refuses: Mutex<(u64, usize)>,
    /// How many fetches more bring damaged bytes, each other ones.
    pub damages: AtomicU32,
}

impl MemorySource {
    pub fn with(objects: impl IntoIterator<Item = (ObjectName, Vec<u8>)>) -> Arc<Self> {
        Arc::new(MemorySource {
            objects: Mutex::new(
                objects
                    .into_iter()
                    .map(|(n, b)| (n, Bytes::from(b)))
                    .collect(),
            ),
            ..MemorySource::default()
        })
    }

    /// Takes `name` away: a fetch of it fails until it is given back.
    pub fn take_away(&self, name: &ObjectName) -> Option<Bytes> {
        self.objects.lock().remove(name)
    }

    /// Gives `name` back.
    pub fn give_back(&self, name: ObjectName, bytes: Bytes) {
        self.objects.lock().insert(name, bytes);
    }

    /// The durable origin holding `objects` under `copy`: a request that names no copy finds
    /// nothing, as the origin answers an object with no known copy.
    pub fn origin(
        objects: impl IntoIterator<Item = (ObjectName, Vec<u8>)>,
        copy: CopyId,
    ) -> Arc<Self> {
        Arc::new(MemorySource {
            objects: Mutex::new(
                objects
                    .into_iter()
                    .map(|(n, b)| (n, Bytes::from(b)))
                    .collect(),
            ),
            copy: Some(copy),
            ..MemorySource::default()
        })
    }
}

struct Frames(Option<Bytes>);

impl SourceBody for Frames {
    fn next(&mut self) -> BoxFuture<'_, std::result::Result<Option<Bytes>, SourceFailure>> {
        Box::pin(async move { Ok(self.0.take()) })
    }
}

impl RemoteSource for MemorySource {
    fn kind(&self) -> SourceKind {
        SourceKind::ObjectStorage
    }

    fn fetch(
        &self,
        request: FetchRequest,
    ) -> BoxFuture<'_, std::result::Result<Box<dyn SourceBody>, SourceFailure>> {
        Box::pin(async move {
            self.fetches.fetch_add(1, Ordering::Relaxed);
            self.copies.lock().push(request.object.copy);
            let asked = request.offset..request.offset + request.length;
            (self.asked.lock()).push((request.object.name, asked.clone()));
            {
                let mut refuses = self.refuses.lock();
                if refuses.1 > 0 && asked.contains(&refuses.0) {
                    refuses.1 -= 1;
                    return Err(SourceFailure::new(SourceFault::NotHere, "refused"));
                }
            }
            if self.stalled.load(Ordering::SeqCst) {
                std::future::pending::<()>().await;
            }
            let delay = self.delay_ms.load(Ordering::SeqCst);
            if delay > 0 {
                {
                    let mut waiting = self.waiting.lock();
                    waiting.0 += 1;
                    waiting.1 = waiting.1.max(waiting.0);
                }
                tokio::time::sleep(std::time::Duration::from_millis(delay)).await;
                self.waiting.lock().0 -= 1;
            }
            if let Some(copy) = self.copy
                && request.object.copy != Some(copy)
            {
                return Err(SourceFailure::new(
                    SourceFault::NotHere,
                    format!("{} has no known copy on the origin", request.object.name),
                ));
            }
            let objects = self.objects.lock();
            let Some(bytes) = objects.get(&request.object.name) else {
                return Err(SourceFailure::new(SourceFault::NotHere, "not here"));
            };
            let end = (request.offset + request.length) as usize;
            let Some(slice) = bytes.get(request.offset as usize..end) else {
                return Err(SourceFailure::new(SourceFault::NotHere, "past the end"));
            };
            let mut answer = slice.to_vec();
            let left = (self.damages).fetch_update(Ordering::SeqCst, Ordering::SeqCst, |left| {
                left.checked_sub(1)
            });
            if let Ok(left) = left {
                answer.iter_mut().for_each(|byte| *byte ^= 1 << (left % 8));
            }
            Ok(Box::new(Frames(Some(Bytes::from(answer)))) as Box<dyn SourceBody>)
        })
    }
}

/// What a fake driver did.
#[derive(Debug, Default)]
pub(crate) struct DriverLog {
    pub opened: Vec<(u64, Option<u32>)>,
    /// Closes that began, finished or not.
    pub closing: u32,
    pub closed: Vec<u32>,
    pub left: Vec<u32>,
    pub vmms: Vec<ExpectedVmm>,
    pub flushed: u32,
    /// Each reopen of a root backing, with the image devices its context named.
    pub lowers_resumed: Vec<(u64, Vec<u32>)>,
    /// Each reopening of the devices as it begins, and as it ends with whether a backing's
    /// records were unreadable.
    pub reopenings: Vec<Option<bool>>,
    /// The process said that it ends, and then that no backing uses a device.
    pub stopping: bool,
    pub devices_left: bool,
}

/// Holds every close (or open) of a fake device while it is shut, as a device's delete waits for
/// an open of it that is still held.
#[derive(Debug, Default)]
pub(crate) struct Gate {
    shut: Mutex<bool>,
    changed: parking_lot::Condvar,
}

impl Gate {
    pub fn shut(&self) {
        *self.shut.lock() = true;
    }

    pub fn open(&self) {
        *self.shut.lock() = false;
        self.changed.notify_all();
    }

    fn pass(&self) {
        let mut shut = self.shut.lock();
        while *shut {
            self.changed.wait(&mut shut);
        }
    }
}

/// A driver whose devices are files in a directory.
#[derive(Debug)]
pub(crate) struct FakeDriver {
    dir: PathBuf,
    next: AtomicU32,
    pub log: Arc<Mutex<DriverLog>>,
    /// Devices whose takeover fails.
    pub lost: Mutex<Vec<u32>>,
    /// Every device's close passes it.
    pub closes: Arc<Gate>,
    /// Every open passes it.
    pub opens: Arc<Gate>,
    /// Each first open takes one, last first, and is answered that another open founds its
    /// device.
    pub elsewhere: Mutex<Vec<crate::driver::shared::FoundingWait>>,
    /// The places the opens held, as each open found it.
    pub places: Mutex<Vec<crate::backing::OpenPlace>>,
    /// The ends of the backings it served, by their devices.
    pub events: Mutex<std::collections::BTreeMap<u32, crate::backing::BackingEvents>>,
}

/// The name by which a backing's records know a fake device, and the device of a name.
fn device_name(device: u32) -> String {
    format!("device-{device}")
}

fn device_of(name: &str) -> u32 {
    name.strip_prefix("device-").unwrap().parse().unwrap()
}

fn device_record(device_id: u32, size: u64) -> DeviceRecord {
    DeviceRecord {
        version: RecordVersion::CURRENT,
        device_id,
        shape: DeviceShapeRecord {
            queues: 1,
            queue_depth: 64,
            max_io_bytes: 256 << 10,
        },
        size,
        mark: 7,
        disk_sequence: u64::from(device_id) + 100,
    }
}

impl FakeDriver {
    /// Takeovers of `device` fail from now on.
    pub fn lock_lost(&self, device: u32) {
        self.lost.lock().push(device);
    }

    pub fn new(dir: &Path) -> Arc<Self> {
        std::fs::create_dir_all(dir).unwrap();
        Arc::new(FakeDriver {
            dir: dir.to_path_buf(),
            next: AtomicU32::new(10),
            log: Arc::new(Mutex::new(DriverLog::default())),
            lost: Mutex::new(Vec::new()),
            closes: Arc::new(Gate::default()),
            opens: Arc::new(Gate::default()),
            elsewhere: Mutex::new(Vec::new()),
            places: Mutex::new(Vec::new()),
            events: Mutex::default(),
        })
    }

    /// Opens a backing of `images` lower images: each a device of its own, or the one the
    /// context names for a reopen.
    fn open_with(&self, ctx: OpenContext, images: usize) -> Result<Box<dyn ServedBacking>> {
        self.opens.pass();
        self.places.lock().push(ctx.place.clone());
        if ctx.resume.is_none()
            && let Some(wait) = self.elsewhere.lock().pop()
        {
            return crate::error::FoundingElsewhereSnafu {
                key: "a device another open founds",
                wait,
            }
            .fail();
        }
        let resumed = ctx.resume.as_ref().map(|devices| {
            let device = device_of(devices.device.as_ref().unwrap());
            let lowers: Vec<u32> = devices.images.iter().map(|name| device_of(name)).collect();
            (device, lowers)
        });
        let device_id = match &resumed {
            Some((device, _)) => {
                if self.lost.lock().contains(device) {
                    return Err(RemoteError::refused(
                        format!("device {device} is gone"),
                        false,
                    ));
                }
                *device
            }
            None => self.next.fetch_add(1, Ordering::Relaxed),
        };
        let path = self.dir.join(format!("ublkb{device_id}"));
        if !path.exists() {
            std::fs::write(&path, format!("device {device_id}")).unwrap();
        }
        let from = resumed.as_ref().map(|(device, _)| *device);
        self.log.lock().opened.push((ctx.backing, from));
        let lowers: Vec<u32> = match resumed {
            Some((_, lowers)) => {
                let mut log = self.log.lock();
                log.lowers_resumed.push((ctx.backing, lowers.clone()));
                lowers
            }
            None => (0..images)
                .map(|_| self.next.fetch_add(1, Ordering::Relaxed))
                .collect(),
        };
        self.events.lock().insert(device_id, ctx.events.clone());
        ctx.liveness.add(1);
        Ok(Box::new(FakeServed {
            lowers,
            record: device_record(device_id, 1 << 20),
            path,
            log: Arc::clone(&self.log),
            gate: Arc::clone(&self.closes),
            ctx,
        }))
    }
}

impl BackingDriver for FakeDriver {
    fn open_memory(
        &self,
        spec: &MemoryBackingSpec,
        ctx: OpenContext,
    ) -> Result<Box<dyn ServedBacking>> {
        if spec.manifest == "refuse" {
            return Err(RemoteError::refused("the chain is refused", false));
        }
        self.open_with(ctx, 0)
    }

    fn open_rootfs(
        &self,
        spec: &RootfsBackingSpec,
        ctx: OpenContext,
    ) -> Result<Box<dyn ServedBacking>> {
        if spec.manifest == "refuse" {
            return Err(RemoteError::refused("the chain is refused", false));
        }
        self.open_with(ctx, spec.lowers.len())
    }

    fn begin_reopen(self: Arc<Self>) {
        self.log.lock().reopenings.push(None);
    }

    fn end_reopen(&self, members_unknown: bool) {
        self.log.lock().reopenings.push(Some(members_unknown));
    }

    fn stopping(&self) {
        self.log.lock().stopping = true;
    }

    fn leave_devices(&self) {
        self.log.lock().devices_left = true;
    }
}

#[derive(Debug)]
struct FakeServed {
    /// Its lower images' devices.
    lowers: Vec<u32>,
    record: DeviceRecord,
    path: PathBuf,
    log: Arc<Mutex<DriverLog>>,
    gate: Arc<Gate>,
    ctx: OpenContext,
}

impl ServedBacking for FakeServed {
    fn device(&self) -> Option<PresentedDevice> {
        Some(PresentedDevice {
            record: self.record.clone(),
            block_device: self.path.clone(),
            part_map: None,
            base_device: None,
        })
    }

    fn descriptor(&self) -> Result<Option<BlockFile>> {
        Ok(Some(BlockFile::hold(
            std::fs::File::open(&self.path).unwrap(),
        )))
    }

    fn expect_vmm(&self, vmm: ExpectedVmm) -> Result<()> {
        self.log.lock().vmms.push(vmm);
        self.ctx
            .records
            .publish("pager.armed.json", &serde_json::json!({"vmm": vmm.pid}))
    }

    fn flush_reads(&self) -> Result<()> {
        self.log.lock().flushed += 1;
        Ok(())
    }

    /// Its device has answered one request for each flush.
    fn progress(&self) -> Vec<agentrun_node_channel::remote::v1::DeviceProgress> {
        vec![agentrun_node_channel::remote::v1::DeviceProgress {
            device_id: self.record.device_id,
            disk_sequence: self.record.disk_sequence,
            answered: u64::from(self.log.lock().flushed),
        }]
    }

    fn lowers(&self) -> Vec<(u32, PathBuf)> {
        self.lowers
            .iter()
            .map(|id| (*id, PathBuf::from(format!("/dev/ublkb{id}"))))
            .collect()
    }

    fn devices(&self) -> BackingDevices {
        BackingDevices {
            device: Some(device_name(self.record.device_id)),
            images: self.lowers.iter().map(|id| device_name(*id)).collect(),
            ..BackingDevices::default()
        }
    }

    fn close(self: Box<Self>) -> Result<()> {
        self.log.lock().closing += 1;
        self.gate.pass();
        self.log.lock().closed.push(self.record.device_id);
        Ok(())
    }

    fn leave(self: Box<Self>) {
        self.log.lock().left.push(self.record.device_id);
    }
}

/// A memory backing's specification under `system_dir`.
pub(crate) fn memory_spec(
    system_dir: &Path,
    execution: u64,
    incarnation: &str,
) -> MemoryBackingSpec {
    let state_dir = system_dir
        .join("memory-backings")
        .join(format!("{}-{execution}", sandbox()));
    MemoryBackingSpec {
        version: RecordVersion::CURRENT,
        read_admission: None,
        sandbox: sandbox(),
        execution,
        incarnation: incarnation.into(),
        manifest: "{}".into(),
        source: "origin".into(),
        tenant_id: tenant(),
        artifact: None,
        grants: Vec::new(),
        listener_path: state_dir.join("pager.sock"),
        state_dir,
        prefetch_pages: 64,
        fault_deadline_ms: 30_000,
        take_over: None,
        device: Some(crate::records::backing::MemoryDeviceSpec {
            queues: 1,
            queue_depth: 64,
            max_io_bytes: 256 << 10,
            part: None,
            base: None,
        }),
        playback: Playback::Off,
        playback_install: None,
        playback_budget_pages: 0,
        first_reads: Vec::new(),
    }
}

/// A root backing's specification under `system_dir`.
pub(crate) fn root_spec(system_dir: &Path, execution: u64, incarnation: &str) -> RootfsBackingSpec {
    let dir = system_dir
        .join("root-backings")
        .join(format!("{}-{execution}", sandbox()));
    RootfsBackingSpec {
        version: RecordVersion::CURRENT,
        read_admission: None,
        sandbox: sandbox(),
        execution,
        incarnation: incarnation.into(),
        manifest: "{}".into(),
        source: "origin".into(),
        tenant_id: tenant(),
        artifact: None,
        grants: Vec::new(),
        owner_path: dir.join("owner.json"),
        lowers: Vec::new(),
        image_reads: None,
        held_base: None,
        device_root: None,
    }
}

/// A ublk driver's devices as a kernel keeps them, a plane over it, and a node's directories, for
/// the tests of what this process does with its devices.
pub(crate) mod stock {
    use agentrun_ublk::BlockFile;
    use std::collections::{BTreeMap, BTreeSet};
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
    use std::time::Duration;

    use agentrun_node_channel::remote::v1::DeviceRecovery;
    use agentrun_ublk::{
        BlockBacking, ControlCommands, DeviceCapabilities, DeviceMark, DeviceShape, DeviceTurns,
        DiskIdentity, HeldMarks, HostRoom, MarkFile, StockPolicy,
    };
    use agentrun_ublk_sys::abi::{
        UBLK_F_USER_COPY, UBLK_F_USER_RECOVERY, UBLK_F_USER_RECOVERY_REISSUE, UBLK_S_DEV_DEAD,
        UBLK_S_DEV_LIVE, UBLK_S_DEV_QUIESCED,
    };
    use agentrun_ublk_sys::{UblkDeviceInfo, UblkParams};
    use parking_lot::{Condvar, Mutex};

    use crate::driver::ahead::{AheadPlane, FencedDevice};
    use crate::driver::hand::{DevicesInHand, STARTED_DIR};
    use crate::driver::stock::{HostDevices, PlaneStock, STOCK_DIR, StockParts, StockSettings};
    use crate::driver::stocked::AddedPlane;
    use crate::driver::{PlaneDevice, Unserved};
    use crate::error::{RemoteError, Result};
    use crate::records::backing::DeviceRecord;

    pub(crate) const MEMORY: DeviceShape = DeviceShape::DEFAULT;
    pub(crate) const FLAGS: u64 =
        UBLK_F_USER_RECOVERY | UBLK_F_USER_RECOVERY_REISSUE | UBLK_F_USER_COPY;
    const EBUSY: i32 = 16;
    const ENODEV: i32 = 19;

    /// The driver's devices as a kernel keeps them, and the host's count of them.
    #[derive(Debug, Default)]
    pub(crate) struct Kernel {
        pub(crate) devices: Mutex<BTreeMap<u32, UblkDeviceInfo>>,
        disks: Mutex<BTreeMap<u32, DiskIdentity>>,
        sequences: AtomicU64,
        pub(crate) next: AtomicU32,
        /// Whether a device gets the lowest free ID, as a kernel gives it. Tests that ask after
        /// a deleted device by its ID leave it off.
        pub(crate) reuses_ids: AtomicBool,
        pub(crate) adds: AtomicU32,
        pub(crate) fail_adds: AtomicBool,
        /// The host's devices of other nodes, and how often the host's devices were counted.
        pub(crate) others: AtomicU32,
        pub(crate) counts: AtomicU32,
        /// The disks whose server fails them.
        pub(crate) broken: Mutex<BTreeSet<u64>>,
        /// The disks whose recovery began and did not end.
        recovering: Mutex<BTreeSet<u64>>,
        /// What a kernel would not have survived, or a guest.
        pub(crate) faults: Mutex<Vec<String>>,
        /// The processes that died.
        dead: Mutex<BTreeSet<i32>>,
        /// The devices something has open, whose delete waits; those with a delete that waits.
        open: Mutex<BTreeSet<u32>>,
        deleting: Mutex<BTreeSet<u32>>,
        closed: Condvar,
    }

    impl Kernel {
        /// A device another process added: of `shape`, carrying `mark` and `flags`.
        pub(crate) fn add_as(&self, shape: DeviceShape, mark: u64, flags: u64) -> u32 {
            self.insert(UblkDeviceInfo {
                nr_hw_queues: shape.queues,
                queue_depth: shape.queue_depth,
                max_io_buf_bytes: shape.max_io_bytes,
                flags,
                ublksrv_flags: mark,
                ..UblkDeviceInfo::default()
            })
            .dev_id
        }

        fn insert(&self, info: UblkDeviceInfo) -> UblkDeviceInfo {
            let mut devices = self.devices.lock();
            let dev_id = if self.reuses_ids.load(Ordering::Relaxed) {
                (0..).find(|id| !devices.contains_key(id)).unwrap()
            } else {
                self.next.fetch_add(1, Ordering::Relaxed)
            };
            let info = UblkDeviceInfo {
                dev_id,
                state: UBLK_S_DEV_DEAD,
                ..info
            };
            devices.insert(dev_id, info);
            info
        }

        pub(crate) fn start_as(&self, dev_id: u32, pid: i32) {
            self.start_of(dev_id, pid, 1 << 30);
        }

        /// Device `dev_id` is started by `pid` with a new disk of `bytes`.
        pub(crate) fn start_of(&self, dev_id: u32, pid: i32, bytes: u64) {
            if let Some(info) = self.devices.lock().get_mut(&dev_id) {
                info.state = UBLK_S_DEV_LIVE;
                info.ublksrv_pid = pid;
                let sequence = 1 + self.sequences.fetch_add(1, Ordering::Relaxed);
                self.disks
                    .lock()
                    .insert(dev_id, DiskIdentity { sequence, bytes });
            }
        }

        fn resize(&self, dev_id: u32, bytes: u64) {
            if let Some(disk) = self.disks.lock().get_mut(&dev_id) {
                disk.bytes = bytes;
            }
        }

        /// The process `pid` is gone: the devices it served wait for another server.
        pub(crate) fn server_died(&self, pid: i32) {
            self.dead.lock().insert(pid);
            for info in self.devices.lock().values_mut() {
                if info.state == UBLK_S_DEV_LIVE && info.ublksrv_pid == pid {
                    info.state = UBLK_S_DEV_QUIESCED;
                    info.ublksrv_pid = -1;
                }
            }
        }

        pub(crate) fn holds(&self, dev_id: u32) -> bool {
            self.devices.lock().contains_key(&dev_id)
        }

        pub(crate) fn count(&self) -> usize {
            self.devices.lock().len()
        }

        /// The number of the disk of device `dev_id`.
        pub(crate) fn sequence(&self, dev_id: u32) -> Option<u64> {
            self.disks.lock().get(&dev_id).map(|disk| disk.sequence)
        }

        /// The device of the disk `sequence`, and who serves it.
        pub(crate) fn server_of(&self, sequence: u64) -> Option<(u32, i32)> {
            let disks = self.disks.lock();
            let (dev_id, _) = disks.iter().find(|(_, disk)| disk.sequence == sequence)?;
            let info = *self.devices.lock().get(dev_id)?;
            (info.state == UBLK_S_DEV_LIVE).then_some((*dev_id, info.ublksrv_pid))
        }

        /// Something opens device `dev_id`, or lets it go.
        pub(crate) fn hold_open(&self, dev_id: u32, open: bool) {
            let mut opened = self.open.lock();
            if open {
                opened.insert(dev_id);
            } else {
                opened.remove(&dev_id);
            }
            self.closed.notify_all();
        }

        fn fault(&self, what: impl Into<String>) {
            self.faults.lock().push(what.into());
        }

        pub(crate) fn carrying(&self, mark: DeviceMark) -> Vec<u32> {
            self.devices
                .lock()
                .values()
                .filter(|info| info.ublksrv_flags == mark.value())
                .map(|info| info.dev_id)
                .collect()
        }
    }

    impl ControlCommands for Kernel {
        fn features(&self) -> std::result::Result<u64, i32> {
            Ok(FLAGS)
        }
        fn add(&self, info: &UblkDeviceInfo) -> std::result::Result<UblkDeviceInfo, i32> {
            if self.fail_adds.load(Ordering::Relaxed) {
                return Err(12);
            }
            self.adds.fetch_add(1, Ordering::Relaxed);
            Ok(self.insert(*info))
        }
        fn info(&self, dev_id: u32) -> std::result::Result<UblkDeviceInfo, i32> {
            self.devices.lock().get(&dev_id).copied().ok_or(ENODEV)
        }
        fn set_params(&self, _dev_id: u32, _params: &UblkParams) -> std::result::Result<(), i32> {
            Ok(())
        }
        fn params(&self, _dev_id: u32) -> std::result::Result<UblkParams, i32> {
            Err(95)
        }
        fn start(&self, dev_id: u32, pid: i32) -> std::result::Result<(), i32> {
            self.start_as(dev_id, pid);
            Ok(())
        }
        fn stop(&self, dev_id: u32) -> std::result::Result<(), i32> {
            let mut devices = self.devices.lock();
            let info = devices.get_mut(&dev_id).ok_or(ENODEV)?;
            info.state = UBLK_S_DEV_DEAD;
            info.ublksrv_pid = -1;
            self.disks.lock().remove(&dev_id);
            Ok(())
        }
        fn delete(&self, dev_id: u32) -> std::result::Result<(), i32> {
            if !self.holds(dev_id) {
                return Err(ENODEV);
            }
            {
                let mut open = self.open.lock();
                self.deleting.lock().insert(dev_id);
                while open.contains(&dev_id) {
                    self.closed.wait(&mut open);
                }
            }
            self.disks.lock().remove(&dev_id);
            self.devices.lock().remove(&dev_id);
            self.deleting.lock().remove(&dev_id);
            Ok(())
        }
        fn start_recovery(&self, dev_id: u32) -> std::result::Result<(), i32> {
            if self.info(dev_id)?.state != UBLK_S_DEV_QUIESCED {
                return Err(EBUSY);
            }
            let sequence = self.sequence(dev_id).ok_or(ENODEV)?;
            if !self.recovering.lock().insert(sequence) {
                self.fault(format!("a second recovery of disk {sequence} began"));
            }
            Ok(())
        }
        fn end_recovery(&self, dev_id: u32, pid: i32) -> std::result::Result<(), i32> {
            let sequence = self.sequence(dev_id).ok_or(ENODEV)?;
            if !self.recovering.lock().remove(&sequence) {
                return Err(EBUSY);
            }
            if let Some(info) = self.devices.lock().get_mut(&dev_id) {
                info.state = UBLK_S_DEV_LIVE;
                info.ublksrv_pid = pid;
            }
            Ok(())
        }
        fn update_size(&self, _dev_id: u32, _sectors: u64) -> std::result::Result<(), i32> {
            Ok(())
        }
    }

    impl HostDevices for Kernel {
        fn devices(&self) -> agentrun_ublk::Result<Vec<u32>> {
            let deleting = self.deleting.lock().clone();
            let devices = self.devices.lock();
            let listed = devices.keys().filter(|id| !deleting.contains(id));
            Ok(listed.copied().collect())
        }
        fn disk(&self, dev_id: u32) -> agentrun_ublk::Result<Option<DiskIdentity>> {
            Ok(self.disks.lock().get(&dev_id).copied())
        }
        /// An open device here is a file that holds the number of its disk.
        fn opened(&self, device: &BlockFile) -> agentrun_ublk::Result<Option<u64>> {
            let mut text = [0; 20];
            let read = rustix::io::pread(device, &mut text, 0).unwrap();
            Ok(std::str::from_utf8(&text[..read]).unwrap().parse().ok())
        }
        fn quiesce_wait(&self, _dev_id: u32) -> Duration {
            Duration::from_secs(1)
        }
        fn room(&self) -> agentrun_ublk::Result<HostRoom> {
            self.counts.fetch_add(1, Ordering::Relaxed);
            let own = u32::try_from(self.count()).unwrap_or(u32::MAX);
            Ok(HostRoom {
                limit: 8192,
                count: own.saturating_add(self.others.load(Ordering::Relaxed)),
            })
        }
    }

    /// Where a start of [`Plane`] fails.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(crate) enum Fails {
        /// Before the device started.
        Before,
        /// After it started, its queues armed.
        After,
    }

    /// A plane over the kernel: what one process, `pid`, does with devices.
    pub(crate) struct Plane {
        pub(crate) kernel: Arc<Kernel>,
        /// This process's way to the kernel.
        pub(crate) control: Arc<dyn ControlCommands>,
        pub(crate) turns: Arc<DeviceTurns>,
        pub(crate) pid: i32,
        pub(crate) fails: Mutex<Option<Fails>>,
        pub(crate) fail_recovery: AtomicBool,
        pub(crate) fail_resize: AtomicBool,
        /// Every device started fenced has a failed queue.
        pub(crate) fail_queues: AtomicBool,
        /// The resizes of devices started ahead.
        pub(crate) resizes: AtomicU32,
        /// The starts that failed.
        pub(crate) failed: AtomicU32,
        /// Whether each start saw itself counted as a start.
        pub(crate) counted: Mutex<Vec<bool>>,
        pub(crate) recovery: DeviceRecovery,
        /// Where the devices' nodes are.
        nodes: PathBuf,
    }

    impl std::fmt::Debug for Plane {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("Plane").field("pid", &self.pid).finish()
        }
    }

    impl Plane {
        pub(crate) fn new(node: &Node, pid: i32) -> Arc<Self> {
            let control = Arc::clone(&node.kernel) as Arc<dyn ControlCommands>;
            Self::over(node, pid, control, Arc::clone(&node.turns))
        }

        pub(crate) fn over(
            node: &Node,
            pid: i32,
            control: Arc<dyn ControlCommands>,
            turns: Arc<DeviceTurns>,
        ) -> Arc<Self> {
            Arc::new(Plane {
                kernel: Arc::clone(&node.kernel),
                control,
                turns,
                pid,
                fails: Mutex::new(None),
                fail_recovery: AtomicBool::new(false),
                fail_resize: AtomicBool::new(false),
                fail_queues: AtomicBool::new(false),
                resizes: AtomicU32::new(0),
                failed: AtomicU32::new(0),
                counted: Mutex::new(Vec::new()),
                recovery: DeviceRecovery::ReattachWorker,
                nodes: node.dir.path().join("nodes"),
            })
        }

        /// The device `dev_id` as this process serves it now.
        fn served(self: &Arc<Self>, dev_id: u32) -> Box<Served> {
            Box::new(Served {
                plane: Arc::clone(self),
                dev_id,
                sequence: self.kernel.sequence(dev_id),
            })
        }

        /// `START_DEV` with a disk of `size` bytes, or its failure.
        fn start(
            self: &Arc<Self>,
            dev_id: u32,
            size: u64,
        ) -> std::result::Result<Box<Served>, Box<Unserved>> {
            let fails = *self.fails.lock();
            let answer = match fails {
                Some(Fails::Before) => Err("START_DEV failed".to_owned()),
                _ => self
                    .control
                    .start(dev_id, self.pid)
                    .map_err(|errno| format!("START_DEV answers {errno}")),
            };
            self.kernel.resize(dev_id, size);
            let failed = match answer {
                Ok(()) if fails.is_none() => return Ok(self.served(dev_id)),
                Ok(()) => "the device's node is missing".to_owned(),
                Err(reason) => reason,
            };
            self.failed.fetch_add(1, Ordering::SeqCst);
            let armed = fails == Some(Fails::After);
            Err(Box::new(Unserved {
                error: RemoteError::refused(failed, true),
                device: armed.then(|| self.served(dev_id) as Box<dyn PlaneDevice>),
            }))
        }
    }

    impl AddedPlane for Arc<Plane> {
        fn turns(&self) -> &Arc<DeviceTurns> {
            &self.turns
        }
        fn bring_up_added(
            &self,
            info: UblkDeviceInfo,
            _shape: DeviceShape,
            size: u64,
            _backing: Box<dyn BlockBacking>,
        ) -> std::result::Result<Box<dyn PlaneDevice>, Box<Unserved>> {
            self.counted.lock().push(self.turns.starting());
            self.start(info.dev_id, size)
                .map(|device| device as Box<dyn PlaneDevice>)
        }
        fn recover(
            &self,
            info: UblkDeviceInfo,
            _record: &DeviceRecord,
            begin: &mut dyn FnMut() -> Result<()>,
            _backing: Box<dyn BlockBacking>,
        ) -> std::result::Result<Box<dyn PlaneDevice>, Box<Unserved>> {
            begin()?;
            let refused = |what: &str, errno: i32| {
                RemoteError::refused(format!("{what} answers {errno}"), true)
            };
            self.control
                .start_recovery(info.dev_id)
                .map_err(|errno| refused("START_USER_RECOVERY", errno))?;
            let ended = if self.fail_recovery.load(Ordering::Relaxed) {
                Err(5)
            } else {
                self.control.end_recovery(info.dev_id, self.pid)
            };
            match ended {
                Ok(()) => Ok(self.served(info.dev_id)),
                Err(errno) => Err(Box::new(Unserved {
                    error: refused("END_USER_RECOVERY", errno),
                    device: Some(self.served(info.dev_id)),
                })),
            }
        }
        fn recovery(&self) -> DeviceRecovery {
            self.recovery
        }
    }

    impl AheadPlane for Arc<Plane> {
        fn start_fenced(
            &self,
            info: UblkDeviceInfo,
            _shape: DeviceShape,
            size: u64,
        ) -> std::result::Result<Box<dyn FencedDevice>, Box<Unserved>> {
            let device = self.start(info.dev_id, size)?;
            Ok(Box::new(Fenced { device, size }))
        }
    }

    /// A device of [`Plane`], which knows its disk.
    #[derive(Debug)]
    pub(crate) struct Served {
        plane: Arc<Plane>,
        dev_id: u32,
        sequence: Option<u64>,
    }

    impl PlaneDevice for Served {
        fn dev_id(&self) -> u32 {
            self.dev_id
        }
        fn block_path(&self) -> PathBuf {
            self.plane.nodes.join(format!("ublkb{}", self.dev_id))
        }
        fn failure(&self) -> Option<String> {
            let broken = self.plane.kernel.broken.lock();
            let disk = self.sequence.filter(|disk| broken.contains(disk))?;
            Some(format!("disk {disk} is broken"))
        }
        fn open_block(&self) -> Result<BlockFile> {
            let now = self.plane.kernel.sequence(self.dev_id).unwrap_or(0);
            std::fs::create_dir_all(&self.plane.nodes).unwrap();
            std::fs::write(self.block_path(), now.to_string()).unwrap();
            let block = std::fs::File::open(self.block_path()).unwrap();
            Ok(BlockFile::hold(block))
        }
        fn take_down(&self) -> Result<()> {
            let kernel = &self.plane.kernel;
            // A thread of a killed process that a test leaves running reaches no kernel: what it
            // finds of a device that another process has now harms nobody.
            let is_dead = kernel.dead.lock().contains(&self.plane.pid);
            if kernel.sequence(self.dev_id) != self.sequence && !is_dead {
                kernel.fault(format!(
                    "the stop of device {} meets another disk",
                    self.dev_id
                ));
            }
            let control = self.plane.control.as_ref();
            agentrun_ublk::teardown(control, &agentrun_ublk::SystemClock, self.dev_id, || ())
                .map(|_| ())
                .map_err(crate::driver::stock::device_error)
        }
        fn leave(&self) {}
    }

    #[derive(Debug)]
    struct Fenced {
        device: Box<Served>,
        size: u64,
    }

    impl FencedDevice for Fenced {
        fn dev_id(&self) -> u32 {
            self.device.dev_id
        }
        fn size(&self) -> u64 {
            self.size
        }
        fn resize(&mut self, size: u64) -> Result<()> {
            let plane = &self.device.plane;
            if plane.fail_resize.load(Ordering::Relaxed) {
                return Err(RemoteError::refused("UPDATE_SIZE failed", true));
            }
            plane.kernel.resize(self.device.dev_id, size);
            self.size = size;
            plane.resizes.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
        fn failed(&self) -> bool {
            self.device.plane.fail_queues.load(Ordering::Relaxed)
        }
        fn bind(self: Box<Self>, _backing: Box<dyn BlockBacking>) -> Box<dyn PlaneDevice> {
            self.device
        }
        fn retire(self: Box<Self>) -> Result<()> {
            self.device.take_down()
        }
    }

    /// Bytes that nobody reads.
    #[derive(Debug)]
    pub(crate) struct Empty(pub(crate) u64);

    impl BlockBacking for Empty {
        fn size(&self) -> u64 {
            self.0
        }
        fn read_at(
            &self,
            _offset: u64,
            _buf: &mut [u8],
        ) -> std::result::Result<(), agentrun_error::BoxError> {
            Ok(())
        }
    }

    /// A node's directories, a kernel, and this process's turns and mark.
    pub(crate) struct Node {
        pub(crate) dir: tempfile::TempDir,
        pub(crate) marks: PathBuf,
        pub(crate) records: PathBuf,
        /// The records of the started devices.
        pub(crate) started: PathBuf,
        pub(crate) kernel: Arc<Kernel>,
        pub(crate) turns: Arc<DeviceTurns>,
        pub(crate) own: Option<MarkFile>,
    }

    impl Node {
        pub(crate) fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let marks = dir.path().join("marks");
            std::fs::create_dir_all(&marks).unwrap();
            let own = MarkFile::create(&marks, None).unwrap();
            Node {
                marks,
                records: dir.path().join(STOCK_DIR),
                started: dir.path().join(STARTED_DIR),
                dir,
                kernel: Arc::new(Kernel::default()),
                turns: DeviceTurns::new(),
                own: Some(own),
            }
        }

        pub(crate) fn mark(&self) -> DeviceMark {
            self.own.as_ref().unwrap().mark()
        }

        /// The process is gone: its mark's lock goes, its file stays; the next one mints its own.
        pub(crate) fn restart(&mut self) {
            drop(self.own.take());
            self.own = Some(MarkFile::create(&self.marks, None).unwrap());
            self.turns = DeviceTurns::new();
        }

        pub(crate) fn settings(&self, memory_floor: u32) -> StockSettings {
            StockSettings {
                policy: StockPolicy {
                    high_watermark: 64,
                    ..StockPolicy::default()
                },
                memory: MEMORY,
                memory_floor,
                disk: MEMORY,
                disk_floor: 0,
                max_shapes: 4,
                pass_yield: crate::driver::stock::PASS_YIELD,
                records: self.records.clone(),
            }
        }

        pub(crate) fn parts(&self) -> StockParts {
            StockParts {
                control: Arc::clone(&self.kernel) as Arc<dyn ControlCommands>,
                turns: Arc::clone(&self.turns),
                caps: caps(),
                marks: Arc::new(HeldMarks::new(self.mark(), self.marks.clone())),
                hands: DevicesInHand::new(self.started.clone()),
                host: Arc::clone(&self.kernel) as Arc<dyn HostDevices>,
            }
        }

        /// The stock of a process that has nothing of a gone one to take back.
        pub(crate) fn open(&self, settings: StockSettings) -> Arc<PlaneStock> {
            let stock = self.open_unswept(settings);
            stock.start_sweep();
            stock
        }

        /// The stock before its process took anything back: nothing is swept yet.
        pub(crate) fn open_unswept(&self, settings: StockSettings) -> Arc<PlaneStock> {
            PlaneStock::open(self.parts(), settings)
        }

        /// The records: each device and the mark its record holds.
        pub(crate) fn records(&self) -> BTreeMap<u32, String> {
            let Ok(entries) = std::fs::read_dir(&self.records) else {
                return BTreeMap::new();
            };
            // A record being written is under another name until it is whole.
            entries
                .map(|entry| entry.unwrap())
                .filter_map(|entry| {
                    let dev_id = entry.file_name().to_str()?.parse().ok()?;
                    Some((dev_id, std::fs::read_to_string(entry.path()).ok()?))
                })
                .collect()
        }

        /// The started devices that a record of their own names.
        pub(crate) fn started(&self) -> Vec<u32> {
            ids_in(&self.started)
        }

        pub(crate) fn record(&self, dev_id: u32, mark: DeviceMark) {
            std::fs::create_dir_all(&self.records).unwrap();
            std::fs::write(self.records.join(dev_id.to_string()), mark.file_name()).unwrap();
        }

        pub(crate) fn mark_file(&self, mark: DeviceMark) -> bool {
            self.marks.join(mark.file_name()).exists()
        }
    }

    /// The records of `dir` that are named by a device.
    pub(crate) fn ids_in(dir: &Path) -> Vec<u32> {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return Vec::new();
        };
        let mut ids: Vec<u32> = entries
            .filter_map(|entry| entry.ok()?.file_name().to_str()?.parse().ok())
            .collect();
        ids.sort_unstable();
        ids
    }

    /// A mark another process held and let go: its file stays, unlocked.
    pub(crate) fn gone_mark(marks: &Path) -> DeviceMark {
        MarkFile::create(marks, None).unwrap().mark()
    }

    pub(crate) fn until(what: &str, mut done: impl FnMut() -> bool) {
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while !done() {
            assert!(std::time::Instant::now() < deadline, "{what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    pub(crate) fn caps() -> DeviceCapabilities {
        DeviceCapabilities {
            features: FLAGS,
            worker_recovery: true,
            user_copy: true,
            update_size: false,
            cachestat: false,
        }
    }
}

/// The memory chain `text` with `prefetch`, `(first page, pages)` runs, as its recorded order.
pub fn with_prefetch(text: &str, prefetch: &[(u64, u64)]) -> String {
    let frozen = MemoryChainDocument::decode(text.as_bytes()).unwrap();
    let mut document = frozen.document().clone();
    document.prefetch = (prefetch.iter())
        .map(|(first_page, pages)| PageRun {
            first_page: *first_page,
            pages: *pages,
        })
        .collect();
    String::from_utf8(document.freeze().unwrap().bytes().to_vec()).unwrap()
}
