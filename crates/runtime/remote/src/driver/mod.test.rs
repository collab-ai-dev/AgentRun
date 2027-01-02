use agentrun_ublk::BlockFile;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use agentrun_remote_reads::{Engine, EngineSettings};
use agentrun_ublk::{
    BlockBacking, ControlCommands, DeviceMark, DeviceShape, Recovery, SystemClock, add_device,
    recover_device,
};
use agentrun_ublk_sys::abi::{UBLK_S_DEV_DEAD, UBLK_S_DEV_LIVE, UBLK_S_DEV_QUIESCED};
use agentrun_ublk_sys::{UblkDeviceInfo, UblkParams};
use parking_lot::Mutex;
use tokio::runtime::Handle;

use super::instances::{Asked, Member, SharedDevices, Standing};
use super::{
    DeviceDriver, DeviceIdentity, DevicePlane, DriverSettings, LeftDevice, PlaneDevice, Stands,
    Unserved,
};
use crate::backing::{BackingDriver, BackingEvents, Liveness, OpenContext, ServedBacking};
use crate::error::{RemoteError, Result};
use crate::fill::FillSources;
use crate::records::backing::{BackingDevices, DevicePart, DeviceRecord, MemoryDeviceSpec};
use crate::records::{RecordDir, RecordWaker};
use crate::testkit::{memory_chain, memory_spec};

/// The driver's devices as a kernel keeps them.
#[derive(Debug, Default)]
struct Kernel {
    devices: Mutex<HashMap<u32, UblkDeviceInfo>>,
    next: AtomicU32,
    /// Devices whose queue failed.
    failed: Mutex<std::collections::HashSet<u32>>,
    /// An add is answered once so many were asked: the opens that make them do not wait for
    /// each other.
    adds_together: AtomicU32,
}

impl Kernel {
    fn set_state(&self, dev_id: u32, state: u16) {
        if let Some(info) = self.devices.lock().get_mut(&dev_id) {
            info.state = state;
        }
    }

    fn state(&self, dev_id: u32) -> Option<u16> {
        self.devices.lock().get(&dev_id).map(|info| info.state)
    }

