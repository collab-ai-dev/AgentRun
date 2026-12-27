//! What the unit tests share: identities, a memory chain written as objects, a source of bytes
//! in memory, and drivers and planes that serve nothing real.

use std::collections::HashMap;
use std::os::fd::OwnedFd;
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
    DeviceRecord, DeviceShapeRecord, MemoryBackingSpec, Playback, RootfsBackingSpec,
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

fn chain_object(bytes: &[u8]) -> ChainObject {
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
            data: GenerationData::Raw {
                object: chain_object(&data),
            },
            owned_pages,
            zero_pages,
        };
        data_names.push(content(&data));
        objects.push((content(&owned), owned));
        objects.push((content(&zero), zero));
        objects.push((content(&data), data));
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

/// The disk chain of `layers` (LSMT layer files stored whole, base first) for a disk of `size`
/// bytes, with `prefetch` as its prefetch hint: its canonical text and its objects.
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
            layer_size: bytes.len() as u64,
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
            Ok(Box::new(Frames(Some(Bytes::copy_from_slice(slice)))) as Box<dyn SourceBody>)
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
        let device_id = match &ctx.resume {
            Some(record) => {
                if self.lost.lock().contains(&record.device_id) {
                    return Err(RemoteError::refused(
                        format!("device {} is gone", record.device_id),
                        false,
                    ));
                }
                record.device_id
            }
            None => self.next.fetch_add(1, Ordering::Relaxed),
        };
        let path = self.dir.join(format!("ublkb{device_id}"));
        if !path.exists() {
            std::fs::write(&path, format!("device {device_id}")).unwrap();
        }
        self.log
            .lock()
            .opened
            .push((ctx.backing, ctx.resume.as_ref().map(|r| r.device_id)));
        let lowers: Vec<DeviceRecord> = if ctx.resume.is_some() {
            self.log.lock().lowers_resumed.push((
                ctx.backing,
                ctx.lowers.iter().map(|record| record.device_id).collect(),
            ));
            ctx.lowers.clone()
        } else {
            (0..images)
                .map(|_| DeviceRecord {
                    version: RecordVersion::CURRENT,
                    device_id: self.next.fetch_add(1, Ordering::Relaxed),
                    shape: DeviceShapeRecord {
                        queues: 1,
                        queue_depth: 64,
                        max_io_bytes: 256 << 10,
                    },
                    size: 2 << 20,
                    mark: 7,
                })
                .collect()
        };
        ctx.liveness.add(1);
        Ok(Box::new(FakeServed {
            lowers,
            record: DeviceRecord {
                version: RecordVersion::CURRENT,
                device_id,
                shape: DeviceShapeRecord {
                    queues: 1,
                    queue_depth: 64,
                    max_io_bytes: 256 << 10,
                },
                size: 1 << 20,
                mark: 7,
            },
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
}

#[derive(Debug)]
struct FakeServed {
    /// Its lower images' devices.
    lowers: Vec<DeviceRecord>,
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

    fn descriptor(&self) -> Result<Option<OwnedFd>> {
        Ok(Some(OwnedFd::from(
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

    fn lowers(&self) -> Vec<(u32, PathBuf)> {
        self.lowers
            .iter()
            .map(|record| {
                (
                    record.device_id,
                    PathBuf::from(format!("/dev/ublkb{}", record.device_id)),
                )
            })
            .collect()
    }

    fn lower_records(&self) -> Vec<DeviceRecord> {
        self.lowers.clone()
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
            resume: None,
            part: None,
            base: None,
        }),
        playback: Playback::Off,
        playback_install: None,
        playback_budget_pages: 0,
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
        playback_budget_bytes: 0,
        boot_hint: Vec::new(),
        held_base: None,
        lowers: Vec::new(),
        image_reads: None,
        device_root: None,
    }
}

/// A ublk driver's devices as a kernel keeps them, and a node's directories, for the device
/// stock's tests and those of the devices started ahead.
pub(crate) mod stock {
    use std::collections::BTreeMap;
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

    use agentrun_ublk::{
        ControlCommands, DeviceCapabilities, DeviceMark, DeviceShape, DeviceTurns, HostRoom,
        MarkFile, StockPolicy,
    };
    use agentrun_ublk_sys::abi::{
        UBLK_F_USER_COPY, UBLK_F_USER_RECOVERY, UBLK_F_USER_RECOVERY_REISSUE, UBLK_S_DEV_DEAD,
        UBLK_S_DEV_LIVE,
    };
    use agentrun_ublk_sys::{UblkDeviceInfo, UblkParams};
    use parking_lot::Mutex;

    use crate::driver::stock::{HostDevices, PlaneStock, STOCK_DIR, StockParts, StockSettings};

    pub(crate) const MEMORY: DeviceShape = DeviceShape::DEFAULT;
    pub(crate) const FLAGS: u64 =
        UBLK_F_USER_RECOVERY | UBLK_F_USER_RECOVERY_REISSUE | UBLK_F_USER_COPY;

    /// The driver's devices as a kernel keeps them, and the host's count of them.
    #[derive(Debug, Default)]
    pub(crate) struct Kernel {
        pub(crate) devices: Mutex<BTreeMap<u32, UblkDeviceInfo>>,
        pub(crate) next: AtomicU32,
        pub(crate) adds: AtomicU32,
        pub(crate) fail_adds: AtomicBool,
    }

    impl Kernel {
        /// A device another process added: of `shape`, carrying `mark` and `flags`.
        pub(crate) fn add_as(&self, shape: DeviceShape, mark: u64, flags: u64) -> u32 {
            let dev_id = self.next.fetch_add(1, Ordering::Relaxed);
            self.devices.lock().insert(
                dev_id,
                UblkDeviceInfo {
                    nr_hw_queues: shape.queues,
                    queue_depth: shape.queue_depth,
                    max_io_buf_bytes: shape.max_io_bytes,
                    dev_id,
                    state: UBLK_S_DEV_DEAD,
                    flags,
                    ublksrv_flags: mark,
                    ..UblkDeviceInfo::default()
                },
            );
            dev_id
        }

        pub(crate) fn start_as(&self, dev_id: u32, pid: i32) {
            if let Some(info) = self.devices.lock().get_mut(&dev_id) {
                info.state = UBLK_S_DEV_LIVE;
                info.ublksrv_pid = pid;
            }
        }

        pub(crate) fn holds(&self, dev_id: u32) -> bool {
            self.devices.lock().contains_key(&dev_id)
        }

        pub(crate) fn count(&self) -> usize {
            self.devices.lock().len()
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
            let mut added = *info;
            added.dev_id = self.next.fetch_add(1, Ordering::Relaxed);
            added.state = UBLK_S_DEV_DEAD;
            self.devices.lock().insert(added.dev_id, added);
            Ok(added)
        }
        fn info(&self, dev_id: u32) -> std::result::Result<UblkDeviceInfo, i32> {
            self.devices.lock().get(&dev_id).copied().ok_or(19)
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
        fn stop(&self, _dev_id: u32) -> std::result::Result<(), i32> {
            Ok(())
        }
        fn delete(&self, dev_id: u32) -> std::result::Result<(), i32> {
            self.devices.lock().remove(&dev_id).map(|_| ()).ok_or(19)
        }
        fn start_recovery(&self, _dev_id: u32) -> std::result::Result<(), i32> {
            Err(95)
        }
        fn end_recovery(&self, _dev_id: u32, _pid: i32) -> std::result::Result<(), i32> {
            Err(95)
        }
        fn update_size(&self, _dev_id: u32, _sectors: u64) -> std::result::Result<(), i32> {
            Ok(())
        }
    }

    impl HostDevices for Kernel {
        fn devices(&self) -> agentrun_ublk::Result<Vec<u32>> {
            Ok(self.devices.lock().keys().copied().collect())
        }
        fn room(&self) -> agentrun_ublk::Result<HostRoom> {
            Ok(HostRoom {
                limit: 8192,
                count: u32::try_from(self.count()).unwrap_or(u32::MAX),
            })
        }
    }

    /// A node's directories, a kernel, and this process's turns and mark.
    pub(crate) struct Node {
        pub(crate) dir: tempfile::TempDir,
        pub(crate) marks: PathBuf,
        pub(crate) records: PathBuf,
        pub(crate) kernel: Arc<Kernel>,
        pub(crate) turns: Arc<DeviceTurns>,
        pub(crate) own: Option<MarkFile>,
    }

    impl Node {
        pub(crate) fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let marks = dir.path().join("marks");
            std::fs::create_dir_all(&marks).unwrap();
            let records = dir.path().join(STOCK_DIR);
            let own = MarkFile::create(&marks).unwrap();
            Node {
                marks,
                records,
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
            self.own = Some(MarkFile::create(&self.marks).unwrap());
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

        pub(crate) fn open(&self, settings: StockSettings) -> Arc<PlaneStock> {
            PlaneStock::open(
                StockParts {
                    control: Arc::clone(&self.kernel) as Arc<dyn ControlCommands>,
                    turns: Arc::clone(&self.turns),
                    caps: caps(),
                    mark: self.mark(),
                    mark_dir: self.marks.clone(),
                    host: Arc::clone(&self.kernel) as Arc<dyn HostDevices>,
                },
                settings,
            )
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

        pub(crate) fn record(&self, dev_id: u32, mark: DeviceMark) {
            std::fs::create_dir_all(&self.records).unwrap();
            std::fs::write(self.records.join(dev_id.to_string()), mark.file_name()).unwrap();
        }

        pub(crate) fn mark_file(&self, mark: DeviceMark) -> bool {
            self.marks.join(mark.file_name()).exists()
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
