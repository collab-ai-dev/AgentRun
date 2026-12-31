//! `ReclaimGuest`: the steps that shrink what a capture takes, in the request's order, each
//! within its budget, one request at a time.
//!
//! - `sync`, `drop_caches` and `compact_memory` run on a thread of their own; one past its
//!   budget answers `timed_out` and the chain goes on.
//! - `fstrim` discards the free blocks of every writable block filesystem but the scratch
//!   disks, one range at a time, checking its budget between ranges, and keeps a cursor so the
//!   next trim goes on where this one stopped. Without a round it discards only the larger free
//!   extents and goes round them; a named round sweeps every free extent once, and answers
//!   `ran` once it swept the last range. Its answer counts the bytes the kernel discarded.
//! - `stop_reclaim` stops the guest's DAMON reclaim (the agent's context, else the kernel's
//!   module) and answers once its thread has ended; it sets the floor to the file pages at the
//!   stop and holds the reclaim stopped until the next restore's seed. One that is stopped
//!   already is held all the same. Where the guest has none it answers `unsupported`.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use agentrun_guest_wire::operations::{
    ReclaimGuestRequest, ReclaimGuestResponse, ReclaimResult, ReclaimStep, ReclaimStepOutcome,
};
use parking_lot::Mutex;

use crate::mounts::{MountLine, parse_mountinfo};

/// The bytes of a filesystem one trim call covers.
pub const TRIM_RANGE: u64 = 128 << 20;
/// The smallest free extent a trim outside a round discards. What package managers and compilers
/// leave behind is smaller than a MiB; a discard of less than this costs more than it gives back.
pub const TRIM_LARGE_EXTENT: u64 = 64 << 10;
/// How often a stop looks whether the reclaim's thread ended.
const STOP_POLL: Duration = Duration::from_millis(1);

/// The filesystems a trim takes: block filesystems whose driver discards.
const TRIMMABLE: &[&str] = &["ext4", "xfs", "btrfs", "f2fs", "vfat", "exfat"];

/// The system calls and files the steps use.
pub trait ReclaimSystem: Send + Sync + 'static {
    /// Writes every dirty page back.
    fn sync(&self) -> io::Result<()>;
    /// Reads a file of `/proc` or `/sys`.
    fn read(&self, path: &Path) -> io::Result<String>;
    /// Writes a file of `/proc` or `/sys`.
    fn write(&self, path: &Path, text: &str) -> io::Result<()>;
    /// The mount table, as `/proc/self/mountinfo` writes it.
    fn mount_table(&self) -> io::Result<String>;
    /// The size of the filesystem mounted at `point`, in bytes.
    fn size(&self, point: &str) -> io::Result<u64>;
    /// Discards the free extents of at least `minimum` bytes in `[start, start + length)` of
    /// the filesystem at `point`; answers the bytes discarded.
    fn trim(&self, point: &str, start: u64, length: u64, minimum: u64) -> io::Result<u64>;
}

/// Where the steps' files are.
#[derive(Clone, Debug)]
pub struct ReclaimPaths {
    /// `/proc/sys/vm/drop_caches`.
    pub drop_caches: PathBuf,
    /// `/proc/sys/vm/compact_memory`.
    pub compact_memory: PathBuf,
    /// `/proc/meminfo`.
    pub meminfo: PathBuf,
    /// DAMON's sysfs administration directory.
    pub damon: PathBuf,
    /// The reclaim module's parameters.
    pub module: PathBuf,
}

impl ReclaimPaths {
    /// The guest's own files.
    pub fn of_guest() -> ReclaimPaths {
        ReclaimPaths {
            drop_caches: "/proc/sys/vm/drop_caches".into(),
            compact_memory: "/proc/sys/vm/compact_memory".into(),
            meminfo: "/proc/meminfo".into(),
            damon: "/sys/kernel/mm/damon/admin".into(),
            module: "/sys/module/damon_reclaim/parameters".into(),
        }
    }
}

