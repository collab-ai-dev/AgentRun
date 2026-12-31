//! The disk guard's step for flat memory images: each filesystem that holds a catalog's images is
//! measured by its own reading, and one above `capacity.disk.evict_above` gives up idle images
//! toward `capacity.disk.evict_to`.

use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, PoisonError, RwLock};

use crate::flat::catalog::FlatCatalog;
use crate::flat::parts::PartStore;

const PPM: u64 = 1_000_000;

/// One filesystem's reading: its size and the bytes the node may still write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DiskReading {
    /// The filesystem's size in bytes.
    pub size: u64,
    /// The bytes available to the node.
    pub available: u64,
}

/// `ppm` millionths as a percent with one decimal: `97.2`.
pub fn percent(ppm: u64) -> String {
    format!("{:.1}", ppm as f64 / 10_000.0)
}

impl DiskReading {
    /// The bytes in use: all the node cannot write.
    pub fn used(&self) -> u64 {
        self.size.saturating_sub(self.available)
    }

    /// The share in use, in millionths; an empty filesystem is none.
    pub fn used_ppm(&self) -> u64 {
        if self.size == 0 {
            return 0;
        }
        let ppm = u128::from(self.used()) * u128::from(PPM) / u128::from(self.size);
        u64::try_from(ppm).unwrap_or(PPM)
    }
}

/// Measures the filesystem that holds a directory: one `statvfs` on a host, a model on the
/// simulated one.
pub trait DiskMeter: Send + Sync {
    /// The reading of the filesystem that holds `dir`; none where it cannot be measured.
    fn measure(&self, dir: &Path) -> Option<DiskReading>;

    /// The free inodes of the filesystem that holds `dir`; none where it does not say, as one
    /// that makes them on demand.
    fn free_inodes(&self, dir: &Path) -> Option<u64> {
        let _ = dir;
        None
    }
}

/// The last reading of each data directory, taken by one thread: what chooses a directory for new
/// work asks this, and never the filesystem, whose answer may wait behind a burst of writes. What
/// is about to write much asks the filesystem itself.
pub struct DiskReadings {
    meter: Arc<dyn DiskMeter>,
    last: RwLock<Vec<(PathBuf, Option<DiskReading>)>>,
}

impl std::fmt::Debug for DiskReadings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DiskReadings")
            .field(
                "last",
                &*self.last.read().unwrap_or_else(PoisonError::into_inner),
            )
            .finish_non_exhaustive()
    }
}

impl DiskReadings {
    /// The readings of `dirs` by `meter`, each taken once here.
    pub fn new(meter: Arc<dyn DiskMeter>, dirs: &[PathBuf]) -> Self {
        let last = (dirs.iter())
            .map(|dir| (dir.clone(), meter.measure(dir)))
            .collect();
        DiskReadings {
            meter,
            last: RwLock::new(last),
        }
    }

    /// Reads each directory's filesystem again.
    pub fn refresh(&self) {
        let dirs: Vec<PathBuf> = (self
            .last
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .iter())
        .map(|(dir, _)| dir.clone())
        .collect();
        // Measured with no lock held.
        let read = dirs.into_iter().map(|dir| {
            let reading = self.meter.measure(&dir);
            (dir, reading)
        });
        let read = read.collect();
        *self.last.write().unwrap_or_else(PoisonError::into_inner) = read;
    }
}

impl DiskMeter for DiskReadings {
    /// The last reading of `dir`; a directory that is none of the node's is measured now.
    fn measure(&self, dir: &Path) -> Option<DiskReading> {
        let known = (self
            .last
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .iter())
        .find(|(of, _)| of == dir)
        .map(|(_, reading)| *reading);
        known.unwrap_or_else(|| self.meter.measure(dir))
    }

    fn free_inodes(&self, dir: &Path) -> Option<u64> {
        self.meter.free_inodes(dir)
    }
}

/// The judge of a data directory's room: its filesystem is no fuller than the refusal
/// watermark. An unmeasured filesystem has none for what may go elsewhere, and refuses nothing
/// that is tied to it.
#[derive(Clone)]
pub struct DiskRoom {
    meter: Arc<dyn DiskMeter>,
    refuse_above_ppm: u64,
}

impl std::fmt::Debug for DiskRoom {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DiskRoom")
            .field("refuse_above_ppm", &self.refuse_above_ppm)
            .finish_non_exhaustive()
    }
}

impl DiskRoom {
    /// Room judged by `meter` against `refuse_above_ppm`.
    pub fn new(meter: Arc<dyn DiskMeter>, refuse_above_ppm: u64) -> Self {
        DiskRoom {
            meter,
            refuse_above_ppm,
        }
    }

    /// The used share of `dir`'s filesystem, in millionths; none where unmeasured.
    pub fn used_ppm(&self, dir: &Path) -> Option<u64> {
        self.meter.measure(dir).map(|reading| reading.used_ppm())
    }

    /// Whether `dir`'s filesystem has room. One that cannot be measured has none: a disk that
    /// fails would look like the emptiest, and take all that is new.
    pub fn has_room(&self, dir: &Path) -> bool {
        self.used_ppm(dir)
            .is_some_and(|used| used <= self.refuse_above_ppm)
    }

