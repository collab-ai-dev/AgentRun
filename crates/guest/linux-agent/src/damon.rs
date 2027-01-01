//! The guest's reclaim of untouched file pages, and its pacer.
//!
//! - **The context.** Where the command line names a reclaim age, the agent starts one DAMON
//!   context through DAMON's sysfs administration directory: it pages out file pages untouched
//!   for that age, leaves anonymous pages alone, over every `System RAM` range of `/proc/iomem`
//!   (ranges at most 1 GiB apart taken as one), with the node's quotas and watermarks and the
//!   reclaim module's own intervals (sample 5 ms, aggregate 100 ms, update 1 s). A pass that has
//!   more than its quota takes the longest untouched first. A kernel without DAMON's sysfs runs
//!   no reclaim, and the agent starts.
//! - **The pacer** takes whichever reclaim runs: the agent's context where one runs, otherwise
//!   the kernel's reclaim module where it is enabled. It looks every 30 s on the blocking pool.
//!   A look is quiet where it gave back less than 8 MiB, or the guest holds less than 16 MiB of
//!   file pages: the agent's own pages then go and come back with each look. A running reclaim
//!   stops after two quiet looks in a row, once it ran for at least twice its minimum age plus two
//!   looks: the first pass over a page only marks it, and the one an age later takes it. A stopped
//!   reclaim keeps its floor (the lowest file pages seen since the stop) and starts again when
//!   file pages reach 16 MiB above it, unless a capture's stop holds it until the next restore's
//!   seed. A stop or a start that fails changes nothing, and the next look tries again; the first
//!   failure is logged once.
//! - **What starts in the module's place** is a context over the module's range, with its age.
//!   The module keeps its scheme between two runs, and with it the place where its quota ended
//!   the last pass; the run after it waits for a target that is gone, reads as enabled and takes
//!   nothing until the guest boots again. A snapshot would carry that to every restored guest.
//!   A reclaim age a seed gives is written at the next look and takes effect at once where the
//!   context runs, or at its start. The pacer's state lives in guest memory, so a snapshot
//!   carries it to every restored guest.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use parking_lot::Mutex;

use crate::reclaim::{ReclaimHold, ReclaimPaths, ReclaimSystem, file_pages};

/// How often the pacer looks.
pub const LOOK: Duration = Duration::from_secs(30);
/// A look that gave back less than this is a quiet one.
pub const QUIET_BYTES: u64 = 8 << 20;
/// File pages this far above the floor start a stopped reclaim again.
pub const RESTART_ABOVE_FLOOR: u64 = 16 << 20;
/// A guest that holds less file pages than this has little to give back, whatever a look took.
pub const FEW_FILE_PAGES: u64 = 16 << 20;
/// The looks in a row that gave back little before a stop.
const QUIET_LOOKS: u32 = 2;
/// The context's sampling interval.
const SAMPLE_US: u64 = 5_000;
/// The context's aggregation interval: a region's age counts in these.
const AGGREGATE_US: u64 = 100_000;
/// The context's update interval.
const UPDATE_US: u64 = 1_000_000;
/// The scheme's time quota per reset interval.
const QUOTA_MS: u64 = 20;
/// The scheme's size quota per reset interval.
const QUOTA_BYTES: u64 = 1 << 30;
/// The quotas' reset interval.
const QUOTA_RESET_MS: u64 = 500;
/// The watermarks of free memory, in per mille, and their check interval.
const WATERMARKS: [(&str, &str); 5] = [
    ("metric", "free_mem_rate"),
    ("interval_us", "1000000"),
    ("high", "990"),
    ("mid", "990"),
    ("low", "200"),
];

/// Which reclaim the pacer takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Paced {
    /// The agent's DAMON context.
    Context,
    /// The kernel's reclaim module.
    Module,
}

/// The context's scheme directory under `damon`.
fn scheme(damon: &Path) -> PathBuf {
    damon.join("kdamonds/0/contexts/0/schemes/0")
}

fn state(damon: &Path) -> PathBuf {
    damon.join("kdamonds/0/state")
}

/// The age of the scheme, in aggregation intervals, for an age in milliseconds: at least one,
/// since none matches pages in use.
pub fn age_intervals(age_ms: u64) -> u64 {
    (age_ms.saturating_mul(1_000) / AGGREGATE_US).max(1)
}

/// Starts the agent's DAMON context over `ranges`, its scheme paging out file pages untouched for
/// `age_ms`. A kernel without DAMON's sysfs runs no reclaim: `Ok(false)`. A write the kernel
/// refuses fails the start and leaves no context: a half of one would read as a stopped one, and
/// may lack the filter that keeps it off anonymous pages.
pub fn start_context(
    system: &dyn ReclaimSystem,
    damon: &Path,
    ranges: &[(u64, u64)],
    age_ms: u64,
) -> std::io::Result<bool> {
    let count = damon.join("kdamonds/nr_kdamonds");
    if system.read(&count).is_err() {
        return Ok(false);
    }
    write_context(system, damon, ranges, age_ms)
        .inspect_err(|_| {
            let _ = system.write(&count, "0");
        })
        .map(|()| true)
}

