//! Backings: what the remote process serves for one execution, and their records.
//!
//! A **backing** is a memory backing (a memory device membership, or a pager) or a root backing
//! (a shared disk device and its overlay images). The control process opens it with a
//! specification that holds no secret; the backing writes its records before it answers ready
//! and removes them at close. What serves a backing's bytes is a [`BackingDriver`]: ublk
//! devices and the pager on Linux, fakes in tests.

pub mod liveness;
pub mod pool;
mod table;

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use agentrun_identity::SandboxId;
use agentrun_ublk::BlockFile;
use tokio::sync::watch;

use crate::error::Result;
use crate::records::RecordDir;
use crate::records::backing::{BackingDevices, DeviceRecord, MemoryBackingSpec, RootfsBackingSpec};

pub use liveness::{LIVENESS_INTERVAL, Liveness};
pub use pool::{BLOCK_FILE_PLACES, BlockFilePool, FOUNDING_PLACES, IDLE_END, OpenPlace};
pub use table::{Backings, BackingsSettings, CLOSE_WAIT, Opened, OpenedKind, Recovered};

/// What a backing serves.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum BackingKind {
    Memory,
    Rootfs,
}

impl BackingKind {
    /// The directory of its records under the system directory.
    pub fn dir_name(self) -> &'static str {
        match self {
            BackingKind::Memory => "memory-backings",
            BackingKind::Rootfs => "root-backings",
        }
    }
}

/// One execution's backing of one kind.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BackingKey {
    pub kind: BackingKind,
    pub sandbox: SandboxId,
    pub execution: u64,
}

impl BackingKey {
    /// The name of its records' directory: `<sandbox>-<execution>`.
    pub fn dir_name(&self) -> String {
        format!("{}-{}", self.sandbox, self.execution)
    }

    /// Parses a records directory's name.
    pub fn parse_dir(kind: BackingKind, name: &str) -> Option<BackingKey> {
        let (sandbox, execution) = name.rsplit_once('-')?;
        Some(BackingKey {
            kind,
            sandbox: SandboxId::parse(sandbox).ok()?,
            execution: execution.parse().ok()?,
        })
    }
}

impl fmt::Display for BackingKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let kind = match self.kind {
            BackingKind::Memory => "memory",
            BackingKind::Rootfs => "rootfs",
        };
        write!(f, "{kind} backing {}-{}", self.sandbox, self.execution)
    }
}

/// Where backings keep their records.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackingPaths {
    system_dir: PathBuf,
}

impl BackingPaths {
    /// The records under `system_dir`.
    pub fn new(system_dir: &Path) -> Self {
        BackingPaths {
            system_dir: system_dir.to_path_buf(),
        }
    }

    /// The directory of every backing of `kind`.
    pub fn kind_dir(&self, kind: BackingKind) -> PathBuf {
        self.system_dir.join(kind.dir_name())
    }

    /// The records' directory of `key`.
    pub fn dir(&self, key: &BackingKey) -> PathBuf {
        self.kind_dir(key.kind).join(key.dir_name())
    }
}

/// The device a backing presents to its guest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PresentedDevice {
    /// The device's record, which a replacement takes it back by.
    pub record: DeviceRecord,
    /// Its block device.
    pub block_device: PathBuf,
    /// A part device's map: the pages its generations own, data or zero, which its descriptor
    /// records.
    pub part_map: Option<std::sync::Arc<agentrun_cow::OwnershipMap>>,
    /// The block device of the generations below a part, where the part's device presents its
    /// base too.
    pub base_device: Option<PathBuf>,
}

/// The VMM a backing's guest runs in, as the control process names it on the backing's
/// connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExpectedVmm {
    pub pid: i32,
    pub start_time: u64,
    pub uid: u32,
}

/// What a served backing reports to its table: its end.
#[derive(Clone, Debug)]
pub struct BackingEvents {
    ended: Arc<watch::Sender<Option<String>>>,
}

impl BackingEvents {
    /// Events and their watching end.
    pub fn new() -> (BackingEvents, watch::Receiver<Option<String>>) {
        let (sender, receiver) = watch::channel(None);
        (
            BackingEvents {
                ended: Arc::new(sender),
            },
            receiver,
        )
    }

    /// The backing ended, failing for `reason`.
    pub fn end(&self, reason: impl Into<String>) {
        let reason = reason.into();
        self.ended.send_if_modified(|ended| {
            if ended.is_some() {
                return false;
            }
            *ended = Some(reason);
            true
        });
    }

    /// Why the backing ended, if it did.
    pub fn ended(&self) -> Option<String> {
        self.ended.borrow().clone()
    }

    /// Another watching end.
    pub fn subscribe(&self) -> watch::Receiver<Option<String>> {
        self.ended.subscribe()
    }
}

/// What a driver opens a backing with.
#[derive(Debug)]
pub struct OpenContext {
    /// The backing's ID.
    pub backing: u64,
    /// Its records' directory: the driver publishes the records the control process waits on
    /// through it.
    pub records: RecordDir,
    /// Its liveness: the driver moves it each time the backing answers its guest.
    pub liveness: Arc<Liveness>,
    /// Its end.
    pub events: BackingEvents,
    /// The devices an earlier process served it on, for a new process to give it again.
    pub resume: Option<BackingDevices>,
    /// The block-file place the open holds, which a founding of a shared device trades.
    pub place: pool::OpenPlace,
}