/// Where a trim stands: the filesystem it reached and the offset in it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Cursor {
    point: Option<String>,
    offset: u64,
}

/// A named round: where it stands, or that it swept every range.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Round {
    name: String,
    cursor: Cursor,
    swept: bool,
}

#[derive(Debug, Default)]
struct Trim {
    /// The cursor of the trims outside a round.
    cursor: Cursor,
    round: Option<Round>,
}

/// The reclaim's state the agent keeps: the hold a stop leaves and the floor it set.
#[derive(Debug, Default)]
pub struct ReclaimHold {
    /// Held by `stop_reclaim` until the next restore's seed.
    pub held: Arc<AtomicBool>,
    /// The file pages at the last stop, in bytes.
    pub floor: AtomicU64,
    /// The kernel's module ran and was stopped, by a `stop_reclaim` or by the pacer: a reclaim
    /// that the pacer goes on with, though a capture may have stopped it before its first look.
    pub module: AtomicBool,
    /// Held over a whole look of the pacer, a whole `stop_reclaim` and the write of a growing
    /// guest's ranges: each writes many files of one context.
    pub switching: Mutex<()>,
}

/// The reclaim steps.
pub struct Reclaim {
    system: Arc<dyn ReclaimSystem>,
    paths: ReclaimPaths,
    hold: Arc<ReclaimHold>,
    turn: Mutex<()>,
    trim: Mutex<Trim>,
}

impl std::fmt::Debug for Reclaim {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Reclaim")
            .field("paths", &self.paths)
            .finish_non_exhaustive()
    }
}

/// The filesystems a trim takes, in mount point order: each writable mount of a trimmable
/// filesystem on a device, once per device, the scratch disks' devices passed over.
pub fn trim_points(mounts: &[MountLine], scratch: &[String]) -> Vec<String> {
    let mut seen: Vec<&str> = Vec::new();
    let mut points: Vec<String> = Vec::new();
    for mount in mounts {
        let writable = !mount.options.iter().any(|option| option == "ro")
            && !mount.super_options.iter().any(|option| option == "ro");
        if !writable
            || !TRIMMABLE.contains(&mount.filesystem.as_str())
            || !mount.source.starts_with("/dev/")
            || scratch.contains(&mount.source)
            || seen.contains(&mount.source.as_str())
        {
            continue;
        }
        seen.push(&mount.source);
        points.push(mount.point.clone());
    }
    points.sort();
    points
}

/// `Active(file)` plus `Inactive(file)` of `/proc/meminfo`, in bytes.
pub fn file_pages(meminfo: &str) -> u64 {
    let field = |name: &str| -> u64 {
        meminfo
            .lines()
            .find_map(|line| line.strip_prefix(name))
            .and_then(|rest| {
                rest.trim()
                    .trim_end_matches("kB")
                    .trim()
                    .parse::<u64>()
                    .ok()
            })
            .map_or(0, |kib| kib.saturating_mul(1024))
    };
    field("Active(file):").saturating_add(field("Inactive(file):"))
}

fn millis(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

/// How a sweep of the trim ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Swept {
    /// It reached the end of its lap.
    Done,
    /// It stopped at its budget.
    Stopped,
    /// A filesystem refused it.
    Failed,
}

impl Reclaim {
    /// The steps over `system` and `paths`, the hold shared with the seed.
    pub fn new(
        system: Arc<dyn ReclaimSystem>,
        paths: ReclaimPaths,
        hold: Arc<ReclaimHold>,
    ) -> Reclaim {
        Reclaim {
            system,
            paths,
            hold,
            turn: Mutex::new(()),
            trim: Mutex::new(Trim::default()),
        }
    }

    /// The reclaim's hold.
    pub fn hold(&self) -> &Arc<ReclaimHold> {
        &self.hold
    }

