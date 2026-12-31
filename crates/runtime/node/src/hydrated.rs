//! The control process's view of the hydration store: the objects the remote process filled into
//! each store directory, what an eviction may take of them, and the sweep to the store's budget.
//!
//! Each hydration pass replaces the [`Standings`]: an object is **kept** where a job holds it or a
//! running guest reads it, **redundant** where it belongs to a chain decoded here that no job
//! fills, and **ordinary** otherwise. Until the first pass every object is kept, so nothing an
//! adopted guest reads goes before the node knows what runs. The sweep gives up redundant, then
//! ordinary objects, least recently used first, until the objects no running guest reads fit the
//! budget: `hydration.max_bytes`, or a quarter of the store's filesystems up to 1 TiB. Under disk
//! pressure the guard gives up redundant objects before flat memory images, and ordinary ones
//! after them. Nothing a maintenance job pins goes, nor an object a reader has open: its blocks
//! would stay taken.
//!
//! What an ended fill left staged counts as held and goes before any object, and after a day however
//! much room there is: the job that would resume it is long derived again or gone.

use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use agentrun_artifact_format::ObjectName;

use agentrun_remote_reads::{StagedFile, remove_staged, staged_in};

use crate::flat::{DiskMeter, DiskWatermarks};

/// How often the store is swept to its budget.
pub const SWEEP_EVERY: Duration = Duration::from_secs(60);

/// How long a staged file nobody writes to stays for a job that resumes it.
pub const ABANDONED_AFTER: Duration = Duration::from_secs(24 * 60 * 60);

/// The most an unset budget comes to: 1 TiB.
pub const BUDGET_CAP: u64 = 1 << 40;

const PPM: u64 = 1_000_000;

/// What an eviction may take of an object.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    /// A job holds it or a running guest reads it: no eviction takes it.
    Kept,
    /// Of a chain decoded here that no job fills: eviction takes it first.
    Redundant,
    /// Anything else.
    Ordinary,
}

/// The standings the last pass set.
#[derive(Clone, Debug, Default)]
pub struct Standings {
    /// Whether a pass set them since the node started.
    passed: bool,
    kept: ahash::AHashSet<ObjectName>,
    /// Of the kept, those running guests read: the budget does not count them.
    read: ahash::AHashSet<ObjectName>,
    redundant: ahash::AHashSet<ObjectName>,
}

impl Standings {
    /// What a pass found: the objects jobs hold or running guests read, those running guests
    /// read, and those of chains decoded here. An object kept is never redundant.
    pub fn new(
        kept: ahash::AHashSet<ObjectName>,
        read: ahash::AHashSet<ObjectName>,
        mut redundant: ahash::AHashSet<ObjectName>,
    ) -> Self {
        redundant.retain(|name| !kept.contains(name) && !read.contains(name));
        Standings {
            passed: true,
            kept,
            read,
            redundant,
        }
    }

    /// The standing of the object `name`.
    pub fn of(&self, name: &ObjectName) -> Standing {
        if !self.passed || self.kept.contains(name) || self.read.contains(name) {
            Standing::Kept
        } else if self.redundant.contains(name) {
            Standing::Redundant
        } else {
            Standing::Ordinary
        }
    }

    /// Whether a running guest reads `name`, so the budget does not count it.
    pub fn read(&self, name: &ObjectName) -> bool {
        self.read.contains(name)
    }
}

/// One object of the store.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredObject {
    /// Its file.
    pub path: PathBuf,
    /// Its content's digest, or the name its writer gave it.
    pub name: ObjectName,
    /// The bytes that its removal gives back: a hole of its file takes none.
    pub size: u64,
    /// When it was last read or written.
    pub used: SystemTime,
    /// The filesystem that holds it.
    pub device: u64,
}