    /// The process that serves the devices is gone, and they wait for the next one.
    fn server_died(&self) {
        for info in self.devices.lock().values_mut() {
            info.state = UBLK_S_DEV_QUIESCED;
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
        let asked = std::time::Instant::now();
        while self.next.load(Ordering::Relaxed) < self.adds_together.load(Ordering::Relaxed) {
            if asked.elapsed() > std::time::Duration::from_secs(10) {
                return Err(110);
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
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
#[derive(Debug)]
struct Plane {
    nodes: Nodes,
}

#[derive(Debug)]
struct Device {
    dev_id: u32,
    path: PathBuf,
    kernel: Arc<Kernel>,
    /// The read-ahead each device was given, by device.
    read_ahead: ReadAheads,
}

impl PlaneDevice for Device {
    fn dev_id(&self) -> u32 {
        self.dev_id
    }
    fn identity(&self) -> DeviceIdentity {
        DeviceIdentity {
            mark: 5,
            disk_sequence: u64::from(self.dev_id) + 1,
        }
    }
    fn block_path(&self) -> PathBuf {
        self.path.clone()
    }
    fn failure(&self) -> Option<String> {
        let failed = self.kernel.failed.lock().contains(&self.dev_id);
        failed.then(|| "queue 0 is gone".to_owned())
    }
    fn open_block(&self) -> Result<BlockFile> {
        Ok(BlockFile::hold(std::fs::File::open(&self.path).unwrap()))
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
    fn take_down(&self) -> Result<()> {
        self.kernel.stop(self.dev_id).ok();
        self.kernel.delete(self.dev_id).ok();
        Ok(())
    }
    fn leave(&self) {}
}

/// The parts of a plane that a device it takes back needs.
#[derive(Clone)]
struct Nodes {
    kernel: Arc<Kernel>,
    dir: PathBuf,
    served: Served,
    read_ahead: ReadAheads,
}

impl std::fmt::Debug for Nodes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Nodes").finish_non_exhaustive()
    }
}

impl Nodes {
    fn device(&self, dev_id: u32, backing: Option<Box<dyn BlockBacking>>) -> Box<dyn PlaneDevice> {
        let path = self.dir.join(format!("ublkb{dev_id}"));
        std::fs::write(&path, b"device").unwrap();
        if let Some(backing) = backing {
            // As long as its disk, or a playback's read of it would fail and end the fetch.
            let file = std::fs::File::options().write(true).open(&path).unwrap();
            file.set_len(backing.size()).unwrap();
            self.served.lock().insert(dev_id, Arc::from(backing));
        }
        Box::new(Device {
            dev_id,
            path,
            kernel: Arc::clone(&self.kernel),
            read_ahead: Arc::clone(&self.read_ahead),
        })
    }
}

/// A device of the process before.
#[derive(Debug)]
struct Left {
    nodes: Nodes,
    record: DeviceRecord,
}

impl LeftDevice for Left {
    fn block_path(&self) -> PathBuf {
        let dev_id = self.record.device_id;
        self.nodes.dir.join(format!("ublkb{dev_id}"))
    }
    fn unfinished(&self) -> bool {
        false
    }
    fn take_back(
        self: Box<Self>,
        backing: Box<dyn BlockBacking>,
    ) -> std::result::Result<Box<dyn PlaneDevice>, Box<Unserved>> {
        let shape = self.record.shape;
        let recovery = Recovery {
            dev_id: self.record.device_id,
            expected: DeviceShape {
                queues: shape.queues,
                queue_depth: shape.queue_depth,
                max_io_bytes: shape.max_io_bytes,
            },
            pid: 2,
            quiesce: Duration::ZERO,
        };
        let kernel = self.nodes.kernel.as_ref();
        match recover_device(kernel, &SystemClock, recovery, || Ok(()), || Ok(())) {
            Ok(_) => Ok(self.nodes.device(self.record.device_id, Some(backing))),
            // The device stands, and its stop is all that is left.
            Err(error) => Err(Box::new(Unserved {
                error: super::stock::device_error(error),
                device: Some(self.give_up()),
            })),
        }
    }
    fn give_up(self: Box<Self>) -> Box<dyn PlaneDevice> {
        self.nodes.device(self.record.device_id, None)
    }
}

impl DevicePlane for Plane {
    fn bring_up(
        &self,
        shape: DeviceShape,
        _size: u64,
        backing: Box<dyn BlockBacking>,
    ) -> std::result::Result<Box<dyn PlaneDevice>, Box<Unserved>> {
        let info = add_device(
            self.nodes.kernel.as_ref(),
            shape,
            0,
            DeviceMark::new(5).unwrap(),
        )
        .map_err(super::stock::device_error)?;
        self.nodes.kernel.start(info.dev_id, 1).unwrap();
        Ok(self.nodes.device(info.dev_id, Some(backing)))
    }
    fn stands(&self, record: &DeviceRecord) -> Stands {
        match self.nodes.kernel.state(record.device_id) {
            Some(_) => Stands::Yes(Box::new(Left {
                nodes: self.nodes.clone(),
                record: record.clone(),
            })),
            None => Stands::No,
        }
    }
    fn settled(&self, record: &DeviceRecord) -> Result<()> {
        match self.nodes.kernel.state(record.device_id) {
            // Given up, and deleted, since its turn began.
            None => Err(RemoteError::refused("the device is gone", false)),
            state => {
                assert_eq!(state, Some(UBLK_S_DEV_QUIESCED));
                Ok(())
            }
        }
    }
    fn recovery(&self) -> agentrun_node_channel::remote::v1::DeviceRecovery {
        agentrun_node_channel::remote::v1::DeviceRecovery::ReattachWorker
    }
}

fn context(dir: &std::path::Path, resume: Option<BackingDevices>) -> OpenContext {
    member(dir, resume, 1)
}

fn member(dir: &std::path::Path, resume: Option<BackingDevices>, backing: u64) -> OpenContext {
    let (waker, _) = RecordWaker::new();
    let (events, _) = BackingEvents::new();
    OpenContext {
        backing,
        records: RecordDir::new(dir.to_path_buf(), waker),
        liveness: Liveness::new(),
        events,
        resume,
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
    let given = Arc::clone(&driver.plane.nodes.read_ahead);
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
            indexes: Default::default(),
            engine: Engine::new(EngineSettings::default()),
            cache: None,
            sources,
            peers: None,
            complete: Vec::new(),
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
    let nodes = Nodes {
        kernel,
        dir: dir.join("dev"),
        served: Arc::clone(&served),
        read_ahead: Arc::new(Mutex::new(Vec::new())),
    };
    std::fs::create_dir_all(dir.join("dev")).unwrap();
    let driver = DeviceDriver::new(
        Plane { nodes },
        &dir.join("run"),
        sources,
        vec![dir.join("store")],
        settings,
        serving,
        device_reads,
    );
    (driver, served)
}

/// The one device of `devices`, and its members.
fn only(devices: &SharedDevices) -> (String, Vec<u64>) {
    let names = devices.names();
    assert_eq!(names.len(), 1, "{names:?}");
    let members = devices.members(&names[0]);
    (names[0].clone(), members)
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
        inner: agentrun_remote_reads::SparseCache::new(&dir.path().join("sparse")),
        threads: Arc::clone(&threads),
    });
    let (driver, _served) = driver_on(
        dir.path(),
        Arc::new(Kernel::default()),
        DriverSettings::default(),
        FillSources {
            indexes: Default::default(),
            engine: Engine::new(EngineSettings::default()),
            cache: Some(cache),
            sources: vec![Arc::clone(&source) as Arc<dyn agentrun_remote_reads::RemoteSource>],
            peers: None,
            complete: Vec::new(),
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
    // A later flush publishes the record as it grew. A read of zeros alone (page 0) is none of it.
    let mut buf = vec![0u8; 4096];
    served.read_at(0, &mut buf).unwrap();
    served.read_at(4096, &mut buf).unwrap();
    backing.flush_reads().unwrap();
    let record: crate::records::backing::MemoryReadRecord =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(record.reads, 4);
    assert_eq!(record.runs, vec![[5, 2], [2, 1], [7, 3], [1, 1]]);
}

/// A device that plays an earlier guest's reads back hands them on: its founder's record begins
/// with all of them, and a guest that joined it, whose own reads nobody sees, passes them on alone.
#[tokio::test(flavor = "multi_thread")]
async fn what_a_device_plays_back_is_what_its_record_begins_with() {
    let dir = tempfile::tempdir().unwrap();
    let chain = memory_chain(32);
    chain.write_to(&dir.path().join("store"));
    let text = crate::testkit::with_prefetch(&chain.text, &[(9, 2), (1, 2)]);
    let (driver, served) = driver(dir.path(), Arc::new(Kernel::default()));
    let driver = Arc::new(driver);
    let mut spec = memory_spec(dir.path(), 1, "i");
    spec.manifest = text;
    spec.playback = crate::records::backing::Playback::Recorded;
    let open = |backing: u64| {
        let records = dir.path().join(format!("member-{backing}"));
        std::fs::create_dir_all(&records).unwrap();
        let driver = Arc::clone(&driver);
        let mut spec = spec.clone();
        spec.execution = backing;
        let ctx = member(&records, None, backing);
        let opened = off_runtime(move || driver.open_memory(&spec, ctx)).unwrap();
        (opened, records.join(crate::records::backing::MEMORY_READS))
    };
    let (founder, founders) = open(1);
    let (joined, joins) = open(2);
    let device = joined.device().unwrap().record.device_id;
    let device = served.lock().get(&device).cloned().unwrap();
    let mut buf = vec![0u8; 4096];
    device.read_at(9 * 4096, &mut buf).unwrap();
    device.read_at(7 * 4096, &mut buf).unwrap();
    joined.flush_reads().unwrap();
    // The process goes: what the founder's guest read is kept for the next one.
    founder.leave();
    let runs = |path: &std::path::Path| {
        let bytes = std::fs::read(path).unwrap();
        let record: crate::records::backing::MemoryReadRecord =
            serde_json::from_slice(&bytes).unwrap();
        (record.reads, record.runs)
    };
    assert_eq!(runs(&founders), (1, vec![[9, 2], [1, 2], [7, 1]]));
    assert_eq!(runs(&joins), (0, vec![[9, 2], [1, 2]]));
}

/// The process that takes a device back knows none of the reads before it: its flush adds to them.
#[test]
fn a_flush_adds_to_what_an_earlier_process_published() {
    use super::shared::DeviceReads;
    let dir = tempfile::tempdir().unwrap();
    let (waker, _wakes) = crate::records::RecordWaker::new();
    let records = crate::records::RecordDir::new(dir.path().to_owned(), waker);
    let path = dir.path().join(crate::records::backing::MEMORY_READS);
    let published = || {
        let bytes = std::fs::read(&path).unwrap();
        serde_json::from_slice::<crate::records::backing::MemoryReadRecord>(&bytes).unwrap()
    };
    let process = |reads: &[(u64, u64)]| {
        let record = agentrun_pager::ReadRecord::new(64);
        reads
            .iter()
            .for_each(|(first, n)| record.record(*first, *n));
        DeviceReads::Memory {
            record: Arc::new(record),
            plays_recorded: false,
        }
    };
    let first = process(&[(8, 4), (2, 1)]);
    first.publish(&records).unwrap();
    first.publish(&records).unwrap();
    assert_eq!(published().runs, [[8, 4], [2, 1]]);
    process(&[]).publish(&records).unwrap();
    assert_eq!(published().runs, [[8, 4], [2, 1]]);
    process(&[(10, 4)]).publish(&records).unwrap();
    assert_eq!(published().runs, [[8, 4], [2, 1], [12, 2]]);
    assert_eq!(published().reads, 2);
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
    let image_name = &backing.devices().images[0];
    let image_dir = driver.image_devices().dir_of(image_name);
    let path = image_dir.join(crate::records::shared::SHARED_DEVICE);
    let record = crate::records::load::<DeviceRecord>(&path)
        .record()
        .unwrap();
    assert_eq!((record.device_id, record.size), (lowers[0].0, 2 << 20));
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
    assert!(driver.image_devices().names().is_empty());
    // A root whose chain does not open takes the images it served down.
    spec.manifest = "{}".into();
    let refused = {
        let ctx = context(&records, None);
        let driver = Arc::clone(&driver);
        off_runtime(move || driver.open_rootfs(&spec, ctx))
    };
    assert!(refused.is_err());
    until("its image goes", || {
        kernel.devices.lock().is_empty() && driver.image_devices().names().is_empty()
    });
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
    assert_eq!(only(driver.image_devices()).1, [1, 2]);
    assert!(
        driver.memory_devices().names().is_empty(),
        "no memory device"
    );
    first.close().unwrap();
    assert_eq!(kernel.devices.lock().len(), 1, "a member remains");
    second.close().unwrap();
    assert!(
        kernel.devices.lock().is_empty(),
        "the last member's leave deletes it"
    );
    assert!(driver.image_devices().names().is_empty());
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
    let joinable = driver.image_devices().joinable();
    assert_eq!(joinable, 1, "only the shared image's device is joined");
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
    assert_eq!(driver.image_devices().names().len(), 2);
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
    assert_eq!(only(driver.image_devices()).1, [1]);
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
async fn the_images_of_a_root_are_founded_beside_each_other() {
    let dir = tempfile::tempdir().unwrap();
    let image = |mib: u64| {
        let (image, objects) = crate::testkit::disk_chain(mib << 20, &[]);
        store_layers(dir.path(), &objects);
        lower(&image, false, None)
    };
    let kernel = Arc::new(Kernel::default());
    let (driver, _) = driver(dir.path(), Arc::clone(&kernel));
    let driver = Arc::new(driver);
    let images = [2, 4, 8].map(image);
    // No add is answered before three were asked; the image named twice is founded once.
    kernel.adds_together.store(3, Ordering::Relaxed);
    let named = [&images[0], &images[1], &images[0], &images[2]];
    let spec = images_spec(dir.path(), named.into_iter().cloned().collect());
    let (opened, _) = open_images(&driver, dir.path(), &spec, 1);
    let opened = opened.unwrap();
    let ids: Vec<u32> = opened.lowers().iter().map(|lower| lower.0).collect();
    assert_eq!(ids[0], ids[2]);
    let sizes: Vec<u64> = (opened.devices().images.iter())
        .map(|name| {
            let path = driver.image_devices().dir_of(name);
            let path = path.join(crate::records::shared::SHARED_DEVICE);
            let record = crate::records::load::<DeviceRecord>(&path).record();
            record.unwrap().size >> 20
        })
        .collect();
    assert_eq!(sizes, [2, 4, 2, 8], "each at its own place");
    assert_eq!(kernel.devices.lock().len(), 3);
    opened.close().unwrap();
    assert!(kernel.devices.lock().is_empty());
}

#[tokio::test]
async fn a_backing_s_broker_reads_under_the_driver_s_terms() {
    let dir = tempfile::tempdir().unwrap();
    let reads = agentrun_remote_reads::ReadTerms {
        hedge: false,
        background_peer_first: true,
        max_window_bytes: 1 << 20,
        readahead: false,
        readahead_percent: 40,
        guest_deadline: std::time::Duration::from_secs(60),
    };
    let settings = DriverSettings {
        reads,
        ..DriverSettings::default()
    };
    let (driver, _) = driver_with(dir.path(), Arc::new(Kernel::default()), settings);
    let broker = (driver.reading)
        .broker_for(agentrun_remote_reads::BrokerKind::Memory, None, None, None)
        .unwrap();
    let settings = broker.settings();
    assert_eq!((settings.hedge, settings.readahead), (false, false));
    assert!(settings.background_peer_first);
    assert_eq!(settings.max_window_bytes, reads.max_window_bytes);
    assert_eq!(settings.readahead_percent, reads.readahead_percent);
    assert_eq!(settings.guest_deadline, reads.guest_deadline);
}

#[tokio::test(flavor = "multi_thread")]
async fn only_the_open_that_founds_an_image_device_has_what_plays_it_back() {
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
            let broker = (driver.reading)
                .broker_for(agentrun_remote_reads::BrokerKind::Disk, None, None, None)
                .unwrap();
            let ctx = member(&records, None, backing);
            let joined = spec.lowers.iter().map(|lower| {
                let (joined, founded) = driver.join_image(&spec, lower, &broker, &ctx).unwrap();
                (founded.is_some(), joined)
            });
            joined.unzip::<bool, _, Vec<bool>, Vec<_>>()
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
        vec![true, true, true],
        "the founder has the chain of each device it founded"
    );
    let (joiner, joined) = serve(images_spec(dir.path(), vec![lower(&text, false, None)]), 2);
    assert_eq!(joiner, vec![false], "a joining open has none");
    drop((joined, founded));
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
    // Only the origin holds the document.
    let origin = crate::testkit::MemorySource::with([(name, reads.bytes().to_vec())]);
    let (driver, _) = driver_over(
        dir.path(),
        Arc::new(Kernel::default()),
        DriverSettings::default(),
        vec![origin],
    );
    let named = crate::records::backing::ImageReadsRef {
        digest: name.to_string(),
        size: reads.bytes().len() as u64,
    };
    let broker = (driver.reading)
        .broker_for(agentrun_remote_reads::BrokerKind::Disk, None, None, None)
        .unwrap();
    // The document is read ahead of the startup class, whatever fills wait while a guest reads.
    let scheduler = broker.engine().scheduler().clone();
    let _guest = scheduler.guest_blocked();
    let kind = agentrun_remote_reads::RequestClass::DiskFill;
    let _fill = scheduler.acquire(kind, 7, false, false).await;
    let read = tokio::time::timeout(
        Duration::from_secs(5),
        super::images::read_document(&broker, &named, &[]),
    )
    .await
    .unwrap()
    .unwrap();
    let (order, plan) = super::images::plan_of(Some(&read), image, &document);
    assert_eq!(order, "recorded");
    assert_eq!(plan, reads.document().images[0].reads);
    // A document that names no record of the image, or none at all, leaves its own list.
    let other = agentrun_identity::ChainIdentity::of_bytes(b"another image");
    for (recorded, image) in [(Some(&read), other), (None, image)] {
        let (order, plan) = super::images::plan_of(recorded, image, &document);
        assert_eq!((order, plan), ("prefetch", document.prefetch.as_slice()));
    }
    // A document too large or not named by its content is never read.
    let too_large = crate::records::backing::ImageReadsRef {
        digest: named.digest.clone(),
        size: (agentrun_artifact_format::MAX_IMAGE_READS_BYTES as u64) + 1,
    };
    let unnamed = crate::records::backing::ImageReadsRef {
        digest: "uuid7:t0a1b2c3-01a22be779c07d9d9d9d9d9d9d9d9d9d".to_owned(),
        size: 11,
    };
    for refused in [too_large, unnamed] {
        let read = super::images::read_document(&broker, &refused, &[]).await;
        assert!(read.is_err());
    }
}

/// An image of one layer that holds 4 MiB of `seed`'s bytes, its chain's text and its objects.
fn image_of(seed: u8) -> (String, Vec<(agentrun_artifact_format::ObjectName, Vec<u8>)>) {
    let bytes: Vec<u8> = (0..4u32 << 20)
        .map(|at| (at / 4096) as u8 ^ (at as u8).wrapping_mul(seed))
        .collect();
    let mut layer = agentrun_layer_codec::LayerEncoder::new(Vec::new(), 4 << 20).unwrap();
    layer.data(0, &bytes).unwrap();
    crate::testkit::disk_chain_of(4 << 20, vec![layer.finish().unwrap().0], &[])
}

#[tokio::test(flavor = "multi_thread")]
async fn the_images_of_a_start_are_played_back_together_and_once() {
    let dir = tempfile::tempdir().unwrap();
    let images = [image_of(3), image_of(5)];
    // A hundred blocks of each, none in the chunk of another.
    let reads: Vec<_> = (0..100u64)
        .map(|at| agentrun_artifact_format::Extent {
            offset: at * (32 << 10),
            length: 4096,
        })
        .collect();
    let record = agentrun_artifact_format::ImageReads {
        images: images
            .iter()
            .map(|(text, _)| agentrun_artifact_format::ImageRecord {
                image: agentrun_identity::ChainIdentity::of_bytes(text.as_bytes()),
                reads: reads.clone(),
            })
            .collect(),
    }
    .freeze()
    .unwrap();
    let name = agentrun_artifact_format::ObjectName::Content(record.digest());
    let objects = images.iter().flat_map(|(_, objects)| objects.clone());
    let source =
        crate::testkit::MemorySource::with(objects.chain([(name, record.bytes().to_vec())]));
    source.delay_ms.store(30, Ordering::SeqCst);
    let engine = Engine::new(EngineSettings::default());
    let cache: Arc<dyn agentrun_remote_reads::ChunkStore> = Arc::new(
        agentrun_remote_reads::SparseCache::new(&dir.path().join("sparse")),
    );
    let (driver, _) = driver_on(
        dir.path(),
        Arc::new(Kernel::default()),
        DriverSettings::default(),
        FillSources {
            indexes: Default::default(),
            engine,
            cache: Some(cache),
            sources: vec![Arc::clone(&source) as Arc<dyn agentrun_remote_reads::RemoteSource>],
            peers: None,
            complete: Vec::new(),
        },
        (Handle::current(), Handle::current()),
    );
    let driver = Arc::new(driver);
    let lowers = images
        .iter()
        .map(|(text, _)| lower(text, false, None))
        .collect();
    let mut spec = images_spec(dir.path(), lowers);
    spec.image_reads = Some(crate::records::backing::ImageReadsRef {
        digest: name.to_string(),
        size: record.bytes().len() as u64,
    });
    let (first, _) = open_images(&driver, dir.path(), &spec, 1);
    let first = first.unwrap();
    let broker = (driver.reading)
        .broker_for(agentrun_remote_reads::BrokerKind::Disk, None, None, None)
        .unwrap();
    // The layer's data begins after its header of 4 KiB.
    let held = || {
        images.iter().all(|(_, objects)| {
            let object =
                agentrun_remote_reads::ObjectRef::new(objects[0].0, objects[0].1.len() as u64);
            (reads.iter()).all(|read| broker.holds(&object, read.offset + 4096, read.length))
        })
    };
    let until = std::time::Instant::now() + Duration::from_secs(10);
    while !held() {
        assert!(
            std::time::Instant::now() < until,
            "the images were not played"
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    // Both images' requests were on the wire at once: more than one image has.
    let most = source.waiting.lock().1;
    assert!(most > 100, "{most} at once");
    // A start that joins the devices plays nothing.
    let fetched = source.fetches.load(Ordering::SeqCst);
    let (second, _) = open_images(&driver, dir.path(), &spec, 2);
    let second = second.unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(source.fetches.load(Ordering::SeqCst), fetched);
    second.close().unwrap();
    first.close().unwrap();
}

/// The objects of a chain, by name.
type Objects = Vec<(agentrun_artifact_format::ObjectName, Vec<u8>)>;

/// The first reads of a disk's guest, a hundred blocks 32 KiB apart, as its chain names them;
/// the text of the chain of 4 MiB and its objects.
fn disk_with_first_reads() -> (Vec<(u64, u64)>, String, Objects) {
    let reads: Vec<(u64, u64)> = (0..100u64).map(|at| (at * (32 << 10), 4096)).collect();
    let bytes: Vec<u8> = (0..4u32 << 20)
        .map(|at| (at / 4096) as u8 ^ at as u8)
        .collect();
    let mut layer = agentrun_layer_codec::LayerEncoder::new(Vec::new(), 4 << 20).unwrap();
    layer.data(0, &bytes).unwrap();
    let layers = vec![layer.finish().unwrap().0];
    let (text, objects) = crate::testkit::disk_chain_of(4 << 20, layers, &reads);
    (reads, text, objects)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_disk_whose_base_is_founded_plays_back_its_chain_s_first_reads_once() {
    let (reads, text, objects) = disk_with_first_reads();
    let object = agentrun_remote_reads::ObjectRef::new(objects[0].0, objects[0].1.len() as u64);
    for playback_bytes in [super::images::PLAYED_BYTES, 0] {
        let dir = tempfile::tempdir().unwrap();
        let source = crate::testkit::MemorySource::with(objects.clone());
        let cache: Arc<dyn agentrun_remote_reads::ChunkStore> = Arc::new(
            agentrun_remote_reads::SparseCache::new(&dir.path().join("sparse")),
        );
        let (driver, _) = driver_on(
            dir.path(),
            Arc::new(Kernel::default()),
            DriverSettings {
                playback_bytes,
                ..DriverSettings::default()
            },
            FillSources {
                indexes: Default::default(),
                engine: Engine::new(EngineSettings::default()),
                cache: Some(cache),
                sources: vec![Arc::clone(&source) as Arc<dyn agentrun_remote_reads::RemoteSource>],
                peers: None,
                complete: Vec::new(),
            },
            (Handle::current(), Handle::current()),
        );
        let driver = Arc::new(driver);
        let mut spec = crate::testkit::root_spec(dir.path(), 1, "i");
        spec.manifest = text.clone();
        let first = open_images(&driver, dir.path(), &spec, 1).0.unwrap();
        let broker = (driver.reading)
            .broker_for(agentrun_remote_reads::BrokerKind::Disk, None, None, None)
            .unwrap();
        // The layer's data begins after its header of 4 KiB.
        let held = || {
            (reads.iter())
                .filter(|(offset, length)| broker.holds(&object, offset + 4096, *length))
                .count()
        };
        if playback_bytes == 0 {
            // Opening the chain fetched its header and its index, and nothing plays.
            tokio::time::sleep(Duration::from_millis(100)).await;
            assert!(held() < reads.len(), "{} are held", held());
            first.close().unwrap();
            continue;
        }
        let until = std::time::Instant::now() + Duration::from_secs(10);
        while held() < reads.len() {
            assert!(std::time::Instant::now() < until, "the disk was not played");
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        // An open that joins the base plays nothing.
        let fetched = source.fetches.load(Ordering::SeqCst);
        let second = open_images(&driver, dir.path(), &spec, 2).0.unwrap();
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(source.fetches.load(Ordering::SeqCst), fetched);
        second.close().unwrap();
        first.close().unwrap();
    }
}

/// What a restore asks of its origin and its kernel, by itself and with others of the same
/// checkpoint at once. A change that moves one of these figures says in its commit why: each
/// request is a round trip to an object store, before the guest's first answer.
const RESTORE_REQUESTS: usize = 118;
const RESTORE_BYTES: u64 = 2_273_552;
const RESTORE_DEVICES: usize = 2;

/// A thread that opens a backing of `restore`. Where another open founds its device now, it waits for
/// that one and opens again, as the table of the backings does.
fn opening(
    dir: &std::path::Path,
    (kind, restore): (&str, u64),
    open: impl Fn(OpenContext) -> Result<Box<dyn ServedBacking>> + Send + 'static,
) -> std::thread::JoinHandle<Result<Box<dyn ServedBacking>>> {
    let records = dir.join(format!("{kind}-{restore}"));
    std::fs::create_dir_all(&records).unwrap();
    let runtime = Handle::current();
    std::thread::spawn(move || {
        loop {
            match open(member(&records, None, restore)) {
                Err(RemoteError::FoundingElsewhere { wait, .. }) => {
                    assert!(runtime.block_on(wait.wait(Duration::from_secs(10))));
                }
                opened => return opened,
            }
        }
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn a_restore_asks_its_origin_for_what_it_always_did_and_for_no_byte_twice() {
    let (disk_reads, disk_text, disk_objects) = disk_with_first_reads();
    let chain = memory_chain(512);
    let memory_reads: Vec<(u64, u64)> = (2..102u64).step_by(5).map(|at| (at * 4 + 1, 3)).collect();
    let memory_text = crate::testkit::with_prefetch(&chain.text, &memory_reads);
    // Where each first read lies in its object: behind the layer's header of 4 KiB, and behind the
    // pages before it that are not zero, each fourth being one.
    let named = |objects: &Objects, name| {
        let (name, bytes) = objects.iter().find(|(held, _)| *held == name).unwrap();
        agentrun_remote_reads::ObjectRef::new(*name, bytes.len() as u64)
    };
    let (layer, pages) = (
        named(&disk_objects, disk_objects[0].0),
        named(&chain.objects, chain.data[0]),
    );
    let mut first_reads: Vec<_> = (disk_reads.iter())
        .map(|(offset, length)| (&layer, offset + 4096, *length))
        .collect();
    first_reads.extend(
        (memory_reads.iter()).map(|(page, pages_read)| {
            (&pages, (page - page.div_ceil(4)) * 4096, pages_read * 4096)
        }),
    );
    for restores in [1u64, 3] {
        let dir = tempfile::tempdir().unwrap();
        let objects = [chain.objects.clone(), disk_objects.clone()].concat();
        let source = crate::testkit::MemorySource::with(objects);
        let cache = agentrun_remote_reads::SparseCache::new(&dir.path().join("sparse"));
        let (driver, served) = driver_on(
            dir.path(),
            Arc::new(Kernel::default()),
            DriverSettings::default(),
            FillSources {
                indexes: Default::default(),
                engine: Engine::new(EngineSettings::default()),
                cache: Some(Arc::new(cache)),
                sources: vec![Arc::clone(&source) as Arc<dyn agentrun_remote_reads::RemoteSource>],
                peers: None,
                complete: Vec::new(),
            },
            (Handle::current(), Handle::current()),
        );
        let driver = Arc::new(driver);
        let opens = (1..=restores).flat_map(|restore| {
            let mut root = crate::testkit::root_spec(dir.path(), restore, "i");
            root.manifest = disk_text.clone();
            let mut memory = memory_spec(dir.path(), restore, "i");
            memory.manifest = memory_text.clone();
            memory.playback = crate::records::backing::Playback::Recorded;
            let (of_root, of_memory) = (Arc::clone(&driver), Arc::clone(&driver));
            [
                opening(dir.path(), ("root", restore), move |ctx| {
                    of_root.open_rootfs(&root, ctx)
                }),
                opening(dir.path(), ("memory", restore), move |ctx| {
                    of_memory.open_memory(&memory, ctx)
                }),
            ]
        });
        let opens: Vec<_> = opens.collect();
        let backings: Vec<_> = (opens.into_iter())
            .map(|open| open.join().unwrap().unwrap())
            .collect();
        let broker = (driver.reading)
            .broker_for(agentrun_remote_reads::BrokerKind::Disk, None, None, None)
            .unwrap();
        let until = std::time::Instant::now() + Duration::from_secs(10);
        while !(first_reads.iter()).all(|(object, at, length)| broker.holds(object, *at, *length)) {
            assert!(
                std::time::Instant::now() < until,
                "the first reads were not played back"
            );
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        // Every guest reads what its template's first one did, and waits on no origin.
        let played = source.asked.lock().len();
        let devices: Vec<_> = served.lock().values().cloned().collect();
        let sizes = [
            (4u64 << 20, &disk_reads, 1),
            (512 * 4096, &memory_reads, 4096),
        ];
        for device in &devices {
            let (_, reads, unit) =
                (sizes.iter().find(|(size, ..)| *size == device.size())).unwrap();
            for (at, length) in *reads {
                let mut buf = vec![0u8; usize::try_from(length * unit).unwrap()];
                let (device, offset) = (Arc::clone(device), at * unit);
                off_runtime(move || device.read_at(offset, &mut buf)).unwrap();
            }
        }
        assert_eq!(
            source.asked.lock().len(),
            played,
            "a first read asked again"
        );

        let mut asked = source.asked.lock().clone();
        asked.sort_by_key(|(name, range)| (name.to_string(), range.start));
        for pair in asked.windows(2) {
            let twice = pair[0].0 == pair[1].0 && pair[1].1.start < pair[0].1.end;
            assert!(!twice, "{restores} restores asked twice: {pair:?}");
        }
        let bytes: u64 = asked.iter().map(|(_, range)| range.end - range.start).sum();
        assert_eq!(
            (asked.len(), bytes, devices.len()),
            (RESTORE_REQUESTS, RESTORE_BYTES, RESTORE_DEVICES),
            "{restores} restores at once: requests, bytes and devices"
        );
        for backing in backings {
            backing.close().unwrap();
        }
    }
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
    assert_eq!(only(driver.memory_devices()).1, [1, 2]);
    first.close().unwrap();
    assert_eq!(kernel.devices.lock().len(), 1, "a member remains");
    second.close().unwrap();
    assert!(
        kernel.devices.lock().is_empty(),
        "the last member's leave deletes it"
    );
    assert!(driver.memory_devices().names().is_empty());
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
        Some("the shared device failed: queue 0 is gone")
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
async fn memory_and_image_devices_are_given_their_read_ahead_as_they_are_presented_and_disks_not() {
    let dir = tempfile::tempdir().unwrap();
    let chain = memory_chain(32);
    chain.write_to(&dir.path().join("store"));
    let settings = DriverSettings {
        memory_read_ahead_kib: 128,
        image_read_ahead_kib: 2048,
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
    let memory_id = memory.device().unwrap().record.device_id;
    // 128 KiB in 512-byte sectors, set again four times on a device started for this restore.
    assert_eq!(
        *given.lock(),
        vec![(memory_id, 256, agentrun_ublk::READ_AHEAD_AGAIN.len())]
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
    assert_eq!(given.lock().len(), 1);
    // An image's device has its own, a recording one too.
    let (image, image_objects) = crate::testkit::disk_chain(4 << 20, &[]);
    store_layers(dir.path(), &image_objects);
    let images = images_spec(
        dir.path(),
        vec![lower(&image, false, None), lower(&image, true, None)],
    );
    let (images, _) = open_images(&driver, dir.path(), &images, 3);
    let images = images.unwrap();
    let again = agentrun_ublk::READ_AHEAD_AGAIN.len();
    let to_images: Vec<_> = given.lock()[1..]
        .iter()
        .map(|&(dev_id, sectors, again)| (dev_id != memory_id, sectors, again))
        .collect();
    assert_eq!(to_images, vec![(true, 4096, again); 2]);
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
    resume: Option<BackingDevices>,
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

/// The node holds the template's image decoded: a disk over the template is read from it and from
/// its own layer, whose origin is asked nothing of the template's. Where the file is gone by the
/// open, the chain is read whole.
#[tokio::test(flavor = "multi_thread")]
async fn a_disk_over_a_held_image_reads_nothing_of_the_layers_below_it() {
    const SIZE: usize = 4 << 20;
    let (text, objects) = crate::testkit::disk_chain(SIZE as u64, &[(0, 128 << 10)]);
    let (lowest, bytes) = objects[0].clone();
    let mut image = vec![0u8; SIZE];
    image[..64 << 10].fill(0x11);
    image[1 << 20..(1 << 20) + (64 << 10)].fill(0x22);
    let mut expected = image.clone();
    expected[8 << 10..12 << 10].fill(0x33);
    expected[32 << 10..36 << 10].fill(0);
    for held in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let source = crate::testkit::MemorySource::with(objects.clone());
        let (driver, served) = driver_over(
            dir.path(),
            Arc::new(Kernel::default()),
            DriverSettings::default(),
            vec![Arc::clone(&source) as Arc<dyn agentrun_remote_reads::RemoteSource>],
        );
        let driver = Arc::new(driver);
        let mut spec = crate::testkit::root_spec(dir.path(), 1, "i");
        spec.manifest = text.clone();
        let file = dir.path().join("template.img");
        spec.held_base = Some(crate::records::backing::HeldBase {
            image: file.clone(),
            layers: 1,
        });
        if held {
            std::fs::write(&file, &image).unwrap();
            source.take_away(&lowest).unwrap();
        }
        let first = open_images(&driver, dir.path(), &spec, 1).0.unwrap();
        // A later open joins the device, whatever it knows of an image.
        spec.held_base = None;
        let second = open_images(&driver, dir.path(), &spec, 2).0.unwrap();
        let (_, members) = only(&driver.disks);
        assert_eq!(members, [1, 2]);
        let backing = Arc::clone(served.lock().values().next().unwrap());
        let read = off_runtime(move || {
            let mut disk = vec![0xffu8; SIZE];
            backing.read_at(0, &mut disk).map(|()| disk)
        });
        assert!(read.unwrap() == expected, "held: {held}");
        if held {
            source.give_back(lowest, bytes::Bytes::from(bytes.clone()));
        }
        second.close().unwrap();
        first.close().unwrap();
    }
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
    assert_eq!(only(driver.disk_bases()).1, [1, 2]);
    assert!(
        driver.memory_devices().names().is_empty(),
        "no memory device"
    );
    assert!(driver.image_devices().names().is_empty(), "no image device");
    assert!(second.descriptor().unwrap().is_some());
    // A read through the one device; every member's flush publishes the record.
    let backing = served
        .lock()
        .get(&device.record.device_id)
        .cloned()
        .unwrap();
    let mut buf = vec![0u8; 4096];
    backing.read_at(1 << 20, &mut buf).unwrap();
    let runs = |records: &std::path::Path| {
        let path = records.join(crate::records::backing::ROOT_READS);
        let record: crate::records::backing::DiskReadRecord =
            serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        record.runs
    };
    first.flush_reads().unwrap();
    second.flush_reads().unwrap();
    assert_eq!(runs(&first_records), vec![[256, 1]]);
    assert_eq!(runs(&second_records), vec![[256, 1]]);
    first.close().unwrap();
    assert_eq!(kernel.devices.lock().len(), 1, "a member remains");
    // The founder is gone, and what is read from now on is published all the same.
    backing.read_at(3 << 20, &mut buf).unwrap();
    second.flush_reads().unwrap();
    assert_eq!(runs(&second_records), vec![[256, 1], [768, 1]]);
    second.close().unwrap();
    assert!(
        kernel.devices.lock().is_empty(),
        "the last member's close deletes the base"
    );
    assert!(driver.disk_bases().names().is_empty());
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
    assert_eq!(driver.disk_bases().names().len(), 3);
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
        Some("the shared device failed: queue 0 is gone")
    );
    assert_eq!(
        second_events.ended().as_deref(),
        Some("the shared device failed: queue 0 is gone")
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

fn until(what: &str, done: impl FnMut() -> bool) {
    crate::testkit::stock::until(what, done);
}

/// The next process, once the one of `driver` is killed: it began to take the devices back.
fn next_process(
    dir: &std::path::Path,
    driver: Arc<DeviceDriver<Plane>>,
) -> (Arc<DeviceDriver<Plane>>, Served, ReadAheads) {
    let kernel = Arc::clone(&driver.plane.nodes.kernel);
    driver.stopping();
    driver.leave_devices();
    kernel.server_died();
    let (next, served, given) = driver_reading(dir, kernel, DriverSettings::default());
    let next = Arc::new(next);
    let begun = Arc::clone(&next);
    off_runtime(move || begun.begin_reopen());
    (next, served, given)
}

/// Memory backings of a whole chain and of a part with what is below it, and a disk with its
/// images, one of which only it uses: each has its own devices again in the next process.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_process_gives_every_backing_its_devices_again() {
    let dir = tempfile::tempdir().unwrap();
    let chain = memory_chain(32);
    chain.write_to(&dir.path().join("store"));
    let (disk, objects) = crate::testkit::disk_chain(4 << 20, &[]);
    store_layers(dir.path(), &objects);
    let (image, objects) = crate::testkit::disk_chain(2 << 20, &[]);
    store_layers(dir.path(), &objects);
    let decoded = dir.path().join("decoded.img");
    std::fs::write(&decoded, vec![0x77u8; 2 << 20]).unwrap();
    let kernel = Arc::new(Kernel::default());
    let (driver, _) = driver(dir.path(), Arc::clone(&kernel));
    let driver = Arc::new(driver);
    let mut whole = memory_spec(dir.path(), 1, "i");
    whole.manifest = chain.text.clone();
    whole.playback = crate::records::backing::Playback::Recorded;
    whole.playback_budget_pages = 8;
    let mut paired = whole.clone();
    if let Some(device) = paired.device.as_mut() {
        device.part = Some(DevicePart {
            chain: "c".into(),
            first: 1,
            last: 1,
        });
    }
    let mut root = crate::testkit::root_spec(dir.path(), 1, "i");
    root.manifest = disk;
    root.lowers = vec![
        lower(&image, false, None),
        lower(&image, false, Some(decoded)),
    ];
    type Open =
        Arc<dyn Fn(&Arc<DeviceDriver<Plane>>, u64, Option<BackingDevices>) -> Opened + Send + Sync>;
    type Opened = (Result<Box<dyn ServedBacking>>, BackingEvents);
    let records = dir.path().to_path_buf();
    let open: Open = Arc::new(move |driver, backing, resume| {
        let records = records.join(format!("member-{backing}"));
        std::fs::create_dir_all(&records).unwrap();
        let ctx = member(&records, resume, backing);
        let events = ctx.events.clone();
        let driver = Arc::clone(driver);
        let (whole, paired, root) = (whole.clone(), paired.clone(), root.clone());
        let opened = off_runtime(move || match backing {
            1 | 2 => driver.open_memory(&whole, ctx),
            3 | 6 => driver.open_memory(&paired, ctx),
            _ => driver.open_rootfs(&root, ctx),
        });
        (opened, events)
    });
    let backings = [1, 2, 3, 4, 5];
    let opened = backings.map(|backing| open(&driver, backing, None).0.unwrap());
    let devices = opened.each_ref().map(|backing| backing.devices());
    let presented = opened.each_ref().map(|backing| backing.device().unwrap());
    let lowers = opened.each_ref().map(|backing| backing.lowers());
    assert_eq!(devices[0], devices[1], "one device for both");
    // The device below the part is one of its own: the whole chain has a generation more.
    assert!(devices[2].base.is_some() && devices[2].base != devices[0].device);
    assert_eq!(
        driver.reading.generations.len(),
        2,
        "three devices of one chain hold it once"
    );
    let standing = kernel.devices.lock().len();
    driver.stopping();
    opened.into_iter().for_each(|backing| backing.leave());
    assert_eq!(kernel.devices.lock().len(), standing);

    let (next, served, given) = next_process(dir.path(), driver);
    let mut again = Vec::new();
    for (at, backing) in backings.into_iter().enumerate() {
        let (opened, events) = open(&next, backing, Some(devices[at].clone()));
        let opened = opened.unwrap();
        assert_eq!(opened.devices(), devices[at]);
        assert_eq!(opened.lowers(), lowers[at]);
        let device = opened.device().unwrap();
        assert_eq!(device.record, presented[at].record);
        assert_eq!(device.base_device, presented[at].base_device);
        again.push((opened, events));
    }
    next.end_reopen(false);
    let kinds = [
        next.memory_devices(),
        next.disk_bases(),
        next.image_devices(),
    ];
    until("each is taken back", || {
        kinds.iter().all(|devices| {
            let presents = |name| devices.standing(name) == Some(Standing::Presented);
            devices.names().iter().all(|name| presents(name))
        })
    });
    assert_eq!(kernel.devices.lock().len(), standing);
    let is_live = |info: &UblkDeviceInfo| info.state == UBLK_S_DEV_LIVE;
    assert!(kernel.devices.lock().values().all(is_live));
    // Each serves its own bytes.
    let read = |dev_id: u32, offset: u64| {
        let backing = served.lock().get(&dev_id).cloned().unwrap();
        let mut page = vec![0u8; 4096];
        backing.read_at(offset, &mut page).unwrap();
        page
    };
    assert_eq!(
        read(presented[0].record.device_id, 4096),
        chain.image[4096..8192]
    );
    assert_eq!(
        read(presented[2].record.device_id, 0),
        chain.image[4096..8192]
    );
    assert_eq!(read(presented[3].record.device_id, 1 << 20)[0], 0x22);
    assert_eq!(read(lowers[3][0].0, 0)[0], 0x11);
    assert_eq!(read(lowers[3][1].0, 0)[0], 0x77);
    // Each memory device has its read-ahead again and each image's its own; a disk base none.
    let given_to = |of_sectors: u64| {
        let given = given.lock();
        let devices = given
            .iter()
            .filter(|(_, sectors, _)| *sectors == of_sectors);
        devices
            .map(|(dev_id, ..)| *dev_id)
            .collect::<std::collections::HashSet<_>>()
            .len()
    };
    let memory = next.memory_devices().names().len();
    assert_eq!(memory, 3, "the whole device, the part's and the one below");
    assert_eq!(given_to(next.memory_read_ahead_sectors()), memory);
    let images = next.image_devices().names().len();
    assert_eq!(given_to(next.image_read_ahead_sectors()), images);
    assert_eq!(standing, memory + images + next.disk_bases().names().len());
    assert!(again.iter().all(|(_, events)| events.ended().is_none()));
    // A new open joins what was taken back.
    let (joined, _) = open(&next, 2, None);
    assert_eq!(joined.unwrap().devices(), devices[1]);
    // One that joins the part's device is given the part's map, as its founder was.
    let (joined, _) = open(&next, 6, None);
    let joined = joined.unwrap();
    assert_eq!(joined.devices(), devices[2]);
    let owned = |device: &crate::backing::PresentedDevice| -> Vec<(u64, agentrun_cow::Ownership)> {
        let map = device.part_map.as_ref().expect("a part's map");
        map.owned().collect()
    };
    assert_eq!(owned(&joined.device().unwrap()), owned(&presented[2]));
    joined.close().unwrap();
    for (backing, _) in again {
        backing.close().unwrap();
    }
    until("all of them go", || kernel.devices.lock().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_process_stops_what_it_does_not_take_back_and_ends_its_backings() {
    let dir = tempfile::tempdir().unwrap();
    let (disk, objects) = crate::testkit::disk_chain(4 << 20, &[]);
    let (image, image_objects) = crate::testkit::disk_chain(2 << 20, &[]);
    store_layers(dir.path(), &objects);
    store_layers(dir.path(), &image_objects);
    let kernel = Arc::new(Kernel::default());
    let (driver, _) = driver(dir.path(), Arc::clone(&kernel));
    let driver = Arc::new(driver);
    // Its image's device records the first reads, which are lost with the process.
    let recording = images_spec(dir.path(), vec![lower(&image, true, None)]);
    // Its device is another than its record says by the time that a new process takes it.
    let mut lost = crate::testkit::root_spec(dir.path(), 2, "i");
    lost.manifest = disk;
    // Nobody names its device any more.
    let unnamed = images_spec(dir.path(), vec![lower(&image, false, None)]);
    let recording = {
        let (opened, _) = open_images(&driver, dir.path(), &recording, 1);
        (recording, opened.unwrap())
    };
    let (opened, _, _) = open_disk(&driver, dir.path(), &lost, 2, None);
    let lost = (lost, opened.unwrap());
    // The kernel gave the second device the higher number.
    let last = *kernel.devices.lock().keys().max().unwrap();
    let (opened, _) = open_images(&driver, dir.path(), &unnamed, 3);
    assert_eq!(kernel.devices.lock().len(), 3);
    driver.stopping();
    let left = [recording, lost].map(|(spec, backing)| {
        let devices = backing.devices();
        backing.leave();
        (spec, devices)
    });
    opened.unwrap().leave();
    (kernel.devices.lock().get_mut(&last).unwrap()).nr_hw_queues += 1;

    let (next, _, _) = next_process(dir.path(), driver);
    let [(recording, first), (lost, second)] = left;
    let (refused, _, _) = open_disk(&next, dir.path(), &recording, 1, Some(first));
    let refused = refused.unwrap_err();
    assert!(refused.to_string().contains("first reads"), "{refused}");
    // Its records name a device less than it has images.
    let (refused, _, _) = open_disk(&next, dir.path(), &recording, 1, Some(second.clone()));
    assert!(refused.is_err());
    let (reopened, events, _) = open_disk(&next, dir.path(), &lost, 2, Some(second));
    next.end_reopen(false);
    let by = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !kernel.devices.lock().is_empty() {
        let left: Vec<u32> = kernel.devices.lock().keys().copied().collect();
        let kinds = [next.disk_bases(), next.image_devices()];
        assert!(std::time::Instant::now() < by, "{left:?} stay: {kinds:#?}");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    // The backing was told, before it had its device or after.
    assert!(reopened.is_err() || events.ended().is_some());
    for devices in [next.disk_bases(), next.image_devices()] {
        until("their records go", || devices.names().is_empty());
        assert_eq!(devices.joinable(), 0);
    }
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
        let (driver, key, spec) = (Arc::clone(&driver), key.clone(), spec.clone());
        let records = dir.path().join("founder");
        std::fs::create_dir_all(&records).unwrap();
        let ctx = member(&records, None, 9);
        std::thread::spawn(move || {
            let member = Member {
                backing: 9,
                records: ctx.records.clone(),
                events: ctx.events.clone(),
                liveness: Arc::clone(&ctx.liveness),
                place: ctx.place.clone(),
            };
            let asked = Asked {
                key,
                shares: true,
                source: crate::records::shared::SharedSource::Disk {
                    spec: Box::new(spec),
                },
            };
            driver
                .disk_bases()
                .found_or_join(asked, member, |_| {
                    released.recv().unwrap();
                    Err(RemoteError::refused("the founding gave up", true).into())
                })
                .map(drop)
        })
    };
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while driver.disk_bases().of_key(&key).is_none() {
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

/// Fails every read, on the reader's thread or as a task.
struct Lost {
    detaches: bool,
}

impl BlockBacking for Lost {
    fn size(&self) -> u64 {
        1 << 20
    }
    fn read_at(&self, _: u64, _: &mut [u8]) -> std::result::Result<(), agentrun_error::BoxError> {
        Err(agentrun_error::BoxError::new(RemoteError::refused(
            "the origin is away",
            true,
        )))
    }
    fn read_detached(
        &self,
        offset: u64,
        _: usize,
        done: agentrun_ublk::Detached,
    ) -> agentrun_ublk::Handed {
        if !self.detaches {
            return agentrun_ublk::Handed::NotStarted(done);
        }
        done.finish(Vec::new(), self.read_at(offset, &mut []));
        agentrun_ublk::Handed::Started
    }
}

#[test]
fn a_disk_read_that_failed_is_not_recorded() {
    for detaches in [false, true] {
        let record = Arc::new(agentrun_pager::ReadRecord::new(256));
        let disk = super::RecordedDisk {
            inner: Box::new(Lost { detaches }),
            reads: Arc::clone(&record),
            block_bytes: 4096,
        };
        let done = agentrun_ublk::Detached::new(|_, read| assert!(read.is_err()));
        if let agentrun_ublk::Handed::NotStarted(done) = disk.read_detached(8192, 4096, done) {
            let read = disk.read_at(8192, &mut [0; 4096]);
            done.uninspected().finish(Vec::new(), read);
        }
        assert_eq!(record.reads(), 0, "detached: {detaches}");
    }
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
        super::instances::Served::of(&liveness),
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
        super::instances::Served::of(&liveness),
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
