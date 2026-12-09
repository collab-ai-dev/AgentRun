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
    use agentrun_artifact_format::{
        BootstrapExtent, DiskChainDocument, DiskLayer, Extent, FilesystemProfile, RootRole,
    };
    use agentrun_layer_codec::{LayerEncoder, OpenLayer};

    let mut lower = LayerEncoder::new(Vec::new(), size).unwrap();
    lower.data(0, &vec![0x11u8; 64 << 10]).unwrap();
    lower.data(1 << 20, &vec![0x22u8; 64 << 10]).unwrap();
    let lower = lower.finish().unwrap().0;
    let mut upper = LayerEncoder::new(Vec::new(), size).unwrap();
    upper.data(8 << 10, &vec![0x33u8; 4 << 10]).unwrap();
    upper.zero(32 << 10, 4 << 10).unwrap();
    let upper = upper.finish().unwrap().0;
    let mut lowers = Vec::new();
    let mut objects = Vec::new();
    for bytes in [lower, upper] {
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
            fetches: AtomicU32::new(0),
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
        })
    }

    /// Opens a backing of `images` lower images: each a device of its own, or the one the
    /// context names for a reopen.
    fn open_with(&self, ctx: OpenContext, images: usize) -> Result<Box<dyn ServedBacking>> {
        self.opens.pass();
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
