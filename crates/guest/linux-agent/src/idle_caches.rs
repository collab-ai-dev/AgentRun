//! What the kernel of a resting guest caches, given back.
//!
//! A command that walks many files leaves their names and inodes in the kernel, and the pages of
//! those it read. A guest is alone with its memory, so nothing ever pushes them out: DAMON takes
//! file pages that nobody reads, and no names. A sandbox that asks for it gives them back once
//! its workload rested for a while and the caches grew far enough. The next command that walks
//! many files reads them again, so nobody is given this who did not ask.
//!
//! - The figures are those of the workload's cgroup: the CPU time it used, its names
//!   (`slab_reclaimable`) and its file pages. A figure that is missing changes nothing.
//! - What the caches held at the first look after the guest was told is what they must grow from.
//!   Most of what a restored guest holds at first is shared with every guest of its template.
//! - Names go through `drop_caches`: the kernel does not count freed slab as reclaimed from a
//!   cgroup, and would go over its lists again and again. File pages go through `memory.reclaim`
//!   in parts, without the workload's own memory, and only down to what was there before.
//! - A workload that goes on ends the reclaim at the next part.

use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use agentrun_guest_wire::operations::IdleReclaim;
use parking_lot::Mutex;
use tokio::sync::Notify;

use crate::reclaim::ReclaimSystem;

/// How often the agent looks, where the workload need not rest for less.
pub const LOOK: Duration = Duration::from_secs(10);
/// The file pages one write of `memory.reclaim` asks for.
const PART: u64 = 16 << 20;
/// What one write asks for: `PART`, and none of the processes' own memory.
const ASK: &str = "16777216 swappiness=0";
/// The CPU time that others may use in a reclaim before it ends for them.
const OTHERS: Duration = Duration::from_millis(10);

/// Where the workload's figures are.
#[derive(Clone, Debug)]
pub struct IdlePaths {
    /// `cpu.stat` of the workload's cgroup.
    pub cpu: PathBuf,
    /// `memory.stat` of the workload's cgroup.
    pub memory: PathBuf,
    /// `memory.reclaim` of the workload's cgroup.
    pub reclaim: PathBuf,
    /// `/proc/sys/vm/drop_caches`.
    pub drop_caches: PathBuf,
}

impl IdlePaths {
    /// The files of the cgroup at `group` and of the guest's kernel.
    pub fn of(group: &std::path::Path) -> IdlePaths {
        IdlePaths {
            cpu: group.join("cpu.stat"),
            memory: group.join("memory.stat"),
            reclaim: group.join("memory.reclaim"),
            drop_caches: "/proc/sys/vm/drop_caches".into(),
        }
    }
}

/// The clocks a look reads.
pub trait IdleClock: Send + Sync + 'static {
    /// A clock that no change of the wall clock moves.
    fn now(&self) -> Duration;
    /// The CPU time that the calling thread used.
    fn own_cpu(&self) -> Duration;
}

/// The kernel's clocks.
#[derive(Clone, Copy, Debug, Default)]
pub struct KernelClock;

impl IdleClock for KernelClock {
    fn now(&self) -> Duration {
        read_clock(rustix::time::ClockId::Monotonic)
    }

    fn own_cpu(&self) -> Duration {
        read_clock(rustix::time::ClockId::ThreadCPUTime)
    }
}

fn read_clock(clock: rustix::time::ClockId) -> Duration {
    let now = rustix::time::clock_gettime(clock);
    Duration::new(
        u64::try_from(now.tv_sec).unwrap_or(0),
        u32::try_from(now.tv_nsec).unwrap_or(0),
    )
}

/// What the kernel caches for the workload, in bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cached {
    /// Names and inodes.
    pub names: u64,
    /// Pages of files.
    pub files: u64,
}

/// What a look found, and did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Looked {
    /// Nobody asked for a reclaim: nothing was read.
    Off,
    /// The first look since the guest was told: what is cached now was there before.
    First,
    /// The workload worked since the last look.
    Worked,
    /// It rests, not yet for long enough.
    Rests,
    /// It rested, and the caches grew too little.
    Small,
    /// The caches were given back: what was held before and is held now.
    Reclaimed {
        /// Before the reclaim.
        before: Cached,
        /// After it.
        after: Cached,
    },
}

/// What the last look left.
#[derive(Clone, Copy, Debug)]
struct Last {
    at: Duration,
    cpu: Duration,
    /// Since when the workload rests.
    rests_since: Duration,
    /// The least of each that was held since the guest was told, or since the last reclaim.
    floor: Cached,
}

#[derive(Debug)]
struct State {
    when: IdleReclaim,
    /// Rises each time the guest is told something.
    turn: u64,
    last: Option<Last>,
}

/// The looks at a workload's caches.
pub struct IdleCaches {
    system: Arc<dyn ReclaimSystem>,
    clock: Arc<dyn IdleClock>,
    paths: IdlePaths,
    state: Mutex<State>,
    told: Notify,
    logged: AtomicBool,
}

impl std::fmt::Debug for IdleCaches {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IdleCaches")
            .field("paths", &self.paths)
            .field("state", &self.state)
            .finish_non_exhaustive()
    }
}

/// The value of `key` in a file of `key value` lines.
fn value_of(text: &str, key: &str) -> io::Result<u64> {
    text.lines()
        .filter_map(|line| line.split_once(' '))
        .find(|(name, _)| *name == key)
        .and_then(|(_, value)| value.trim().parse().ok())
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("the workload's cgroup states no `{key}`"),
            )
        })
}

