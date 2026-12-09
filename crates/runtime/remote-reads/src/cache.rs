//! The sparse cache: chunks a node fetched before, each with its CRC32C record.
//!
//! One directory per object name with three files: `data` (each chunk at its offset), `records`
//! (8 bytes per chunk) and `lock`. A chunk is present when its record is valid. The writer writes
//! the data, then the records, in pieces of at most 256 KiB: a crash between them leaves an absent
//! chunk. Nothing in the cache is synced. Many processes share the directory: an open entry holds a
//! shared `flock` on `lock` (tried without waiting: finding it held exclusively is a miss) and
//! stamps its modification time at open and at close, which is the order eviction follows. Each
//! reader of a process holds the entries it reads ([`ChunkStore::hold`]) until it lets them go; the
//! last to let one go closes it. The evictor ([`evict_oldest`], callable from any process) takes
//! only exclusive locks it gets without waiting, renames the entry to a tombstone and then removes
//! it, so an opener that raced it finds nothing rather than half an entry.

use std::fmt;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io;
use std::ops::Range;
use std::os::unix::fs::{FileExt, MetadataExt};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime};

use agentrun_artifact_format::{CHUNK_RECORD_BYTES, ChunkRecord, ObjectName};
use agentrun_singleflight::FlightGroup;
use ahash::AHashMap;
use bytes::Bytes;
use parking_lot::Mutex;

use crate::object::{CHUNK, ObjectRef};

/// The largest piece one cache write writes.
pub const WRITE_PIECE: usize = 256 << 10;
/// How long an absent entry is remembered.
pub const ABSENT_MEMORY: Duration = Duration::from_millis(500);
/// Opens tried before a miss.
const OPEN_TRIES: usize = 3;
/// The prefix of an entry being evicted.
const TOMBSTONE: &str = ".evicting-";

/// Chunks a node keeps, each checked by its record. Every failure is a counted miss to the
/// caller: no read fails because the cache did.
pub trait ChunkStore: Send + Sync + fmt::Debug {
    /// The records of chunks `range` of `object`; all absent when the object has no entry.
    fn records(&self, object: &ObjectRef, range: Range<u64>) -> io::Result<Vec<ChunkRecord>>;

    /// Reads cached bytes at `offset` of `object`.
    fn read(&self, object: &ObjectRef, offset: u64, buf: &mut [u8]) -> io::Result<()>;

    /// Writes a run from chunk `first`: its data, then its records.
    fn write_run(&self, object: &ObjectRef, first: u64, run: &[Bytes]) -> io::Result<()>;

    /// Clears the records of chunks `range`.
    fn clear(&self, object: &ObjectRef, range: Range<u64>) -> io::Result<()>;

    /// A reader of `name` holds its entry until it lets it go.
    fn hold(&self, _name: &ObjectName) {}

    /// A reader of `name` lets its entry go: the last one closes it, so an evictor may take it.
    fn let_go(&self, _name: &ObjectName) {}
}

/// The records of a run's chunks: CRC32C of each, or `FMTC` for a self-checked format.
pub fn run_records(object: &ObjectRef, run: &[Bytes]) -> Vec<u8> {
    let total: usize = run.iter().map(Bytes::len).sum();
    let chunks = (total as u64).div_ceil(CHUNK) as usize;
    let mut out = Vec::with_capacity(chunks * CHUNK_RECORD_BYTES);
    if object.self_checked {
        for _ in 0..chunks {
            out.extend_from_slice(&ChunkRecord::FormatChecked.encode());
        }
        return out;
    }
    let mut crc = 0u32;
    let mut in_chunk = 0usize;
    let chunk = CHUNK as usize;
    for segment in run {
        let mut rest: &[u8] = segment;
        while !rest.is_empty() {
            let take = (chunk - in_chunk).min(rest.len());
            crc = crc32c::crc32c_append(crc, &rest[..take]);
            in_chunk += take;
            rest = &rest[take..];
            if in_chunk == chunk {
                out.extend_from_slice(&ChunkRecord::Checked { crc }.encode());
                crc = 0;
                in_chunk = 0;
            }
        }
    }
    if in_chunk > 0 {
        out.extend_from_slice(&ChunkRecord::Checked { crc }.encode());
    }
    out
}

struct Entry {
    dir: PathBuf,
    data: File,
    records: File,
    lock: File,
}

impl fmt::Debug for Entry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Entry").field("dir", &self.dir).finish()
    }
}

