//! The freeze of the guest's filesystems before a capture of its disks alone, and its thaw.
//!
//! - **The freeze** takes every writable filesystem on a block device (an overlay root's disk at
//!   the storage root included; virtual filesystems, read-only mounts and a second mount of a
//!   frozen device are passed over), outermost first, with `FIFREEZE`, which writes each one's
//!   dirty pages back first. It answers the mounts frozen, or an error after it thawed what it
//!   froze: there is no partial answer. A freeze outlives the connection that took it, and a
//!   freeze that finds filesystems still frozen answers them as they stand.
//! - **The thaw** walks what the freeze took in reverse with `FITHAW`. A filesystem the kernel
//!   says is not frozen is thawed all the same; one whose thaw fails stays tracked, so the next
//!   thaw (or the next restore's seed) tries it again.

use std::io;
use std::os::fd::OwnedFd;

use agentrun_guest_wire::AgentError;
use agentrun_guest_wire::operations::{QuiesceGuestResponse, ThawGuestResponse};
use parking_lot::Mutex;

use crate::mounts::{MountLine, parse_mountinfo};

/// The filesystems a freeze takes: block filesystems whose kernel driver freezes.
const FREEZABLE: &[&str] = &[
    "ext2", "ext3", "ext4", "xfs", "btrfs", "f2fs", "vfat", "exfat",
];

/// The system calls a freeze makes.
pub trait FreezeSystem: Send + Sync + 'static {
    /// The mount table, as `/proc/self/mountinfo` writes it.
    fn mount_table(&self) -> io::Result<String>;

    /// Freezes the filesystem mounted at `point`: the open directory the thaw is asked through.
    fn freeze(&self, point: &str) -> io::Result<OwnedFd>;

    /// Thaws the filesystem `held` is open on. `InvalidInput` says it was not frozen.
    fn thaw(&self, held: &OwnedFd) -> io::Result<()>;
}

/// One frozen filesystem.
#[derive(Debug)]
struct Frozen {
    point: String,
    held: OwnedFd,
}

/// The freezes the guest holds.
pub struct Freezer {
    system: Box<dyn FreezeSystem>,
    frozen: Mutex<Vec<Frozen>>,
    checks: agentrun_agent_core::HoldCount,
}

impl std::fmt::Debug for Freezer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Freezer")
            .field("frozen", &self.frozen())
            .finish_non_exhaustive()
    }
}

/// The mount points a freeze takes, outermost first: each writable mount of a freezable
/// filesystem on a device, once per device.
pub fn freeze_points(mounts: &[MountLine]) -> Vec<String> {
    let mut seen: Vec<&str> = Vec::new();
    let mut points: Vec<&MountLine> = Vec::new();
    for mount in mounts {
        let writable = !mount.options.iter().any(|option| option == "ro")
            && !mount.super_options.iter().any(|option| option == "ro");
        if !writable
            || !FREEZABLE.contains(&mount.filesystem.as_str())
            || !mount.source.starts_with("/dev/")
            || seen.contains(&mount.source.as_str())
        {
            continue;
        }
        seen.push(&mount.source);
        points.push(mount);
    }
    // Outermost first: the fewest components, then the order the mounts were made in.
    points.sort_by_key(|mount| depth(&mount.point));
    points
        .into_iter()
        .map(|mount| mount.point.clone())
        .collect()
}

fn depth(point: &str) -> usize {
    point.split('/').filter(|part| !part.is_empty()).count()
}

fn now_secs() -> i64 {
    i64::try_from(crate::unix_ms() / 1000).unwrap_or(i64::MAX)
}

impl Freezer {
    /// A freezer over `system`, holding no freeze.
    pub fn new(system: Box<dyn FreezeSystem>) -> Freezer {
        Freezer {
            system,
            frozen: Mutex::new(Vec::new()),
            checks: agentrun_agent_core::HoldCount::default(),
        }
    }

    /// The freezer of this system.
    pub fn of_system() -> Freezer {
        Freezer::new(Box::new(KernelFreeze))
    }

    /// The mount points frozen, in the order the freeze took them.
    pub fn frozen(&self) -> Vec<String> {
        self.frozen
            .lock()
            .iter()
            .map(|frozen| frozen.point.clone())
            .collect()
    }

    /// Whether a freeze holds.
    pub fn holds(&self) -> bool {
        !self.frozen.lock().is_empty()
    }

    /// What freezes hold of the liveness checks, from before the first filesystem stops until the
    /// last one goes on.
    pub fn check_holds(&self) -> agentrun_agent_core::CheckHolds {
        self.checks.now()
    }

