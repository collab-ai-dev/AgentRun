//! A served device: brought up (parameters, queues armed on ring threads, `START_DEV` under a
//! start's turn, its node checked), taken back by recovery, resized, and taken down on a stop's
//! turn. Its nodes are found through [`DeviceNodes`]: the kernel's on Linux ([`KernelNodes`]), a
//! directory of stand-ins in tests.

use std::fs::OpenOptions;
use std::os::fd::OwnedFd;
use std::os::unix::fs::FileTypeExt;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use agentrun_ublk_sys::UblkDeviceInfo;
use agentrun_ublk_sys::abi::{block_device_path, char_device_path};
use snafu::ResultExt;

use crate::error::{IoSnafu, NodeMissingSnafu, Result, SettingsSnafu};
use crate::features::DeviceCapabilities;
use crate::lifecycle::{
    Clock, ControlCommands, RecoveryReport, StartReport, StartSteps, TeardownReport,
    recover_device, start_device, teardown,
};
use crate::request::BackendSlot;
use crate::shape::{DiskShape, SECTOR};
use crate::turns::{DeviceTurns, TURN_WAIT};
use crate::worker::{DeviceHealth, QueueHandle, QueueSpec, QueueThread};

/// How long a teardown waits for each queue to end after `STOP_DEV`.
pub const QUEUE_JOIN_WAIT: Duration = Duration::from_secs(30);

/// Where a device's nodes are: its character device, its block device and the block device's
/// size in sysfs.
pub trait DeviceNodes: Send + Sync + std::fmt::Debug {
    /// The character device of device `dev_id`.
    fn char_device(&self, dev_id: u32) -> String;
    /// The block device of device `dev_id`.
    fn block_device(&self, dev_id: u32) -> String;
    /// The file that holds the block device's size in sectors.
    fn size_file(&self, dev_id: u32) -> String;
    /// Whether `path` is a block device node.
    fn is_block_node(&self, path: &str) -> bool;
}

/// The kernel's nodes: `/dev/ublkc<N>`, `/dev/ublkb<N>`, `/sys/block/ublkb<N>/size`.
#[derive(Clone, Copy, Debug, Default)]
pub struct KernelNodes;

impl DeviceNodes for KernelNodes {
    fn char_device(&self, dev_id: u32) -> String {
        char_device_path(dev_id)
    }

    fn block_device(&self, dev_id: u32) -> String {
        block_device_path(dev_id)
    }

    fn size_file(&self, dev_id: u32) -> String {
        format!("/sys/block/ublkb{dev_id}/size")
    }

    fn is_block_node(&self, path: &str) -> bool {
        std::fs::metadata(path).is_ok_and(|meta| meta.file_type().is_block_device())
    }
}

/// A device this process serves: started or recovered, with its queues on ring threads.
#[derive(Debug)]
pub struct ServedDevice {
    nodes: Arc<dyn DeviceNodes>,
    info: UblkDeviceInfo,
    disk: DiskShape,
    char_device: Arc<OwnedFd>,
    queues: Vec<QueueHandle>,
    backend: Arc<BackendSlot>,
    health: Arc<DeviceHealth>,
    size: Arc<AtomicU64>,
}

impl ServedDevice {
    /// [`ServedDevice::bring_up_on`] the kernel's nodes.
    #[allow(clippy::too_many_arguments)]
    pub fn bring_up(
        control: &dyn ControlCommands,
        clock: &dyn Clock,
        turns: &Arc<DeviceTurns>,
        rings: &[QueueThread],
        caps: &DeviceCapabilities,
        info: UblkDeviceInfo,
        disk: DiskShape,
        backend: Arc<BackendSlot>,
    ) -> Result<(Self, StartReport)> {
        ServedDevice::bring_up_on(
            Arc::new(KernelNodes),
            control,
            clock,
            turns,
            rings,
            caps,
            info,
            disk,
            backend,
        )
    }

    /// [`ServedDevice::recover_on`] the kernel's nodes.
    pub fn recover(
        control: &dyn ControlCommands,
        clock: &dyn Clock,
        rings: &[QueueThread],
        caps: &DeviceCapabilities,
        info: UblkDeviceInfo,
        disk: DiskShape,
        backend: Arc<BackendSlot>,
    ) -> Result<(Self, RecoveryReport)> {
        ServedDevice::recover_on(
            Arc::new(KernelNodes),
            control,
            clock,
            rings,
            caps,
            info,
            disk,
            backend,
        )
    }