/// Writes the whole context, its state last.
fn write_context(
    system: &dyn ReclaimSystem,
    damon: &Path,
    ranges: &[(u64, u64)],
    age_ms: u64,
) -> std::io::Result<()> {
    let kdamonds = damon.join("kdamonds");
    let write = |path: PathBuf, value: &str| system.write(&path, value);
    write(kdamonds.join("nr_kdamonds"), "1")?;
    let contexts = kdamonds.join("0/contexts");
    write(contexts.join("nr_contexts"), "1")?;
    let context = contexts.join("0");
    write(context.join("operations"), "paddr")?;
    let intervals = context.join("monitoring_attrs/intervals");
    write(intervals.join("sample_us"), &SAMPLE_US.to_string())?;
    write(intervals.join("aggr_us"), &AGGREGATE_US.to_string())?;
    write(intervals.join("update_us"), &UPDATE_US.to_string())?;
    write(context.join("targets/nr_targets"), "1")?;
    let regions = context.join("targets/0/regions");
    write(regions.join("nr_regions"), &ranges.len().to_string())?;
    for (index, (start, end)) in ranges.iter().enumerate() {
        let region = regions.join(index.to_string());
        write(region.join("start"), &start.to_string())?;
        write(region.join("end"), &end.to_string())?;
    }
    write(context.join("schemes/nr_schemes"), "1")?;
    let scheme = scheme(damon);
    write(scheme.join("action"), "pageout")?;
    // Every bound of every pattern: a new scheme's are 0, and a range of 0 matches no region.
    let pattern = scheme.join("access_pattern");
    write(pattern.join("sz/min"), "4096")?;
    write(pattern.join("sz/max"), &u64::MAX.to_string())?;
    write(pattern.join("nr_accesses/min"), "0")?;
    write(pattern.join("nr_accesses/max"), "0")?;
    write(pattern.join("age/min"), &age_intervals(age_ms).to_string())?;
    write(pattern.join("age/max"), &u32::MAX.to_string())?;
    let quotas = scheme.join("quotas");
    write(quotas.join("ms"), &QUOTA_MS.to_string())?;
    write(quotas.join("bytes"), &QUOTA_BYTES.to_string())?;
    write(
        quotas.join("reset_interval_ms"),
        &QUOTA_RESET_MS.to_string(),
    )?;
    let weights = quotas.join("weights");
    write(weights.join("sz_permil"), "0")?;
    write(weights.join("nr_accesses_permil"), "0")?;
    write(weights.join("age_permil"), "1")?;
    for (name, value) in WATERMARKS {
        write(scheme.join("watermarks").join(name), value)?;
    }
    // Anonymous pages are left alone: a filter that matches them keeps the scheme off them.
    let filters = scheme.join("filters");
    write(filters.join("nr_filters"), "1")?;
    write(filters.join("0/type"), "anon")?;
    write(filters.join("0/matching"), "Y")?;
    write(state(damon), "on")
}

/// What the pacer keeps between looks.
#[derive(Debug, Default)]
struct Looks {
    /// The reclaim it paces, once it saw one.
    paced: Option<Paced>,
    /// Whether the reclaim ran at the last look.
    running: bool,
    /// The looks the reclaim ran for since it started.
    running_looks: u64,
    /// The looks in a row that gave back little.
    quiet: u32,
    /// The bytes the reclaim had given back at the last look.
    applied: Option<u64>,
    /// The age the context's scheme holds, in milliseconds.
    written_age: Option<u64>,
    /// A failed stop or start was logged.
    logged: bool,
    /// The agent tried to start its context.
    tried_start: bool,
}

/// The reclaim pacer.
pub struct Pacer {
    system: Arc<dyn ReclaimSystem>,
    paths: ReclaimPaths,
    iomem: PathBuf,
    hold: Arc<ReclaimHold>,
    age_ms: Arc<Mutex<Option<u64>>>,
    looks: Mutex<Looks>,
}

impl std::fmt::Debug for Pacer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pacer")
            .field("paths", &self.paths)
            .field("looks", &self.looks)
            .finish_non_exhaustive()
    }
}