    /// Runs the request's steps in order; `scratch` names the scratch disks' devices.
    pub fn run(&self, request: &ReclaimGuestRequest, scratch: &[String]) -> ReclaimGuestResponse {
        let _turn = self.turn.lock();
        let budget = Duration::from_millis(u64::from(request.step_budget_ms));
        let steps = request
            .steps
            .iter()
            .map(|step| {
                let started = Instant::now();
                let (outcome, bytes) = match step {
                    ReclaimStep::Sync => (self.bounded(budget, |system, _| system.sync()), None),
                    ReclaimStep::DropCaches => (
                        self.bounded(budget, |system, paths| {
                            system.write(&paths.drop_caches, "3")
                        }),
                        None,
                    ),
                    ReclaimStep::CompactMemory => (
                        self.bounded(budget, |system, paths| {
                            system.write(&paths.compact_memory, "1")
                        }),
                        None,
                    ),
                    ReclaimStep::Fstrim => {
                        let (outcome, bytes) =
                            self.fstrim(budget, request.trim_round.as_deref(), scratch);
                        (outcome, Some(bytes))
                    }
                    ReclaimStep::StopReclaim => (self.stop_reclaim(budget), None),
                };
                ReclaimStepOutcome {
                    step: *step,
                    outcome,
                    elapsed_ms: millis(started.elapsed()),
                    bytes,
                }
            })
            .collect();
        ReclaimGuestResponse { steps }
    }

    /// Runs a step that may block on a thread of its own, waiting at most `budget`.
    fn bounded(
        &self,
        budget: Duration,
        step: impl FnOnce(&dyn ReclaimSystem, &ReclaimPaths) -> io::Result<()> + Send + 'static,
    ) -> ReclaimResult {
        let system = Arc::clone(&self.system);
        let paths = self.paths.clone();
        let (done, result) = std::sync::mpsc::channel();
        let started = std::thread::Builder::new()
            .name("agentrun-reclaim".to_string())
            .spawn(move || {
                let _ = done.send(step(system.as_ref(), &paths));
            });
        if started.is_err() {
            return ReclaimResult::Failed;
        }
        match result.recv_timeout(budget) {
            Ok(Ok(())) => ReclaimResult::Ran,
            Ok(Err(error)) if is_unsupported(&error) => ReclaimResult::Unsupported,
            Ok(Err(_)) => ReclaimResult::Failed,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => ReclaimResult::TimedOut,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => ReclaimResult::Failed,
        }
    }

    /// One trim within `budget`: the round's sweep, or a lap of the larger extents from the
    /// last cursor. Answers its outcome and the bytes discarded.
    fn fstrim(
        &self,
        budget: Duration,
        round: Option<&str>,
        scratch: &[String],
    ) -> (ReclaimResult, u64) {
        let Some(mut trim) = self.trim.try_lock() else {
            // Another trim runs: what it leaves, a later one discards.
            return (ReclaimResult::TimedOut, 0);
        };
        let points = match self.system.mount_table() {
            Ok(table) => trim_points(&parse_mountinfo(&table), scratch),
            Err(_) => return (ReclaimResult::Failed, 0),
        };
        if points.is_empty() {
            return (ReclaimResult::Ran, 0);
        }
        let deadline = Instant::now() + budget;
        match round {
            Some(name) => {
                let fresh = trim.round.as_ref().is_none_or(|held| held.name != name);
                if fresh {
                    trim.round = Some(Round {
                        name: name.to_string(),
                        cursor: Cursor::default(),
                        swept: false,
                    });
                }
                let Some(held) = trim.round.as_mut() else {
                    return (ReclaimResult::Failed, 0);
                };
                if held.swept {
                    return (ReclaimResult::Ran, 0);
                }
                let (swept, bytes) = self.sweep(&points, &mut held.cursor, 0, deadline, false);
                if swept == Swept::Done {
                    held.swept = true;
                }
                (result_of(swept), bytes)
            }
            None => {
                let (swept, bytes) =
                    self.sweep(&points, &mut trim.cursor, TRIM_LARGE_EXTENT, deadline, true);
                (result_of(swept), bytes)
            }
        }
    }

