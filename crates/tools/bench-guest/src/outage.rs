//! A guest's disk while the process that serves its base is away.
//!
//! One thread writes a file of its own in slots of 64 KiB, round after round, and reads each slot
//! back; another reads the files of the image again and again; a third reads through the disk that
//! the guest writes to, whose blocks below its own come from the process that serves them. All use
//! direct I/O, so that every byte comes from the disk and none from the guest's page cache. A slot
//! holds the guest, the slot and the round, so a disk that is opened again from an older state
//! shows; a piece of the image must read the same each time. What the third reads may change under
//! it, so it tells what failed and what waited alone.

use std::fs::File;
use std::os::unix::fs::FileExt as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use snafu::ResultExt as _;

use crate::error::{ArgumentsSnafu, IoSnafu, Result};
use crate::selfcheck::{Aligned, UNIT, fill, held, open_disk};

/// The bytes of one slot, and of one read of the image.
const SLOT: usize = 64 << 10;
/// The pause between two rounds of the writer.
const ROUND_PAUSE: Duration = Duration::from_millis(100);
/// The pause between two reads of the image: a pass lasts longer than an outage.
const READ_PAUSE: Duration = Duration::from_millis(5);
/// The reads of one pass through the disk, from its start, where an image has its data: what lies
/// behind was never written and is asked of nobody. A pass ends within a few seconds, so that each
/// outage finds the disk read again.
const DISK_PIECES: usize = 1_000;
/// A request that took longer than this waited.
const WAITED: Duration = Duration::from_secs(1);

/// What a guest does until `<dir>/stop` exists.
#[derive(Clone, Debug)]
pub(crate) struct Plan {
    pub dir: PathBuf,
    /// The file that is written.
    pub file: PathBuf,
    pub slots: usize,
    /// Tells this guest's slots from another's.
    pub guest: u8,
    /// Where the files of the image are that are read.
    pub image: PathBuf,
    /// The disk that is read through.
    pub disk: PathBuf,
}

/// The requests of one thread.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub(crate) struct Requests {
    pub done: u64,
    /// The requests that failed, and what the first of them said.
    pub failed: u64,
    pub first_failure: Option<String>,
    /// The bytes that were not what they had to be, in slots or pieces.
    pub wrong: u64,
    /// The requests that took over a second.
    pub waited: u64,
    pub longest_ms: f64,
}

impl Requests {
    fn took(&mut self, took: Duration) {
        self.done += 1;
        self.waited += u64::from(took > WAITED);
        self.longest_ms = self.longest_ms.max(took.as_secs_f64() * 1e3);
    }

    fn fail(&mut self, error: impl std::fmt::Display) {
        self.failed += 1;
        self.first_failure.get_or_insert_with(|| error.to_string());
    }
}

/// What the guest saw.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub(crate) struct OutageReport {
    /// The last round that was written whole.
    pub round: u64,
    pub writes: Requests,
    pub reads: Requests,
    pub disk_reads: Requests,
    /// The pieces of the image, and how often all of them were read.
    pub pieces: usize,
    pub passes: u64,
    /// When each round ended, in milliseconds of the Unix time.
    pub rounds_ended_ms: Vec<u64>,
}

/// What a slot holds: the guest, the slot and the round.
fn value(guest: u8, slot: usize, round: u64) -> u64 {
    (u64::from(guest) << 56) | ((slot as u64 & 0xff_ffff) << 32) | (round & 0xffff_ffff)
}

/// Whether all of `bytes` hold `value`.
fn holds(bytes: &[u8], value: u64) -> bool {
    bytes.chunks_exact(UNIT).all(|unit| held(unit) == value)
}

fn slots(plan: &Plan) -> Result<File> {
    if plan.slots == 0 {
        return ArgumentsSnafu {
            reason: "the writer has at least one slot",
        }
        .fail();
    }
    open_disk(&plan.file, plan.slots * (SLOT / UNIT))
}

/// Writes and reads until the plan's stop file exists.
pub(crate) fn run(plan: &Plan) -> Result<OutageReport> {
    let file = slots(plan)?;
    let pieces = pieces(&plan.image)?;
    let disk = disk_pieces(&plan.disk)?;
    let stop = plan.dir.join("stop");
    std::thread::scope(|scope| {
        let image = scope.spawn(|| read(&pieces, &stop, true));
        let through = scope.spawn(|| read(&disk, &stop, false));
        let mut report = write(plan, &file, &stop);
        let ended = |reader: std::thread::ScopedJoinHandle<'_, (Requests, u64)>| {
            reader
                .join()
                .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
        };
        (report.reads, report.passes) = ended(image);
        (report.disk_reads, _) = ended(through);
        report.pieces = pieces.len();
        Ok(report)
    })
}

/// The slots of `plan`'s file that do not hold `round`: of a guest whose writer ended.
pub(crate) fn check(plan: &Plan, round: u64) -> Result<Requests> {
    let file = slots(plan)?;
    let mut requests = Requests::default();
    let mut buffer = Aligned::new(SLOT);
    for slot in 0..plan.slots {
        let began = Instant::now();
        match file.read_exact_at(buffer.as_mut_slice(), (slot * SLOT) as u64) {
            Ok(()) if holds(buffer.as_slice(), value(plan.guest, slot, round)) => {}
            Ok(()) => requests.wrong += 1,
            Err(error) => requests.fail(error),
        }
        requests.took(began.elapsed());
    }
    Ok(requests)
}

