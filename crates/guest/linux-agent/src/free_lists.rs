//! The free lists of a resting guest's CPUs, emptied.
//!
//! The kernel keeps what a CPU frees on a list of that CPU, so that its next allocation takes no
//! lock. Free page reporting does not see those lists: what stands on them the host never gets
//! back. They grow to over 100 MiB in a guest of two CPUs, the kernel stops shrinking the list of
//! an idle CPU after some seconds, and it never goes below a floor. So the agent looks every
//! 10 s, or as often as its node says, and where the guest rested since the last look it lowers the floor to the least the
//! kernel allows, has every CPU give back its list, and sets the floor back.
//!
//! The floor is not left low: a pipe and short-lived memory are up to two fifths slower under it.
//! A floor that somebody else set is theirs, and the lists are held already.
//!
//! What a look keeps is guest memory: a snapshot carries it, and both of its clocks stand still
//! in one, so the first look after a restore compares like with like.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Duration;

use parking_lot::Mutex;
use tokio::sync::Notify;

use crate::reclaim::ReclaimSystem;

/// How often the agent looks until its node says otherwise, in seconds.
pub const LOOK_SECS: u32 = 10;
/// A guest that used less of its CPUs since the last look rested, in thousandths of one CPU: a
/// sandbox with a command every few seconds uses some 100, one busy thread 1,000.
const REST_MILLICORES: u128 = 500;
/// Lists that hold less for each CPU are too small to be worth it. It is above [`EMPTY`], so
/// lists that were just emptied are not emptied again.
const WORTH: u64 = 4 << 20;
/// Lists that hold less for each CPU are empty enough: it is what stays in two zones.
const EMPTY: u64 = 2 << 20;
/// The rounds of one look, and the refreshes of one round. Each refresh takes an eighth of a list,
/// or 8 MiB of it, whichever is less.
const ROUNDS: u32 = 4;
const REFRESHES: u32 = 8;
/// The fraction of memory a list may hold, so small that each keeps the least the kernel allows.
const LEAST: &str = "1000000";
/// The kernel counts CPU time in hundredths of a second for user space.
const TICK: Duration = Duration::from_millis(10);

/// Where the files are.
#[derive(Clone, Debug)]
pub struct FreeListPaths {
    /// `/proc/stat`.
    pub stat: PathBuf,
    /// `/proc/zoneinfo`.
    pub zoneinfo: PathBuf,
    /// `/proc/sys/vm/percpu_pagelist_high_fraction`.
    pub fraction: PathBuf,
    /// `/proc/sys/vm/stat_refresh`.
    pub refresh: PathBuf,
}

impl FreeListPaths {
    /// The guest's own files.
    pub fn of_guest() -> FreeListPaths {
        FreeListPaths {
            stat: "/proc/stat".into(),
            zoneinfo: "/proc/zoneinfo".into(),
            fraction: "/proc/sys/vm/percpu_pagelist_high_fraction".into(),
            refresh: "/proc/sys/vm/stat_refresh".into(),
        }
    }
}

/// What a look found, and did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Looked {
    /// The first look has nothing to compare with.
    First,
    /// The guest worked since the last look.
    Worked,
    /// The lists hold too little.
    Small,
    /// Somebody set a floor of their own.
    Capped,
    /// The lists were emptied: what they held before and hold now, in bytes.
    Emptied {
        /// Before the look.
        before: u64,
        /// After it.
        after: u64,
    },
}

/// The looks.
pub struct FreeLists {
    system: Arc<dyn ReclaimSystem>,
    paths: FreeListPaths,
    page: u64,
    /// The CPU time used at the last look, in ticks, and when that was.
    last: Mutex<Option<(u64, Duration)>>,
    /// How often to look, in seconds; 0 is never.
    every: AtomicU32,
    told: Notify,
    logged: AtomicBool,
}

impl std::fmt::Debug for FreeLists {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FreeLists")
            .field("paths", &self.paths)
            .field("last", &self.last)
            .field("every", &self.every)
            .finish_non_exhaustive()
    }
}

/// The CPU time the guest used, in ticks: that of user space, the kernel and interrupts of the
/// first line of `/proc/stat`. Not the idle time, nor what a CPU waited for a disk or for the host.
fn used_ticks(stat: &str) -> Option<u64> {
    let mut fields = stat
        .lines()
        .next()?
        .strip_prefix("cpu ")?
        .split_whitespace();
    let mut next = || fields.next()?.parse::<u64>().ok();
    let (user, nice, system) = (next()?, next()?, next()?);
    let (_idle, _waiting) = (next()?, next()?);
    let (interrupts, soft) = (next()?, next()?);
    Some(user + nice + system + interrupts + soft)
}

