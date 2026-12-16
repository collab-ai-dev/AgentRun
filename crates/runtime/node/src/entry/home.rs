//! Template homes: the shard a template's images are decoded in, so that the boots over it, and
//! everything that follows their VMs, spread over the node's data directories instead of all
//! standing in the first.
//!
//! A template's home is the shard with room and the fewest snapshot bytes. The homing of a disk
//! is kept a while or until the disk is decoded there, so registrations that race land on one
//! home. Ties go to the shard the disk's score ranks first, which spreads templates over a fresh
//! node where every reading is zero. An image a shard already holds is read in place.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ahash::AHashMap;
use parking_lot::Mutex;

/// How long a disk's homing is kept before it is chosen again, unless it is decoded first.
pub(crate) const HOMING_FOR: Duration = Duration::from_secs(30 * 60);

/// The directory of a data directory's decoded images.
const DECODED: &str = "decoded";

/// A shard's snapshot bytes, measured at `at`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Snapshots {
    /// The bytes its snapshots and holds take on disk.
    pub bytes: u64,
    /// When they were measured.
    pub at: Instant,
}

/// A shard as a home is chosen among them: its data directory, whether it has room, and its
/// snapshot bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ShardReading {
    pub dir: PathBuf,
    pub room: bool,
    pub snapshots: u64,
}

/// The homes of the templates being decoded, and each shard's snapshot bytes as last measured.
#[derive(Debug)]
pub(crate) struct TemplateHomes {
    homing: Mutex<AHashMap<String, (PathBuf, Instant)>>,
    measured: Mutex<AHashMap<PathBuf, Snapshots>>,
    /// How long a measurement is kept: one sweep interval.
    keep: Duration,
}

impl TemplateHomes {
    /// Homes whose snapshot readings are kept `keep`.
    pub(crate) fn new(keep: Duration) -> Self {
        TemplateHomes {
            homing: Mutex::new(AHashMap::new()),
            measured: Mutex::new(AHashMap::new()),
            keep,
        }
    }

    /// The home of the image `disk` among the data directories `dirs`: its kept homing, else
    /// the [`lightest`] shard, which it is then homed in. Snapshot bytes are measured outside
    /// the homing lock: a directory walk under it would hold every registration behind it.
    pub(crate) fn home(
        &self,
        disk: &str,
        dirs: &[PathBuf],
        room: &dyn Fn(&Path) -> bool,
    ) -> PathBuf {
        let Some(first) = dirs.first() else {
            return PathBuf::new();
        };
        if dirs.len() == 1 {
            return first.clone();
        }
        let now = Instant::now();
        if let Some(home) = self.kept(disk, now) {
            return home;
        }
        let readings: Vec<ShardReading> = dirs
            .iter()
            .map(|dir| ShardReading {
                dir: dir.clone(),
                room: room(dir),
                snapshots: self.snapshots(dir, now),
            })
            .collect();
        let mut homing = self.homing.lock();
        homing.retain(|_, (_, at)| now.saturating_duration_since(*at) < HOMING_FOR);
        // A registration of the same disk that raced homed it meanwhile.
        if let Some((home, _)) = homing.get(disk) {
            return home.clone();
        }
        let arriving: Vec<&Path> = homing.values().map(|(dir, _)| dir.as_path()).collect();
        let home = lightest(&readings, &arriving, disk.as_bytes());
        homing.insert(disk.to_owned(), (home.clone(), now));
        home
    }

    /// The disk `disk` is decoded in its home: its homing ends.
    pub(crate) fn decoded(&self, disk: &str) {
        self.homing.lock().remove(disk);
    }

    fn kept(&self, disk: &str, now: Instant) -> Option<PathBuf> {
        self.homing
            .lock()
            .get(disk)
            .filter(|(_, at)| now.saturating_duration_since(*at) < HOMING_FOR)
            .map(|(home, _)| home.clone())
    }

    /// The snapshot bytes of `dir`: the kept measurement while it is fresh, else measured now.
    fn snapshots(&self, dir: &Path, now: Instant) -> u64 {
        let kept = self
            .measured
            .lock()
            .get(dir)
            .copied()
            .filter(|kept| now.saturating_duration_since(kept.at) < self.keep);
        if let Some(kept) = kept {
            return kept.bytes;
        }
        let measured = measure(dir);
        self.measured.lock().insert(dir.to_path_buf(), measured);
        measured.bytes
    }
}

/// The data directory among `dirs` whose decoded store holds the image `name` of `size` bytes.
pub(crate) fn held_in<'a>(dirs: &'a [PathBuf], name: &str, size: u64) -> Option<&'a Path> {
    dirs.iter()
        .map(PathBuf::as_path)
        .find(|dir| holds(dir, name, size))
}

/// Whether the decoded store of `dir` holds the image `name` of `size` bytes.
pub(crate) fn holds(dir: &Path, name: &str, size: u64) -> bool {
    std::fs::metadata(dir.join(DECODED).join(name)).is_ok_and(|meta| meta.len() == size)
}

/// The home among `shards`: of those with room (of all, where none has room), the fewest
/// snapshot bytes, then the fewest homings `arriving` at it, then the highest score for `key`.
pub(crate) fn lightest(shards: &[ShardReading], arriving: &[&Path], key: &[u8]) -> PathBuf {
    let with_room = shards.iter().any(|shard| shard.room);
    let homings = |dir: &Path| arriving.iter().filter(|home| **home == dir).count();
    shards
        .iter()
        .filter(|shard| shard.room || !with_room)
        .min_by(|a, b| {
            a.snapshots
                .cmp(&b.snapshots)
                .then_with(|| homings(&a.dir).cmp(&homings(&b.dir)))
                .then_with(|| {
                    agentrun_chains::shards::score(&b.dir, key)
                        .cmp(&agentrun_chains::shards::score(&a.dir, key))
                })
                .then_with(|| a.dir.cmp(&b.dir))
        })
        .map(|shard| shard.dir.clone())
        .unwrap_or_default()
}

/// The snapshot bytes of the data directory `dir`: what its snapshots and its delta root's holds
/// take on disk, links not followed.
pub(crate) fn measure(dir: &Path) -> Snapshots {
    let mut bytes = walk(&dir.join("snapshots"));
    if let Ok(root) = agentrun_chains::DataDirectory::open(dir).and_then(|data| data.delta_root()) {
        bytes = bytes.saturating_add(walk(&root.holds()));
    }
    Snapshots {
        bytes,
        at: Instant::now(),
    }
}

/// The bytes the files under `dir` take on disk.
fn walk(dir: &Path) -> u64 {
    use std::os::unix::fs::MetadataExt;
    let mut bytes = 0u64;
    let mut pending = vec![dir.to_path_buf()];
    while let Some(dir) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(meta) = entry.path().symlink_metadata() else {
                continue;
            };
            if meta.is_dir() {
                pending.push(entry.path());
            } else if meta.is_file() {
                bytes = bytes.saturating_add(meta.blocks().saturating_mul(512));
            }
        }
    }
    bytes
}

#[cfg(test)]
#[path = "home.test.rs"]
mod tests;
