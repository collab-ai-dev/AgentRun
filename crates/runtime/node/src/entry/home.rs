//! Template homes: the shard a template's images are decoded in, so that the boots over it, and
//! everything that follows their VMs, spread over the node's data directories instead of all
//! standing in the first.
//!
//! A template's home is the shard with room and the lowest score: its snapshot bytes plus, for
//! each template homed there and not yet decoded, the node's mean snapshot size. Where no shard
//! has room, it is the least used shard. The homing of a disk is kept a while or until the disk
//! is decoded there, so registrations that race land on one home, and templates that arrive
//! together spread. Ties go to the shard fewer templates arrive at, then to the one the disk's
//! score ranks first, which spreads templates over a fresh node where every reading is zero. An
//! image a shard already holds is read in place.
//!
//! What a node fetches of a checkpoint to restore it, and what the rounds of a handoff bring ahead
//! of its restore, follows the template: a link crosses no filesystem, so the disks of such a
//! closure, the image they lie over and the memory image it maps stand in one shard.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use agentrun_artifact_format::DiskChainDocument;
use agentrun_identity::ArtifactId;
use agentrun_vmm_driver::Driver;
use ahash::AHashMap;
use parking_lot::Mutex;

use crate::engine::Core;
use crate::entry::remote::FETCHED_CLOSURE;
use crate::subsystems::chain_documents;

/// How long a disk's homing is kept before it is chosen again, unless it is decoded first.
pub(crate) const HOMING_FOR: Duration = Duration::from_secs(30 * 60);

/// The directory of a data directory's decoded images.
const DECODED: &str = "decoded";

/// The directory of a data directory's checkpoints, and of the closures it fetched.
const SNAPSHOTS: &str = "snapshots";

/// A shard's snapshots, measured at `at`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Snapshots {
    /// The bytes its snapshots and holds take on disk.
    pub bytes: u64,
    /// The snapshots it holds: the entries of its `snapshots/`.
    pub count: u64,
    /// When they were measured.
    pub at: Instant,
}

/// A shard as a home is chosen among them: its data directory, whether it has room, how used
/// its filesystem is (none where unmeasured), and its snapshots' bytes and count.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ShardReading {
    pub dir: PathBuf,
    pub room: bool,
    pub used_ppm: Option<u64>,
    pub snapshots: u64,
    pub count: u64,
}

/// The homes of the templates being decoded, and each shard's snapshot bytes as last measured.
#[derive(Debug)]
pub(crate) struct TemplateHomes {
    homing: Mutex<AHashMap<String, (PathBuf, Instant)>>,
    measured: Mutex<AHashMap<PathBuf, Snapshots>>,
    /// The shards that closures were given, kept [`HOMING_FOR`] from their last use: the rounds of
    /// a handoff come one after another, and its restore after them.
    closures: Mutex<AHashMap<ArtifactId, (PathBuf, Instant)>>,
    /// How old a measurement grows before it is made again: one sweep interval.
    keep: Duration,
}

impl TemplateHomes {
    /// Homes whose snapshot readings are made again once they are `keep` old.
    pub(crate) fn new(keep: Duration) -> Self {
        TemplateHomes {
            homing: Mutex::new(AHashMap::new()),
            measured: Mutex::new(AHashMap::new()),
            closures: Mutex::new(AHashMap::new()),
            keep,
        }
    }

