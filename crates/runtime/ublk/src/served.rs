//! A served device: brought up (parameters, queues armed on ring threads, `START_DEV` under a
//! start's turn, its node checked), taken back by recovery, resized, and taken down on a stop's
//! turn. Its nodes are found through [`DeviceNodes`]: the kernel's on Linux ([`KernelNodes`]), a
//! directory of stand-ins in tests.

use std::fs::OpenOptions;
use std::os::fd::OwnedFd;
use std::os::unix::fs::FileTypeExt;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use agentrun_ublk_sys::UblkDeviceInfo;
use agentrun_ublk_sys::abi::{block_device_path, char_device_path};
use snafu::ResultExt;

use crate::error::UblkError;
use crate::error::{IoSnafu, NodeMissingSnafu, Result, SettingsSnafu};
use crate::features::DeviceCapabilities;
use crate::identity::quiesce_wait;
use crate::lifecycle::{
    Clock, ControlCommands, Recovery, RecoveryReport, StartReport, StartSteps, TeardownReport,
    recover_device, start_device, teardown,
};
use crate::request::BackendSlot;
use crate::rings::RingThreads;
use crate::shape::{DiskShape, SECTOR};
use crate::turns::{DeviceTurns, TURN_WAIT};
use crate::worker::{DeviceHealth, QueueHandle, QueueSpec};

/// How long a teardown waits for its queues to end after `STOP_DEV`, all of them together.
pub const QUEUE_JOIN_WAIT: Duration = Duration::from_secs(30);

/// Where a device's nodes are: its character device, its block device and what sysfs tells of
/// that.
pub trait DeviceNodes: Send + Sync + std::fmt::Debug {
    /// The character device of device `dev_id`.
    fn char_device(&self, dev_id: u32) -> String;
    /// The block device of device `dev_id`.
    fn block_device(&self, dev_id: u32) -> String;
    /// The file that holds the block device's size in sectors.
    fn size_file(&self, dev_id: u32) -> String;
    /// The file that holds the block device's sequence number.
    fn sequence_file(&self, dev_id: u32) -> String;
    /// The file that holds the milliseconds after which the block layer asks after a request.
    fn timeout_file(&self, dev_id: u32) -> String;
    /// Whether `path` is a block device node.
    fn is_block_node(&self, path: &str) -> bool;
}

/// The kernel's nodes: `/dev/ublkc<N>`, `/dev/ublkb<N>` and the files under
/// `/sys/block/ublkb<N>`.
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

    fn sequence_file(&self, dev_id: u32) -> String {
        format!("/sys/block/ublkb{dev_id}/diskseq")
    }

    fn timeout_file(&self, dev_id: u32) -> String {
        format!("/sys/block/ublkb{dev_id}/queue/io_timeout")
    }

    fn is_block_node(&self, path: &str) -> bool {
        std::fs::metadata(path).is_ok_and(|meta| meta.file_type().is_block_device())
    }
}

/// Why a start or a recovery failed, and what it had made of the device by then. Whoever has the
/// device takes it down, after the start is answered: that can wait for as long as something has
/// the device open.
#[derive(Debug)]
pub struct Unmade {
    /// Why.
    pub error: UblkError,
    /// The device, where any of its queues may be armed. None: nothing of it is held here.
    pub device: Option<ServedDevice>,
}

impl From<UblkError> for Box<Unmade> {
    fn from(error: UblkError) -> Self {
        Box::new(Unmade {
            error,
            device: None,
        })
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
        rings: &RingThreads,
        caps: &DeviceCapabilities,
        info: UblkDeviceInfo,
        disk: DiskShape,
        backend: Arc<BackendSlot>,
    ) -> Result<(Self, StartReport), Box<Unmade>> {
        ServedDevice::bring_up_on(
            Arc::new(KernelNodes),
            control,
            clock,
            Some(turns),
            rings,
            caps,
            info,
            disk,
            backend,
        )
    }

    /// [`ServedDevice::bring_up_on`] the kernel's nodes, ahead of demand: nobody waits for the
    /// device, so its start takes no turn, and no stop, refill or further start ahead makes way
    /// for it.
    pub fn bring_up_ahead(
        control: &dyn ControlCommands,
        clock: &dyn Clock,
        rings: &RingThreads,
        caps: &DeviceCapabilities,
        info: UblkDeviceInfo,
        disk: DiskShape,
        backend: Arc<BackendSlot>,
    ) -> Result<(Self, StartReport), Box<Unmade>> {
        ServedDevice::bring_up_on(
            Arc::new(KernelNodes),
            control,
            clock,
            None,
            rings,
            caps,
            info,
            disk,
            backend,
        )
    }

    /// [`ServedDevice::recover_on`] the kernel's nodes.
    #[allow(clippy::too_many_arguments)]
    pub fn recover(
        control: &dyn ControlCommands,
        clock: &dyn Clock,
        rings: &RingThreads,
        caps: &DeviceCapabilities,
        info: UblkDeviceInfo,
        disk: DiskShape,
        backend: Arc<BackendSlot>,
        begin: impl FnOnce() -> Result<()>,
    ) -> Result<(Self, RecoveryReport), Box<Unmade>> {
        ServedDevice::recover_on(
            Arc::new(KernelNodes),
            control,
            clock,
            rings,
            caps,
            info,
            disk,
            backend,
            begin,
        )
    }