    /// Brings an added device up: publishes its parameters, arms every queue on the ring
    /// threads that hold the fewest queues, then `START_DEV` (asked again after `ENOMEM`) under
    /// a start's turn, and checks the node devtmpfs made. A failure after the arm takes the
    /// device down again, every step run.
    #[allow(clippy::too_many_arguments)]
    pub fn bring_up_on(
        nodes: Arc<dyn DeviceNodes>,
        control: &dyn ControlCommands,
        clock: &dyn Clock,
        turns: &Arc<DeviceTurns>,
        rings: &[QueueThread],
        caps: &DeviceCapabilities,
        info: UblkDeviceInfo,
        disk: DiskShape,
        backend: Arc<BackendSlot>,
    ) -> Result<(Self, StartReport)> {
        disk.validate()?;
        caps.check_serves()?;
        let _start = turns.begin_start();
        let began = clock.now();
        control
            .set_params(info.dev_id, &disk.parameters())
            .map_err(|errno| command_error("SET_PARAMS", info.dev_id, errno))?;
        let params = clock.now();
        let mut device = ServedDevice::open(nodes, info, disk, backend)?;
        let opened = clock.now();
        let pid = std::process::id() as i32;
        let armed = device.arm(rings, caps.clears_admin_to_arm());
        let armed_at = clock.now();
        let started = armed.and_then(|()| start_device(control, clock, info.dev_id, pid));
        let started_at = clock.now();
        let started = started.and_then(|report| device.check_node().map(|()| report));
        let checked = clock.now();
        match started {
            Ok(mut report) => {
                report.steps = StartSteps {
                    params: params.saturating_duration_since(began),
                    open: opened.saturating_duration_since(params),
                    arm: armed_at.saturating_duration_since(opened),
                    start: started_at.saturating_duration_since(armed_at),
                    node: checked.saturating_duration_since(started_at),
                };
                Ok((device, report))
            }
            Err(error) => {
                let _ = device.take_down_now(control, clock, || Ok(()));
                Err(error)
            }
        }
    }

    /// Takes a started device back in this process by the recovery sequence; a failed
    /// recovery leaves the device quiesced.
    #[allow(clippy::too_many_arguments)]
    pub fn recover_on(
        nodes: Arc<dyn DeviceNodes>,
        control: &dyn ControlCommands,
        clock: &dyn Clock,
        rings: &[QueueThread],
        caps: &DeviceCapabilities,
        info: UblkDeviceInfo,
        disk: DiskShape,
        backend: Arc<BackendSlot>,
    ) -> Result<(Self, RecoveryReport)> {
        caps.check_serves()?;
        let pid = std::process::id() as i32;
        // The driver refuses START_USER_RECOVERY while any process holds the character device
        // open, this server included: the device opens once the recovery started, before it
        // ends, as the kernel's own server does.
        let mut recovered: Option<ServedDevice> = None;
        let arm = || -> Result<()> {
            let mut device = ServedDevice::open(nodes, info, disk, backend)?;
            device.arm(rings, false)?;
            recovered = Some(device);
            Ok(())
        };
        let report = recover_device(control, clock, info.dev_id, disk.device, pid, arm)?;
        let Some(device) = recovered else {
            return SettingsSnafu {
                reason: "a recovery answered with no device armed",
            }
            .fail();
        };
        Ok((device, report))
    }

    fn open(
        nodes: Arc<dyn DeviceNodes>,
        info: UblkDeviceInfo,
        disk: DiskShape,
        backend: Arc<BackendSlot>,
    ) -> Result<Self> {
        let path = nodes.char_device(info.dev_id);
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(&path)
            .context(IoSnafu {
                op: format!("open {path}"),
            })?;
        Ok(ServedDevice {
            nodes,
            info,
            disk,
            char_device: Arc::new(OwnedFd::from(file)),
            queues: Vec::new(),
            backend,
            health: Arc::new(DeviceHealth::default()),
            size: Arc::new(AtomicU64::new(disk.size)),
        })
    }

