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
use crate::backing::{BackingDriver, BackingEvents, Liveness, OpenContext};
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
    }
}

/// The backings a plane's devices serve, by device.
type Served = Arc<Mutex<HashMap<u32, Arc<dyn BlockBacking>>>>;

fn driver(dir: &std::path::Path, kernel: Arc<Kernel>) -> (DeviceDriver<Plane>, Served) {
    let served = Arc::new(Mutex::new(HashMap::new()));
    let plane = Plane {
        kernel,
        dir: dir.join("dev"),
        served: Arc::clone(&served),
    };
    std::fs::create_dir_all(dir.join("dev")).unwrap();
    let driver = DeviceDriver::new(
        plane,
        FillSources {
            engine: Engine::new(EngineSettings::default()),
            cache: None,
            sources: Vec::new(),
            peers: None,
        },
        vec![dir.join("store")],
        DriverSettings::default(),
        Handle::current(),
    );
    (driver, served)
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
async fn a_pager_or_an_overlay_root_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let (driver, _) = driver(dir.path(), Arc::new(Kernel::default()));
    let driver = Arc::new(driver);
    let mut spec = memory_spec(dir.path(), 1, "i");
    spec.device = None;
    let refused = {
        let (driver, ctx) = (Arc::clone(&driver), context(dir.path(), None));
        off_runtime(move || driver.open_memory(&spec, ctx))
    };
    assert!(refused.is_err());
    let mut root = crate::testkit::root_spec(dir.path(), 1, "i");
    root.lowers = vec![crate::records::backing::LowerSpec {
        manifest: "{}".into(),
        grants: Vec::new(),
    }];
    let refused = {
        let (driver, ctx) = (Arc::clone(&driver), context(dir.path(), None));
        off_runtime(move || driver.open_rootfs(&root, ctx))
    };
    assert!(refused.is_err());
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