impl Pacer {
    /// The pacer over `system` and `paths`, the memory map at `iomem`, with the hold and floor
    /// a capture's stop shares, and the reclaim age the command line or a seed gives.
    pub fn new(
        system: Arc<dyn ReclaimSystem>,
        paths: ReclaimPaths,
        iomem: PathBuf,
        hold: Arc<ReclaimHold>,
        age_ms: Arc<Mutex<Option<u64>>>,
    ) -> Pacer {
        Pacer {
            system,
            paths,
            iomem,
            hold,
            age_ms,
            looks: Mutex::new(Looks::default()),
        }
    }

    /// Starts the agent's context with the reclaim age given, once: answers whether it runs. A
    /// kernel without DAMON's sysfs, or one that refuses a write, runs no reclaim; a refusal is
    /// logged.
    pub fn start(&self) -> bool {
        let mut looks = self.looks.lock();
        let _switching = self.hold.switching.lock();
        self.start_once(&mut looks)
    }

    fn start_once(&self, looks: &mut Looks) -> bool {
        let Some(age) = *self.age_ms.lock() else {
            return false;
        };
        if looks.tried_start {
            return false;
        }
        looks.tried_start = true;
        let ranges = self.ram_ranges();
        match start_context(self.system.as_ref(), &self.paths.damon, &ranges, age) {
            Ok(started) => {
                if started {
                    looks.written_age = Some(age);
                }
                started
            }
            Err(error) => {
                crate::log::line(&format!("cannot start the reclaim context: {error}"));
                false
            }
        }
    }

    /// The guest's memory, as the ranges a context takes.
    fn ram_ranges(&self) -> Vec<(u64, u64)> {
        crate::memory::reclaim_ranges(&self.system.read(&self.iomem).unwrap_or_default())
    }

    /// Starts a context in the place of the stopped module: over its range, with its age.
    fn replace_module(&self, looks: &mut Looks) -> std::io::Result<()> {
        let bound = |name: &str| {
            self.read(&self.paths.module.join(name))?
                .parse::<u64>()
                .ok()
        };
        let ranges = match (bound("monitor_region_start"), bound("monitor_region_end")) {
            (Some(start), Some(end)) if start < end => vec![(start, end)],
            _ => self.ram_ranges(),
        };
        let age = self.min_age_ms(Paced::Module, looks);
        if !start_context(self.system.as_ref(), &self.paths.damon, &ranges, age)? {
            return Err(std::io::ErrorKind::Unsupported.into());
        }
        looks.written_age = Some(age);
        looks.paced = Some(Paced::Context);
        Ok(())
    }

    fn read(&self, path: &Path) -> Option<String> {
        self.system
            .read(path)
            .ok()
            .map(|text| text.trim().to_owned())
    }

    /// The reclaim that exists and whether it runs: the context where one exists, else the
    /// module where its parameters read.
    fn reclaim(&self) -> Option<(Paced, bool)> {
        let damon = &self.paths.damon;
        let contexts = self
            .read(&damon.join("kdamonds/nr_kdamonds"))
            .and_then(|count| count.parse::<u32>().ok())
            .unwrap_or(0);
        if contexts >= 1 {
            let on = self.read(&state(damon)).is_some_and(|state| state == "on");
            return Some((Paced::Context, on));
        }
        self.read(&self.paths.module.join("enabled"))
            .map(|enabled| (Paced::Module, enabled == "Y"))
    }

    /// The reclaim's minimum age, in milliseconds.
    fn min_age_ms(&self, paced: Paced, looks: &Looks) -> u64 {
        match paced {
            Paced::Context => looks.written_age.unwrap_or_else(|| {
                self.read(&scheme(&self.paths.damon).join("access_pattern/age/min"))
                    .and_then(|age| age.parse::<u64>().ok())
                    .map_or(0, |intervals| {
                        intervals.saturating_mul(AGGREGATE_US) / 1_000
                    })
            }),
            Paced::Module => self
                .read(&self.paths.module.join("min_age"))
                .and_then(|age| age.parse::<u64>().ok())
                .map_or(0, |micros| micros / 1_000),
        }
    }

    /// The bytes the reclaim gave back since it started.
    fn applied(&self, paced: Paced) -> Option<u64> {
        let path = match paced {
            Paced::Context => {
                self.system
                    .write(&state(&self.paths.damon), "update_schemes_stats")
                    .ok()?;
                scheme(&self.paths.damon).join("stats/sz_applied")
            }
            Paced::Module => self.paths.module.join("bytes_reclaimed_regions"),
        };
        self.read(&path)?.parse().ok()
    }