    fn arm(&mut self, rings: &[QueueThread], clear_admin: bool) -> Result<()> {
        for q_id in 0..self.disk.device.queues {
            let ring = QueueThread::least_loaded(rings).ok_or_else(|| {
                SettingsSnafu {
                    reason: "no ring thread",
                }
                .build()
            })?;
            let handle = ring.serve(QueueSpec {
                device: Arc::clone(&self.char_device),
                dev_id: self.info.dev_id,
                q_id,
                shape: self.disk.device,
                size: Arc::clone(&self.size),
                backend: Arc::clone(&self.backend),
                health: Arc::clone(&self.health),
                clear_admin,
            })?;
            self.queues.push(handle);
        }
        Ok(())
    }

    fn check_node(&self) -> Result<()> {
        let path = self.nodes.block_device(self.info.dev_id);
        if self.nodes.is_block_node(&path) {
            return Ok(());
        }
        NodeMissingSnafu {
            dev_id: self.info.dev_id,
            path,
        }
        .fail()
    }

    /// The device's ID.
    pub fn dev_id(&self) -> u32 {
        self.info.dev_id
    }

    /// The block device's path.
    pub fn block_path(&self) -> String {
        self.nodes.block_device(self.info.dev_id)
    }

    /// The disk shape it serves.
    pub fn disk(&self) -> DiskShape {
        self.disk
    }

    /// The backend: bind another disk to a kept device, or fence it.
    pub fn backend(&self) -> &Arc<BackendSlot> {
        &self.backend
    }

    /// Whether a queue failed or a read panicked.
    pub fn failed(&self) -> bool {
        self.health.failed()
    }

    /// Whether a queue has held one request for `stall` or longer: the device is stuck.
    pub fn stalled(&self, stall: Duration) -> bool {
        self.queues.iter().any(|q| q.stalled(stall))
    }

    /// Resizes the started, fenced device to `size` (`UPDATE_SIZE`) and reads the size back.
    pub fn resize(&mut self, control: &dyn ControlCommands, size: u64) -> Result<()> {
        let disk = DiskShape { size, ..self.disk };
        disk.validate()?;
        control
            .update_size(self.info.dev_id, size / SECTOR)
            .map_err(|errno| command_error("UPDATE_SIZE", self.info.dev_id, errno))?;
        let sysfs = self.nodes.size_file(self.info.dev_id);
        let read = std::fs::read_to_string(&sysfs).context(IoSnafu {
            op: format!("read {sysfs}"),
        })?;
        let sectors: u64 = read.trim().parse().map_err(|_| {
            SettingsSnafu {
                reason: format!("{sysfs} holds `{}`", read.trim()),
            }
            .build()
        })?;
        if sectors * SECTOR != size {
            return SettingsSnafu {
                reason: format!(
                    "a resize to {size} bytes read back {} bytes",
                    sectors * SECTOR
                ),
            }
            .fail();
        }
        self.disk = disk;
        self.size.store(size, Ordering::Release);
        Ok(())
    }

    /// Takes the device down on a stop's turn: `remove_record` first, then the stop while every
    /// queue still serves, the queues joined, the delete; every step runs. Answers each step's
    /// time, the turn's wait among them.
    pub fn take_down(
        self,
        control: &dyn ControlCommands,
        clock: &dyn Clock,
        turns: &Arc<DeviceTurns>,
        remove_record: impl FnOnce() -> Result<()>,
    ) -> Result<TeardownReport> {
        let asked = clock.now();
        let _turn = turns.stop_turn(TURN_WAIT);
        let turn = clock.now().saturating_duration_since(asked);
        self.take_down_now(control, clock, remove_record)
            .map(|report| TeardownReport { turn, ..report })
    }

    fn take_down_now(
        self,
        control: &dyn ControlCommands,
        clock: &dyn Clock,
        remove_record: impl FnOnce() -> Result<()>,
    ) -> Result<TeardownReport> {
        let ServedDevice {
            info,
            char_device,
            queues,
            ..
        } = self;
        let join = move || {
            for queue in &queues {
                // A queue that does not end in its wait leaves its ring thread holding the
                // character device; the delete then waits for it.
                let _ = queue.join(QUEUE_JOIN_WAIT);
            }
            drop(char_device);
            Ok(())
        };
        teardown(control, clock, info.dev_id, remove_record, join)
    }
}

fn command_error(op: &'static str, dev_id: u32, errno: i32) -> crate::error::UblkError {
    crate::error::CommandSnafu { op, dev_id, errno }.build()
}

#[cfg(test)]
#[path = "served.test.rs"]
mod tests;