/// Every object the store directories `dirs` hold: each regular file whose name is an object's.
/// A directory that cannot be read holds none.
pub fn objects(dirs: &[PathBuf]) -> Vec<StoredObject> {
    let mut found: Vec<StoredObject> = Vec::new();
    let mut known: ahash::AHashSet<ObjectName> = ahash::AHashSet::new();
    for dir in dirs {
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            let Ok(name) = ObjectName::parse(&name) else {
                continue;
            };
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if !meta.is_file() || !known.insert(name) {
                continue;
            }
            let used = [meta.accessed().ok(), meta.modified().ok()]
                .into_iter()
                .flatten()
                .max()
                .unwrap_or(SystemTime::UNIX_EPOCH);
            found.push(StoredObject {
                path: entry.path(),
                name,
                size: meta.len().min(meta.blocks().saturating_mul(512)),
                used,
                device: meta.dev(),
            });
        }
    }
    found
}

/// What an eviction gave up.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Evicted {
    /// Objects removed.
    pub objects: usize,
    /// Staged files of ended fills removed.
    pub staged: usize,
    /// The bytes of both.
    pub bytes: u64,
    /// Objects left because a reader has them open.
    pub in_use: usize,
}

impl Evicted {
    fn add(&mut self, other: Evicted) {
        self.objects += other.objects;
        self.staged += other.staged;
        self.in_use += other.in_use;
        self.bytes = self.bytes.saturating_add(other.bytes);
    }
}

/// The store's budget: `max_bytes` where set, else a quarter of each filesystem that holds a
/// directory of `dirs`, at most 1 TiB; none where no filesystem is measured.
pub fn budget(dirs: &[PathBuf], max_bytes: u64, meter: &dyn DiskMeter) -> Option<u64> {
    if max_bytes > 0 {
        return Some(max_bytes);
    }
    let mut judged: Vec<u64> = Vec::new();
    let mut quarter: Option<u64> = None;
    for dir in dirs {
        let Ok(meta) = fs::metadata(dir) else {
            continue;
        };
        if judged.contains(&meta.dev()) {
            continue;
        }
        judged.push(meta.dev());
        if let Some(reading) = meter.measure(dir) {
            quarter = Some(quarter.unwrap_or(0).saturating_add(reading.size / 4));
        }
    }
    quarter.map(|bytes| bytes.min(BUDGET_CAP))
}

/// The most that the sparse chunk cache holds where nothing else is said: 32 GiB.
const SPARSE_CAP: u64 = 32 << 30;

/// The budget of the sparse chunk cache in `dir`: `max_bytes` where set, else a tenth of its
/// filesystem, at most 32 GiB; none where the filesystem is not measured.
pub fn sparse_budget(dir: &Path, max_bytes: u64, meter: &dyn DiskMeter) -> Option<u64> {
    if max_bytes > 0 {
        return Some(max_bytes);
    }
    let reading = meter.measure(dir)?;
    Some((reading.size / 10).min(SPARSE_CAP))
}

/// Gives up the objects of `objects` that stand as `standing` on `device` (on any where none),
/// least recently used first, until `need` bytes went; never one `pinned` names.
fn evict(
    objects: &[StoredObject],
    standings: &Standings,
    standing: Standing,
    device: Option<u64>,
    need: u64,
    pinned: &dyn Fn(&str) -> bool,
) -> Evicted {
    let mut evicted = Evicted::default();
    if need == 0 || standing == Standing::Kept {
        return evicted;
    }
    let mut candidates: Vec<&StoredObject> = objects
        .iter()
        .filter(|object| device.is_none_or(|device| object.device == device))
        .filter(|object| standings.of(&object.name) == standing)
        .filter(|object| !pinned(&object.name.to_string()))
        .collect();
    candidates.sort_by_key(|object| object.used);
    for object in candidates {
        if evicted.bytes >= need {
            break;
        }
        match remove_unread(&object.path) {
            Ok(false) => evicted.in_use += 1,
            Ok(true) => {
                tracing::debug!(object = %object.name, bytes = object.size, ?standing, "a hydrated object is evicted");
                evicted.objects += 1;
                evicted.bytes = evicted.bytes.saturating_add(object.size);
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                tracing::warn!(object = %object.name, %error, "a hydrated object is not evicted");
            }
        }
    }
    evicted
}

/// Removes the object's file at `path` unless a reader has it open: each holds it under a shared
/// lock. Answers whether it did.
fn remove_unread(path: &std::path::Path) -> std::io::Result<bool> {
    use rustix::fs::{FlockOperation, flock};
    let file = fs::File::open(path)?;
    match flock(&file, FlockOperation::NonBlockingLockExclusive) {
        Ok(()) => fs::remove_file(path).map(|()| true),
        Err(rustix::io::Errno::WOULDBLOCK) => Ok(false),
        Err(error) => Err(error.into()),
    }
}