#[derive(Debug)]
enum Slot {
    Open(Arc<Entry>),
    Absent(Instant),
}

/// What one open of an entry answers every reader that waited for it.
type Opened = Result<Option<Arc<Entry>>, io::ErrorKind>;

/// The counts a cache keeps.
#[derive(Debug, Default)]
pub struct CacheCounters {
    /// Opens that found the entry held exclusively (an eviction).
    pub held_exclusively: AtomicU64,
    /// Entries evicted.
    pub evicted: AtomicU64,
}

/// The sparse cache over one directory, shared by every broker of a process.
#[derive(Debug)]
pub struct SparseCache {
    root: PathBuf,
    entries: Mutex<AHashMap<ObjectName, Slot>>,
    /// Concurrent first readers of one entry open it once.
    opening: FlightGroup<(ObjectName, bool), Opened>,
    /// The readers holding each entry: the last to let one go closes it.
    holders: Mutex<AHashMap<ObjectName, usize>>,
    counters: CacheCounters,
}

fn would_block(error: TryLockError) -> io::Error {
    match error {
        TryLockError::WouldBlock => io::Error::from(io::ErrorKind::WouldBlock),
        TryLockError::Error(error) => error,
    }
}

impl SparseCache {
    /// A cache over `root`, made if absent; tombstones an earlier process left are removed.
    pub fn new(root: &Path) -> io::Result<Self> {
        fs::create_dir_all(root)?;
        let cache = SparseCache {
            root: root.to_path_buf(),
            entries: Mutex::new(AHashMap::new()),
            opening: FlightGroup::new(),
            holders: Mutex::new(AHashMap::new()),
            counters: CacheCounters::default(),
        };
        cache.sweep_tombstones()?;
        Ok(cache)
    }

    /// The cache's counts.
    pub fn counters(&self) -> &CacheCounters {
        &self.counters
    }

    /// The directory of `name`'s entry.
    pub fn entry_dir(&self, name: &ObjectName) -> PathBuf {
        self.root.join(name.to_string())
    }

    fn entry(&self, name: &ObjectName, create: bool) -> io::Result<Option<Arc<Entry>>> {
        {
            let entries = self.entries.lock();
            match entries.get(name) {
                Some(Slot::Open(entry)) => return Ok(Some(Arc::clone(entry))),
                Some(Slot::Absent(at)) if !create && at.elapsed() < ABSENT_MEMORY => {
                    return Ok(None);
                }
                _ => {}
            }
        }
        self.opening
            .run_blocking((*name, create), || {
                self.open_entry(name, create).map_err(|e| e.kind())
            })
            .map_err(io::Error::from)
    }