    /// Freezes the guest's writable filesystems. Blocks while each writes back.
    pub fn quiesce(&self) -> Result<QuiesceGuestResponse, AgentError> {
        let mut frozen = self.frozen.lock();
        if !frozen.is_empty() {
            // A freeze that holds already: its filesystems are frozen as they stand.
            return Ok(QuiesceGuestResponse {
                frozen: frozen.iter().map(|frozen| frozen.point.clone()).collect(),
                taken_at: now_secs(),
                thaws_at_reseed: Some(true),
            });
        }
        let table = self.system.mount_table().map_err(|error| {
            agentrun_agent_core::internal(format!("cannot read the mount table: {error}"))
        })?;
        let points = freeze_points(&parse_mountinfo(&table));
        if points.is_empty() {
            return Err(agentrun_agent_core::unsupported(
                "the guest has no writable filesystem on a disk to freeze",
            ));
        }
        self.checks.begin();
        for point in points {
            match self.system.freeze(&point) {
                Ok(held) => frozen.push(Frozen { point, held }),
                Err(error) => {
                    let failed = self.thaw_all(&mut frozen);
                    let left = if failed.is_empty() {
                        String::new()
                    } else {
                        format!("; {} stay frozen", failed.join(", "))
                    };
                    return Err(agentrun_agent_core::internal(format!(
                        "cannot freeze {point}: {error}{left}"
                    )));
                }
            }
        }
        Ok(QuiesceGuestResponse {
            frozen: frozen.iter().map(|frozen| frozen.point.clone()).collect(),
            taken_at: now_secs(),
            thaws_at_reseed: Some(true),
        })
    }

    /// Thaws what the freeze took, in reverse. A thaw that fails stays tracked and fails the
    /// answer.
    pub fn thaw(&self) -> Result<ThawGuestResponse, AgentError> {
        let mut frozen = self.frozen.lock();
        let points: Vec<String> = frozen.iter().map(|frozen| frozen.point.clone()).collect();
        let failed = self.thaw_all(&mut frozen);
        if !failed.is_empty() {
            return Err(agentrun_agent_core::internal(format!(
                "cannot thaw {}",
                failed.join(", ")
            )));
        }
        Ok(ThawGuestResponse {
            thawed: points.into_iter().rev().collect(),
        })
    }

    /// Thaws `frozen`; the checks go on once nothing of it is left. Answers what stays frozen.
    fn thaw_all(&self, frozen: &mut Vec<Frozen>) -> Vec<String> {
        let failed = thaw_all(&*self.system, frozen);
        if frozen.is_empty() {
            self.checks.end();
        }
        failed
    }
}

/// Thaws `frozen` in reverse, keeping what fails: answers the points that stay frozen.
fn thaw_all(system: &dyn FreezeSystem, frozen: &mut Vec<Frozen>) -> Vec<String> {
    let mut kept = Vec::new();
    while let Some(entry) = frozen.pop() {
        match system.thaw(&entry.held) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::InvalidInput => {}
            Err(error) => {
                crate::log::line(&format!("cannot thaw {}: {error}", entry.point));
                kept.push(entry);
            }
        }
    }
    kept.reverse();
    let failed = kept.iter().map(|entry| entry.point.clone()).collect();
    *frozen = kept;
    failed
}

/// The kernel's freeze: `FIFREEZE` and `FITHAW` on an open directory of the mount.
#[derive(Debug)]
pub struct KernelFreeze;

#[cfg(target_os = "linux")]
mod kernel {
    use std::io;
    use std::os::fd::{AsRawFd, OwnedFd};

    /// `_IOWR('X', 119, int)`.
    const FIFREEZE: u32 = 0xC004_5877;
    /// `_IOWR('X', 120, int)`.
    const FITHAW: u32 = 0xC004_5878;

    pub fn open(point: &str) -> io::Result<OwnedFd> {
        rustix::fs::open(
            point,
            rustix::fs::OFlags::RDONLY
                | rustix::fs::OFlags::DIRECTORY
                | rustix::fs::OFlags::CLOEXEC,
            rustix::fs::Mode::empty(),
        )
        .map_err(io::Error::from)
    }

    #[allow(unsafe_code)]
    pub fn call(held: &OwnedFd, request: u32) -> io::Result<()> {
        // SAFETY: the descriptor is open for the call's length, and FIFREEZE and FITHAW read
        // nothing from their argument, which is passed as zero.
        let result = unsafe { libc::ioctl(held.as_raw_fd(), request as _, 0) };
        if result < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    pub fn freeze(point: &str) -> io::Result<OwnedFd> {
        let held = open(point)?;
        call(&held, FIFREEZE)?;
        Ok(held)
    }

    pub fn thaw(held: &OwnedFd) -> io::Result<()> {
        call(held, FITHAW)
    }
}

impl FreezeSystem for KernelFreeze {
    fn mount_table(&self) -> io::Result<String> {
        std::fs::read_to_string("/proc/self/mountinfo")
    }

    #[cfg(target_os = "linux")]
    fn freeze(&self, point: &str) -> io::Result<OwnedFd> {
        kernel::freeze(point)
    }

    #[cfg(not(target_os = "linux"))]
    fn freeze(&self, _point: &str) -> io::Result<OwnedFd> {
        Err(io::ErrorKind::Unsupported.into())
    }

    #[cfg(target_os = "linux")]
    fn thaw(&self, held: &OwnedFd) -> io::Result<()> {
        kernel::thaw(held)
    }

    #[cfg(not(target_os = "linux"))]
    fn thaw(&self, _held: &OwnedFd) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
}

#[cfg(test)]
#[path = "freeze.test.rs"]
mod tests;