    /// Stops or starts the reclaim: answers whether the write landed.
    fn switch(&self, paced: Paced, on: bool, looks: &mut Looks) -> bool {
        let write = |path: PathBuf, value: &str| self.system.write(&path, value);
        let switched = match (paced, on) {
            (Paced::Context, true) => write(state(&self.paths.damon), "on"),
            (Paced::Context, false) => write(state(&self.paths.damon), "off"),
            (Paced::Module, true) => self.replace_module(looks),
            (Paced::Module, false) => write(self.paths.module.join("enabled"), "N"),
        };
        match switched {
            Ok(()) => true,
            Err(error) => {
                if !looks.logged {
                    looks.logged = true;
                    crate::log::line(&format!(
                        "the reclaim pacer could not {} the reclaim: {error}",
                        if on { "start" } else { "stop" }
                    ));
                }
                false
            }
        }
    }

    /// Writes the age a seed gave where the reclaim holds another: the context's scheme in
    /// aggregation intervals, the module's parameter in microseconds. A running reclaim takes
    /// it at once by a commit; a stopped one reads it when it starts.
    fn write_age(&self, paced: Paced, running: bool, looks: &mut Looks) {
        let Some(age) = *self.age_ms.lock() else {
            return;
        };
        if looks.written_age == Some(age) {
            return;
        }
        let (path, value, commit, commits) = match paced {
            Paced::Context => (
                scheme(&self.paths.damon).join("access_pattern/age/min"),
                age_intervals(age).to_string(),
                state(&self.paths.damon),
                "commit",
            ),
            Paced::Module => (
                self.paths.module.join("min_age"),
                age.saturating_mul(1_000).to_string(),
                self.paths.module.join("commit_inputs"),
                "Y",
            ),
        };
        if self.system.write(&path, &value).is_err() {
            return;
        }
        if running && self.system.write(&commit, commits).is_err() {
            return;
        }
        looks.written_age = Some(age);
    }

    /// One look: stops a reclaim that gives back little, starts a stopped one that file pages
    /// grew past its floor.
    pub fn look(&self) {
        let mut looks = self.looks.lock();
        // A capture's stop, and the regions of a guest that grows, wait for the whole look.
        let _switching = self.hold.switching.lock();
        // A module that a stop stopped ran, whether or not a look saw it.
        let stopped = self.hold.module.load(Ordering::Relaxed);
        // A reclaim age a seed gave starts the context where no reclaim runs.
        let idle = match self.reclaim() {
            None => true,
            Some((Paced::Module, false)) => looks.paced.is_none() && !stopped,
            Some(_) => false,
        };
        if idle {
            self.start_once(&mut looks);
        }
        let Some((paced, running)) = self.reclaim() else {
            return;
        };
        // The module is paced only where it ran: found running, or stopped by a capture. The
        // context always.
        if looks.paced.is_none() {
            if paced == Paced::Module && !running && !stopped {
                return;
            }
            looks.paced = Some(paced);
        }
        self.write_age(paced, running, &mut looks);
        if running {
            if !looks.running {
                // Started since the last look: its run counts from here.
                looks.running = true;
                looks.running_looks = 0;
                looks.quiet = 0;
                looks.applied = None;
            }
            looks.running_looks += 1;
            let applied = self.applied(paced);
            let gave = match (looks.applied, applied) {
                (Some(before), Some(now)) => Some(now.saturating_sub(before)),
                _ => None,
            };
            looks.applied = applied;
            let few = || self.file_pages().is_some_and(|file| file < FEW_FILE_PAGES);
            looks.quiet = match gave {
                Some(bytes) if bytes < QUIET_BYTES || few() => looks.quiet + 1,
                _ => 0,
            };
            let ran = LOOK.saturating_mul(u32::try_from(looks.running_looks).unwrap_or(u32::MAX));
            let due = Duration::from_millis(self.min_age_ms(paced, &looks))
                .saturating_add(LOOK)
                .saturating_mul(2);
            if ran >= due && looks.quiet >= QUIET_LOOKS && self.switch(paced, false, &mut looks) {
                looks.running = false;
                if paced == Paced::Module {
                    self.hold.module.store(true, Ordering::Relaxed);
                }
                self.hold
                    .floor
                    .store(self.file_pages().unwrap_or(0), Ordering::Relaxed);
            }
            return;
        }
        looks.running = false;
        let Some(file) = self.file_pages() else {
            return;
        };
        let floor = self.hold.floor.fetch_min(file, Ordering::Relaxed).min(file);
        if !self.hold.held.load(Ordering::Relaxed)
            && file >= floor.saturating_add(RESTART_ABOVE_FLOOR)
            && self.switch(paced, true, &mut looks)
        {
            looks.running = true;
            looks.running_looks = 0;
            looks.quiet = 0;
            looks.applied = None;
        }
    }

    fn file_pages(&self) -> Option<u64> {
        self.system
            .read(&self.paths.meminfo)
            .ok()
            .map(|meminfo| file_pages(&meminfo))
    }
}

#[cfg(test)]
#[path = "damon.test.rs"]
mod tests;
