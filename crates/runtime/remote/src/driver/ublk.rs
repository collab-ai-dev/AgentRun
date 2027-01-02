//! The ublk plane: the process's control ring, its ring threads, and the devices it starts or
//! takes back by user recovery. Its devices are added, kept in hand and recorded by
//! [`super::stocked`].

use std::fs::OpenOptions;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use agentrun_node_channel::remote::v1::DeviceRecovery;
use agentrun_ublk::{
    BackendSlot, BlockBacking, BlockFile, ControlCommands, ControlThread, DeviceCapabilities,
    DeviceShape, DeviceTurns, DiskShape, HeldMarks, MarkFile, QueueThread, ReadPool, RingThreads,
    ServedDevice, SystemClock, UblkError, Unmade, says_no_driver,
};

use agentrun_ublk_sys::UblkDeviceInfo;
use parking_lot::Mutex;

use super::ahead::{AheadPlane, FencedDevice, STARTED_BLOCK};
use super::hand::{DevicesInHand, STARTED_DIR};
use super::plane::{PlaneDevice, Unserved};
use super::read_ahead::Given;
use super::stock::{KernelHost, StockParts, device_error};
use super::stocked::AddedPlane;
use crate::error::{RemoteError, Result};
use crate::records::backing::DeviceRecord;