/// A backing being served.
pub trait ServedBacking: Send + Sync + fmt::Debug {
    /// The device it presents, if it presents one.
    fn device(&self) -> Option<PresentedDevice>;

    /// A descriptor of the presented device for the control process, opened by this process.
    fn descriptor(&self) -> Result<Option<BlockFile>>;

    /// The VMM its guest runs in (a pager arms for it).
    fn expect_vmm(&self, vmm: ExpectedVmm) -> Result<()>;

    /// Publishes its read record now.
    fn flush_reads(&self) -> Result<()>;

    /// Each lower image's device and block device, in attach order; none for a whole disk.
    fn lowers(&self) -> Vec<(u32, PathBuf)> {
        Vec::new()
    }

    /// The devices it uses, by which a new process gives it the same ones again.
    fn devices(&self) -> BackingDevices {
        BackingDevices::default()
    }

    /// The devices it reads through, each once, with the requests each answered under this
    /// process: what a keeper judges beside the kernel's count of requests in flight.
    fn progress(&self) -> Vec<agentrun_node_channel::remote::v1::DeviceProgress> {
        Vec::new()
    }

    /// Stops serving, and waits for the end of the devices that nobody uses any more. Blocking.
    fn close(self: Box<Self>) -> Result<()>;

    /// Stops serving at the process's stop: its devices are left for the next process
    /// ([`BackingDriver::leave_devices`]).
    fn leave(self: Box<Self>);
}

/// What serves backings' bytes.
pub trait BackingDriver: Send + Sync + fmt::Debug {
    /// Opens a memory backing, or gives one the devices that `ctx.resume` names. Blocking.
    fn open_memory(
        &self,
        spec: &MemoryBackingSpec,
        ctx: OpenContext,
    ) -> Result<Box<dyn ServedBacking>>;

    /// Opens a root backing, or gives one the devices that `ctx.resume` names. Blocking.
    fn open_rootfs(
        &self,
        spec: &RootfsBackingSpec,
        ctx: OpenContext,
    ) -> Result<Box<dyn ServedBacking>>;

    /// Whether it opens a memory backing that names no device.
    fn pages_memory(&self) -> bool {
        false
    }

    /// What a device this driver creates does when its server dies; `None` where it creates
    /// none.
    fn device_recovery(&self) -> Option<agentrun_node_channel::remote::v1::DeviceRecovery> {
        None
    }

    /// Ends every shared device that failed, telling its members. Called by the process's
    /// probe, on each look at a backing, and as a device fails.
    fn check_devices(&self) {}

    /// Notified as a device fails, for whoever then calls [`BackingDriver::check_devices`].
    fn failures(&self) -> Option<Arc<tokio::sync::Notify>> {
        None
    }

    /// Begins to take back the devices that a gone process left: until
    /// [`BackingDriver::end_reopen`] each backing of it is given its own again, and no device
    /// goes. Blocking.
    fn begin_reopen(self: Arc<Self>) {}

    /// Every backing of the gone process has its devices again: those that nobody uses go now,
    /// and what else gone processes left on the host. `members_unknown`: a backing's records
    /// could not be read, so a device without a user may have one.
    fn end_reopen(&self, members_unknown: bool) {
        let _ = members_unknown;
    }

    /// The process ends: no device is stopped from now on.
    fn stopping(&self) {}

    /// Leaves every device started for the next process, once no backing uses one. Blocking.
    fn leave_devices(&self) {}

    /// Stops the devices that stay started with nobody using them, and waits for them for a time;
    /// answers how many are gone. Blocking.
    fn release_idle(&self) -> u64 {
        0
    }

    /// Whether a start that adds a device would take one of the host's last.
    fn device_room_low(&self) -> bool {
        false
    }

    /// Whether this process can start, stop and take back no device any more: the next one can.
    fn is_lost(&self) -> bool {
        false
    }
}

/// A driver that serves nothing: every open is refused as unsupported (a host whose kernel
/// serves no remote memory and no remote root).
#[derive(Clone, Copy, Debug, Default)]
pub struct NoDriver;

impl BackingDriver for NoDriver {
    fn open_memory(
        &self,
        _spec: &MemoryBackingSpec,
        _ctx: OpenContext,
    ) -> Result<Box<dyn ServedBacking>> {
        crate::error::UnsupportedSnafu {
            what: "remote memory on this host",
        }
        .fail()
    }

    fn open_rootfs(
        &self,
        _spec: &RootfsBackingSpec,
        _ctx: OpenContext,
    ) -> Result<Box<dyn ServedBacking>> {
        crate::error::UnsupportedSnafu {
            what: "a remote root on this host",
        }
        .fail()
    }
}

/// A shared handle on a served backing: the table's, a connection's, a close's.
pub type ServedHandle = Arc<parking_lot::Mutex<Option<Box<dyn ServedBacking>>>>;

#[cfg(test)]
#[path = "mod.test.rs"]
mod tests;