    /// Trims range by range from `cursor`: with `lap`, all the way round the filesystems to
    /// where it started; otherwise to the end of the last one. Stops at `deadline` and leaves
    /// `cursor` where it stopped.
    fn sweep(
        &self,
        points: &[String],
        cursor: &mut Cursor,
        minimum: u64,
        deadline: Instant,
        lap: bool,
    ) -> (Swept, u64) {
        // The filesystems end to end: one line of bytes, the cursor a place on it.
        let segments: Vec<(&str, u64)> = points
            .iter()
            .filter_map(|point| Some((point.as_str(), self.system.size(point).ok()?)))
            .filter(|(_, size)| *size > 0)
            .collect();
        let total: u64 = segments.iter().map(|(_, size)| size).sum();
        if total == 0 {
            *cursor = Cursor::default();
            return (Swept::Done, 0);
        }
        let mut base = 0u64;
        let mut from = 0u64;
        for (point, size) in &segments {
            if cursor.point.as_deref() == Some(*point) {
                from = base + cursor.offset.min(*size);
            }
            base += size;
        }
        if from >= total {
            from = 0;
        }
        let span = if lap { total } else { total - from };
        let mut done = 0u64;
        let mut bytes = 0u64;
        while done < span {
            let at = (from + done) % total;
            let (point, offset, room) = place(&segments, at);
            if Instant::now() >= deadline {
                *cursor = Cursor {
                    point: Some(point.to_string()),
                    offset,
                };
                return (Swept::Stopped, bytes);
            }
            let length = TRIM_RANGE.min(room).min(span - done);
            if length == 0 {
                break;
            }
            match self.system.trim(point, offset, length, minimum) {
                Ok(discarded) => bytes = bytes.saturating_add(discarded),
                Err(error) if is_unsupported(&error) => {}
                Err(_) => {
                    *cursor = Cursor {
                        point: Some(point.to_string()),
                        offset,
                    };
                    return (Swept::Failed, bytes);
                }
            }
            done += length;
        }
        if !lap {
            *cursor = Cursor::default();
        }
        (Swept::Done, bytes)
    }

    /// Stops the reclaim that runs and waits for its thread to end, at most `budget`.
    fn stop_reclaim(&self, budget: Duration) -> ReclaimResult {
        let _switching = self.hold.switching.lock();
        let kdamonds = self.paths.damon.join("kdamonds");
        let read = |path: &Path| self.system.read(path).map(|text| text.trim().to_string());
        let context = read(&kdamonds.join("nr_kdamonds"))
            .is_ok_and(|count| count.parse::<u32>().is_ok_and(|count| count >= 1));
        let module = read(&self.paths.module.join("enabled")).is_ok_and(|enabled| enabled == "Y");
        let (stop, value, pid): (PathBuf, &str, PathBuf) = if context {
            (kdamonds.join("0/state"), "off", kdamonds.join("0/pid"))
        } else if module {
            (
                self.paths.module.join("enabled"),
                "N",
                self.paths.module.join("kdamond_pid"),
            )
        } else if self.hold.module.load(Ordering::Relaxed) {
            self.hold_stopped();
            return ReclaimResult::Ran;
        } else {
            return ReclaimResult::Unsupported;
        };
        let running = !(context && read(&stop).is_ok_and(|state| state == "off"));
        if running && self.system.write(&stop, value).is_err() {
            return ReclaimResult::Failed;
        }
        let deadline = Instant::now() + budget;
        loop {
            match read(&pid) {
                Ok(pid) if pid == "-1" => break,
                Ok(_) => {}
                Err(_) => return ReclaimResult::Failed,
            }
            if Instant::now() >= deadline {
                return ReclaimResult::Failed;
            }
            std::thread::sleep(STOP_POLL);
        }
        if !context {
            self.hold.module.store(true, Ordering::Relaxed);
        }
        self.hold_stopped();
        ReclaimResult::Ran
    }

