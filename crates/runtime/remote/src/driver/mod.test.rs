use std::collections::HashMap;
use std::os::fd::OwnedFd;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use agentrun_remote_reads::{Engine, EngineSettings};
use agentrun_ublk::{
    BlockBacking, ControlCommands, DeviceMark, DeviceShape, SystemClock, add_device, recover_device,
};
use agentrun_ublk_sys::abi::{UBLK_S_DEV_DEAD, UBLK_S_DEV_LIVE, UBLK_S_DEV_QUIESCED};
use agentrun_ublk_sys::{UblkDeviceInfo, UblkParams};
use parking_lot::Mutex;
use tokio::runtime::Handle;

use super::{DeviceDriver, DevicePlane, DriverSettings, PlaneDevice};
use crate::backing::{BackingDriver, BackingEvents, Liveness, OpenContext, ServedBacking};
use crate::error::{RemoteError, Result};
use crate::fill::FillSources;
use crate::records::backing::{DevicePart, MemoryDeviceSpec};
use crate::records::{RecordDir, RecordWaker};
use crate::testkit::{memory_chain, memory_spec};

/// The driver's devices as a kernel keeps them.
#[derive(Debug, Default)]
struct Kernel {
    devices: Mutex<HashMap<u32, UblkDeviceInfo>>,
    next: AtomicU32,
    /// Devices whose queue failed.
    failed: Mutex<std::collections::HashSet<u32>>,
}

impl Kernel {
    fn set_state(&self, dev_id: u32, state: u16) {
        if let Some(info) = self.devices.lock().get_mut(&dev_id) {
            info.state = state;
        }
    }
}

impl ControlCommands for Kernel {
    fn features(&self) -> std::result::Result<u64, i32> {
        Ok(0)
    }
    fn add(&self, info: &UblkDeviceInfo) -> std::result::Result<UblkDeviceInfo, i32> {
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
    fn start(&self, dev_id: u32, _pid: i32) -> std::result::Result<(), i32> {
        self.set_state(dev_id, UBLK_S_DEV_LIVE);
        Ok(())
    }
    fn stop(&self, dev_id: u32) -> std::result::Result<(), i32> {
        self.set_state(dev_id, UBLK_S_DEV_DEAD);
        Ok(())
    }
    fn delete(&self, dev_id: u32) -> std::result::Result<(), i32> {
        self.devices.lock().remove(&dev_id).map(|_| ()).ok_or(19)
    }
    fn start_recovery(&self, dev_id: u32) -> std::result::Result<(), i32> {
        match self.devices.lock().get(&dev_id) {
            Some(info) if info.state == UBLK_S_DEV_QUIESCED => Ok(()),
            _ => Err(16),
        }
    }
    fn end_recovery(&self, dev_id: u32, _pid: i32) -> std::result::Result<(), i32> {
        self.set_state(dev_id, UBLK_S_DEV_LIVE);
        Ok(())
    }
    fn update_size(&self, _dev_id: u32, _sectors: u64) -> std::result::Result<(), i32> {
        Ok(())
    }
}

/// A plane whose devices are a fake kernel's, serving their backings to the test.
struct Plane {
    kernel: Arc<Kernel>,
    dir: PathBuf,
    served: Served,
    /// The read-ahead its devices were given: device, sectors, repeats.
    read_ahead: Arc<parking_lot::Mutex<Vec<(u32, u64, usize)>>>,
}

impl std::fmt::Debug for Plane {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Plane")
            .field("kernel", &self.kernel)
            .finish()
    }
}

#[derive(Debug)]
struct Device {
    dev_id: u32,
    path: PathBuf,
    kernel: Arc<Kernel>,
    /// The read-ahead each device was given, by device.
    read_ahead: Arc<parking_lot::Mutex<Vec<(u32, u64, usize)>>>,
}

impl PlaneDevice for Device {
    fn dev_id(&self) -> u32 {
        self.dev_id
    }
    fn block_path(&self) -> PathBuf {
        self.path.clone()
    }
    fn failed(&self) -> bool {
        self.kernel.failed.lock().contains(&self.dev_id)
    }
    fn in_flight(&self) -> u64 {
        0
    }
    fn open_block(&self) -> Result<OwnedFd> {
        Ok(OwnedFd::from(std::fs::File::open(&self.path).unwrap()))
    }
    fn give_read_ahead(
        &self,
        sectors: u64,
        again: &'static [std::time::Duration],
        _runtime: &Handle,
    ) -> bool {
        self.read_ahead
            .lock()
            .push((self.dev_id, sectors, again.len()));
        true
    }
    fn take_down(self: Box<Self>) -> Result<()> {
        self.kernel.stop(self.dev_id).ok();
        self.kernel.delete(self.dev_id).ok();
        Ok(())
    }
    fn leave(self: Box<Self>) {}
}

impl Plane {
    fn device(&self, dev_id: u32, backing: Box<dyn BlockBacking>) -> Box<dyn PlaneDevice> {
        let path = self.dir.join(format!("ublkb{dev_id}"));
        std::fs::write(&path, b"device").unwrap();
        self.served.lock().insert(dev_id, Arc::from(backing));
        Box::new(Device {
            dev_id,
            path,
            kernel: Arc::clone(&self.kernel),
            read_ahead: Arc::clone(&self.read_ahead),
        })
    }
}

impl DevicePlane for Plane {
    fn mark(&self) -> u64 {
        5
    }
    fn bring_up(
        &self,
        shape: DeviceShape,
        _size: u64,
        backing: Box<dyn BlockBacking>,
    ) -> Result<Box<dyn PlaneDevice>> {
        let info = add_device(self.kernel.as_ref(), shape, 0, DeviceMark::new(5).unwrap())
            .map_err(|source| RemoteError::Device {
                source,
                location: snafu::location!(),
            })?;
        self.kernel.start(info.dev_id, 1).unwrap();
        Ok(self.device(info.dev_id, backing))
    }
    fn recover(
        &self,
        record: &crate::records::backing::DeviceRecord,
        backing: Box<dyn BlockBacking>,
    ) -> Result<Box<dyn PlaneDevice>> {
        let shape = DeviceShape {
            queues: record.shape.queues,
            queue_depth: record.shape.queue_depth,
            max_io_bytes: record.shape.max_io_bytes,
        };
        recover_device(
            self.kernel.as_ref(),
            &SystemClock,
            record.device_id,
            shape,
            2,
            || Ok(()),
        )
        .map_err(|source| RemoteError::Device {
            source,
            location: snafu::location!(),
        })?;
        Ok(self.device(record.device_id, backing))
    }
    fn recovery(&self) -> agentrun_node_channel::remote::v1::DeviceRecovery {
        agentrun_node_channel::remote::v1::DeviceRecovery::ReattachWorker
    }
}

fn context(
    dir: &std::path::Path,
    resume: Option<crate::records::backing::DeviceRecord>,
) -> OpenContext {
    member(dir, resume, 1)
}

fn member(
    dir: &std::path::Path,
    resume: Option<crate::records::backing::DeviceRecord>,
    backing: u64,
) -> OpenContext {
    let (waker, _) = RecordWaker::new();
    let (events, _) = BackingEvents::new();
    OpenContext {
        backing,
        records: RecordDir::new(dir.to_path_buf(), waker),
        liveness: Liveness::new(),
        events,
        resume,
        lowers: Vec::new(),
        place: crate::backing::OpenPlace::none(),
    }
}

/// The backings a plane's devices serve, by device.
type Served = Arc<Mutex<HashMap<u32, Arc<dyn BlockBacking>>>>;

fn driver(dir: &std::path::Path, kernel: Arc<Kernel>) -> (DeviceDriver<Plane>, Served) {
    driver_with(dir, kernel, DriverSettings::default())
}

/// The read-ahead the driver's devices were given: device, sectors, repeats.
type ReadAheads = Arc<parking_lot::Mutex<Vec<(u32, u64, usize)>>>;

fn driver_reading(
    dir: &std::path::Path,
    kernel: Arc<Kernel>,
    settings: DriverSettings,
) -> (DeviceDriver<Plane>, Served, ReadAheads) {
    let (driver, served) = driver_with(dir, kernel, settings);
    let given = Arc::clone(&driver.plane.read_ahead);
    (driver, served, given)
}

fn driver_with(
    dir: &std::path::Path,
    kernel: Arc<Kernel>,
    settings: DriverSettings,
) -> (DeviceDriver<Plane>, Served) {
    driver_over(dir, kernel, settings, Vec::new())
}

/// A driver whose brokers read `sources` after the store of `dir`.
fn driver_over(
    dir: &std::path::Path,
    kernel: Arc<Kernel>,
    settings: DriverSettings,
    sources: Vec<Arc<dyn agentrun_remote_reads::RemoteSource>>,
) -> (DeviceDriver<Plane>, Served) {
    driver_on(
        dir,
        kernel,
        settings,
        FillSources {
            engine: Engine::new(EngineSettings::default()),
            cache: None,
            sources,
            peers: None,
        },
        (Handle::current(), Handle::current()),
    )
}

/// A driver reading through `sources`, serving on the first runtime of `runtimes` and reading
/// its devices' reads that wait on the second.
fn driver_on(
    dir: &std::path::Path,
    kernel: Arc<Kernel>,
    settings: DriverSettings,
    sources: FillSources,
    (serving, device_reads): (Handle, Handle),
) -> (DeviceDriver<Plane>, Served) {
    let served = Arc::new(Mutex::new(HashMap::new()));
    let plane = Plane {
        kernel,
        dir: dir.join("dev"),
        served: Arc::clone(&served),
        read_ahead: Arc::new(Mutex::new(Vec::new())),
    };
    std::fs::create_dir_all(dir.join("dev")).unwrap();
    let driver = DeviceDriver::new(
        plane,
        sources,
        vec![dir.join("store")],
        settings,
        serving,
        device_reads,
    );
    (driver, served)
}

