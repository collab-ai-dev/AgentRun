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
        false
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
    let (waker, _) = RecordWaker::new();
    let (events, _) = BackingEvents::new();
    OpenContext {
        backing: 1,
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