    /// Brings an added device up: publishes its parameters, arms every queue on the ring
    /// threads that hold the fewest queues, then `START_DEV` (asked again after `ENOMEM`) under
    /// a start's turn where `turns` are given, and checks the node devtmpfs made. A failure
    /// answers at once, with the device where it was opened.
    #[allow(clippy::too_many_arguments)]
    pub fn bring_up_on(
        nodes: Arc<dyn DeviceNodes>,
        control: &dyn ControlCommands,
        clock: &dyn Clock,
        turns: Option<&Arc<DeviceTurns>>,
        rings: &RingThreads,
        caps: &DeviceCapabilities,
        info: UblkDeviceInfo,
        disk: DiskShape,
        backend: Arc<BackendSlot>,
    ) -> Result<(Self, StartReport), Box<Unmade>> {
        disk.validate()?;
        caps.check_serves()?;
        let _start = turns.map(DeviceTurns::begin_start);
        let began = clock.now();
        control
            .set_params(info.dev_id, &disk.parameters())
            .map_err(|errno| command_error("SET_PARAMS", info.dev_id, errno))?;
        let params = clock.now();
        let mut device = ServedDevice::open(nodes, rings, info, disk, backend)?;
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
            Err(error) => Err(Box::new(Unmade {
                error,
                device: Some(device),
            })),
        }
    }

    /// Takes a started device back in this process by the recovery sequence, `begin` run before
    /// the first command of it. A failure answers the device where any of its queues was armed.
    #[allow(clippy::too_many_arguments)]
    pub fn recover_on(
        nodes: Arc<dyn DeviceNodes>,
        control: &dyn ControlCommands,
        clock: &dyn Clock,
        rings: &RingThreads,
        caps: &DeviceCapabilities,
        info: UblkDeviceInfo,
        disk: DiskShape,
        backend: Arc<BackendSlot>,
        begin: impl FnOnce() -> Result<()>,
    ) -> Result<(Self, RecoveryReport), Box<Unmade>> {
        caps.check_serves()?;
        let recovery = Recovery {
            dev_id: info.dev_id,
            expected: disk.device,
            pid: std::process::id() as i32,
            quiesce: quiesce_wait(nodes.as_ref(), info.dev_id),
        };
        // The driver refuses START_USER_RECOVERY while any process holds the character device
        // open, this server included: the device opens once the recovery started, before it
        // ends, as the kernel's own server does.
        let mut recovered: Option<ServedDevice> = None;
        let arm = || -> Result<()> {
            let device = recovered.insert(ServedDevice::open(nodes, rings, info, disk, backend)?);
            device.arm(rings, false)
        };
        let report = recover_device(control, clock, recovery, begin, arm);
        match (report, recovered) {
            (Ok(report), Some(device)) => Ok((device, report)),
            (Err(error), device) => Err(Box::new(Unmade { error, device })),
            (Ok(_), None) => Err(SettingsSnafu {
                reason: "a recovery answered with no device armed",
            }
            .build()
            .into()),
        }
    }

    fn open(
        nodes: Arc<dyn DeviceNodes>,
        rings: &RingThreads,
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
            health: Arc::new(DeviceHealth::telling(rings.failures())),
            size: Arc::new(AtomicU64::new(disk.size)),
        })
    }

    /// Arms every queue, all at once. After a failure it holds each queue that was armed, for the
    /// take-down that follows.
    fn arm(&mut self, rings: &RingThreads, clear_admin: bool) -> Result<()> {
        let mut armed = Ok(());
        let mut arming = Vec::with_capacity(usize::from(self.disk.device.queues));
        for q_id in 0..self.disk.device.queues {
            let begun = rings.begin(QueueSpec {
                device: Arc::clone(&self.char_device),
                dev_id: self.info.dev_id,
                q_id,
                shape: self.disk.device,
                size: Arc::clone(&self.size),
                backend: Arc::clone(&self.backend),
                health: Arc::clone(&self.health),
                clear_admin,
            });
            match begun {
                Ok(queue) => arming.push(queue),
                Err(error) => {
                    armed = Err(error);
                    break;
                }
            }
        }
        for queue in arming {
            match queue.wait() {
                Ok(handle) => self.queues.push(handle),
                Err(error) => armed = armed.and(Err(error)),
            }
        }
        armed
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
        self.failure().is_some()
    }

    /// Why the device failed; none while it serves.
    pub fn failure(&self) -> Option<&str> {
        self.health.reason()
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

    /// Takes the device down on a stop's turn: the stop while every queue still serves, the
    /// queues joined, `stopped` (which closes what else has the device open here), the delete;
    /// every step runs. Answers each step's time, the turn's wait among them.
    pub fn take_down(
        self,
        control: &dyn ControlCommands,
        clock: &dyn Clock,
        turns: &Arc<DeviceTurns>,
        stopped: impl FnOnce(),
    ) -> Result<TeardownReport> {
        let asked = clock.now();
        let _turn = turns.stop_turn(TURN_WAIT);
        let turn = clock.now().saturating_duration_since(asked);
        // From here on the driver ends the queues because it was asked to.
        self.health.stops();
        let ServedDevice {
            info,
            char_device,
            queues,
            ..
        } = self;
        let join = move || {
            let deadline = Instant::now() + QUEUE_JOIN_WAIT;
            for queue in &queues {
                // A queue that does not end in its wait leaves its ring thread holding the
                // character device; the delete then waits for it.
                let _ = queue.join(deadline.saturating_duration_since(Instant::now()));
            }
            drop(char_device);
            stopped();
        };
        teardown(control, clock, info.dev_id, join).map(|report| TeardownReport { turn, ..report })
    }
}

fn command_error(op: &'static str, dev_id: u32, errno: i32) -> crate::error::UblkError {
    crate::error::CommandSnafu { op, dev_id, errno }.build()
}

#[cfg(test)]
#[path = "served.test.rs"]
mod tests;