impl IdleCaches {
    /// The looks over `paths`; nothing is given back until the guest is told to.
    pub fn new(
        system: Arc<dyn ReclaimSystem>,
        clock: Arc<dyn IdleClock>,
        paths: IdlePaths,
    ) -> IdleCaches {
        IdleCaches {
            system,
            clock,
            paths,
            state: Mutex::new(State {
                when: IdleReclaim::OFF,
                turn: 0,
                last: None,
            }),
            told: Notify::new(),
            logged: AtomicBool::new(false),
        }
    }

    /// Tells the guest when to reclaim from now on. Answers the reason where its kernel cannot;
    /// what it was told before then stands.
    pub fn tell(&self, when: IdleReclaim) -> Result<(), String> {
        // The file only takes writes, so any other refusal of a read says that it is there.
        if when.after_secs != 0
            && let Err(error) = self.system.read(&self.paths.reclaim)
            && error.kind() == io::ErrorKind::NotFound
        {
            return Err("this guest's kernel reclaims from no cgroup".to_owned());
        }
        let mut state = self.state.lock();
        let was_off = state.when.after_secs == 0;
        state.when = when;
        state.turn += 1;
        state.last = None;
        drop(state);
        if !(was_off && when.after_secs == 0) {
            self.told.notify_one();
        }
        Ok(())
    }

    /// Returns once the guest was told something since the last return.
    pub async fn told(&self) {
        self.told.notified().await;
    }

    /// One look. The first failure is logged. Answers when the next one is due; none while nobody
    /// asks for a reclaim.
    pub fn look(&self) -> Option<Duration> {
        let looked = self.look_now();
        let after = self.state.lock().when.after_secs;
        if after == 0 {
            return None;
        }
        match looked {
            Ok(_) => Some(LOOK.min(Duration::from_secs(after.into()))),
            Err(error) => {
                if !self.logged.swap(true, Ordering::Relaxed) {
                    crate::log::line(&format!(
                        "the resting workload's caches are not given back: {error}"
                    ));
                }
                Some(LOOK)
            }
        }
    }

    fn look_now(&self) -> io::Result<Looked> {
        let (when, turn, last) = {
            let state = self.state.lock();
            (state.when, state.turn, state.last)
        };
        if when.after_secs == 0 {
            return Ok(Looked::Off);
        }
        let now = self.clock.now();
        let cpu = self.used_cpu()?;
        let held = self.cached()?;
        let Some(last) = last else {
            let first = Last {
                at: now,
                cpu,
                rests_since: now,
                floor: held,
            };
            self.keep(turn, first);
            return Ok(Looked::First);
        };
        let floor = Cached {
            names: last.floor.names.min(held.names),
            files: last.floor.files.min(held.files),
        };
        let mut next = Last {
            at: now,
            cpu,
            rests_since: last.rests_since,
            floor,
        };
        let passed = now.saturating_sub(last.at).as_nanos().max(1);
        let used = cpu.saturating_sub(last.cpu).as_nanos();
        if used.saturating_mul(1_000) > passed * u128::from(when.max_cpu_millicores) {
            next.rests_since = now;
            self.keep(turn, next);
            return Ok(Looked::Worked);
        }
        if now.saturating_sub(last.rests_since) < Duration::from_secs(when.after_secs.into()) {
            self.keep(turn, next);
            return Ok(Looked::Rests);
        }
        let grew = (held.names - floor.names).saturating_add(held.files - floor.files);
        if grew < u64::from(when.min_growth_mib) << 20 {
            self.keep(turn, next);
            return Ok(Looked::Small);
        }
        let ended = self.reclaim(turn, floor.files);
        // Also after a failure: what is held now is what the caches must grow from, so a kernel
        // that refuses is not asked again at every look. The reclaim's own time is no work.
        let after = self.cached()?;
        let now = self.clock.now();
        self.keep(
            turn,
            Last {
                at: now,
                cpu: self.used_cpu()?,
                rests_since: now,
                floor: after,
            },
        );
        ended.map(|()| Looked::Reclaimed {
            before: held,
            after,
        })
    }

    /// Drops the names, then takes the file pages above `floor` in parts, until less than a part
    /// is left, the kernel gives no more, the workload goes on or the guest is told something.
    fn reclaim(&self, turn: u64, floor: u64) -> io::Result<()> {
        let (began, own, used) = (self.clock.now(), self.clock.own_cpu(), self.used_cpu()?);
        self.system.write(&self.paths.drop_caches, "2")?;
        while self.cached()?.files.saturating_sub(floor) >= PART {
            match self.system.write(&self.paths.reclaim, ASK) {
                // The kernel took what it could.
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
                taken => taken?,
            }
            // The agent runs in the same cgroup: what this thread used is no work of others.
            let own = self.clock.own_cpu().saturating_sub(own);
            let others = (self.used_cpu()?.saturating_sub(used)).saturating_sub(own);
            let elapsed = self.clock.now().saturating_sub(began);
            if self.state.lock().turn != turn || others > OTHERS.max(elapsed / 2) {
                break;
            }
        }
        Ok(())
    }

    /// Keeps what a look left, where the guest was told nothing since the look began.
    fn keep(&self, turn: u64, last: Last) {
        let mut state = self.state.lock();
        if state.turn == turn {
            state.last = Some(last);
        }
    }

    fn used_cpu(&self) -> io::Result<Duration> {
        let stat = self.system.read(&self.paths.cpu)?;
        value_of(&stat, "usage_usec").map(Duration::from_micros)
    }

    /// The names and the file pages. Not `file`, which counts tmpfs.
    fn cached(&self) -> io::Result<Cached> {
        let stat = self.system.read(&self.paths.memory)?;
        Ok(Cached {
            names: value_of(&stat, "slab_reclaimable")?,
            files: value_of(&stat, "active_file")?
                .saturating_add(value_of(&stat, "inactive_file")?),
        })
    }
}

#[cfg(test)]
#[path = "idle_caches.test.rs"]
mod tests;
