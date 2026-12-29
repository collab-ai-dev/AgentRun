//! The loads of a guest's disk, for a bench that asks what a cut of the disk costs the guest:
//!
//! - `commit`: one writer, a random 4 KiB write and then a sync, again and again: a database, a
//!   package manager, a commit of a repository.
//! - `mixed`: 16 threads, direct I/O of 4 KiB at random places, seven reads for three writes: a
//!   build beside an agent.
//!
//! Every request is timed and the longest is named with the moment it ended, so that a stall is
//! found that a percentile hides. The file is filled with random bytes before: a load over holes
//! would pay the first allocation of each block, and over zeros the upload would send nothing.

use std::fs::File;
use std::os::unix::fs::FileExt as _;
use std::path::Path;
use std::time::{Duration, Instant};

use clap::ValueEnum;
use serde::Serialize;
use snafu::ResultExt as _;

use crate::error::{ArgumentsSnafu, IoSnafu, Result};
use crate::selfcheck::{Aligned, Picker, UNIT, open_disk};

/// The threads of the mixed load: each has one request out.
const MIXED_THREADS: usize = 16;
/// Of ten requests of the mixed load, the reads.
const MIXED_READS: usize = 7;
/// The bytes the fill writes at once.
const FILL: usize = 1 << 20;

/// What a guest does with its disk.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, ValueEnum)]
#[serde(rename_all = "lowercase")]
pub(crate) enum DiskLoad {
    /// Synced random writes of 4 KiB, one after the other.
    Commit,
    /// Direct random reads and writes of 4 KiB, 16 at a time.
    Mixed,
}

/// What a load came to.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub(crate) struct DiskReport {
    pub load: DiskLoad,
    pub requests: u64,
    pub elapsed_ms: f64,
    pub per_second: f64,
    pub p50_us: f64,
    pub p99_us: f64,
    pub p999_us: f64,
    /// The longest request, and when it ended after the start of the load.
    pub longest_us: f64,
    pub longest_at_ms: f64,
    /// The flushes that the guest's kernel sent to its virtio disks meanwhile.
    pub flushes: u64,
    /// How the kernel sees the disks' caches: `write back` where a disk takes a flush.
    pub write_caches: Vec<String>,
}

/// One request: how long it took and when it ended.
#[derive(Clone, Copy, Debug)]
struct Request {
    took: Duration,
    ended: Duration,
}

/// Fills `path` with `bytes` random bytes and syncs them.
pub(crate) fn fill(path: &Path, bytes: u64) -> Result<()> {
    let what = "filling the load's file";
    let file = File::create(path).context(IoSnafu { what })?;
    let mut picker = Picker::new(seed());
    let mut chunk = vec![0u8; FILL];
    let mut at = 0;
    while at < bytes {
        random(&mut chunk, &mut picker);
        let len = (bytes - at).min(FILL as u64) as usize;
        file.write_all_at(&chunk[..len], at)
            .context(IoSnafu { what })?;
        at += len as u64;
    }
    sync(&file)
}

/// Runs `load` over the filled file `path` for `run`.
pub(crate) fn run(path: &Path, load: DiskLoad, run: Duration) -> Result<DiskReport> {
    let len = std::fs::metadata(path)
        .context(IoSnafu {
            what: "reading the length of the load's file",
        })?
        .len();
    let units = (len / UNIT as u64) as usize;
    if units == 0 {
        return ArgumentsSnafu {
            reason: format!("{} holds no block: fill it first", path.display()),
        }
        .fail();
    }
    let before = disks(Path::new("/sys/block"));
    let start = Instant::now();
    let requests = match load {
        DiskLoad::Commit => commit(path, units, start, run)?,
        DiskLoad::Mixed => mixed(path, units, start, run)?,
    };
    let elapsed = start.elapsed();
    let after = disks(Path::new("/sys/block"));
    let mut report = report(load, requests, elapsed);
    report.flushes = after.flushes.saturating_sub(before.flushes);
    report.write_caches = after.write_caches;
    Ok(report)
}

/// The sync is what the load measures.
#[allow(clippy::disallowed_methods)]
fn sync(file: &File) -> Result<()> {
    file.sync_data().context(IoSnafu {
        what: "syncing the load's file",
    })
}