/// Each of `objects` granted under the test's copy.
fn granted_all(
    objects: &[(agentrun_artifact_format::ObjectName, Vec<u8>)],
) -> Vec<crate::records::backing::Grant> {
    objects
        .iter()
        .map(|(name, _)| crate::records::backing::Grant {
            blob: name.to_string(),
            copy: crate::testkit::copy(),
        })
        .collect()
}

/// Hands `length` bytes at `offset` to `backing`'s detached read and waits for its answer.
async fn read_detached(
    backing: &Arc<dyn BlockBacking>,
    offset: u64,
    length: usize,
) -> (Vec<u8>, std::result::Result<(), String>) {
    let answered = Arc::new(Mutex::new(None));
    let noted = Arc::clone(&answered);
    let done = agentrun_ublk::Detached::new(move |buf, read| {
        *noted.lock() = Some((buf, read.map_err(|error| format!("{error:?}"))));
    });
    assert!(matches!(
        backing.read_detached(offset, length, done),
        agentrun_ublk::Handed::Started
    ));
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(answer) = answered.lock().take() {
            return answer;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the read never landed"
        );
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
}

/// Writes the layers of the disk chain `objects` into the store of `dir`.
fn store_layers(
    dir: &std::path::Path,
    objects: &[(agentrun_artifact_format::ObjectName, Vec<u8>)],
) {
    let store = dir.join("store");
    std::fs::create_dir_all(&store).unwrap();
    for (name, bytes) in objects {
        std::fs::write(store.join(name.to_string()), bytes).unwrap();
    }
}

fn lower(
    manifest: &str,
    recording: bool,
    decoded: Option<PathBuf>,
) -> crate::records::backing::LowerSpec {
    crate::records::backing::LowerSpec {
        manifest: manifest.to_owned(),
        grants: Vec::new(),
        recording,
        decoded,
    }
}

/// A backing of the images `lowers` alone, of execution `backing`, recording into `dir`.
fn images_spec(
    dir: &std::path::Path,
    lowers: Vec<crate::records::backing::LowerSpec>,
) -> crate::records::backing::RootfsBackingSpec {
    let mut spec = crate::testkit::root_spec(dir, 1, "i");
    spec.manifest = String::new();
    spec.lowers = lowers;
    spec
}

/// Opens `spec` on `driver` as backing `backing`, its records under `dir/<backing>`.
fn open_images(
    driver: &Arc<DeviceDriver<Plane>>,
    dir: &std::path::Path,
    spec: &crate::records::backing::RootfsBackingSpec,
    backing: u64,
) -> (Result<Box<dyn ServedBacking>>, BackingEvents) {
    let records = dir.join(format!("member-{backing}"));
    std::fs::create_dir_all(&records).unwrap();
    let ctx = member(&records, None, backing);
    let events = ctx.events.clone();
    let (driver, spec) = (Arc::clone(driver), spec.clone());
    (off_runtime(move || driver.open_rootfs(&spec, ctx)), events)
}