    /// Holds the stopped reclaim until the next restore's seed, its floor the file pages now.
    fn hold_stopped(&self) {
        let floor = self
            .system
            .read(&self.paths.meminfo)
            .map_or(0, |meminfo| file_pages(&meminfo));
        self.hold.floor.store(floor, Ordering::Relaxed);
        self.hold.held.store(true, Ordering::Relaxed);
    }
}

/// The filesystem, the offset in it and the bytes left in it at `at` of the line of bytes.
fn place<'a>(segments: &[(&'a str, u64)], at: u64) -> (&'a str, u64, u64) {
    let mut base = 0u64;
    for (point, size) in segments {
        if at < base + size {
            return (point, at - base, base + size - at);
        }
        base += size;
    }
    let (point, size) = segments.last().copied().unwrap_or(("", 0));
    (point, size, 0)
}

fn result_of(swept: Swept) -> ReclaimResult {
    match swept {
        Swept::Done => ReclaimResult::Ran,
        Swept::Stopped => ReclaimResult::TimedOut,
        Swept::Failed => ReclaimResult::Failed,
    }
}

/// Whether an error says the kernel lacks the knob or the call, a fact of the template.
fn is_unsupported(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::NotFound | io::ErrorKind::Unsupported
    ) || matches!(
        error.raw_os_error(),
        Some(code) if code == libc::EOPNOTSUPP || code == libc::ENOTTY
    )
}

/// The guest kernel's calls.
#[derive(Debug)]
pub struct KernelReclaim;

#[cfg(target_os = "linux")]
mod kernel {
    use std::io;
    use std::os::fd::AsRawFd;

    /// `_IOWR('X', 121, struct fstrim_range)`.
    const FITRIM: u32 = 0xC018_5879;

    /// `struct fstrim_range`.
    #[repr(C)]
    struct FstrimRange {
        start: u64,
        len: u64,
        minlen: u64,
    }

    #[allow(unsafe_code)]
    pub fn trim(point: &str, start: u64, length: u64, minimum: u64) -> io::Result<u64> {
        let held = rustix::fs::open(
            point,
            rustix::fs::OFlags::RDONLY
                | rustix::fs::OFlags::DIRECTORY
                | rustix::fs::OFlags::CLOEXEC,
            rustix::fs::Mode::empty(),
        )?;
        let mut range = FstrimRange {
            start,
            len: length,
            minlen: minimum,
        };
        // SAFETY: the descriptor is open for the call's length, and FITRIM reads and writes one
        // `struct fstrim_range`, which `range` is and outlives the call.
        let result = unsafe {
            libc::ioctl(
                held.as_raw_fd(),
                FITRIM as _,
                std::ptr::from_mut(&mut range),
            )
        };
        if result < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(range.len)
    }
}

impl ReclaimSystem for KernelReclaim {
    #[cfg(target_os = "linux")]
    fn sync(&self) -> io::Result<()> {
        rustix::fs::sync();
        Ok(())
    }

    #[cfg(not(target_os = "linux"))]
    fn sync(&self) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }

    fn read(&self, path: &Path) -> io::Result<String> {
        std::fs::read_to_string(path)
    }

    fn write(&self, path: &Path, text: &str) -> io::Result<()> {
        std::fs::write(path, text)
    }

    fn mount_table(&self) -> io::Result<String> {
        std::fs::read_to_string("/proc/self/mountinfo")
    }

    fn size(&self, point: &str) -> io::Result<u64> {
        let stat = rustix::fs::statvfs(point)?;
        Ok(stat.f_blocks.saturating_mul(stat.f_frsize))
    }

    #[cfg(target_os = "linux")]
    fn trim(&self, point: &str, start: u64, length: u64, minimum: u64) -> io::Result<u64> {
        kernel::trim(point, start, length, minimum)
    }

    #[cfg(not(target_os = "linux"))]
    fn trim(&self, _point: &str, _start: u64, _length: u64, _minimum: u64) -> io::Result<u64> {
        Err(io::ErrorKind::Unsupported.into())
    }
}

#[cfg(test)]
#[path = "reclaim.test.rs"]
mod tests;