    fn open_entry(&self, name: &ObjectName, create: bool) -> io::Result<Option<Arc<Entry>>> {
        let dir = self.entry_dir(name);
        let mut last = None;
        for _ in 0..OPEN_TRIES {
            match self.open(&dir, create) {
                Ok(Some(entry)) => {
                    let entry = Arc::new(entry);
                    let mut entries = self.entries.lock();
                    // Another opener of this process may have won: keep one descriptor set.
                    if let Some(Slot::Open(existing)) = entries.get(name) {
                        return Ok(Some(Arc::clone(existing)));
                    }
                    entries.insert(*name, Slot::Open(Arc::clone(&entry)));
                    return Ok(Some(entry));
                }
                Ok(None) => {
                    self.entries
                        .lock()
                        .insert(*name, Slot::Absent(Instant::now()));
                    return Ok(None);
                }
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    // Held exclusively: being evicted. A miss, not a wait.
                    self.counters
                        .held_exclusively
                        .fetch_add(1, Ordering::Relaxed);
                    return Ok(None);
                }
                Err(error) => last = Some(error),
            }
        }
        Err(last.unwrap_or_else(|| io::Error::other("the entry cannot be opened")))
    }

    fn open(&self, dir: &Path, create: bool) -> io::Result<Option<Entry>> {
        if create {
            fs::create_dir_all(dir)?;
        } else if !dir.is_dir() {
            return Ok(None);
        }
        let lock_path = dir.join("lock");
        let lock = match OpenOptions::new()
            .read(true)
            .write(true)
            .create(create)
            .truncate(false)
            .open(&lock_path)
        {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound && !create => return Ok(None),
            Err(error) => return Err(error),
        };
        lock.try_lock_shared().map_err(would_block)?;
        // The evictor may have renamed the entry between our open and our lock.
        let locked = lock.metadata()?;
        match fs::metadata(&lock_path) {
            Ok(current) if current.ino() == locked.ino() && current.dev() == locked.dev() => {}
            Ok(_) | Err(_) => return Err(io::Error::other("the entry moved while it was locked")),
        }
        let open = |name: &str| {
            OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .open(dir.join(name))
        };
        let data = open("data")?;
        let records = open("records")?;
        let _ = lock.set_modified(SystemTime::now());
        Ok(Some(Entry {
            dir: dir.to_path_buf(),
            data,
            records,
            lock,
        }))
    }

    /// Closes `name`'s entry: its descriptors go and its time is stamped.
    pub fn close(&self, name: &ObjectName) {
        let slot = self.entries.lock().remove(name);
        if let Some(Slot::Open(entry)) = slot {
            let _ = entry.lock.set_modified(SystemTime::now());
        }
    }

    /// Evicts `name`'s entry if no process holds it: an exclusive lock taken without waiting, a
    /// rename to a tombstone, then the removal. Answers whether it was evicted.
    pub fn evict(&self, name: &ObjectName) -> io::Result<bool> {
        if matches!(self.entries.lock().get(name), Some(Slot::Open(_))) {
            return Ok(false);
        }
        let evicted = matches!(
            evict_entry(&self.root, &name.to_string())?,
            Evicted::Removed(_)
        );
        if evicted {
            self.entries.lock().remove(name);
            self.counters.evicted.fetch_add(1, Ordering::Relaxed);
        }
        Ok(evicted)
    }

    /// Removes tombstones an interrupted eviction left.
    pub fn sweep_tombstones(&self) -> io::Result<usize> {
        let mut removed = 0;
        for entry in fs::read_dir(&self.root)? {
            let entry = entry?;
            if entry.file_name().to_string_lossy().starts_with(TOMBSTONE) {
                fs::remove_dir_all(entry.path())?;
                removed += 1;
            }
        }
        Ok(removed)
    }
}

/// What an eviction of one entry did.
#[derive(Debug, PartialEq, Eq)]
enum Evicted {
    /// It was removed, freeing these bytes on disk.
    Removed(u64),
    /// A reader holds it.
    InUse,
    /// It was not there.
    Gone,
}

/// The bytes the files of `dir` occupy on disk: their allocated blocks, since a data file is
/// sparse.
fn allocated_bytes(dir: &Path) -> u64 {
    fs::read_dir(dir)
        .map(|listing| {
            listing
                .flatten()
                .filter_map(|entry| entry.metadata().ok())
                .map(|meta| meta.blocks().saturating_mul(512))
                .sum()
        })
        .unwrap_or(0)
}

/// Evicts the entry `name` under `root` unless a reader holds it: its lock taken exclusively
/// without waiting, the entry renamed to a tombstone, then removed.
fn evict_entry(root: &Path, name: &str) -> io::Result<Evicted> {
    let dir = root.join(name);
    let lock = match File::open(dir.join("lock")) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Evicted::Gone),
        Err(error) => return Err(error),
    };
    match lock.try_lock() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => return Ok(Evicted::InUse),
        Err(TryLockError::Error(error)) => return Err(error),
    }
    let bytes = allocated_bytes(&dir);
    let tombstone = root.join(format!(
        "{TOMBSTONE}{name}-{}",
        SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos())
    ));
    fs::rename(&dir, &tombstone)?;
    drop(lock);
    fs::remove_dir_all(&tombstone)?;
    Ok(Evicted::Removed(bytes))
}

/// What a pass of [`evict_oldest`] did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EvictionReport {
    /// The entries removed, tombstones an interrupted eviction left among them.
    pub evicted: u64,
    /// The bytes on disk they freed.
    pub evicted_bytes: u64,
    /// The entries a reader held, which the pass left.
    pub in_use: u64,
}