/// What the lists of `/proc/zoneinfo` hold, in pages, and the number of the guest's CPUs.
fn held_pages(zoneinfo: &str) -> Option<(u64, u64)> {
    let numbers = |name: &'static str| {
        (zoneinfo.lines())
            .filter_map(move |line| line.trim_start().strip_prefix(name))
            .filter_map(|number| number.trim().parse::<u64>().ok())
    };
    let cpus = numbers("cpu:").max()?.saturating_add(1);
    Some((numbers("count:").sum(), cpus))
}

fn unread(what: &str) -> std::io::Error {
    std::io::Error::new(
        std::io::ErrorKind::InvalidData,
        format!("{what} does not read"),
    )
}

impl FreeLists {
    /// The looks over `system` and `paths`, in a guest of pages of `page` bytes.
    pub fn new(system: Arc<dyn ReclaimSystem>, paths: FreeListPaths, page: u64) -> FreeLists {
        FreeLists {
            system,
            paths,
            page,
            last: Mutex::new(None),
            every: AtomicU32::new(LOOK_SECS),
            told: Notify::new(),
            logged: AtomicBool::new(false),
        }
    }

    /// Looks every `secs` seconds from now on; 0 is never.
    pub fn look_every(&self, secs: u32) {
        if self.every.swap(secs, Ordering::AcqRel) != secs {
            self.told.notify_one();
        }
    }

    /// How often to look; none is never.
    pub fn every(&self) -> Option<Duration> {
        match self.every.load(Ordering::Acquire) {
            0 => None,
            secs => Some(Duration::from_secs(secs.into())),
        }
    }

    /// Returns when the next look is due: an interval later, counted anew where another one is
    /// said meanwhile.
    pub async fn due(&self) {
        loop {
            let told = self.told.notified();
            match self.every() {
                None => told.await,
                Some(every) => tokio::select! {
                    () = tokio::time::sleep(every) => return,
                    () = told => {}
                },
            }
        }
    }

    /// One look at `now`, by a clock that no change of the wall clock moves. The first failure is
    /// logged; the lists stay as they are.
    pub fn look(&self, now: Duration) {
        if let Err(error) = self.look_at(now)
            && !self.logged.swap(true, Ordering::Relaxed)
        {
            crate::log::line(&format!("the CPUs' free lists are not emptied: {error}"));
        }
    }

    fn look_at(&self, now: Duration) -> std::io::Result<Looked> {
        let stat = self.system.read(&self.paths.stat)?;
        let used = used_ticks(&stat).ok_or_else(|| unread("/proc/stat"))?;
        let Some((before, at)) = self.last.lock().replace((used, now)) else {
            return Ok(Looked::First);
        };
        let passed = now.saturating_sub(at).as_nanos().max(1);
        let ran = u128::from(used.saturating_sub(before)) * TICK.as_nanos();
        if ran * 1_000 / passed >= REST_MILLICORES {
            return Ok(Looked::Worked);
        }
        let (before, cpus) = self.held()?;
        if before < WORTH * cpus {
            return Ok(Looked::Small);
        }
        if self.system.read(&self.paths.fraction)?.trim() != "0" {
            return Ok(Looked::Capped);
        }
        let emptied = (self.system.write(&self.paths.fraction, LEAST))
            .and_then(|()| self.empty(before, EMPTY * cpus));
        // Whatever came of it: a floor that stays low is a price on all that the guest does next.
        self.system.write(&self.paths.fraction, "0")?;
        emptied.map(|after| Looked::Emptied { before, after })
    }

    /// Has the CPUs give back their lists, which hold `held`, until they hold less than `enough`
    /// or shrink no more. Answers what they hold then.
    fn empty(&self, mut held: u64, enough: u64) -> std::io::Result<u64> {
        for _ in 0..ROUNDS {
            for _ in 0..REFRESHES {
                self.system.write(&self.paths.refresh, "1")?;
            }
            let (now, _) = self.held()?;
            let shrank = now < held;
            held = now;
            if held < enough || !shrank {
                break;
            }
        }
        Ok(held)
    }

    /// The bytes on the lists and the number of CPUs.
    fn held(&self) -> std::io::Result<(u64, u64)> {
        let zoneinfo = self.system.read(&self.paths.zoneinfo)?;
        let (pages, cpus) = held_pages(&zoneinfo).ok_or_else(|| unread("/proc/zoneinfo"))?;
        Ok((pages.saturating_mul(self.page), cpus))
    }
}

#[cfg(test)]
#[path = "free_lists.test.rs"]
mod tests;