fn off_runtime<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::spawn(work).join().unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_memory_device_serves_its_chain_and_counts_its_reads() {
    let dir = tempfile::tempdir().unwrap();
    let chain = memory_chain(32);
    chain.write_to(&dir.path().join("store"));
    let kernel = Arc::new(Kernel::default());
    let (driver, served) = driver(dir.path(), Arc::clone(&kernel));
    let mut spec = memory_spec(dir.path(), 1, "i");
    spec.manifest = chain.text.clone();
    let ctx = context(dir.path(), None);
    let liveness = Arc::clone(&ctx.liveness);
    let driver = Arc::new(driver);
    let backing = {
        let driver = Arc::clone(&driver);
        off_runtime(move || driver.open_memory(&spec, ctx))
    }
    .unwrap();
    let device = backing.device().unwrap();
    assert_eq!(device.record.size, chain.image.len() as u64);
    assert_eq!(device.record.mark, 5);
    assert!(backing.descriptor().unwrap().is_some());
    let served = served
        .lock()
        .get(&device.record.device_id)
        .cloned()
        .unwrap();
    let mut buf = vec![0u8; chain.image.len()];
    served.read_at(0, &mut buf).unwrap();
    assert_eq!(buf, chain.image);
    assert_eq!(
        liveness.count(),
        1,
        "each answered request moves the liveness count"
    );
    assert_eq!(
        driver.device_recovery(),
        Some(agentrun_node_channel::remote::v1::DeviceRecovery::ReattachWorker)
    );
    backing.close().unwrap();
    assert!(
        kernel.devices.lock().is_empty(),
        "a close takes the device down"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_waiting_read_fetches_an_origin_only_object_under_its_granted_copy() {
    let dir = tempfile::tempdir().unwrap();
    let chain = memory_chain(32);
    // Only the durable origin holds the chain, under its grants' copy: no store, no cache, no
    // peer.
    let origin =
        crate::testkit::MemorySource::origin(chain.objects.clone(), crate::testkit::copy());
    let (driver, served) = driver_over(
        dir.path(),
        Arc::new(Kernel::default()),
        DriverSettings::default(),
        vec![Arc::clone(&origin) as Arc<dyn agentrun_remote_reads::RemoteSource>],
    );
    let mut spec = memory_spec(dir.path(), 1, "i");
    spec.manifest = chain.text.clone();
    spec.grants = granted_all(&chain.objects);
    let ctx = context(dir.path(), None);
    let backing = off_runtime(move || driver.open_memory(&spec, ctx)).unwrap();
    let device = backing.device().unwrap();
    let served = served
        .lock()
        .get(&device.record.device_id)
        .cloned()
        .unwrap();
    // The node holds none of the data: the ring thread declines, and the read waits on a fetch.
    let mut page = vec![0u8; 4096];
    assert!(!served.read_now(4096, &mut page).unwrap());
    let opened = origin.copies.lock().len();
    let (bytes, read) = read_detached(&served, 0, chain.image.len()).await;
    assert_eq!(read, Ok(()));
    assert_eq!(bytes, chain.image);
    let copies = origin.copies.lock();
    assert!(copies.len() > opened, "the read fetched from the origin");
    assert!(
        copies
            .iter()
            .all(|copy| *copy == Some(crate::testkit::copy())),
        "every origin request names the grant's copy: {copies:?}"
    );
    drop(copies);
    backing.close().unwrap();
}

/// A sparse cache that notes the name of every thread that asks it for records: a warm asks
/// on the thread it runs on.
#[derive(Debug)]
struct Watched {
    inner: agentrun_remote_reads::SparseCache,
    threads: Arc<Mutex<std::collections::HashSet<String>>>,
}

impl agentrun_remote_reads::ChunkStore for Watched {
    fn records(
        &self,
        object: &agentrun_remote_reads::ObjectRef,
        range: std::ops::Range<u64>,
    ) -> std::io::Result<Vec<agentrun_artifact_format::ChunkRecord>> {
        let name = std::thread::current().name().unwrap_or("").to_owned();
        self.threads.lock().insert(name);
        self.inner.records(object, range)
    }
    fn read(
        &self,
        object: &agentrun_remote_reads::ObjectRef,
        offset: u64,
        buf: &mut [u8],
    ) -> std::io::Result<()> {
        self.inner.read(object, offset, buf)
    }
    fn write_run(
        &self,
        object: &agentrun_remote_reads::ObjectRef,
        first: u64,
        run: &[bytes::Bytes],
    ) -> std::io::Result<()> {
        self.inner.write_run(object, first, run)
    }
    fn clear(
        &self,
        object: &agentrun_remote_reads::ObjectRef,
        range: std::ops::Range<u64>,
    ) -> std::io::Result<()> {
        self.inner.clear(object, range)
    }
    fn known_present(
        &self,
        object: &agentrun_remote_reads::ObjectRef,
        range: std::ops::Range<u64>,
    ) -> bool {
        self.inner.known_present(object, range)
    }
    fn read_known(
        &self,
        object: &agentrun_remote_reads::ObjectRef,
        offset: u64,
        buf: &mut [u8],
    ) -> std::io::Result<bool> {
        self.inner.read_known(object, offset, buf)
    }
    fn read_known_now(
        &self,
        object: &agentrun_remote_reads::ObjectRef,
        offset: u64,
        buf: &mut [u8],
    ) -> std::io::Result<bool> {
        self.inner.read_known_now(object, offset, buf)
    }
    fn records_now(
        &self,
        object: &agentrun_remote_reads::ObjectRef,
        range: std::ops::Range<u64>,
    ) -> std::io::Result<Option<Vec<agentrun_artifact_format::ChunkRecord>>> {
        self.inner.records_now(object, range)
    }
    fn read_now(
        &self,
        object: &agentrun_remote_reads::ObjectRef,
        offset: u64,
        buf: &mut [u8],
    ) -> std::io::Result<bool> {
        self.inner.read_now(object, offset, buf)
    }
    fn hold(&self, name: &agentrun_artifact_format::ObjectName) {
        self.inner.hold(name);
    }
    fn let_go(&self, name: &agentrun_artifact_format::ObjectName) {
        self.inner.let_go(name);
    }
}

#[test]
fn a_memory_device_s_playback_fetch_runs_on_the_serving_runtime() {
    let runtime = |name: &str| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name(name)
            .enable_all()
            .build()
            .unwrap()
    };
    let (serving, device_reads) = (runtime("serving"), runtime("remote-reads"));
    let dir = tempfile::tempdir().unwrap();
    let chain = memory_chain(32);
    // The chain is fetched from a source into the cache: the store holds none of it.
    let source = crate::testkit::MemorySource::with(chain.objects.clone());
    let threads = Arc::new(Mutex::new(std::collections::HashSet::new()));
    let cache = Arc::new(Watched {
        inner: agentrun_remote_reads::SparseCache::new(&dir.path().join("sparse")).unwrap(),
        threads: Arc::clone(&threads),
    });
    let (driver, _served) = driver_on(
        dir.path(),
        Arc::new(Kernel::default()),
        DriverSettings::default(),
        FillSources {
            engine: Engine::new(EngineSettings::default()),
            cache: Some(cache),
            sources: vec![Arc::clone(&source) as Arc<dyn agentrun_remote_reads::RemoteSource>],
            peers: None,
        },
        (serving.handle().clone(), device_reads.handle().clone()),
    );
    let mut spec = memory_spec(dir.path(), 1, "i");
    spec.manifest = chain.text.clone();
    spec.playback = crate::records::backing::Playback::NewestGeneration;
    spec.playback_budget_pages = 256;
    // Opened on a thread of neither runtime, as a block-file thread opens it.
    let backing = driver
        .open_memory(&spec, context(dir.path(), None))
        .unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while threads.lock().is_empty() {
        assert!(
            std::time::Instant::now() < deadline,
            "the playback warmed nothing"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
    // Let every warm the plan started run.
    std::thread::sleep(Duration::from_millis(100));
    let threads = threads.lock().clone();
    assert!(
        threads.contains("serving") && !threads.contains("remote-reads"),
        "every warm runs on the serving runtime, none on the device reads': {threads:?}"
    );
    backing.close().unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_memory_device_records_its_first_reads_and_a_flush_publishes_them() {
    let dir = tempfile::tempdir().unwrap();
    let chain = memory_chain(32);
    chain.write_to(&dir.path().join("store"));
    let (driver, served) = driver(dir.path(), Arc::new(Kernel::default()));
    let mut spec = memory_spec(dir.path(), 1, "i");
    spec.manifest = chain.text.clone();
    let records = dir.path().join("member");
    std::fs::create_dir_all(&records).unwrap();
    let ctx = context(&records, None);
    let backing = off_runtime(move || driver.open_memory(&spec, ctx)).unwrap();
    let device = backing.device().unwrap();
    let served = served
        .lock()
        .get(&device.record.device_id)
        .cloned()
        .unwrap();
    // Pages 5 and 6, then 2 (half a page), then 5 again and 7 to 9.
    let mut buf = vec![0u8; 2 * 4096];
    served.read_at(5 * 4096, &mut buf).unwrap();
    let mut half = vec![0u8; 2048];
    served.read_at(2 * 4096 + 1024, &mut half).unwrap();
    let mut buf = vec![0u8; 5 * 4096];
    served.read_at(5 * 4096, &mut buf).unwrap();
    backing.flush_reads().unwrap();
    let path = records.join(crate::records::backing::MEMORY_READS);
    let record: crate::records::backing::MemoryReadRecord =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(record.reads, 3);
    assert!(!record.full);
    assert_eq!(record.runs, vec![[5, 2], [2, 1], [7, 3]]);
    // A later flush publishes the record as it grew.
    let mut buf = vec![0u8; 4096];
    served.read_at(0, &mut buf).unwrap();
    backing.flush_reads().unwrap();
    let record: crate::records::backing::MemoryReadRecord =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(record.reads, 4);
    assert_eq!(record.runs, vec![[5, 2], [2, 1], [7, 3], [0, 1]]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_root_device_records_its_first_reads_in_blocks_and_a_flush_publishes_them() {
    let dir = tempfile::tempdir().unwrap();
    let (text, objects) = crate::testkit::disk_chain(4 << 20, &[]);
    let store = dir.path().join("store");
    std::fs::create_dir_all(&store).unwrap();
    for (name, bytes) in &objects {
        std::fs::write(store.join(name.to_string()), bytes).unwrap();
    }
    let (driver, served) = driver(dir.path(), Arc::new(Kernel::default()));
    let mut spec = crate::testkit::root_spec(dir.path(), 1, "i");
    spec.manifest = text;
    let records = dir.path().join("root");
    std::fs::create_dir_all(&records).unwrap();
    let ctx = context(&records, None);
    let backing = off_runtime(move || driver.open_rootfs(&spec, ctx)).unwrap();
    let device = backing.device().unwrap();
    let served = served
        .lock()
        .get(&device.record.device_id)
        .cloned()
        .unwrap();
    // Part of block 2, then blocks 256 and 257, then blocks 2 and 3.
    let mut part = vec![0u8; 512];
    served.read_at(8192 + 100, &mut part).unwrap();
    assert!(
        part.iter().all(|byte| *byte == 0x33),
        "the top layer's block"
    );
    let mut buf = vec![0u8; 8192];
    served.read_at(1 << 20, &mut buf).unwrap();
    assert!(buf.iter().all(|byte| *byte == 0x22), "the base's block");
    served.read_at(8192, &mut buf).unwrap();
    backing.flush_reads().unwrap();
    let path = records.join(crate::records::backing::ROOT_READS);
    let record: crate::records::backing::DiskReadRecord =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(record.reads, 3);
    assert!(!record.full);
    assert_eq!(record.block_bytes, 4096);
    assert_eq!(record.runs, vec![[2, 1], [256, 2], [3, 1]]);
    assert_eq!(
        record.extents(),
        vec![(8192, 4096), (1 << 20, 8192), (12_288, 4096)]
    );
    backing.close().unwrap();
}

#[test]
fn a_root_device_records_in_its_logical_blocks_and_never_below_a_page() {
    assert_eq!(super::read_block_bytes(512), 4096);
    assert_eq!(super::read_block_bytes(4096), 4096);
    assert_eq!(super::read_block_bytes(16_384), 16_384);
}

#[tokio::test(flavor = "multi_thread")]
async fn only_the_founder_of_a_shared_device_publishes_its_read_record() {
    let dir = tempfile::tempdir().unwrap();
    let chain = memory_chain(32);
    chain.write_to(&dir.path().join("store"));
    let (driver, served) = driver(dir.path(), Arc::new(Kernel::default()));
    let driver = Arc::new(driver);
    let mut spec = memory_spec(dir.path(), 1, "i");
    spec.manifest = chain.text.clone();
    let open = |backing: u64| {
        let records = dir.path().join(format!("member-{backing}"));
        std::fs::create_dir_all(&records).unwrap();
        let driver = Arc::clone(&driver);
        let mut spec = spec.clone();
        spec.execution = backing;
        let ctx = member(&records, None, backing);
        (off_runtime(move || driver.open_memory(&spec, ctx)), records)
    };
    let (founder, founder_records) = open(1);
    let (joined, joined_records) = open(2);
    let (founder, joined) = (founder.unwrap(), joined.unwrap());
    let device = joined.device().unwrap().record.device_id;
    let served = served.lock().get(&device).cloned().unwrap();
    let mut buf = vec![0u8; 4096];
    served.read_at(3 * 4096, &mut buf).unwrap();
    founder.flush_reads().unwrap();
    joined.flush_reads().unwrap();
    let path = founder_records.join(crate::records::backing::MEMORY_READS);
    let record: crate::records::backing::MemoryReadRecord =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(record.runs, vec![[3, 1]]);
    assert!(
        !joined_records
            .join(crate::records::backing::MEMORY_READS)
            .exists(),
        "a member that joined publishes no record"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_part_device_publishes_no_read_record() {
    let dir = tempfile::tempdir().unwrap();
    let chain = memory_chain(32);
    chain.write_to(&dir.path().join("store"));
    let (driver, _) = driver(dir.path(), Arc::new(Kernel::default()));
    let mut spec = memory_spec(dir.path(), 1, "i");
    spec.manifest = chain.text.clone();
    spec.device = Some(MemoryDeviceSpec {
        queues: 1,
        queue_depth: 64,
        max_io_bytes: 256 << 10,
        resume: None,
        part: Some(DevicePart {
            chain: "c".into(),
            first: 1,
            last: 1,
        }),
        base: Some(dir.path().join("memory.base")),
    });
    let ctx = context(dir.path(), None);
    let backing = off_runtime(move || driver.open_memory(&spec, ctx)).unwrap();
    backing.flush_reads().unwrap();
    assert!(
        !dir.path()
            .join(crate::records::backing::MEMORY_READS)
            .exists()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_part_device_presents_its_packed_pages() {
    let dir = tempfile::tempdir().unwrap();
    let chain = memory_chain(32);
    chain.write_to(&dir.path().join("store"));
    let (driver, served) = driver(dir.path(), Arc::new(Kernel::default()));
    let mut spec = memory_spec(dir.path(), 1, "i");
    spec.manifest = chain.text.clone();
    spec.device = Some(MemoryDeviceSpec {
        queues: 1,
        queue_depth: 64,
        max_io_bytes: 256 << 10,
        resume: None,
        part: Some(DevicePart {
            chain: "c".into(),
            first: 1,
            last: 1,
        }),
        base: None,
    });
    let ctx = context(dir.path(), None);
    let backing = off_runtime(move || driver.open_memory(&spec, ctx)).unwrap();
    let device = backing.device().unwrap();
    assert!(device.record.size < chain.image.len() as u64);
    // Its map is what generation 1 owns: pages 1 and 2 of data, page 5 zero.
    let map = device.part_map.clone().unwrap();
    let owned: Vec<(u64, agentrun_cow::Ownership)> = map.owned().collect();
    assert_eq!(
        owned,
        vec![
            (1, agentrun_cow::Ownership::Data),
            (2, agentrun_cow::Ownership::Data),
            (5, agentrun_cow::Ownership::Zero),
        ]
    );
    assert_eq!(map.size(), chain.image.len() as u64);
    let served = served
        .lock()
        .get(&device.record.device_id)
        .cloned()
        .unwrap();
    let mut first = vec![0u8; 4096];
    served.read_at(0, &mut first).unwrap();
    assert_eq!(
        &first[..],
        &chain.image[4096..8192],
        "the part's first packed page is page 1"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_part_over_no_base_presents_the_generations_below_it_as_a_device_too() {
    let dir = tempfile::tempdir().unwrap();
    let chain = memory_chain(32);
    chain.write_to(&dir.path().join("store"));
    let (driver, served) = driver(dir.path(), Arc::new(Kernel::default()));
    let driver = Arc::new(driver);
    let mut spec = memory_spec(dir.path(), 1, "i");
    spec.manifest = chain.text.clone();
    let part = |base: Option<std::path::PathBuf>| MemoryDeviceSpec {
        queues: 1,
        queue_depth: 64,
        max_io_bytes: 256 << 10,
        resume: None,
        part: Some(DevicePart {
            chain: "c".into(),
            first: 1,
            last: 1,
        }),
        base,
    };
    let open = |device: MemoryDeviceSpec, backing: u64| {
        let records = dir.path().join(format!("member-{backing}"));
        std::fs::create_dir_all(&records).unwrap();
        let driver = Arc::clone(&driver);
        let mut spec = spec.clone();
        spec.execution = backing;
        spec.device = Some(device);
        let ctx = member(&records, None, backing);
        off_runtime(move || driver.open_memory(&spec, ctx)).unwrap()
    };
    let paired = open(part(None), 1);
    let device = paired.device().unwrap();
    let base = device.base_device.clone().expect("the base's device");
    assert_ne!(base, device.block_device);
    // The base is generation 0 alone, at the image's offsets: page 1 is generation 0's.
    let below = served
        .lock()
        .values()
        .find(|served| served.size() == chain.image.len() as u64)
        .cloned()
        .expect("a device of the image's size");
    let mut page = vec![0u8; 4096];
    below.read_at(4096, &mut page).unwrap();
    assert_eq!(
        page,
        crate::testkit::page_bytes(0, 1),
        "page 1 is generation 0's"
    );
    // A part over a base the opener maps presents none, and joins the same part device.
    let mapped = open(part(Some(dir.path().join("image"))), 2);
    let alone = mapped.device().unwrap();
    assert_eq!(alone.base_device, None);
    assert_eq!(alone.record.device_id, device.record.device_id);
    // A second pair joins both devices; the base stays while one member stands.
    let again = open(part(None), 3);
    assert_eq!(again.device().unwrap().base_device, Some(base.clone()));
    paired.close().unwrap();
    assert!(again.device().is_some());
    again.close().unwrap();
    mapped.close().unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_replacement_takes_a_quiesced_device_back() {
    let dir = tempfile::tempdir().unwrap();
    let chain = memory_chain(32);
    chain.write_to(&dir.path().join("store"));
    let kernel = Arc::new(Kernel::default());
    let (driver, _) = driver(dir.path(), Arc::clone(&kernel));
    let mut spec = memory_spec(dir.path(), 1, "i");
    spec.manifest = chain.text.clone();
    let driver = Arc::new(driver);
    let first = {
        let (driver, spec, ctx) = (Arc::clone(&driver), spec.clone(), context(dir.path(), None));
        off_runtime(move || driver.open_memory(&spec, ctx))
    }
    .unwrap();
    let record = first.device().unwrap().record;
    first.leave();
    // The process died: the kernel holds the device's requests for a replacement.
    kernel.set_state(record.device_id, UBLK_S_DEV_QUIESCED);
    let (replacement, _) = self::driver(dir.path(), Arc::clone(&kernel));
    let taken = {
        let (spec, ctx) = (spec.clone(), context(dir.path(), Some(record.clone())));
        off_runtime(move || replacement.open_memory(&spec, ctx))
    }
    .unwrap();
    assert_eq!(taken.device().unwrap().record, record);
    assert_eq!(
        kernel.devices.lock().get(&record.device_id).unwrap().state,
        UBLK_S_DEV_LIVE
    );
    let mut wrong = record.clone();
    wrong.size += 4096;
    let (other, _) = self::driver(dir.path(), Arc::clone(&kernel));
    let refused = {
        let ctx = context(dir.path(), Some(wrong));
        off_runtime(move || other.open_memory(&spec, ctx))
    };
    assert!(
        refused.is_err(),
        "a device of another size is not this chain's"
    );
    let _ = Duration::ZERO;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pager_or_an_image_that_does_not_decode_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let kernel = Arc::new(Kernel::default());
    let (driver, _) = driver(dir.path(), Arc::clone(&kernel));
    let driver = Arc::new(driver);
    let mut spec = memory_spec(dir.path(), 1, "i");
    spec.device = None;
    let refused = {
        let (driver, ctx) = (Arc::clone(&driver), context(dir.path(), None));
        off_runtime(move || driver.open_memory(&spec, ctx))
    };
    assert!(refused.is_err());
    let open = |root: crate::records::backing::RootfsBackingSpec| {
        let (driver, ctx) = (Arc::clone(&driver), context(dir.path(), None));
        off_runtime(move || driver.open_rootfs(&root, ctx))
    };
    // An image whose chain does not decode, shared or read from its decoded file.
    let decoded = dir.path().join("decoded.img");
    std::fs::write(&decoded, vec![0u8; 4096]).unwrap();
    let mut root = crate::testkit::root_spec(dir.path(), 1, "i");
    root.lowers = vec![lower("{}", false, None)];
    assert!(open(root.clone()).is_err());
    root.lowers = vec![lower("{}", false, Some(decoded.clone()))];
    let refused = open(root).unwrap_err();
    assert!(!refused.refusal().1, "{refused}");
    assert!(
        refused
            .to_string()
            .contains("an image's chain does not decode"),
        "{refused}"
    );
    // A decoded file of another size than its chain's disk.
    let (text, _) = crate::testkit::disk_chain(4 << 20, &[]);
    let refused = open(images_spec(
        dir.path(),
        vec![lower(&text, false, Some(decoded))],
    ))
    .unwrap_err();
    assert!(
        refused
            .to_string()
            .contains("holds 4096 bytes, not the 4194304 its chain holds"),
        "{refused}"
    );
    // A backing of no disk and no image.
    let refused = open(images_spec(dir.path(), Vec::new())).unwrap_err();
    assert!(
        refused
            .to_string()
            .contains("a root backing of no disk and no image"),
        "{refused}"
    );
    assert!(kernel.devices.lock().is_empty(), "no device was left up");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_backing_of_recording_images_alone_records_each_image_and_a_flush_publishes_them() {
    let dir = tempfile::tempdir().unwrap();
    let (chained, objects) = crate::testkit::disk_chain(4 << 20, &[]);
    store_layers(dir.path(), &objects);
    let (flat, _) = crate::testkit::disk_chain(2 << 20, &[]);
    let decoded = dir.path().join("decoded.img");
    let mut image = vec![0u8; 2 << 20];
    image[16384..20480].fill(0x44);
    std::fs::write(&decoded, &image).unwrap();
    let (driver, served) = driver(dir.path(), Arc::new(Kernel::default()));
    let mut spec = crate::testkit::root_spec(dir.path(), 1, "i");
    spec.manifest = String::new();
    spec.lowers = vec![
        lower(&chained, true, None),
        lower(&flat, true, Some(decoded)),
    ];
    let records = dir.path().join("root");
    std::fs::create_dir_all(&records).unwrap();
    let ctx = context(&records, None);
    let backing = off_runtime(move || driver.open_rootfs(&spec, ctx)).unwrap();
    let lowers = backing.lowers();
    assert_eq!(lowers.len(), 2);
    // The first image stands where a root device would: its owner names it.
    let device = backing.device().unwrap();
    assert_eq!(device.record.device_id, lowers[0].0);
    assert_eq!(device.block_device, lowers[0].1);
    assert!(backing.descriptor().unwrap().is_some());
    let first = served.lock().get(&lowers[0].0).cloned().unwrap();
    let second = served.lock().get(&lowers[1].0).cloned().unwrap();
    let mut buf = vec![0u8; 8192];
    first.read_at(1 << 20, &mut buf).unwrap();
    assert!(
        buf.iter().all(|byte| *byte == 0x22),
        "the chain's base block"
    );
    first.read_at(0, &mut buf[..4096]).unwrap();
    // The decoded image is read in place of its chain.
    second.read_at(16384, &mut buf[..4096]).unwrap();
    assert!(
        buf[..4096].iter().all(|byte| *byte == 0x44),
        "the decoded file's block"
    );
    backing.flush_reads().unwrap();
    let read = |index: usize| -> crate::records::backing::DiskReadRecord {
        let path = records.join(crate::records::backing::lower_reads(index));
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap()
    };
    assert_eq!(read(0).runs, vec![[256, 2], [0, 1]]);
    assert_eq!(read(0).block_bytes, 4096);
    assert_eq!(read(1).runs, vec![[4, 1]]);
    // A backing of images alone keeps no root record.
    assert!(!records.join(crate::records::backing::ROOT_READS).exists());
    backing.close().unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_root_backing_serves_its_images_beside_its_disk_and_takes_every_device_down() {
    let dir = tempfile::tempdir().unwrap();
    let (disk, objects) = crate::testkit::disk_chain(4 << 20, &[]);
    store_layers(dir.path(), &objects);
    let (image, objects) = crate::testkit::disk_chain(2 << 20, &[]);
    store_layers(dir.path(), &objects);
    let kernel = Arc::new(Kernel::default());
    let (driver, served) = driver(dir.path(), Arc::clone(&kernel));
    let driver = Arc::new(driver);
    let mut spec = crate::testkit::root_spec(dir.path(), 1, "i");
    spec.manifest = disk;
    spec.lowers = vec![lower(&image, false, None)];
    let records = dir.path().join("root");
    std::fs::create_dir_all(&records).unwrap();
    let backing = {
        let (driver, spec, ctx) = (Arc::clone(&driver), spec.clone(), context(&records, None));
        off_runtime(move || driver.open_rootfs(&spec, ctx))
    }
    .unwrap();
    let device = backing.device().unwrap();
    let lowers = backing.lowers();
    assert_eq!(lowers.len(), 1);
    assert_ne!(
        device.record.device_id, lowers[0].0,
        "the root has its own device"
    );
    assert_eq!(device.record.size, 4 << 20);
    assert_eq!(backing.lower_records()[0].size, 2 << 20);
    assert_eq!(kernel.devices.lock().len(), 2);
    let image_device = served.lock().get(&lowers[0].0).cloned().unwrap();
    let mut buf = vec![0u8; 4096];
    image_device.read_at(0, &mut buf).unwrap();
    assert!(
        buf.iter().all(|byte| *byte == 0x11),
        "the image's base block"
    );
    backing.flush_reads().unwrap();
    assert!(records.join(crate::records::backing::ROOT_READS).exists());
    assert!(
        !records
            .join(crate::records::backing::lower_reads(0))
            .exists(),
        "a shared image records nothing"
    );
    backing.close().unwrap();
    assert!(
        kernel.devices.lock().is_empty(),
        "a close takes every device down"
    );
    assert!(driver.image_devices().standing().is_empty());
    // A root whose chain does not open takes the images it served down.
    spec.manifest = "{}".into();
    let refused = {
        let ctx = context(&records, None);
        let driver = Arc::clone(&driver);
        off_runtime(move || driver.open_rootfs(&spec, ctx))
    };
    assert!(refused.is_err());
    assert!(kernel.devices.lock().is_empty());
    assert!(driver.image_devices().standing().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn executions_over_one_image_share_its_device_until_the_last_leaves() {
    let dir = tempfile::tempdir().unwrap();
    let (image, objects) = crate::testkit::disk_chain(4 << 20, &[]);
    store_layers(dir.path(), &objects);
    let kernel = Arc::new(Kernel::default());
    let (driver, _) = driver(dir.path(), Arc::clone(&kernel));
    let driver = Arc::new(driver);
    let spec = images_spec(dir.path(), vec![lower(&image, false, None)]);
    let (first, _) = open_images(&driver, dir.path(), &spec, 1);
    let (second, _) = open_images(&driver, dir.path(), &spec, 2);
    let (first, second) = (first.unwrap(), second.unwrap());
    assert_eq!(
        first.lowers(),
        second.lowers(),
        "the second joins the first's device"
    );
    assert_eq!(kernel.devices.lock().len(), 1);
    let standing = driver.image_devices().standing();
    assert_eq!(standing.len(), 1);
    assert_eq!(standing[0].members(), vec![1, 2]);
    assert!(driver.shared().standing().is_empty(), "no memory device");
    first.close().unwrap();
    assert_eq!(kernel.devices.lock().len(), 1, "a member remains");
    second.close().unwrap();
    assert!(
        kernel.devices.lock().is_empty(),
        "the last member's leave deletes it"
    );
    assert!(driver.image_devices().standing().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_recording_or_decoded_image_gets_a_device_of_its_own() {
    let dir = tempfile::tempdir().unwrap();
    let (image, objects) = crate::testkit::disk_chain(4 << 20, &[]);
    store_layers(dir.path(), &objects);
    let decoded = dir.path().join("decoded.img");
    std::fs::write(&decoded, vec![0u8; 4 << 20]).unwrap();
    let kernel = Arc::new(Kernel::default());
    let (driver, _) = driver(dir.path(), Arc::clone(&kernel));
    let driver = Arc::new(driver);
    let shared = images_spec(dir.path(), vec![lower(&image, false, None)]);
    let recording = images_spec(dir.path(), vec![lower(&image, true, None)]);
    let held = images_spec(dir.path(), vec![lower(&image, false, Some(decoded))]);
    let (first, _) = open_images(&driver, dir.path(), &shared, 1);
    let (second, _) = open_images(&driver, dir.path(), &recording, 2);
    let (third, _) = open_images(&driver, dir.path(), &held, 3);
    let (first, second, third) = (first.unwrap(), second.unwrap(), third.unwrap());
    let devices: std::collections::HashSet<u32> = [&first, &second, &third]
        .iter()
        .map(|backing| backing.lowers()[0].0)
        .collect();
    assert_eq!(devices.len(), 3, "each its own device");
    assert_eq!(kernel.devices.lock().len(), 3);
    let standing = driver.image_devices().standing();
    assert_eq!(
        standing.len(),
        1,
        "only the shared image's device is the node's"
    );
    assert_eq!(standing[0].members(), vec![1]);
    for backing in [first, second, third] {
        backing.close().unwrap();
    }
    assert!(kernel.devices.lock().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn another_read_admission_is_another_device() {
    let dir = tempfile::tempdir().unwrap();
    let (image, objects) = crate::testkit::disk_chain(4 << 20, &[]);
    store_layers(dir.path(), &objects);
    let kernel = Arc::new(Kernel::default());
    let (driver, _) = driver(dir.path(), Arc::clone(&kernel));
    let driver = Arc::new(driver);
    let mut one = images_spec(dir.path(), vec![lower(&image, false, None)]);
    one.read_admission = Some(serde_json::json!({"origins": ["origin-a"]}));
    let mut other = one.clone();
    other.read_admission = Some(serde_json::json!({"origins": ["origin-b"]}));
    let (first, _) = open_images(&driver, dir.path(), &one, 1);
    let (second, _) = open_images(&driver, dir.path(), &other, 2);
    let (first, second) = (first.unwrap(), second.unwrap());
    assert_ne!(first.lowers()[0].0, second.lowers()[0].0);
    assert_eq!(driver.image_devices().standing().len(), 2);
    // Another grant of the same image under the same admission joins it.
    let mut granted = one.clone();
    granted.lowers[0].grants = vec![crate::records::backing::Grant {
        blob: "rootfs/image".into(),
        copy: crate::testkit::copy(),
    }];
    let (third, _) = open_images(&driver, dir.path(), &granted, 3);
    let third = third.unwrap();
    assert_eq!(third.lowers(), first.lowers());
    for backing in [first, second, third] {
        backing.close().unwrap();
    }
    assert!(kernel.devices.lock().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn an_open_past_the_shared_image_device_bound_is_refused_before_it_joins_any() {
    let dir = tempfile::tempdir().unwrap();
    let (first_image, objects) = crate::testkit::disk_chain(4 << 20, &[]);
    store_layers(dir.path(), &objects);
    let (second_image, objects) = crate::testkit::disk_chain(2 << 20, &[]);
    store_layers(dir.path(), &objects);
    let kernel = Arc::new(Kernel::default());
    let (driver, _) = driver_with(
        dir.path(),
        Arc::clone(&kernel),
        DriverSettings {
            max_image_devices: 1,
            ..DriverSettings::default()
        },
    );
    let driver = Arc::new(driver);
    let one = images_spec(dir.path(), vec![lower(&first_image, false, None)]);
    let (first, _) = open_images(&driver, dir.path(), &one, 1);
    let first = first.unwrap();
    let both = images_spec(
        dir.path(),
        vec![
            lower(&first_image, false, None),
            lower(&second_image, false, None),
        ],
    );
    let (refused, _) = open_images(&driver, dir.path(), &both, 2);
    let refused = refused.unwrap_err();
    assert!(refused.refusal().1, "{refused}");
    assert!(
        refused
            .to_string()
            .contains("serves 1 shared image devices of the 1"),
        "{refused}"
    );
    assert_eq!(kernel.devices.lock().len(), 1, "nothing was joined");
    assert_eq!(driver.image_devices().standing()[0].members(), vec![1]);
    // An open of the image a device serves already joins it, whatever the bound.
    let (joined, _) = open_images(&driver, dir.path(), &one, 3);
    let joined = joined.unwrap();
    assert_eq!(joined.lowers(), first.lowers());
    // A recording image's own device is not a shared one, and the bound leaves it be.
    let recording = images_spec(dir.path(), vec![lower(&second_image, true, None)]);
    let (own, _) = open_images(&driver, dir.path(), &recording, 4);
    let own = own.unwrap();
    for backing in [first, joined, own] {
        backing.close().unwrap();
    }
    assert!(kernel.devices.lock().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn only_the_open_that_founds_an_image_device_plays_it_back() {
    let dir = tempfile::tempdir().unwrap();
    let (text, objects) = crate::testkit::disk_chain(4 << 20, &[(0, 4096)]);
    store_layers(dir.path(), &objects);
    let decoded = dir.path().join("decoded.img");
    std::fs::write(&decoded, vec![0u8; 4 << 20]).unwrap();
    let (driver, _) = driver(dir.path(), Arc::new(Kernel::default()));
    let driver = Arc::new(driver);
    let serve = |spec: crate::records::backing::RootfsBackingSpec, backing: u64| {
        let driver = Arc::clone(&driver);
        let records = dir.path().join(format!("member-{backing}"));
        std::fs::create_dir_all(&records).unwrap();
        off_runtime(move || {
            let broker = driver
                .broker_for(agentrun_remote_reads::BrokerKind::Disk, None, None, None)
                .unwrap();
            let ctx = member(&records, None, backing);
            let lowers = driver.serve_lowers(&spec, &broker, &ctx).unwrap();
            let plays: Vec<bool> = lowers.devices.iter().map(|lower| lower.plays).collect();
            (plays, lowers)
        })
    };
    let (founder, founded) = serve(
        images_spec(
            dir.path(),
            vec![
                lower(&text, false, None),
                lower(&text, true, None),
                lower(&text, false, Some(decoded)),
            ],
        ),
        1,
    );
    assert_eq!(
        founder,
        vec![true, false, true],
        "the founder plays its shared and its own image back, never a recording one"
    );
    let (joiner, joined) = serve(images_spec(dir.path(), vec![lower(&text, false, None)]), 2);
    assert_eq!(joiner, vec![false], "a joining open plays nothing");
    joined.take_down().unwrap();
    founded.take_down().unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_replacement_takes_a_shared_image_device_back_and_another_member_joins_it() {
    let dir = tempfile::tempdir().unwrap();
    let (text, objects) = crate::testkit::disk_chain(4 << 20, &[(0, 4096)]);
    store_layers(dir.path(), &objects);
    let kernel = Arc::new(Kernel::default());
    let (driver, _) = driver(dir.path(), Arc::clone(&kernel));
    let driver = Arc::new(driver);
    let spec = images_spec(dir.path(), vec![lower(&text, false, None)]);
    let (first, _) = open_images(&driver, dir.path(), &spec, 1);
    let (second, _) = open_images(&driver, dir.path(), &spec, 2);
    let (first, second) = (first.unwrap(), second.unwrap());
    let record = first.lower_records()[0].clone();
    assert_eq!(second.lower_records(), vec![record.clone()]);
    first.leave();
    second.leave();
    assert_eq!(kernel.devices.lock().len(), 1, "a leave keeps the device");
    // The process died: the kernel holds the device's requests for a replacement.
    kernel.set_state(record.device_id, UBLK_S_DEV_QUIESCED);
    let (replacement, _) = self::driver(dir.path(), Arc::clone(&kernel));
    let replacement = Arc::new(replacement);
    let reopen = |backing: u64| {
        let replacement = Arc::clone(&replacement);
        let (spec, record) = (spec.clone(), record.clone());
        let records = dir.path().join(format!("member-{backing}"));
        off_runtime(move || {
            let broker = replacement
                .broker_for(agentrun_remote_reads::BrokerKind::Disk, None, None, None)
                .unwrap();
            // A backing of the images alone names its first image's device as its own.
            let mut ctx = member(&records, Some(record.clone()), backing);
            ctx.lowers = vec![record];
            let lowers = replacement.serve_lowers(&spec, &broker, &ctx).unwrap();
            let plays: Vec<bool> = lowers.devices.iter().map(|lower| lower.plays).collect();
            (plays, lowers)
        })
    };
    let (taken_plays, taken) = reopen(1);
    assert_eq!(taken.devices[0].record, record, "the device is taken back");
    assert_eq!(
        kernel.devices.lock().get(&record.device_id).unwrap().state,
        UBLK_S_DEV_LIVE
    );
    let (joined_plays, joined) = reopen(2);
    assert_eq!(
        joined.devices[0].record, record,
        "the second member joins it"
    );
    assert_eq!(
        (taken_plays, joined_plays),
        (vec![false], vec![false]),
        "a device taken back plays nothing"
    );
    assert_eq!(
        replacement.image_devices().standing()[0].members(),
        vec![1, 2]
    );
    taken.take_down().unwrap();
    assert_eq!(kernel.devices.lock().len(), 1, "a member remains");
    joined.take_down().unwrap();
    assert!(kernel.devices.lock().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_replacement_takes_no_recording_image_device_back_nor_one_it_keeps_no_record_of() {
    let dir = tempfile::tempdir().unwrap();
    let (text, objects) = crate::testkit::disk_chain(4 << 20, &[]);
    store_layers(dir.path(), &objects);
    let kernel = Arc::new(Kernel::default());
    let (driver, _) = driver(dir.path(), Arc::clone(&kernel));
    let driver = Arc::new(driver);
    let record = crate::records::backing::DeviceRecord {
        version: crate::records::RecordVersion::CURRENT,
        device_id: 9,
        shape: crate::records::backing::DeviceShapeRecord {
            queues: 1,
            queue_depth: 64,
            max_io_bytes: 256 << 10,
        },
        size: 4 << 20,
        mark: 5,
    };
    let reopen = |spec: crate::records::backing::RootfsBackingSpec, lowers: usize| {
        let driver = Arc::clone(&driver);
        let record = record.clone();
        let records = dir.path().join("member");
        std::fs::create_dir_all(&records).unwrap();
        off_runtime(move || {
            let mut ctx = member(&records, Some(record.clone()), 1);
            ctx.lowers = vec![record; lowers];
            driver.open_rootfs(&spec, ctx)
        })
    };
    let refused = reopen(images_spec(dir.path(), vec![lower(&text, true, None)]), 1).unwrap_err();
    assert!(!refused.refusal().1, "{refused}");
    assert!(
        refused
            .to_string()
            .contains("a recording image device is not taken back"),
        "{refused}"
    );
    let refused = reopen(images_spec(dir.path(), vec![lower(&text, false, None)]), 0).unwrap_err();
    assert!(!refused.refusal().1, "{refused}");
    assert!(
        refused
            .to_string()
            .contains("a root backing of 1 images keeps the records of 0 devices"),
        "{refused}"
    );
    assert!(kernel.devices.lock().is_empty(), "nothing was taken back");
    assert!(driver.image_devices().standing().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn an_image_plays_back_its_record_in_the_document_the_spec_names_else_its_own_list() {
    let dir = tempfile::tempdir().unwrap();
    let (text, objects) = crate::testkit::disk_chain(4 << 20, &[(0, 4096)]);
    store_layers(dir.path(), &objects);
    let document = agentrun_artifact_format::DiskChainDocument::decode(text.as_bytes())
        .unwrap()
        .into_parts()
        .0;
    let image = agentrun_identity::ChainIdentity::of_bytes(text.as_bytes());
    let reads = agentrun_artifact_format::ImageReads {
        images: vec![agentrun_artifact_format::ImageRecord {
            image,
            reads: vec![agentrun_artifact_format::Extent {
                offset: 1 << 20,
                length: 8192,
            }],
        }],
    }
    .freeze()
    .unwrap();
    let name = agentrun_artifact_format::ObjectName::Content(reads.digest());
    std::fs::write(
        dir.path().join("store").join(name.to_string()),
        reads.bytes(),
    )
    .unwrap();
    let (driver, _) = driver(dir.path(), Arc::new(Kernel::default()));
    let named = crate::records::backing::ImageReadsRef {
        digest: name.to_string(),
        size: reads.bytes().len() as u64,
    };
    let read = {
        let named = named.clone();
        off_runtime(move || {
            let broker = driver
                .broker_for(agentrun_remote_reads::BrokerKind::Disk, None, None, None)
                .unwrap();
            super::images::read_document(&broker, &named, &[])
        })
    }
    .unwrap();
    assert_eq!(read, reads.bytes());
    let (order, plan) = super::images::plan_of(1, Some(&read), image, &document);
    assert_eq!(order, "recorded");
    assert_eq!(plan, vec![(1 << 20)..((1 << 20) + 8192)]);
    // A document that names no record of the image, or none at all, leaves its own list.
    let other = agentrun_identity::ChainIdentity::of_bytes(b"another image");
    let (order, plan) = super::images::plan_of(1, Some(&read), other, &document);
    assert_eq!(order, "prefetch");
    assert_eq!((plan.len(), plan.first()), (1, Some(&(0..4096))));
    let (order, plan) = super::images::plan_of(1, None, image, &document);
    assert_eq!(order, "prefetch");
    assert_eq!((plan.len(), plan.first()), (1, Some(&(0..4096))));
    // A document too large or not named by its content is never read.
    let too_large = crate::records::backing::ImageReadsRef {
        digest: named.digest.clone(),
        size: (agentrun_artifact_format::MAX_IMAGE_READS_BYTES as u64) + 1,
    };
    let (driver, _) = self::driver(dir.path(), Arc::new(Kernel::default()));
    let refused = off_runtime(move || {
        let broker = driver
            .broker_for(agentrun_remote_reads::BrokerKind::Disk, None, None, None)
            .unwrap();
        let unnamed = crate::records::backing::ImageReadsRef {
            digest: "uuid7:t0a1b2c3-01a22be779c07d9d9d9d9d9d9d9d9d9d".to_owned(),
            size: 11,
        };
        (
            super::images::read_document(&broker, &too_large, &[]),
            super::images::read_document(&broker, &unnamed, &[]),
        )
    });
    assert!(refused.0.is_err());
    assert!(refused.1.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn opens_of_one_set_of_generations_share_a_device_until_the_last_leaves() {
    let dir = tempfile::tempdir().unwrap();
    let chain = memory_chain(32);
    chain.write_to(&dir.path().join("store"));
    let kernel = Arc::new(Kernel::default());
    let (driver, _) = driver(dir.path(), Arc::clone(&kernel));
    let driver = Arc::new(driver);
    let mut spec = memory_spec(dir.path(), 1, "i");
    spec.manifest = chain.text.clone();
    let open = |backing: u64, execution: u64| {
        let driver = Arc::clone(&driver);
        let mut spec = spec.clone();
        spec.execution = execution;
        let ctx = member(dir.path(), None, backing);
        off_runtime(move || driver.open_memory(&spec, ctx))
    };
    let first = open(1, 1).unwrap();
    let second = open(2, 2).unwrap();
    let a = first.device().unwrap().record;
    let b = second.device().unwrap().record;
    assert_eq!(
        a.device_id, b.device_id,
        "the second start joins the first's device"
    );
    assert_eq!(kernel.devices.lock().len(), 1);
    let standing = driver.shared().standing();
    assert_eq!(standing.len(), 1);
    assert_eq!(standing[0].members(), vec![1, 2]);
    first.close().unwrap();
    assert_eq!(kernel.devices.lock().len(), 1, "a member remains");
    second.close().unwrap();
    assert!(
        kernel.devices.lock().is_empty(),
        "the last member's leave deletes it"
    );
    assert!(driver.shared().standing().is_empty());
    // Another shape of device is another set: its own device.
    let third = open(3, 3).unwrap();
    let mut other = spec.clone();
    other.execution = 4;
    if let Some(device) = other.device.as_mut() {
        device.queue_depth = 32;
    }
    let fourth = {
        let driver = Arc::clone(&driver);
        let ctx = member(dir.path(), None, 4);
        off_runtime(move || driver.open_memory(&other, ctx))
    }
    .unwrap();
    assert_ne!(
        third.device().unwrap().record.device_id,
        fourth.device().unwrap().record.device_id
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_shared_device_ends_its_members_and_the_next_open_founds_another() {
    let dir = tempfile::tempdir().unwrap();
    let chain = memory_chain(32);
    chain.write_to(&dir.path().join("store"));
    let kernel = Arc::new(Kernel::default());
    let (driver, _) = driver(dir.path(), Arc::clone(&kernel));
    let driver = Arc::new(driver);
    let mut spec = memory_spec(dir.path(), 1, "i");
    spec.manifest = chain.text.clone();
    let open = |backing: u64| {
        let driver = Arc::clone(&driver);
        let mut spec = spec.clone();
        spec.execution = backing;
        let ctx = member(dir.path(), None, backing);
        let events = ctx.events.clone();
        (off_runtime(move || driver.open_memory(&spec, ctx)), events)
    };
    let (first, first_events) = open(1);
    let (second, second_events) = open(2);
    let (first, second) = (first.unwrap(), second.unwrap());
    let failed = first.device().unwrap().record.device_id;
    // The queue's ring fails: the probe's check tells every member before the device stops.
    kernel.failed.lock().insert(failed);
    driver.check_devices();
    assert!(first_events.ended().is_some());
    assert!(second_events.ended().is_some());
    assert_eq!(
        first_events.ended().as_deref(),
        Some(super::shared::DEVICE_FAILED)
    );
    // No start joins it: the next open founds another device.
    let (third, third_events) = open(3);
    let third = third.unwrap();
    let founded = third.device().unwrap().record.device_id;
    assert_ne!(founded, failed);
    assert!(third_events.ended().is_none());
    // The ended device is taken down on a thread of its own.
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while kernel.devices.lock().contains_key(&failed) && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!kernel.devices.lock().contains_key(&failed));
    // A second check tells nobody again; the members' closes are clean.
    driver.check_devices();
    first.close().unwrap();
    second.close().unwrap();
    assert!(kernel.devices.lock().contains_key(&founded));
    third.close().unwrap();
    assert!(kernel.devices.lock().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_memory_device_is_given_its_read_ahead_as_it_is_presented_and_disks_and_images_are_not() {
    let dir = tempfile::tempdir().unwrap();
    let chain = memory_chain(32);
    chain.write_to(&dir.path().join("store"));
    let settings = DriverSettings {
        memory_read_ahead_kib: 128,
        ..DriverSettings::default()
    };
    let (driver, _served, given) =
        driver_reading(dir.path(), Arc::new(Kernel::default()), settings);
    let mut spec = memory_spec(dir.path(), 1, "i");
    spec.manifest = chain.text.clone();
    let ctx = context(dir.path(), None);
    let driver = Arc::new(driver);
    let memory = {
        let driver = Arc::clone(&driver);
        off_runtime(move || driver.open_memory(&spec, ctx))
    }
    .unwrap();
    let dev_id = memory.device().unwrap().record.device_id;
    // 128 KiB in 512-byte sectors, set again four times on a device started for this restore.
    assert_eq!(
        *given.lock(),
        vec![(dev_id, 256, agentrun_ublk::READ_AHEAD_AGAIN.len())]
    );

    // A root device keeps the host's read-ahead.
    let (text, objects) = crate::testkit::disk_chain(4 << 20, &[]);
    let store = dir.path().join("store");
    for (name, bytes) in &objects {
        std::fs::write(store.join(name.to_string()), bytes).unwrap();
    }
    let mut root = crate::testkit::root_spec(dir.path(), 2, "i");
    root.manifest = text;
    let records = dir.path().join("root");
    std::fs::create_dir_all(&records).unwrap();
    let ctx = context(&records, None);
    let rootfs = {
        let driver = Arc::clone(&driver);
        off_runtime(move || driver.open_rootfs(&root, ctx))
    }
    .unwrap();
    // An image's device keeps it too.
    let (image, image_objects) = crate::testkit::disk_chain(4 << 20, &[]);
    store_layers(dir.path(), &image_objects);
    let images = images_spec(dir.path(), vec![lower(&image, false, None)]);
    let (images, _) = open_images(&driver, dir.path(), &images, 3);
    let images = images.unwrap();
    assert_eq!(
        given.lock().len(),
        1,
        "only the memory device was given one"
    );
    images.close().unwrap();
    rootfs.close().unwrap();
    memory.close().unwrap();
}

/// Opens the disk `spec` names on `driver` as backing `backing`, its records under
/// `dir/member-<backing>`; answers the backing, its end and its records' directory.
fn open_disk(
    driver: &Arc<DeviceDriver<Plane>>,
    dir: &std::path::Path,
    spec: &crate::records::backing::RootfsBackingSpec,
    backing: u64,
    resume: Option<crate::records::backing::DeviceRecord>,
) -> (Result<Box<dyn ServedBacking>>, BackingEvents, PathBuf) {
    let records = dir.join(format!("member-{backing}"));
    std::fs::create_dir_all(&records).unwrap();
    let ctx = member(&records, resume, backing);
    let events = ctx.events.clone();
    let (driver, mut spec) = (Arc::clone(driver), spec.clone());
    spec.execution = backing;
    (
        off_runtime(move || driver.open_rootfs(&spec, ctx)),
        events,
        records,
    )
}

#[tokio::test(flavor = "multi_thread")]
async fn executions_over_one_disk_chain_share_one_base_until_the_last_leaves() {
    let dir = tempfile::tempdir().unwrap();
    let (text, objects) = crate::testkit::disk_chain(4 << 20, &[]);
    store_layers(dir.path(), &objects);
    let kernel = Arc::new(Kernel::default());
    let (driver, served) = driver(dir.path(), Arc::clone(&kernel));
    let driver = Arc::new(driver);
    let mut spec = crate::testkit::root_spec(dir.path(), 1, "i");
    spec.manifest = text;
    let (first, _, first_records) = open_disk(&driver, dir.path(), &spec, 1, None);
    // Another checkpoint of the chain from the same source, in another incarnation, joins the
    // same base.
    let mut other = spec.clone();
    other.artifact = Some(crate::testkit::artifact());
    other.incarnation = "j".into();
    let (second, _, second_records) = open_disk(&driver, dir.path(), &other, 2, None);
    let (first, second) = (first.unwrap(), second.unwrap());
    let device = first.device().unwrap();
    assert_eq!(
        device.record,
        second.device().unwrap().record,
        "the second joins the first's base"
    );
    assert_eq!(device.block_device, second.device().unwrap().block_device);
    assert_eq!(kernel.devices.lock().len(), 1, "one device for the chain");
    let standing = driver.disk_bases().standing();
    assert_eq!(standing.len(), 1);
    assert_eq!(standing[0].members(), vec![1, 2]);
    assert!(driver.shared().standing().is_empty(), "no memory device");
    assert!(
        driver.image_devices().standing().is_empty(),
        "no image device"
    );
    assert!(second.descriptor().unwrap().is_some());
    // A read through the one device; only the founder's flush publishes the record.
    let backing = served
        .lock()
        .get(&device.record.device_id)
        .cloned()
        .unwrap();
    let mut buf = vec![0u8; 4096];
    backing.read_at(1 << 20, &mut buf).unwrap();
    first.flush_reads().unwrap();
    second.flush_reads().unwrap();
    let record: crate::records::backing::DiskReadRecord = serde_json::from_slice(
        &std::fs::read(first_records.join(crate::records::backing::ROOT_READS)).unwrap(),
    )
    .unwrap();
    assert_eq!(record.runs, vec![[256, 1]]);
    assert!(
        !second_records
            .join(crate::records::backing::ROOT_READS)
            .exists(),
        "a member that joined publishes no record"
    );
    first.close().unwrap();
    assert_eq!(kernel.devices.lock().len(), 1, "a member remains");
    second.close().unwrap();
    assert!(
        kernel.devices.lock().is_empty(),
        "the last member's close deletes the base"
    );
    assert!(driver.disk_bases().standing().is_empty());
    // Another read admission is another base.
    let (third, _, _) = open_disk(&driver, dir.path(), &spec, 3, None);
    let mut admitted = spec.clone();
    admitted.read_admission = Some(serde_json::json!({"reads": 1}));
    let (fourth, _, _) = open_disk(&driver, dir.path(), &admitted, 4, None);
    // Another source over the same chain founds a base of its own, read under its own grants.
    let mut elsewhere = spec.clone();
    elsewhere.source = "another-origin".into();
    let (fifth, _, _) = open_disk(&driver, dir.path(), &elsewhere, 5, None);
    let (third, fourth, fifth) = (third.unwrap(), fourth.unwrap(), fifth.unwrap());
    let ids = [&third, &fourth, &fifth].map(|backing| backing.device().unwrap().record.device_id);
    assert_ne!(ids[0], ids[1]);
    assert_ne!(ids[0], ids[2], "another source is another base");
    assert_ne!(ids[1], ids[2]);
    assert_eq!(kernel.devices.lock().len(), 3);
    assert_eq!(driver.disk_bases().standing().len(), 3);
    third.close().unwrap();
    fourth.close().unwrap();
    fifth.close().unwrap();
    assert!(kernel.devices.lock().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_disk_base_ends_every_member_and_the_next_open_founds_another() {
    let dir = tempfile::tempdir().unwrap();
    let (text, objects) = crate::testkit::disk_chain(4 << 20, &[]);
    store_layers(dir.path(), &objects);
    let kernel = Arc::new(Kernel::default());
    let (driver, _) = driver(dir.path(), Arc::clone(&kernel));
    let driver = Arc::new(driver);
    let mut spec = crate::testkit::root_spec(dir.path(), 1, "i");
    spec.manifest = text;
    let (first, first_events, _) = open_disk(&driver, dir.path(), &spec, 1, None);
    let (second, second_events, _) = open_disk(&driver, dir.path(), &spec, 2, None);
    let (first, second) = (first.unwrap(), second.unwrap());
    let failed = first.device().unwrap().record.device_id;
    kernel.failed.lock().insert(failed);
    // A member's look at the failed base ends it, and with it every member.
    let _ = second.device();
    assert_eq!(
        first_events.ended().as_deref(),
        Some(super::shared::DEVICE_FAILED)
    );
    assert_eq!(
        second_events.ended().as_deref(),
        Some(super::shared::DEVICE_FAILED)
    );
    let (third, third_events, _) = open_disk(&driver, dir.path(), &spec, 3, None);
    let third = third.unwrap();
    let founded = third.device().unwrap().record.device_id;
    assert_ne!(founded, failed, "no open joins an ended base");
    assert!(third_events.ended().is_none());
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while kernel.devices.lock().contains_key(&failed) && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!kernel.devices.lock().contains_key(&failed));
    first.close().unwrap();
    second.close().unwrap();
    third.close().unwrap();
    assert!(kernel.devices.lock().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_replacement_takes_a_disk_base_back_on_its_first_reopen_and_later_reopens_join_it() {
    let dir = tempfile::tempdir().unwrap();
    let (text, objects) = crate::testkit::disk_chain(4 << 20, &[]);
    store_layers(dir.path(), &objects);
    let kernel = Arc::new(Kernel::default());
    let (driver, _) = driver(dir.path(), Arc::clone(&kernel));
    let driver = Arc::new(driver);
    let mut spec = crate::testkit::root_spec(dir.path(), 1, "i");
    spec.manifest = text;
    let (first, _, _) = open_disk(&driver, dir.path(), &spec, 1, None);
    let (second, _, _) = open_disk(&driver, dir.path(), &spec, 2, None);
    let (first, second) = (first.unwrap(), second.unwrap());
    let record = first.device().unwrap().record;
    first.leave();
    second.leave();
    assert_eq!(kernel.devices.lock().len(), 1, "a leave keeps the base");
    kernel.set_state(record.device_id, UBLK_S_DEV_QUIESCED);
    let (replacement, _) = self::driver(dir.path(), Arc::clone(&kernel));
    let replacement = Arc::new(replacement);
    let (taken, _, _) = open_disk(&replacement, dir.path(), &spec, 1, Some(record.clone()));
    let taken = taken.unwrap();
    assert_eq!(taken.device().unwrap().record, record, "taken back");
    assert_eq!(
        kernel.devices.lock().get(&record.device_id).unwrap().state,
        UBLK_S_DEV_LIVE
    );
    let (joined, _, _) = open_disk(&replacement, dir.path(), &spec, 2, Some(record.clone()));
    let joined = joined.unwrap();
    assert_eq!(joined.device().unwrap().record, record, "joined");
    assert_eq!(replacement.disk_bases().standing()[0].members(), vec![1, 2]);
    assert_eq!(kernel.devices.lock().len(), 1);
    taken.close().unwrap();
    joined.close().unwrap();
    assert!(kernel.devices.lock().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_first_open_whose_base_another_open_founds_is_told_so_and_opens_once_it_ends() {
    let dir = tempfile::tempdir().unwrap();
    let (text, objects) = crate::testkit::disk_chain(4 << 20, &[]);
    store_layers(dir.path(), &objects);
    let kernel = Arc::new(Kernel::default());
    let (driver, _) = driver(dir.path(), Arc::clone(&kernel));
    let driver = Arc::new(driver);
    let mut spec = crate::testkit::root_spec(dir.path(), 1, "i");
    spec.manifest = text;
    let key = super::disks::disk_key(&spec.source, &spec.manifest, None, driver.settings.disk);
    // Another open founds the base and has not ended.
    let (release, released) = std::sync::mpsc::channel::<()>();
    let founding = {
        let (driver, key) = (Arc::clone(&driver), key.clone());
        let records = dir.path().join("founder");
        std::fs::create_dir_all(&records).unwrap();
        let ctx = member(&records, None, 9);
        std::thread::spawn(move || {
            let member = super::shared::Member {
                backing: 9,
                records: ctx.records.clone(),
                events: ctx.events.clone(),
                liveness: Arc::clone(&ctx.liveness),
                place: ctx.place.clone(),
                first: true,
            };
            driver
                .disk_bases()
                .found_or_join(&key, member, None, || {
                    released.recv().unwrap();
                    Err(RemoteError::refused("the founding gave up", true))
                })
                .map(drop)
        })
    };
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while !driver.disk_bases().founding(&key) {
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(2));
    }
    let (told, _, _) = open_disk(&driver, dir.path(), &spec, 1, None);
    assert!(
        matches!(told, Err(RemoteError::FoundingElsewhere { .. })),
        "{told:?}"
    );
    assert!(kernel.devices.lock().is_empty(), "it opened nothing");
    release.send(()).unwrap();
    assert!(founding.join().unwrap().is_err());
    // With the founding ended, the open founds the base itself.
    let (opened, _, _) = open_disk(&driver, dir.path(), &spec, 1, None);
    let opened = opened.unwrap();
    assert_eq!(kernel.devices.lock().len(), 1);
    opened.close().unwrap();
}

/// A backing that starts no read that waits and holds nothing: every read goes to the pool.
struct Plain;

impl BlockBacking for Plain {
    fn size(&self) -> u64 {
        1 << 20
    }
    fn read_at(
        &self,
        offset: u64,
        buf: &mut [u8],
    ) -> std::result::Result<(), agentrun_error::BoxError> {
        buf.fill((offset / 4096) as u8);
        Ok(())
    }
}

/// Hands a read to `backing` as a ring thread does: detached where the backing starts it, else
/// read by `read_at` on the channel with no inspection, as the device I/O pool reads it.
fn hand_as_a_ring_thread(backing: &dyn BlockBacking, offset: u64, length: usize) -> bool {
    let answered = Arc::new(Mutex::new(None));
    let noted = Arc::clone(&answered);
    let done = agentrun_ublk::Detached::new(move |_, read| *noted.lock() = Some(read.is_ok()));
    match backing.read_detached(offset, length, done) {
        agentrun_ublk::Handed::Started => panic!("the backing starts no read that waits"),
        agentrun_ublk::Handed::NotStarted(done) => {
            let done = done.uninspected();
            let mut buf = done.buffer(length);
            let read = backing.read_at(offset, &mut buf);
            done.finish(buf, read);
        }
    }
    let answer = answered.lock().take();
    answer.unwrap_or(false)
}

#[test]
fn a_pooled_disk_read_is_counted_and_recorded_once() {
    let liveness = Liveness::new();
    let record = Arc::new(agentrun_pager::ReadRecord::new(256));
    let counted = super::Counted::new(
        Box::new(super::RecordedDisk {
            inner: Box::new(Plain),
            reads: Arc::clone(&record),
            block_bytes: 4096,
        }),
        Arc::clone(&liveness),
        1,
    );
    assert!(hand_as_a_ring_thread(&counted, 8192, 4096));
    assert_eq!(
        liveness.count(),
        1,
        "the read is counted once, where it is read"
    );
    assert_eq!(record.reads(), 1, "the read takes one slot of the record");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_memory_read_detached_is_recorded_once() {
    let dir = tempfile::tempdir().unwrap();
    let chain = memory_chain(32);
    // Only a source holds the chain: a read waits on a fetch.
    let source = crate::testkit::MemorySource::with(chain.objects.clone());
    let (driver, served) = driver_over(
        dir.path(),
        Arc::new(Kernel::default()),
        DriverSettings::default(),
        vec![source as Arc<dyn agentrun_remote_reads::RemoteSource>],
    );
    let mut spec = memory_spec(dir.path(), 1, "i");
    spec.manifest = chain.text.clone();
    let records = dir.path().join("member");
    std::fs::create_dir_all(&records).unwrap();
    let ctx = context(&records, None);
    let liveness = Arc::clone(&ctx.liveness);
    let backing = off_runtime(move || driver.open_memory(&spec, ctx)).unwrap();
    let device = backing.device().unwrap();
    let served = served
        .lock()
        .get(&device.record.device_id)
        .cloned()
        .unwrap();
    let (bytes, read) = read_detached(&served, 4096, 2 * 4096).await;
    assert_eq!(read, Ok(()));
    assert_eq!(bytes, chain.image[4096..3 * 4096]);
    assert_eq!(liveness.count(), 1, "one read, one count");
    backing.flush_reads().unwrap();
    let record: crate::records::backing::MemoryReadRecord = serde_json::from_slice(
        &std::fs::read(records.join(crate::records::backing::MEMORY_READS)).unwrap(),
    )
    .unwrap();
    assert_eq!(record.reads, 1, "one read, one slot");
    assert_eq!(record.runs, vec![[1, 2]]);
    backing.close().unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_read_is_counted_on_every_path() {
    let liveness = Liveness::new();
    let counted = Arc::new(super::Counted::new(
        Box::new(Broken),
        Arc::clone(&liveness),
        1,
    ));
    let total = crate::metrics::METRICS.device_read_failures_total.value();
    let mut buf = vec![0u8; 4096];
    // On the ring thread.
    assert!(counted.read_now(0, &mut buf).is_err());
    // In the device I/O pool.
    assert!(counted.read_at(0, &mut buf).is_err());
    // A read that waited: the look on its answer counts it.
    let backing: Arc<dyn BlockBacking> = Arc::clone(&counted) as Arc<dyn BlockBacking>;
    let (_, read) = read_detached(&backing, 0, 4096).await;
    assert!(read.is_err());
    assert_eq!(counted.failed.load(Ordering::Relaxed), 3);
    assert!(crate::metrics::METRICS.device_read_failures_total.value() >= total + 3);
    assert_eq!(
        liveness.count(),
        0,
        "no failed read moves the liveness count"
    );
}

/// A backing whose every read fails: on the ring thread, in the pool, and once it has waited.
struct Broken;

fn broken() -> agentrun_error::BoxError {
    agentrun_error::BoxError::new(RemoteError::refused(
        "has no known copy on the origin",
        false,
    ))
}

impl BlockBacking for Broken {
    fn size(&self) -> u64 {
        1 << 20
    }
    fn read_at(
        &self,
        _offset: u64,
        _buf: &mut [u8],
    ) -> std::result::Result<(), agentrun_error::BoxError> {
        Err(broken())
    }
    fn read_now(
        &self,
        _offset: u64,
        _buf: &mut [u8],
    ) -> std::result::Result<bool, agentrun_error::BoxError> {
        Err(broken())
    }
    fn read_detached(
        &self,
        _offset: u64,
        length: usize,
        done: agentrun_ublk::Detached,
    ) -> agentrun_ublk::Handed {
        tokio::spawn(async move {
            let buf = done.buffer(length);
            done.finish(buf, Err(broken()));
        });
        agentrun_ublk::Handed::Started
    }
}