    /// The home of the image `disk` among the data directories `dirs`: its kept homing, else
    /// the [`lightest`] shard, which it is then homed in. `room` answers whether a directory's
    /// filesystem has room, and how used it is. Snapshot bytes are measured outside the homing
    /// lock: a directory walk under it would hold every registration behind it.
    pub(crate) fn home(
        &self,
        disk: &str,
        dirs: &[PathBuf],
        room: &dyn Fn(&Path) -> (bool, Option<u64>),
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
            .map(|dir| {
                let (has_room, used_ppm) = room(dir);
                let snapshots = self.snapshots(dir);
                ShardReading {
                    dir: dir.clone(),
                    room: has_room,
                    used_ppm,
                    snapshots: snapshots.bytes,
                    count: snapshots.count,
                }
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

    /// The shard that the closure of `artifact` was given, where it was.
    fn closure(&self, artifact: &ArtifactId) -> Option<PathBuf> {
        let now = Instant::now();
        let mut closures = self.closures.lock();
        closures.retain(|_, (_, used)| now.saturating_duration_since(*used) < HOMING_FOR);
        let (home, used) = closures.get_mut(artifact)?;
        *used = now;
        Some(home.clone())
    }

    /// Gives the closure of `artifact` the shard `home`, unless another caller gave it one
    /// meanwhile; answers its shard.
    fn give(&self, artifact: ArtifactId, home: PathBuf) -> PathBuf {
        let mut closures = self.closures.lock();
        let (home, _) = (closures.entry(artifact)).or_insert_with(|| (home, Instant::now()));
        home.clone()
    }

    fn kept(&self, disk: &str, now: Instant) -> Option<PathBuf> {
        self.homing
            .lock()
            .get(disk)
            .filter(|(_, at)| now.saturating_duration_since(*at) < HOMING_FOR)
            .map(|(home, _)| home.clone())
    }

    /// Measures the snapshots of those of `dirs` that are due. The background does it, so that no
    /// registration walks a directory. A node of one shard has nothing to choose.
    pub(crate) fn measure(&self, dirs: &[PathBuf]) {
        if dirs.len() < 2 {
            return;
        }
        let now = Instant::now();
        for dir in dirs {
            let is_fresh = (self.measured.lock().get(dir))
                .is_some_and(|kept| now.saturating_duration_since(kept.at) < self.keep);
            if !is_fresh {
                let measured = measure(dir);
                self.measured.lock().insert(dir.clone(), measured);
            }
        }
    }

    /// The snapshots of `dir` as last measured; one not measured yet is measured now.
    fn snapshots(&self, dir: &Path) -> Snapshots {
        if let Some(kept) = self.measured.lock().get(dir) {
            return *kept;
        }
        let measured = measure(dir);
        self.measured.lock().insert(dir.to_path_buf(), measured);
        measured
    }
}

impl<D: Driver + 'static> Core<D> {
    /// The data directory that the image of `document` is decoded in: the one that holds it, else
    /// the home it is given.
    pub(crate) fn image_home(&self, document: &DiskChainDocument) -> PathBuf {
        let name = chain_documents::decoded_name(document.assembly_digest().as_bytes());
        self.home_of(&name, document.virtual_size)
    }

    /// [`Core::image_home`] of the decoded image `name` of `size` bytes.
    pub(crate) fn home_of(&self, name: &str, size: u64) -> PathBuf {
        let shards = self.settings.shard_dirs();
        match held_in(&shards, name, size) {
            Some(held) => held.to_path_buf(),
            None => self.homes.home(name, &shards, &self.shard_room()),
        }
    }

    /// Whether the filesystem of a data directory has room, and how used it is.
    fn shard_room(&self) -> impl Fn(&Path) -> (bool, Option<u64>) + use<D> {
        let room = crate::flat::DiskRoom::new(
            std::sync::Arc::clone(&self.disk_readings) as _,
            self.settings.disk_pressure_ppm.1,
        );
        move |dir| (room.has_room(dir), room.used_ppm(dir))
    }

    /// The data directory that `path` lies in, else the first.
    pub(crate) fn data_dir_of(&self, path: &Path) -> &Path {
        (self.shards.of_path(path))
            .and_then(|root| self.shards.data_dir_of(root))
            .unwrap_or(&self.settings.data_dir)
    }

    /// The directory that the closure fetched of the checkpoint `artifact` is laid out in, and that
    /// whatever a handoff's rounds bring ahead of it stands beside: where it stands already or was
    /// said to come before, else the shard of the file `beside` that a part of it lies over, else
    /// the home of the image `template` under its disks. A shard with no room is left for a home
    /// that has some, where the image is decoded once more.
    pub(crate) fn closure_directory(
        &self,
        artifact: &ArtifactId,
        template: Option<&str>,
        beside: impl FnOnce(&[PathBuf]) -> Option<PathBuf>,
    ) -> PathBuf {
        let name = format!("{FETCHED_CLOSURE}{artifact}");
        let shards = self.settings.shard_dirs();
        let directory = |shard: &Path| shard.join(SNAPSHOTS).join(&name);
        if shards.len() < 2 {
            return directory(&self.settings.data_dir);
        }
        let stands = (shards.iter())
            .map(|shard| directory(shard))
            .find(|closure| closure.exists());
        if let Some(closure) = stands {
            return closure;
        }
        if let Some(home) = self.homes.closure(artifact) {
            return directory(&home);
        }
        let room = self.shard_room();
        let beside = beside(&shards).map(|file| self.data_dir_of(&file).to_path_buf());
        let home = match beside {
            Some(shard) if room(&shard).0 => shard,
            beside => {
                let home = (self.homes).home(template.unwrap_or(&name), &shards, &room);
                beside.filter(|_| !room(&home).0).unwrap_or(home)
            }
        };
        directory(&self.homes.give(*artifact, home))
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
    let image = dir.join(DECODED).join(name);
    super::image_uses::uses(&image);
    std::fs::metadata(image).is_ok_and(|meta| meta.len() == size)
}

/// The home among `shards`: of those with room, the lowest score (its snapshot bytes plus the
/// node's mean snapshot size for each homing `arriving` at it), then the fewest homings, then
/// the highest rank for `key`. Where no shard has room, the [`least_used`].
pub(crate) fn lightest(shards: &[ShardReading], arriving: &[&Path], key: &[u8]) -> PathBuf {
    let (bytes, count) = shards.iter().fold((0u64, 0u64), |(bytes, count), shard| {
        (
            bytes.saturating_add(shard.snapshots),
            count.saturating_add(shard.count),
        )
    });
    let mean = bytes.checked_div(count).unwrap_or(0);
    shards
        .iter()
        .filter(|shard| shard.room)
        .map(|shard| {
            let coming = arriving.iter().filter(|home| **home == shard.dir).count();
            let coming = u64::try_from(coming).unwrap_or(u64::MAX);
            let score = shard.snapshots.saturating_add(coming.saturating_mul(mean));
            let rank = agentrun_chains::shards::score(&shard.dir, key);
            (score, coming, std::cmp::Reverse(rank), &shard.dir)
        })
        .min()
        .map(|(_, _, _, dir)| dir.clone())
        .unwrap_or_else(|| least_used(shards))
}

/// The shard of `shards` whose filesystem is the least used: an unmeasured one after every
/// measured one, the first of equals.
fn least_used(shards: &[ShardReading]) -> PathBuf {
    shards
        .iter()
        .enumerate()
        .min_by_key(|(at, shard)| (shard.used_ppm.unwrap_or(u64::MAX), *at))
        .map(|(_, shard)| shard.dir.clone())
        .unwrap_or_default()
}

/// The snapshots of the data directory `dir`: what its snapshots and its delta root's holds
/// take on disk, links not followed, and how many snapshots it holds.
pub(crate) fn measure(dir: &Path) -> Snapshots {
    let snapshots = dir.join(SNAPSHOTS);
    let mut bytes = walk(&snapshots);
    if let Ok(root) = agentrun_chains::DataDirectory::open(dir).and_then(|data| data.delta_root()) {
        bytes = bytes.saturating_add(walk(&root.holds()));
    }
    let count = std::fs::read_dir(&snapshots).map_or(0, |entries| {
        entries
            .flatten()
            .filter(|entry| entry.file_name() != agentrun_chains::BOOT_FILE)
            .count()
    });
    Snapshots {
        bytes,
        count: u64::try_from(count).unwrap_or(u64::MAX),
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