fn write(plan: &Plan, file: &File, stop: &Path) -> OutageReport {
    let mut report = OutageReport {
        round: 0,
        writes: Requests::default(),
        reads: Requests::default(),
        disk_reads: Requests::default(),
        pieces: 0,
        passes: 0,
        rounds_ended_ms: Vec::new(),
    };
    let mut buffer = Aligned::new(SLOT);
    loop {
        let round = report.round + 1;
        for slot in 0..plan.slots {
            let (value, at) = (value(plan.guest, slot, round), (slot * SLOT) as u64);
            let began = Instant::now();
            fill(buffer.as_mut_slice(), value);
            let done = file
                .write_all_at(buffer.as_slice(), at)
                .and_then(|()| file.read_exact_at(buffer.as_mut_slice(), at));
            match done {
                Ok(()) => report.writes.wrong += u64::from(!holds(buffer.as_slice(), value)),
                Err(error) => report.writes.fail(error),
            }
            report.writes.took(began.elapsed());
        }
        report.round = round;
        report.rounds_ended_ms.push(
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |since| since.as_millis() as u64),
        );
        if stop.exists() {
            return report;
        }
        std::thread::sleep(ROUND_PAUSE);
    }
}

/// One read of the image: a whole number of units at `at` of `path`.
struct Piece {
    path: PathBuf,
    at: u64,
    len: usize,
}

/// The pieces of every file under `image` that is at least a unit long, in the order of names. A
/// file's tail that fills no unit is left out: a direct read takes whole units.
fn pieces(image: &Path) -> Result<Vec<Piece>> {
    let mut pieces = Vec::new();
    let mut left = vec![image.to_path_buf()];
    while let Some(path) = left.pop() {
        let what = "looking at the image's files";
        let kind = std::fs::symlink_metadata(&path).context(IoSnafu { what })?;
        if kind.is_dir() {
            let mut names = std::fs::read_dir(&path)
                .context(IoSnafu { what })?
                .map(|entry| entry.map(|entry| entry.path()))
                .collect::<std::io::Result<Vec<_>>>()
                .context(IoSnafu { what })?;
            names.sort_unstable_by(|one, other| other.cmp(one));
            left.extend(names);
        } else if kind.is_file() {
            let whole = kind.len() - kind.len() % UNIT as u64;
            for at in (0..whole).step_by(SLOT) {
                pieces.push(Piece {
                    path: path.clone(),
                    at,
                    len: (whole - at).min(SLOT as u64) as usize,
                });
            }
        }
    }
    if pieces.is_empty() {
        return ArgumentsSnafu {
            reason: format!("{} has no file to read", image.display()),
        }
        .fail();
    }
    Ok(pieces)
}

/// The first pieces of the block device, or the file, `disk`.
fn disk_pieces(disk: &Path) -> Result<Vec<Piece>> {
    use std::io::Seek as _;
    // A block device tells no length in its metadata.
    let bytes = File::open(disk)
        .and_then(|mut disk| disk.seek(std::io::SeekFrom::End(0)))
        .context(IoSnafu {
            what: "looking at the disk",
        })?;
    let whole = bytes - bytes % SLOT as u64;
    if whole == 0 {
        return ArgumentsSnafu {
            reason: format!("{} is shorter than one read", disk.display()),
        }
        .fail();
    }
    Ok((0..whole)
        .step_by(SLOT)
        .take(DISK_PIECES)
        .map(|at| Piece {
            path: disk.to_path_buf(),
            at,
            len: SLOT,
        })
        .collect())
}

/// Reads `pieces` again and again until `stop` exists. Where they `stay`, each must read as it did
/// the first time.
fn read(pieces: &[Piece], stop: &Path, stay: bool) -> (Requests, u64) {
    let mut requests = Requests::default();
    let mut sums: Vec<Option<u64>> = vec![None; pieces.len()];
    let mut buffer = Aligned::new(SLOT);
    let mut passes = 0;
    loop {
        for (piece, first) in pieces.iter().zip(&mut sums) {
            if stop.exists() {
                return (requests, passes);
            }
            let bytes = &mut buffer.as_mut_slice()[..piece.len];
            let began = Instant::now();
            match open_direct(&piece.path).and_then(|file| file.read_exact_at(bytes, piece.at)) {
                Ok(()) if !stay => {}
                Ok(()) => {
                    let sum = checksum(bytes);
                    requests.wrong += u64::from(*first.get_or_insert(sum) != sum);
                }
                Err(error) => {
                    requests.fail(format!("{} at {}: {error}", piece.path.display(), piece.at));
                }
            }
            requests.took(began.elapsed());
            std::thread::sleep(READ_PAUSE);
        }
        passes += 1;
    }
}

/// FNV-1a over words.
fn checksum(bytes: &[u8]) -> u64 {
    bytes
        .chunks_exact(8)
        .map(|word| u64::from_le_bytes(word.try_into().unwrap_or_default()))
        .fold(0xcbf2_9ce4_8422_2325, |sum, word| {
            (sum ^ word).wrapping_mul(0x100_0000_01b3)
        })
}

#[cfg(target_os = "linux")]
fn open_direct(path: &Path) -> std::io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt as _;
    std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(rustix::fs::OFlags::DIRECT.bits() as i32)
        .open(path)
}

#[cfg(not(target_os = "linux"))]
fn open_direct(path: &Path) -> std::io::Result<File> {
    File::open(path)
}

#[cfg(test)]
#[path = "outage.test.rs"]
mod tests;