/// Removes the files of `staged` that no fill writes to, the longest untouched first, until `need`
/// bytes went; whatever the need, those untouched for [`ABANDONED_AFTER`].
fn evict_staged(mut staged: Vec<StagedFile>, need: u64) -> Evicted {
    let mut evicted = Evicted::default();
    staged.sort_by_key(|file| file.written);
    for file in staged {
        let age = file.written.elapsed().unwrap_or_default();
        if evicted.bytes >= need && age < ABANDONED_AFTER {
            continue;
        }
        match remove_staged(&file.path) {
            Ok(true) => {
                tracing::debug!(path = %file.path.display(), bytes = file.bytes, "what an ended fill left staged is removed");
                evicted.staged += 1;
                evicted.bytes = evicted.bytes.saturating_add(file.bytes);
            }
            Ok(false) => {}
            Err(error) => {
                tracing::warn!(path = %file.path.display(), %error, "what an ended fill left staged is not removed");
            }
        }
    }
    evicted
}

/// Sweeps the store directories `dirs` to `budget`: while the objects no running guest reads and
/// what is staged hold more, gives up what ended fills left staged, then redundant, then ordinary
/// objects, least recently used first.
pub fn sweep(
    dirs: &[PathBuf],
    standings: &Standings,
    budget: u64,
    pinned: &dyn Fn(&str) -> bool,
) -> Evicted {
    // Until a pass found what runs, a job may come back for what is staged.
    if !standings.passed {
        return Evicted::default();
    }
    let objects = objects(dirs);
    let staged: Vec<StagedFile> = dirs.iter().flat_map(|dir| staged_in(dir)).collect();
    let staged_bytes = staged.iter().map(|file| file.bytes);
    let held = objects
        .iter()
        .filter(|object| !standings.read(&object.name))
        .map(|object| object.size)
        .chain(staged_bytes)
        .fold(0u64, u64::saturating_add);
    let over = held.saturating_sub(budget);
    let mut evicted = evict_staged(staged, over);
    for standing in [Standing::Redundant, Standing::Ordinary] {
        let step = evict(
            &objects,
            standings,
            standing,
            None,
            over.saturating_sub(evicted.bytes),
            pinned,
        );
        evicted.add(step);
    }
    evicted
}

/// The disk guard's step over the store directories `dirs`: each filesystem above
/// `evict_above` gives up objects that stand as `standing` toward `evict_to`, the redundant ones
/// after what ended fills left staged there.
pub fn guard(
    dirs: &[PathBuf],
    standings: &Standings,
    standing: Standing,
    meter: &dyn DiskMeter,
    marks: DiskWatermarks,
    pinned: &dyn Fn(&str) -> bool,
) -> Evicted {
    let objects = objects(dirs);
    let mut evicted = Evicted::default();
    let mut judged: Vec<u64> = Vec::new();
    for dir in dirs {
        let Ok(meta) = fs::metadata(dir) else {
            continue;
        };
        let device = meta.dev();
        if judged.contains(&device) {
            continue;
        }
        judged.push(device);
        let Some(reading) = meter.measure(dir) else {
            continue;
        };
        if reading.used_ppm() <= marks.evict_above_ppm {
            continue;
        }
        let target = u128::from(reading.size) * u128::from(marks.evict_to_ppm) / u128::from(PPM);
        let need =
            u64::try_from(u128::from(reading.used()).saturating_sub(target)).unwrap_or(u64::MAX);
        let mut step = Evicted::default();
        if standing == Standing::Redundant && standings.passed {
            let staged = dirs.iter().flat_map(|dir| staged_in(dir));
            step = evict_staged(staged.filter(|file| file.device == device).collect(), need);
        }
        step.add(evict(
            &objects,
            standings,
            standing,
            Some(device),
            need.saturating_sub(step.bytes),
            pinned,
        ));
        evicted.add(step);
    }
    evicted
}

#[cfg(test)]
#[path = "hydrated.test.rs"]
mod tests;