fn commit(path: &Path, units: usize, start: Instant, run: Duration) -> Result<Vec<Request>> {
    let file = std::fs::OpenOptions::new()
        .write(true)
        .open(path)
        .context(IoSnafu {
            what: "opening the load's file",
        })?;
    let mut picker = Picker::new(seed());
    let mut unit = vec![0u8; UNIT];
    let mut requests = Vec::new();
    while start.elapsed() < run {
        random(&mut unit, &mut picker);
        let at = (picker.below(units) * UNIT) as u64;
        let began = Instant::now();
        file.write_all_at(&unit, at).context(IoSnafu {
            what: "writing a block of the load's file",
        })?;
        sync(&file)?;
        requests.push(Request {
            took: began.elapsed(),
            ended: start.elapsed(),
        });
    }
    Ok(requests)
}

fn mixed(path: &Path, units: usize, start: Instant, run: Duration) -> Result<Vec<Request>> {
    let file = open_disk(path, units)?;
    let one = |thread: usize| -> Result<Vec<Request>> {
        let mut picker = Picker::new(seed() ^ ((thread as u64 + 1) << 32));
        let mut unit = Aligned::new(UNIT);
        let mut requests = Vec::new();
        while start.elapsed() < run {
            let reads = picker.below(10) < MIXED_READS;
            let at = (picker.below(units) * UNIT) as u64;
            if !reads {
                random(unit.as_mut_slice(), &mut picker);
            }
            let began = Instant::now();
            if reads {
                file.read_exact_at(unit.as_mut_slice(), at)
            } else {
                file.write_all_at(unit.as_slice(), at)
            }
            .context(IoSnafu {
                what: "a direct request of the load",
            })?;
            requests.push(Request {
                took: began.elapsed(),
                ended: start.elapsed(),
            });
        }
        Ok(requests)
    };
    std::thread::scope(|scope| {
        let threads: Vec<_> = (0..MIXED_THREADS)
            .map(|thread| scope.spawn(move || one(thread)))
            .collect();
        let mut requests = Vec::new();
        for thread in threads {
            match thread.join() {
                Ok(done) => requests.extend(done?),
                Err(panic) => std::panic::resume_unwind(panic),
            }
        }
        Ok(requests)
    })
}

fn report(load: DiskLoad, mut requests: Vec<Request>, elapsed: Duration) -> DiskReport {
    requests.sort_unstable_by_key(|request| request.took);
    let micros = |took: Duration| took.as_secs_f64() * 1e6;
    let at = |share: f64| {
        let rank = (share * requests.len() as f64).ceil() as usize;
        requests
            .get(rank.saturating_sub(1))
            .map_or(0.0, |request| micros(request.took))
    };
    let longest = requests.last().copied();
    let seconds = elapsed.as_secs_f64();
    DiskReport {
        load,
        requests: requests.len() as u64,
        elapsed_ms: seconds * 1e3,
        per_second: if seconds > 0.0 {
            requests.len() as f64 / seconds
        } else {
            0.0
        },
        p50_us: at(0.50),
        p99_us: at(0.99),
        p999_us: at(0.999),
        longest_us: longest.map_or(0.0, |request| micros(request.took)),
        longest_at_ms: longest.map_or(0.0, |request| request.ended.as_secs_f64() * 1e3),
        flushes: 0,
        write_caches: Vec::new(),
    }
}

/// What the kernel says of its virtio disks.
#[derive(Clone, Debug, Default, PartialEq)]
struct Disks {
    flushes: u64,
    write_caches: Vec<String>,
}

/// Adds up the flushes of every `vd*` of `block`, the 16th number of its `stat`, and names each
/// cache mode once. A kernel without the number counts none.
fn disks(block: &Path) -> Disks {
    let mut disks = Disks::default();
    let entries = std::fs::read_dir(block).into_iter().flatten().flatten();
    for entry in entries.filter(|entry| entry.file_name().to_string_lossy().starts_with("vd")) {
        let stat = std::fs::read_to_string(entry.path().join("stat")).unwrap_or_default();
        disks.flushes += stat
            .split_whitespace()
            .nth(15)
            .and_then(|word| word.parse::<u64>().ok())
            .unwrap_or(0);
        if let Ok(mode) = std::fs::read_to_string(entry.path().join("queue/write_cache")) {
            disks.write_caches.push(mode.trim().to_owned());
        }
    }
    disks.write_caches.sort();
    disks.write_caches.dedup();
    disks
}

fn random(bytes: &mut [u8], picker: &mut Picker) {
    for word in bytes.chunks_mut(8) {
        let value = picker.draw().to_le_bytes();
        word.copy_from_slice(&value[..word.len()]);
    }
}

/// Another one for each process and moment: two runs do not write the same bytes.
fn seed() -> u64 {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos() as u64);
    now ^ (u64::from(std::process::id()) << 40)
}

#[cfg(test)]
#[path = "disk.test.rs"]
mod tests;