fn millis(duration: std::time::Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

/// `rings` ring threads sharing one device I/O pool of `io_threads`.
fn ring_threads(rings: u32, io_threads: u32) -> Result<RingThreads> {
    let pool = ReadPool::start(io_threads as usize).map_err(device_error)?;
    RingThreads::start(rings as usize, move |n| {
        QueueThread::spawn(format!("ublk-ring-{n}"), Arc::clone(&pool))
    })
    .map_err(device_error)
}

/// The ublk devices of one process.
#[derive(Debug)]
pub struct UblkPlane {
    control: Arc<ControlThread>,
    rings: RingThreads,
    caps: DeviceCapabilities,
    turns: Arc<DeviceTurns>,
    mark: MarkFile,
}

/// What a host lets a process serve as block devices.
#[derive(Debug)]
pub enum HostDevices {
    Served(UblkPlane),
    /// The host's kernel serves none from user space.
    None {
        why: String,
    },
}

impl UblkPlane {
    /// A plane of `rings` ring threads and a device I/O pool of `io_threads` under a mark
    /// minted in `mark_dir`, the driver's capabilities decided as `caps`; no node answers for its
    /// devices.
    pub fn start(
        rings: u32,
        io_threads: u32,
        control_workers: Option<u32>,
        caps: DeviceCapabilities,
        mark_dir: &std::path::Path,
    ) -> Result<Self> {
        let control = Arc::new(ControlThread::spawn(control_workers).map_err(device_error)?);
        let threads = ring_threads(rings, io_threads)?;
        let mark = MarkFile::create(mark_dir, None).map_err(device_error)?;
        Ok(UblkPlane {
            control,
            rings: threads,
            caps,
            turns: DeviceTurns::new(),
            mark,
        })
    }

    /// A plane of `rings` ring threads under a mark minted in `mark_dir` for the node that keeps
    /// its state in `home`, the driver's capabilities those `host` decided over the feature word
    /// the driver reports. A host without a driver that can serve this process's devices is told as
    /// one, before any device is added; a failure to reach the driver is an error.
    pub fn on_host(
        rings: u32,
        io_threads: u32,
        control_workers: Option<u32>,
        host: &agentrun_capability::HostCapabilities,
        mark_dir: &std::path::Path,
        home: &std::path::Path,
    ) -> Result<HostDevices> {
        let none = |why: String| Ok(HostDevices::None { why });
        let control = match ControlThread::spawn(control_workers) {
            Err(UblkError::Io { op, error, .. })
                if error.raw_os_error().is_some_and(says_no_driver) =>
            {
                return none(format!("{op}: {error}"));
            }
            spawned => spawned.map_err(device_error)?,
        };
        let features = match control.features() {
            Err(errno) if says_no_driver(errno) => {
                return none(format!(
                    "no ublk driver answers on its control file: errno {errno}"
                ));
            }
            answered => answered.map_err(|errno| {
                RemoteError::refused(
                    format!("the ublk driver does not report its features: errno {errno}"),
                    false,
                )
            })?,
        };
        let caps = DeviceCapabilities::from_host(host, features);
        if let Err(error) = caps.check_serves() {
            return none(error.to_string());
        }
        Self::with_control(Arc::new(control), rings, io_threads, caps, mark_dir, home)
            .map(HostDevices::Served)
    }

    fn with_control(
        control: Arc<ControlThread>,
        rings: u32,
        io_threads: u32,
        caps: DeviceCapabilities,
        mark_dir: &std::path::Path,
        home: &std::path::Path,
    ) -> Result<Self> {
        let threads = ring_threads(rings, io_threads)?;
        // Its own mode, whatever the process's mask is: who may write there decides which devices go.
        let mut made = std::fs::DirBuilder::new();
        std::os::unix::fs::DirBuilderExt::mode(&mut made, 0o755);
        made.recursive(true).create(mark_dir).map_err(|error| {
            RemoteError::refused(
                format!("cannot create {}: {error}", mark_dir.display()),
                false,
            )
        })?;
        let mark = MarkFile::create(mark_dir, Some(home)).map_err(device_error)?;
        Ok(UblkPlane {
            control,
            rings: threads,
            caps,
            turns: DeviceTurns::new(),
            mark,
        })
    }

    /// The control ring.
    pub fn control(&self) -> &dyn ControlCommands {
        self.control.as_ref()
    }

    /// A read-only disk of `size` bytes: 4 KiB blocks where the size allows, sectors otherwise.
    fn disk(shape: DeviceShape, size: u64) -> DiskShape {
        DiskShape {
            device: shape,
            size,
            block_size: if size.is_multiple_of(4096) { 4096 } else { 512 },
            read_only: true,
            discard: false,
        }
    }
}

impl UblkPlane {
    /// The driver's capabilities the process decided.
    pub fn caps(&self) -> DeviceCapabilities {
        self.caps
    }

    /// What the device stock works with: this plane's control ring, turns, capabilities and
    /// mark, the kernel's devices, and the records of the started ones under `run_dir`.
    pub fn stock_parts(&self, run_dir: &Path) -> StockParts {
        let mark_dir = self.mark.path().parent().unwrap_or(Path::new("/"));
        StockParts {
            control: Arc::clone(&self.control) as Arc<dyn ControlCommands>,
            turns: Arc::clone(&self.turns),
            caps: self.caps,
            marks: Arc::new(HeldMarks::new(self.mark.mark(), mark_dir.to_path_buf())),
            hands: DevicesInHand::new(run_dir.join(STARTED_DIR)),
            host: Arc::new(KernelHost),
        }
    }

    fn device(&self, device: ServedDevice) -> Box<dyn PlaneDevice> {
        Box::new(UblkDevice::new(device, &self.turns, &self.control))
    }

    fn unserved(&self, unmade: Unmade) -> Box<Unserved> {
        Box::new(Unserved {
            error: device_error(unmade.error),
            device: unmade.device.map(|device| self.device(device)),
        })
    }
}

impl AddedPlane for UblkPlane {
    fn turns(&self) -> &Arc<DeviceTurns> {
        &self.turns
    }

    fn bring_up_added(
        &self,
        info: UblkDeviceInfo,
        shape: DeviceShape,
        size: u64,
        backing: Box<dyn BlockBacking>,
    ) -> std::result::Result<Box<dyn PlaneDevice>, Box<Unserved>> {
        let (device, report) = ServedDevice::bring_up(
            self.control.as_ref(),
            &SystemClock,
            &self.turns,
            &self.rings,
            &self.caps,
            info,
            UblkPlane::disk(shape, size),
            Arc::new(BackendSlot::bound(backing)),
        )
        .map_err(|unmade| self.unserved(*unmade))?;
        let steps = report.steps;
        tracing::info!(
            dev_id = info.dev_id,
            queues = shape.queues,
            params_us = steps.params.as_micros(),
            open_us = steps.open.as_micros(),
            arm_us = steps.arm.as_micros(),
            start_us = steps.start.as_micros(),
            node_us = steps.node.as_micros(),
            enomem_retries = report.enomem_retries,
            "a ublk device started"
        );
        Ok(self.device(device))
    }

    fn recover(
        &self,
        info: UblkDeviceInfo,
        record: &DeviceRecord,
        begin: &mut dyn FnMut() -> Result<()>,
        backing: Box<dyn BlockBacking>,
    ) -> std::result::Result<Box<dyn PlaneDevice>, Box<Unserved>> {
        let shape = DeviceShape {
            queues: record.shape.queues,
            queue_depth: record.shape.queue_depth,
            max_io_bytes: record.shape.max_io_bytes,
        };
        let begin = || {
            begin().map_err(|error| {
                UblkError::not_begun(record.device_id, crate::error::chain_text(&error))
            })
        };
        let (device, report) = ServedDevice::recover(
            self.control.as_ref(),
            &SystemClock,
            &self.rings,
            &self.caps,
            info,
            UblkPlane::disk(shape, record.size),
            Arc::new(BackendSlot::bound(backing)),
            begin,
        )
        .map_err(|unmade| self.unserved(*unmade))?;
        tracing::info!(
            dev_id = record.device_id,
            quiesce_ms = millis(report.quiesce_wait),
            busy_retries = report.busy_retries,
            "a ublk device is taken back"
        );
        Ok(self.device(device))
    }

    fn recovery(&self) -> DeviceRecovery {
        if self.caps.worker_recovery {
            DeviceRecovery::ReattachWorker
        } else {
            DeviceRecovery::FailIo
        }
    }

    fn tell_failures(&self, tell: Box<dyn Fn() + Send + Sync>) {
        self.rings.failures().tell(tell);
    }

    fn is_lost(&self) -> bool {
        self.control.is_lost()
    }
}

impl AheadPlane for UblkPlane {
    fn start_fenced(
        &self,
        info: UblkDeviceInfo,
        shape: DeviceShape,
        size: u64,
    ) -> std::result::Result<Box<dyn FencedDevice>, Box<Unserved>> {
        let disk = DiskShape {
            device: shape,
            size,
            block_size: STARTED_BLOCK,
            read_only: true,
            discard: false,
        };
        let (device, report) = ServedDevice::bring_up_ahead(
            self.control.as_ref(),
            &SystemClock,
            &self.rings,
            &self.caps,
            info,
            disk,
            Arc::new(BackendSlot::fenced()),
        )
        .map_err(|unmade| self.unserved(*unmade))?;
        let steps = report.steps;
        tracing::debug!(
            dev_id = info.dev_id,
            queues = shape.queues,
            params_us = steps.params.as_micros(),
            open_us = steps.open.as_micros(),
            arm_us = steps.arm.as_micros(),
            start_us = steps.start.as_micros(),
            node_us = steps.node.as_micros(),
            enomem_retries = report.enomem_retries,
            "a ublk device started ahead"
        );
        Ok(Box::new(UblkFenced {
            device,
            turns: Arc::clone(&self.turns),
            control: Arc::clone(&self.control),
        }))
    }
}

/// A device of the plane started fenced, serving no backing yet.
#[derive(Debug)]
struct UblkFenced {
    device: ServedDevice,
    turns: Arc<DeviceTurns>,
    control: Arc<ControlThread>,
}

impl FencedDevice for UblkFenced {
    fn dev_id(&self) -> u32 {
        self.device.dev_id()
    }

    fn size(&self) -> u64 {
        self.device.disk().size
    }

    fn resize(&mut self, size: u64) -> Result<()> {
        self.device
            .resize(self.control.as_ref(), size)
            .map_err(device_error)
    }

    fn failed(&self) -> bool {
        self.device.failed()
    }

    fn bind(self: Box<Self>, backing: Box<dyn BlockBacking>) -> Box<dyn PlaneDevice> {
        let UblkFenced {
            device,
            turns,
            control,
        } = *self;
        device.backend().bind(backing);
        Box::new(UblkDevice::new(device, &turns, &control))
    }

    fn retire(self: Box<Self>) -> Result<()> {
        self.device
            .take_down(self.control.as_ref(), &SystemClock, &self.turns, || ())
            .map(|_| ())
            .map_err(device_error)
    }
}

/// A device of the plane.
#[derive(Debug)]
struct UblkDevice {
    dev_id: u32,
    queues: u16,
    block: PathBuf,
    /// None once its stop began, or it was left.
    device: Mutex<Option<ServedDevice>>,
    turns: Arc<DeviceTurns>,
    control: Arc<ControlThread>,
    /// Its read-ahead while it serves, with the open it was set on.
    read_ahead: Mutex<Option<Given>>,
}

impl UblkDevice {
    fn new(device: ServedDevice, turns: &Arc<DeviceTurns>, control: &Arc<ControlThread>) -> Self {
        UblkDevice {
            dev_id: device.dev_id(),
            queues: device.disk().device.queues,
            block: PathBuf::from(device.block_path()),
            device: Mutex::new(Some(device)),
            turns: Arc::clone(turns),
            control: Arc::clone(control),
            read_ahead: Mutex::new(None),
        }
    }
}

impl PlaneDevice for UblkDevice {
    fn dev_id(&self) -> u32 {
        self.dev_id
    }

    fn block_path(&self) -> PathBuf {
        self.block.clone()
    }

    fn failure(&self) -> Option<String> {
        let device = self.device.lock();
        device.as_ref()?.failure().map(str::to_owned)
    }

    fn open_block(&self) -> Result<BlockFile> {
        let file = OpenOptions::new()
            .read(true)
            .open(&self.block)
            .map_err(|error| {
                RemoteError::refused(
                    format!("cannot open {}: {error}", self.block.display()),
                    true,
                )
            })?;
        let file = BlockFile::hold(file);
        let _ = rustix::fs::fadvise(&file, 0, None, rustix::fs::Advice::Random);
        Ok(file)
    }

    fn give_read_ahead(
        &self,
        sectors: u64,
        again: &'static [std::time::Duration],
        runtime: &tokio::runtime::Handle,
    ) -> bool {
        // The kernel gives an elevator to a disk of one hardware queue alone, and small reads
        // lose by it. The switch waits for the device's requests in flight, so no start waits
        // for the switch.
        if self.queues == 1 {
            let dev_id = self.dev_id;
            runtime.spawn_blocking(move || {
                agentrun_ublk::METRICS.elevator_switched(agentrun_ublk::switch_elevator(dev_id));
            });
        }
        let given = super::read_ahead::give(self.dev_id, sectors, again, runtime);
        let set = given.is_some();
        *self.read_ahead.lock() = given;
        set
    }

    fn take_down(&self) -> Result<()> {
        let device = self.device.lock().take();
        let device = device.ok_or_else(|| {
            RemoteError::refused(format!("device {} is not served here", self.dev_id), false)
        })?;
        // The read-ahead's own open is one that the delete waits for.
        let given = self.read_ahead.lock().take();
        let closes = || drop(given);
        let report = device
            .take_down(self.control.as_ref(), &SystemClock, &self.turns, closes)
            .map_err(device_error)?;
        tracing::debug!(
            dev_id = self.dev_id,
            turn_ms = millis(report.turn),
            stop_ms = millis(report.stop),
            join_ms = millis(report.join),
            delete_ms = millis(report.delete),
            stop_errno = report.stop_errno,
            "a device is taken down"
        );
        Ok(())
    }

    fn leave(&self) {
        // The device stays started; the next process takes it back by user recovery.
        drop(self.read_ahead.lock().take());
        drop(self.device.lock().take());
    }
}