    /// The refusal `root_full` of `what`, which `dir` must hold, where its filesystem has no
    /// room.
    pub fn refusal(&self, what: &'static str, dir: &Path) -> Option<crate::EngineError> {
        let used = self.used_ppm(dir)?;
        (used > self.refuse_above_ppm).then(|| crate::EngineError::RootFull {
            what,
            shard: dir.display().to_string(),
            used_percent: percent(used),
            refuse_percent: percent(self.refuse_above_ppm),
            location: snafu::location!(),
        })
    }
}

/// The meter of a node whose disks are not measured: the guard never acts.
#[derive(Clone, Copy, Debug, Default)]
pub struct Unmeasured;

impl DiskMeter for Unmeasured {
    fn measure(&self, _dir: &Path) -> Option<DiskReading> {
        None
    }
}

/// The watermarks the guard acts on, in millionths of a filesystem.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DiskWatermarks {
    /// `capacity.disk.evict_above`: above it the guard evicts.
    pub evict_above_ppm: u64,
    /// `capacity.disk.evict_to`: what eviction works toward.
    pub evict_to_ppm: u64,
}

impl Default for DiskWatermarks {
    fn default() -> Self {
        DiskWatermarks {
            evict_above_ppm: 850_000,
            evict_to_ppm: 750_000,
        }
    }
}

/// What one pass of the guard over the images did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DiskGuardReport {
    /// Filesystems measured.
    pub measured: usize,
    /// Of those, the ones above `evict_above`.
    pub over: usize,
    /// Images evicted.
    pub evicted: usize,
    /// Their bytes.
    pub evicted_bytes: u64,
    /// Filled parts evicted, once the images evicted were not enough.
    pub parts_evicted: usize,
    /// Their bytes.
    pub parts_evicted_bytes: u64,
    /// Entries of the sparse chunk cache no reader held, evicted after the images and parts and
    /// before the hydration store's other objects.
    pub sparse_evicted: u64,
    /// Their bytes on disk.
    pub sparse_evicted_bytes: u64,
    /// Objects of the hydration store evicted: redundant ones before the images, others after.
    pub hydrated_evicted: usize,
    /// Their bytes.
    pub hydrated_evicted_bytes: u64,
    /// Closures whose laid-out disks were taken back, after every object of the store.
    pub laid_evicted: usize,
    /// The bytes that freed.
    pub laid_evicted_bytes: u64,
    /// Landed publications evicted from the publication store, after the laid-out closures.
    pub landed_evicted: usize,
    /// The bytes that freed.
    pub landed_evicted_bytes: u64,
    /// Scratch bases evicted, before the memory images.
    pub scratch_evicted: usize,
    /// Their bytes on disk.
    pub scratch_evicted_bytes: u64,
    /// Decoded images that nothing wants, evicted last.
    pub images_evicted: usize,
    /// Their bytes on disk.
    pub images_evicted_bytes: u64,
    /// The templates let go for them.
    pub templates_evicted: usize,
}

/// What a filesystem read as `reading` gives up, by `marks`: none at or below `evict_above`,
/// else the bytes above `evict_to`.
pub(crate) fn eviction_need(reading: DiskReading, marks: DiskWatermarks) -> Option<u64> {
    if reading.used_ppm() <= marks.evict_above_ppm {
        return None;
    }
    let target = u128::from(reading.size) * u128::from(marks.evict_to_ppm) / u128::from(PPM);
    let need = u128::from(reading.used()).saturating_sub(target);
    Some(u64::try_from(need).unwrap_or(u64::MAX))
}

/// One pass of the guard over the filesystems of `catalog`'s images, each judged once by its
/// own reading: idle images go first, then idle filled parts of `parts`. An image or part a lease
/// holds is never evicted, nor one another name links.
pub fn guard(
    catalog: &FlatCatalog,
    parts: &PartStore,
    meter: &dyn DiskMeter,
    marks: DiskWatermarks,
) -> DiskGuardReport {
    let mut report = DiskGuardReport::default();
    let mut judged: Vec<u64> = Vec::new();
    for root in catalog.roots() {
        let Ok(meta) = fs::metadata(root) else {
            continue;
        };
        let device = meta.dev();
        if judged.contains(&device) {
            continue;
        }
        judged.push(device);
        let Some(reading) = meter.measure(root) else {
            continue;
        };
        report.measured += 1;
        let Some(need) = eviction_need(reading, marks) else {
            continue;
        };
        report.over += 1;
        let evicted = catalog.evict(device, need);
        report.evicted += evicted.images.len();
        report.evicted_bytes = report.evicted_bytes.saturating_add(evicted.bytes);
        let parts = parts.evict(device, need.saturating_sub(evicted.bytes));
        report.parts_evicted += parts.parts;
        report.parts_evicted_bytes = report.parts_evicted_bytes.saturating_add(parts.bytes);
    }
    report
}

#[cfg(test)]
#[path = "disk.test.rs"]
mod tests;