/// Evicts the entries of the sparse cache at `root` least recently used first (by the time an
/// open or a close stamped on each entry's lock) until `wanted` bytes on disk are freed. An entry
/// a reader holds is left however old it is; tombstones an interrupted eviction left go first.
/// Callable from any process: it reads only the directory and coordinates through the locks.
pub fn evict_oldest(root: &Path, wanted: u64) -> io::Result<EvictionReport> {
    let mut report = EvictionReport::default();
    let listing = match fs::read_dir(root) {
        Ok(listing) => listing,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(report),
        Err(error) => return Err(error),
    };
    let mut candidates = Vec::new();
    for entry in listing.flatten() {
        if !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with(TOMBSTONE) {
            let bytes = allocated_bytes(&entry.path());
            if fs::remove_dir_all(entry.path()).is_ok() {
                report.evicted += 1;
                report.evicted_bytes = report.evicted_bytes.saturating_add(bytes);
            }
            continue;
        }
        let used = fs::metadata(entry.path().join("lock"))
            .and_then(|meta| meta.modified())
            .unwrap_or(SystemTime::UNIX_EPOCH);
        candidates.push((used, name));
    }
    // Least recently stamped first.
    candidates.sort();
    for (_, name) in candidates {
        if report.evicted_bytes >= wanted {
            break;
        }
        match evict_entry(root, &name)? {
            Evicted::Removed(bytes) => {
                report.evicted += 1;
                report.evicted_bytes = report.evicted_bytes.saturating_add(bytes);
            }
            Evicted::InUse => report.in_use += 1,
            Evicted::Gone => {}
        }
    }
    Ok(report)
}

impl ChunkStore for SparseCache {
    fn records(&self, object: &ObjectRef, range: Range<u64>) -> io::Result<Vec<ChunkRecord>> {
        let count = (range.end.saturating_sub(range.start)) as usize;
        let Some(entry) = self.entry(&object.name, false)? else {
            return Ok(vec![ChunkRecord::Absent; count]);
        };
        let mut raw = vec![0u8; count * CHUNK_RECORD_BYTES];
        let offset = range.start * CHUNK_RECORD_BYTES as u64;
        let mut filled = 0;
        while filled < raw.len() {
            let n = entry
                .records
                .read_at(&mut raw[filled..], offset + filled as u64)?;
            if n == 0 {
                // Past the records file's end: absent.
                break;
            }
            filled += n;
        }
        Ok(raw
            .chunks_exact(CHUNK_RECORD_BYTES)
            .map(|bytes| {
                let mut record = [0u8; CHUNK_RECORD_BYTES];
                record.copy_from_slice(bytes);
                // A record of an unknown kind is not a valid record: the chunk is absent.
                ChunkRecord::decode(&record).unwrap_or(ChunkRecord::Absent)
            })
            .collect())
    }

    fn read(&self, object: &ObjectRef, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        let Some(entry) = self.entry(&object.name, false)? else {
            return Err(io::Error::from(io::ErrorKind::NotFound));
        };
        entry.data.read_exact_at(buf, offset)
    }

    fn write_run(&self, object: &ObjectRef, first: u64, run: &[Bytes]) -> io::Result<()> {
        let Some(entry) = self.entry(&object.name, true)? else {
            return Err(io::Error::from(io::ErrorKind::WouldBlock));
        };
        let mut offset = first * CHUNK;
        for segment in run {
            for piece in segment.chunks(WRITE_PIECE) {
                entry.data.write_all_at(piece, offset)?;
                offset += piece.len() as u64;
            }
        }
        let records = run_records(object, run);
        let mut at = first * CHUNK_RECORD_BYTES as u64;
        for piece in records.chunks(WRITE_PIECE) {
            entry.records.write_all_at(piece, at)?;
            at += piece.len() as u64;
        }
        Ok(())
    }

    fn clear(&self, object: &ObjectRef, range: Range<u64>) -> io::Result<()> {
        let Some(entry) = self.entry(&object.name, false)? else {
            return Ok(());
        };
        let zeros =
            vec![0u8; (range.end.saturating_sub(range.start)) as usize * CHUNK_RECORD_BYTES];
        entry
            .records
            .write_all_at(&zeros, range.start * CHUNK_RECORD_BYTES as u64)
    }

    fn hold(&self, name: &ObjectName) {
        *self.holders.lock().entry(*name).or_insert(0) += 1;
    }

    fn let_go(&self, name: &ObjectName) {
        let mut holders = self.holders.lock();
        let last = match holders.get_mut(name) {
            Some(count) if *count > 1 => {
                *count -= 1;
                false
            }
            Some(_) => {
                holders.remove(name);
                true
            }
            None => false,
        };
        // Closed under the holders' lock: a reader holding the entry in between keeps it open.
        if last {
            self.close(name);
        }
    }
}

#[cfg(test)]
#[path = "cache.test.rs"]
mod tests;
