//! The ublk plane: the process's control ring, its ring threads, and the devices it brings up
//! or takes back by user recovery.

use std::fs::OpenOptions;
use std::os::fd::OwnedFd;
use std::path::PathBuf;
use std::sync::Arc;

use agentrun_node_channel::remote::v1::DeviceRecovery;
use agentrun_ublk::{
    BackendSlot, BlockBacking, ControlCommands, ControlThread, DeviceCapabilities, DeviceShape,
    DeviceTurns, DiskShape, MarkFile, QueueThread, ReadPool, ServedDevice, SystemClock, add_device,
};

use agentrun_ublk_sys::UblkDeviceInfo;

use super::ahead::{AheadPlane, FencedDevice, STARTED_BLOCK};
use super::stock::{AddedPlane, KernelHost, StockParts};
use super::{DevicePlane, PlaneDevice};
use crate::error::{RemoteError, Result};
use crate::records::backing::DeviceRecord;

fn device_error(source: agentrun_ublk::UblkError) -> RemoteError {
    RemoteError::Device {
        source,
        location: snafu::location!(),
    }
}

fn millis(duration: std::time::Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

/// `rings` ring threads sharing one device I/O pool of `io_threads`.
fn ring_threads(rings: u32, io_threads: u32) -> Result<Vec<QueueThread>> {
    let pool = ReadPool::start(io_threads as usize).map_err(device_error)?;
    let mut threads = Vec::with_capacity(rings.max(1) as usize);
    for n in 0..rings.max(1) {
        threads.push(
            QueueThread::spawn(format!("ublk-ring-{n}"), Arc::clone(&pool))
                .map_err(device_error)?,
        );
    }
    Ok(threads)
}

/// The ublk devices of one process.
#[derive(Debug)]
pub struct UblkPlane {
    control: Arc<ControlThread>,
    rings: Vec<QueueThread>,
    caps: DeviceCapabilities,
    turns: Arc<DeviceTurns>,
    mark: MarkFile,
}

impl UblkPlane {
    /// A plane of `rings` ring threads and a device I/O pool of `io_threads` under a mark
    /// minted in `mark_dir`, the driver's capabilities decided as `caps`.
    pub fn start(
        rings: u32,
        io_threads: u32,
        control_workers: Option<u32>,
        caps: DeviceCapabilities,
        mark_dir: &std::path::Path,
    ) -> Result<Self> {
        let control = Arc::new(ControlThread::spawn(control_workers).map_err(device_error)?);
        let threads = ring_threads(rings, io_threads)?;
        let mark = MarkFile::create(mark_dir).map_err(device_error)?;
        Ok(UblkPlane {
            control,
            rings: threads,
            caps,
            turns: DeviceTurns::new(),
            mark,
        })
    }

    /// A plane of `rings` ring threads under a mark minted in `mark_dir`, the driver's
    /// capabilities those `host` decided over the feature word the driver reports; a driver
    /// that cannot serve read-only devices is refused before any device is added.
    pub fn on_host(
        rings: u32,
        io_threads: u32,
        control_workers: Option<u32>,
        host: &agentrun_capability::HostCapabilities,
        mark_dir: &std::path::Path,
    ) -> Result<Self> {
        let control = ControlThread::spawn(control_workers).map_err(device_error)?;
        let features = control.features().map_err(|errno| {
            RemoteError::refused(
                format!("the ublk driver does not report its features: errno {errno}"),
                false,
            )
        })?;
        let caps = DeviceCapabilities::from_host(host, features);
        caps.check_serves().map_err(device_error)?;
        Self::with_control(Arc::new(control), rings, io_threads, caps, mark_dir)
    }

    fn with_control(
        control: Arc<ControlThread>,
        rings: u32,
        io_threads: u32,
        caps: DeviceCapabilities,
        mark_dir: &std::path::Path,
    ) -> Result<Self> {
        let threads = ring_threads(rings, io_threads)?;
        std::fs::create_dir_all(mark_dir).map_err(|error| {
            RemoteError::refused(
                format!("cannot create {}: {error}", mark_dir.display()),
                false,
            )
        })?;
        let mark = MarkFile::create(mark_dir).map_err(device_error)?;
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
    /// mark, and the kernel's devices.
    pub fn stock_parts(&self) -> StockParts {
        StockParts {
            control: Arc::clone(&self.control) as Arc<dyn ControlCommands>,
            turns: Arc::clone(&self.turns),
            caps: self.caps,
            mark: self.mark.mark(),
            mark_dir: self
                .mark
                .path()
                .parent()
                .map(std::path::Path::to_path_buf)
                .unwrap_or_default(),
            host: Arc::new(KernelHost),
        }
    }
}

impl DevicePlane for UblkPlane {
    fn mark(&self) -> u64 {
        self.mark.mark().value()
    }

    fn bring_up(
        &self,
        shape: DeviceShape,
        size: u64,
        backing: Box<dyn BlockBacking>,
    ) -> Result<Box<dyn PlaneDevice>> {
        let info = add_device(
            self.control.as_ref(),
            shape,
            self.caps.add_flags(),
            self.mark.mark(),
        )
        .map_err(device_error)?;
        AddedPlane::bring_up_added(self, info, shape, size, backing)
    }

    fn recover(
        &self,
        record: &DeviceRecord,
        backing: Box<dyn BlockBacking>,
    ) -> Result<Box<dyn PlaneDevice>> {
        AddedPlane::recover(self, record, backing)
    }

    fn recovery(&self) -> DeviceRecovery {
        AddedPlane::recovery(self)
    }
}

impl AddedPlane for UblkPlane {
    fn mark(&self) -> u64 {
        self.mark.mark().value()
    }

    fn turns(&self) -> &Arc<DeviceTurns> {
        &self.turns
    }

    fn bring_up_added(
        &self,
        info: UblkDeviceInfo,
        shape: DeviceShape,
        size: u64,
        backing: Box<dyn BlockBacking>,
    ) -> Result<Box<dyn PlaneDevice>> {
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
        .map_err(device_error)?;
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
        Ok(Box::new(UblkDevice {
            device: Some(device),
            turns: Arc::clone(&self.turns),
            control: Arc::clone(&self.control),
            read_ahead: parking_lot::Mutex::new(None),
        }))
    }

    fn recover(
        &self,
        record: &DeviceRecord,
        backing: Box<dyn BlockBacking>,
    ) -> Result<Box<dyn PlaneDevice>> {
        let info = self
            .control
            .as_ref()
            .info(record.device_id)
            .map_err(|errno| {
                RemoteError::refused(
                    format!(
                        "device {} cannot be read back: errno {errno}",
                        record.device_id
                    ),
                    false,
                )
            })?;
        let shape = DeviceShape {
            queues: record.shape.queues,
            queue_depth: record.shape.queue_depth,
            max_io_bytes: record.shape.max_io_bytes,
        };
        let (device, _) = ServedDevice::recover(
            self.control.as_ref(),
            &SystemClock,
            &self.rings,
            &self.caps,
            info,
            UblkPlane::disk(shape, record.size),
            Arc::new(BackendSlot::bound(backing)),
        )
        .map_err(device_error)?;
        Ok(Box::new(UblkDevice {
            device: Some(device),
            turns: Arc::clone(&self.turns),
            control: Arc::clone(&self.control),
            read_ahead: parking_lot::Mutex::new(None),
        }))
    }

    fn recovery(&self) -> DeviceRecovery {
        if self.caps.worker_recovery {
            DeviceRecovery::ReattachWorker
        } else {
            DeviceRecovery::FailIo
        }
    }
}

impl AheadPlane for UblkPlane {
    fn start_fenced(
        &self,
        info: UblkDeviceInfo,
        shape: DeviceShape,
        size: u64,
    ) -> Result<Box<dyn FencedDevice>> {
        let disk = DiskShape {
            device: shape,
            size,
            block_size: STARTED_BLOCK,
            read_only: true,
            discard: false,
        };
        let (device, report) = ServedDevice::bring_up(
            self.control.as_ref(),
            &SystemClock,
            &self.turns,
            &self.rings,
            &self.caps,
            info,
            disk,
            Arc::new(BackendSlot::fenced()),
        )
        .map_err(device_error)?;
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

    fn bind(self: Box<Self>, backing: Box<dyn BlockBacking>) -> Box<dyn PlaneDevice> {
        let UblkFenced {
            device,
            turns,
            control,
        } = *self;
        device.backend().bind(backing);
        Box::new(UblkDevice {
            device: Some(device),
            turns,
            control,
            read_ahead: parking_lot::Mutex::new(None),
        })
    }

    fn retire(self: Box<Self>) -> Result<()> {
        self.device
            .take_down(self.control.as_ref(), &SystemClock, &self.turns, || Ok(()))
            .map(|_| ())
            .map_err(device_error)
    }
}

/// A device of the plane.
#[derive(Debug)]
struct UblkDevice {
    device: Option<ServedDevice>,
    turns: Arc<DeviceTurns>,
    control: Arc<ControlThread>,
    /// Its read-ahead while it serves, with the open it was set on.
    read_ahead: parking_lot::Mutex<Option<crate::driver::read_ahead::Given>>,
}

impl PlaneDevice for UblkDevice {
    fn dev_id(&self) -> u32 {
        self.device.as_ref().map_or(u32::MAX, ServedDevice::dev_id)
    }

    fn block_path(&self) -> PathBuf {
        PathBuf::from(
            self.device
                .as_ref()
                .map(ServedDevice::block_path)
                .unwrap_or_default(),
        )
    }

    fn failed(&self) -> bool {
        self.device.as_ref().is_some_and(ServedDevice::failed)
    }

    fn in_flight(&self) -> u64 {
        let path = format!("/sys/block/ublkb{}/inflight", self.dev_id());
        std::fs::read_to_string(path)
            .ok()
            .map(|text| {
                text.split_whitespace()
                    .filter_map(|n| n.parse::<u64>().ok())
                    .sum()
            })
            .unwrap_or(0)
    }

    fn open_block(&self) -> Result<OwnedFd> {
        let path = self.block_path();
        let file = OpenOptions::new().read(true).open(&path).map_err(|error| {
            RemoteError::refused(format!("cannot open {}: {error}", path.display()), true)
        })?;
        let _ = rustix::fs::fadvise(&file, 0, None, rustix::fs::Advice::Random);
        Ok(OwnedFd::from(file))
    }

    fn give_read_ahead(
        &self,
        sectors: u64,
        again: &'static [std::time::Duration],
        runtime: &tokio::runtime::Handle,
    ) -> bool {
        let given = crate::driver::read_ahead::give(self.dev_id(), sectors, again, runtime);
        let set = given.is_some();
        *self.read_ahead.lock() = given;
        set
    }

    fn take_down(mut self: Box<Self>) -> Result<()> {
        // The task ends and the open closes before the device stops: its open must not be the
        // last the close waits for.
        drop(self.read_ahead.lock().take());
        let Some(device) = self.device.take() else {
            return Ok(());
        };
        let dev_id = device.dev_id();
        let report = device
            .take_down(self.control.as_ref(), &SystemClock, &self.turns, || Ok(()))
            .map_err(device_error)?;
        tracing::debug!(
            dev_id,
            turn_ms = millis(report.turn),
            stop_ms = millis(report.stop),
            join_ms = millis(report.join),
            delete_ms = millis(report.delete),
            "a device is taken down"
        );
        Ok(())
    }

    fn leave(mut self: Box<Self>) {
        // The device stays started; the next process takes it back by user recovery.
        drop(self.read_ahead.lock().take());
        drop(self.device.take());
    }
}
