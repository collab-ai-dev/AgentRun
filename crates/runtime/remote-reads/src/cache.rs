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
//! it, so an opener that raced it finds nothing rather than half an entry. An object that a fill
//! brought whole into a store is kept once: its entry goes ([`ChunkStore::supersede`]).

use std::fmt;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, IoSlice, Seek, SeekFrom};
use std::ops::Range;
use std::os::unix::fs::{FileExt, MetadataExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock, PoisonError, RwLock};
use std::time::{Duration, Instant, SystemTime};

use agentrun_artifact_format::{CHUNK_RECORD_BYTES, ChunkRecord, ObjectName};
use agentrun_singleflight::FlightGroup;
use ahash::AHashMap;
use bytes::Bytes;
use parking_lot::Mutex;

use crate::object::{CHUNK, ObjectRef};

/// The largest piece one cache write writes.
pub const WRITE_PIECE: usize = 256 << 10;
/// The most pieces one write gathers.
const MOST_SLICES: usize = 256;
/// How long an absent entry is remembered.
pub const ABSENT_MEMORY: Duration = Duration::from_millis(500);
/// Opens tried before a miss.
const OPEN_TRIES: usize = 3;
/// How old an entry with no lock is before it counts as left: a younger one may be in the making.
const UNLOCKED_AGE: Duration = Duration::from_secs(600);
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

    /// Lets go of chunks `spans` of `object`, which nobody asked to keep: their records are
    /// cleared, and the disk has their space back where no reader holds the entry.
    fn forget(&self, _object: &ObjectRef, _spans: &[Range<u64>]) -> io::Result<Forgotten> {
        Ok(Forgotten::default())
    }

    /// Clears the records of chunks `range`.
    fn clear(&self, object: &ObjectRef, range: Range<u64>) -> io::Result<()>;

    /// Whether every chunk of `range` of a self-checked `object` is known present in an entry
    /// open now: no record is read and nothing is counted. A store that keeps no such knowledge
    /// answers `false`, and its records are read.
    fn known_present(&self, object: &ObjectRef, range: Range<u64>) -> bool {
        let _ = (object, range);
        false
    }

    /// Fills `buf` from `offset` of a self-checked `object` whose every chunk it covers is known
    /// present in an entry open now: one lookup, one read, no record. `false` where a chunk is
    /// not known present; the read may wait on the disk.
    fn read_known(&self, object: &ObjectRef, offset: u64, buf: &mut [u8]) -> io::Result<bool> {
        let _ = (object, offset, buf);
        Ok(false)
    }

    /// [`ChunkStore::read_known`] from a thread that may not wait: `false` also where the read
    /// would wait on the disk.
    fn read_known_now(&self, object: &ObjectRef, offset: u64, buf: &mut [u8]) -> io::Result<bool> {
        let _ = (object, offset, buf);
        Ok(false)
    }

    /// The records of chunks `range` of `object` from an entry open now, read without waiting,
    /// all absent where the store found no entry within the last 500 ms: `None` where it cannot
    /// tell without opening the entry, or where the read would wait. Opens nothing.
    fn records_now(
        &self,
        object: &ObjectRef,
        range: Range<u64>,
    ) -> io::Result<Option<Vec<ChunkRecord>>> {
        let _ = (object, range);
        Ok(None)
    }

    /// Reads cached bytes at `offset` of `object` from an entry open now, without waiting:
    /// `false` where the entry is not open or the read would wait. Opens nothing.
    fn read_now(&self, object: &ObjectRef, offset: u64, buf: &mut [u8]) -> io::Result<bool> {
        let _ = (object, offset, buf);
        Ok(false)
    }

    /// Copies `object`'s whole entry into `to` from its start, in the kernel, where every chunk
    /// of it is present, and checks each chunk of the copy against its record (a self-checked
    /// object's carry none). A store that keeps no entry it can copy answers `NotWhole`, having
    /// written nothing; an error may come after some bytes were written.
    fn copy_whole(&self, object: &ObjectRef, to: &File) -> io::Result<WholeCopy> {
        let _ = (object, to);
        Ok(WholeCopy::NotWhole)
    }

    /// A reader of `name` holds its entry until it lets it go.
    fn hold(&self, _name: &ObjectName) {}

    /// A reader of `name` lets its entry go: the last one closes it, so an evictor may take it.
    fn let_go(&self, _name: &ObjectName) {}

    /// The node keeps `name` whole in a store that every read asks first: its entry is closed
    /// and removed, also where readers hold it. Answers whether none is left; `false` where a
    /// read runs on it now, or another process has it open.
    fn supersede(&self, _name: &ObjectName) -> io::Result<bool> {
        Ok(true)
    }
}

/// What [`ChunkStore::forget`] let go of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Forgotten {
    /// The chunks that were there.
    pub chunks: u64,
    /// The bytes that the disk has back.
    pub bytes: u64,
}

/// What a whole entry's copy did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WholeCopy {
    /// The entry lacks a chunk, or there is none: nothing was copied.
    NotWhole,
    /// Every byte was copied and each chunk of the copy matched its record.
    Copied,
    /// These chunks of the copy, every one that failed its record, in order: the caller clears
    /// them and reads again.
    Failed { chunks: Vec<u64> },
}

/// The bytes a check of a copy reads back at a time.
const CHECK_PIECE: usize = 1 << 20;

/// Checks each chunk of `size` bytes of `copy` against `records`, every one of them: a copy
/// with several bad chunks is cleared of them all at once.
fn check_copy(copy: &File, size: u64, records: &[ChunkRecord]) -> io::Result<WholeCopy> {
    if records
        .iter()
        .all(|record| *record == ChunkRecord::FormatChecked)
    {
        return Ok(WholeCopy::Copied);
    }
    let mut buf = vec![0u8; CHECK_PIECE];
    let mut failed = Vec::new();
    let mut at = 0u64;
    while at < size {
        let want = (size - at).min(CHECK_PIECE as u64) as usize;
        let piece = buf.get_mut(..want).unwrap_or_default();
        copy.read_exact_at(piece, at)?;
        for (n, chunk) in piece.chunks(CHUNK as usize).enumerate() {
            let index = at / CHUNK + n as u64;
            match records.get(index as usize) {
                Some(ChunkRecord::FormatChecked) => {}
                Some(ChunkRecord::Checked { crc })
                    if agentrun_artifact_format::crc32c(chunk) == *crc => {}
                _ => failed.push(index),
            }
        }
        at += want as u64;
    }
    if failed.is_empty() {
        Ok(WholeCopy::Copied)
    } else {
        Ok(WholeCopy::Failed { chunks: failed })
    }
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
            crc = agentrun_artifact_format::crc32c_append(crc, &rest[..take]);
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
    /// One bit per chunk of a self-checked object known present: set once its records are
    /// written or read, cleared before they are cleared. Sized at its first use from the
    /// object's chunks.
    present: OnceLock<Presence>,
    /// The entry's writers take turns a piece at a time, as the kernel's inode lock has them,
    /// sleeping rather than spinning on it; a demand write gets in between two pieces of a
    /// fill's run.
    turn: Mutex<()>,
}

/// The chunks of one open entry this process knows are present, a bit a chunk (8 KiB per GiB
/// of the object), sized once: checked, set and cleared a word at a time with no lock.
struct Presence {
    words: Box<[AtomicU64]>,
    /// The times chunks were cleared. Held by who sets bits and who clears them: what someone read
    /// from the records before a clear is no news after it.
    clears: Mutex<u64>,
}

impl Presence {
    fn new(chunks: u64) -> Self {
        Presence {
            words: (0..chunks.div_ceil(64))
                .map(|_| AtomicU64::new(0))
                .collect(),
            clears: Mutex::new(0),
        }
    }

    /// The clears until now: taken before the records are read or written, and told to
    /// [`Presence::set`].
    fn clears(&self) -> u64 {
        *self.clears.lock()
    }

    /// Each word `range` touches, and the bits of it the range covers; nothing past the bits.
    fn masks(&self, range: &Range<u64>) -> impl Iterator<Item = (Option<&AtomicU64>, u64)> {
        let (first, end) = (range.start, range.end.max(range.start));
        (first / 64..end.div_ceil(64)).map(move |word| {
            let low = first.max(word * 64) - word * 64;
            let high = end.min(word * 64 + 64) - word * 64;
            let mask = if high - low == 64 {
                u64::MAX
            } else {
                ((1u64 << (high - low)) - 1) << low
            };
            (
                usize::try_from(word).ok().and_then(|at| self.words.get(at)),
                mask,
            )
        })
    }

    /// Notes `range` present, unless chunks were cleared since `seen`.
    fn set(&self, range: &Range<u64>, seen: u64) {
        let clears = self.clears.lock();
        if *clears != seen {
            return;
        }
        for (bits, mask) in self.masks(range) {
            if let Some(bits) = bits {
                bits.fetch_or(mask, Ordering::Release);
            }
        }
    }

    fn clear(&self, range: &Range<u64>) {
        let mut clears = self.clears.lock();
        *clears += 1;
        for (bits, mask) in self.masks(range) {
            if let Some(bits) = bits {
                bits.fetch_and(!mask, Ordering::Release);
            }
        }
    }

    /// Whether every chunk of `range` is known; `false` for no chunk.
    fn all(&self, range: &Range<u64>) -> bool {
        range.start < range.end
            && self.masks(range).all(|(bits, mask)| {
                bits.is_some_and(|bits| bits.load(Ordering::Acquire) & mask == mask)
            })
    }
}

impl Entry {
    /// What this process knows present of `object`'s chunks.
    fn known(&self, object: &ObjectRef) -> &Presence {
        self.present.get_or_init(|| Presence::new(object.chunks()))
    }

    /// The records of chunks `range`, read without waiting where `now`: `None` where it would
    /// wait. A self-checked object's present chunks are known present after.
    fn records(
        &self,
        object: &ObjectRef,
        range: Range<u64>,
        now: bool,
    ) -> io::Result<Option<Vec<ChunkRecord>>> {
        let count = (range.end.saturating_sub(range.start)) as usize;
        let mut raw = vec![0u8; count * CHUNK_RECORD_BYTES];
        let offset = range.start * CHUNK_RECORD_BYTES as u64;
        let known = object.self_checked.then(|| self.known(object));
        let seen = known.map_or(0, Presence::clears);
        if now {
            // Past the records file's end: absent.
            if pread_up_to_now(&self.records, offset, &mut raw)?.is_none() {
                return Ok(None);
            }
        } else {
            let mut filled = 0;
            while filled < raw.len() {
                let n = self
                    .records
                    .read_at(&mut raw[filled..], offset + filled as u64)?;
                if n == 0 {
                    // Past the records file's end: absent.
                    break;
                }
                filled += n;
            }
        }
        let records: Vec<ChunkRecord> = raw
            .chunks_exact(CHUNK_RECORD_BYTES)
            .map(|bytes| {
                let mut record = [0u8; CHUNK_RECORD_BYTES];
                record.copy_from_slice(bytes);
                // A record of an unknown kind is not a valid record: the chunk is absent.
                ChunkRecord::decode(&record).unwrap_or(ChunkRecord::Absent)
            })
            .collect();
        if let Some(known) = known {
            let mut chunk = range.start;
            for present in records.chunk_by(|a, b| a.is_present() == b.is_present()) {
                let end = chunk + present.len() as u64;
                if present.first().is_some_and(ChunkRecord::is_present) {
                    known.set(&(chunk..end), seen);
                }
                chunk = end;
            }
        }
        Ok(Some(records))
    }

    /// Reads a self-checked `object`'s bytes at `offset` whose chunks are all known present,
    /// without waiting where `now`: `false` where one is not known, or where the read would wait.
    fn read_known(
        &self,
        object: &ObjectRef,
        offset: u64,
        buf: &mut [u8],
        now: bool,
    ) -> io::Result<bool> {
        let span = object.chunk_span(offset, buf.len() as u64);
        if !object.self_checked || !self.known(object).all(&span) {
            return Ok(false);
        }
        if now {
            return pread_now(&self.data, offset, buf);
        }
        self.data.read_exact_at(buf, offset)?;
        Ok(true)
    }
}

/// Fills `buf` from `offset` of `file` without waiting on the disk: `false` where it would. A
/// platform with no such read reads plainly: none of its threads serves a guest's device.
fn pread_now(file: &File, offset: u64, buf: &mut [u8]) -> io::Result<bool> {
    #[cfg(target_os = "linux")]
    {
        crate::nowait::read_exact_nowait(file, offset, buf)
    }
    #[cfg(not(target_os = "linux"))]
    {
        file.read_exact_at(buf, offset).map(|()| true)
    }
}

/// Reads up to `buf.len()` bytes from `offset` of `file` without waiting, as [`pread_now`]
/// does: the bytes read, or `None` where it would wait.
fn pread_up_to_now(file: &File, offset: u64, buf: &mut [u8]) -> io::Result<Option<usize>> {
    #[cfg(target_os = "linux")]
    {
        crate::nowait::read_up_to_nowait(file, offset, buf)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let mut filled = 0;
        while filled < buf.len() {
            let read = file.read_at(&mut buf[filled..], offset + filled as u64)?;
            if read == 0 {
                break;
            }
            filled += read;
        }
        Ok(Some(filled))
    }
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
    /// Entries opened.
    pub opened: AtomicU64,
    /// Opens that found the entry held exclusively (an eviction).
    pub held_exclusively: AtomicU64,
    /// Entries evicted.
    pub evicted: AtomicU64,
}

/// The sparse cache over one directory, shared by every broker of a process.
#[derive(Debug)]
pub struct SparseCache {
    root: PathBuf,
    /// Every read takes it shared; only an open, a close or an eviction writes.
    entries: RwLock<AHashMap<ObjectName, Slot>>,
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
    /// A cache over `root`, made if absent; tombstones an earlier process left are removed. Neither
    /// is a condition: every write tries again to make what is not there, and until one can, every
    /// chunk is absent. A process without its cache for good would ask the origin for each byte
    /// again and again.
    pub fn new(root: &Path) -> Self {
        if let Err(error) = fs::create_dir_all(root) {
            tracing::warn!(
                dir = %root.display(),
                %error,
                "the sparse chunk cache has no directory yet: every read that misses fetches"
            );
        }
        let cache = SparseCache {
            root: root.to_path_buf(),
            entries: RwLock::new(AHashMap::new()),
            opening: FlightGroup::new(),
            holders: Mutex::new(AHashMap::new()),
            counters: CacheCounters::default(),
        };
        cache.sweep_tombstones();
        cache
    }

    /// The cache's counts.
    pub fn counters(&self) -> &CacheCounters {
        &self.counters
    }

    /// The directory of `name`'s entry.
    pub fn entry_dir(&self, name: &ObjectName) -> PathBuf {
        self.root.join(name.to_string())
    }

    fn read_entries(&self) -> std::sync::RwLockReadGuard<'_, AHashMap<ObjectName, Slot>> {
        self.entries.read().unwrap_or_else(PoisonError::into_inner)
    }

    fn write_entries(&self) -> std::sync::RwLockWriteGuard<'_, AHashMap<ObjectName, Slot>> {
        self.entries.write().unwrap_or_else(PoisonError::into_inner)
    }

    /// The open entry of `name`, if one is open now: no file is touched.
    fn resident(&self, name: &ObjectName) -> Option<Arc<Entry>> {
        match self.read_entries().get(name) {
            Some(Slot::Open(entry)) => Some(Arc::clone(entry)),
            _ => None,
        }
    }

    fn entry(&self, name: &ObjectName, create: bool) -> io::Result<Option<Arc<Entry>>> {
        {
            let entries = self.read_entries();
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
                    let mut entries = self.write_entries();
                    // Another opener of this process may have won: keep one descriptor set.
                    if let Some(Slot::Open(existing)) = entries.get(name) {
                        return Ok(Some(Arc::clone(existing)));
                    }
                    entries.insert(*name, Slot::Open(Arc::clone(&entry)));
                    self.counters.opened.fetch_add(1, Ordering::Relaxed);
                    return Ok(Some(entry));
                }
                Ok(None) => {
                    let mut entries = self.write_entries();
                    // A writer may have made and opened the entry since this open looked: an
                    // absence never replaces an open entry, or its bytes would read as missing.
                    if let Some(Slot::Open(existing)) = entries.get(name) {
                        return Ok(Some(Arc::clone(existing)));
                    }
                    entries.insert(*name, Slot::Absent(Instant::now()));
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
        if !is_same_file(&lock, &lock_path)? {
            return Err(io::Error::other("the entry moved while it was locked"));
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
            present: OnceLock::new(),
            turn: Mutex::new(()),
        }))
    }

    /// Closes `name`'s entry: its descriptors go and its time is stamped.
    pub fn close(&self, name: &ObjectName) {
        let slot = self.write_entries().remove(name);
        if let Some(Slot::Open(entry)) = slot {
            let _ = entry.lock.set_modified(SystemTime::now());
        }
    }

    /// Evicts `name`'s entry if no process holds it: an exclusive lock taken without waiting, a
    /// rename to a tombstone, then the removal. Answers whether it was evicted.
    pub fn evict(&self, name: &ObjectName) -> io::Result<bool> {
        if matches!(self.read_entries().get(name), Some(Slot::Open(_))) {
            return Ok(false);
        }
        let evicted = matches!(
            evict_entry(&self.root, &name.to_string())?,
            Evicted::Removed(_)
        );
        if evicted {
            self.write_entries().remove(name);
            self.counters.evicted.fetch_add(1, Ordering::Relaxed);
        }
        Ok(evicted)
    }

    /// Removes tombstones an interrupted eviction left; answers how many it removed. One that
    /// stays is an evictor's of another process at work, or a later pass's.
    pub fn sweep_tombstones(&self) -> usize {
        let Ok(listing) = fs::read_dir(&self.root) else {
            return 0;
        };
        let mut removed = 0;
        for entry in listing.flatten() {
            if !entry.file_name().to_string_lossy().starts_with(TOMBSTONE) {
                continue;
            }
            match fs::remove_dir_all(entry.path()) {
                Ok(()) => removed += 1,
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => tracing::debug!(
                    entry = %entry.path().display(),
                    %error,
                    "an evicted entry's remains stay for a later pass"
                ),
            }
        }
        removed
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
/// without waiting, the entry renamed to a tombstone, then removed. One with no lock, left by a
/// process that ended as it made it, goes once it is older than [`UNLOCKED_AGE`].
fn evict_entry(root: &Path, name: &str) -> io::Result<Evicted> {
    evict_entry_after(root, name, || {})
}

/// [`evict_entry`], which calls `opened` between its open of the lock and its try to take it.
fn evict_entry_after(root: &Path, name: &str, opened: impl FnOnce()) -> io::Result<Evicted> {
    let dir = root.join(name);
    let lock_path = dir.join("lock");
    let lock = match File::open(&lock_path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return match fs::metadata(&dir).and_then(|meta| meta.modified()) {
                Ok(made) if made.elapsed().is_ok_and(|age| age >= UNLOCKED_AGE) => {
                    remove_entry(root, name)
                }
                Ok(_) => Ok(Evicted::InUse),
                Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Evicted::Gone),
                Err(error) => Err(error),
            };
        }
        Err(error) => return Err(error),
    };
    opened();
    match lock.try_lock() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => return Ok(Evicted::InUse),
        Err(TryLockError::Error(error)) => return Err(error),
    }
    // Another evictor may have taken the entry since the open, and a writer have made it anew: the
    // lock is then that of the entry that is gone, and says nothing of the one that is there.
    if !is_same_file(&lock, &lock_path)? {
        return Ok(Evicted::Gone);
    }
    remove_entry(root, name)
}

/// Frees what chunks `spans` of the entry `name` occupy, or the whole entry where no chunk is left
/// in it; answers the bytes freed. None where a reader holds the entry: one that read a chunk's
/// record before it was cleared would find zeros.
fn free_chunks(root: &Path, name: &str, spans: &[Range<u64>]) -> io::Result<u64> {
    let dir = root.join(name);
    let lock_path = dir.join("lock");
    let lock = match File::open(&lock_path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(0),
        Err(error) => return Err(error),
    };
    match lock.try_lock() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => return Ok(0),
        Err(TryLockError::Error(error)) => return Err(error),
    }
    if !is_same_file(&lock, &lock_path)? {
        return Ok(0);
    }
    if fs::read(dir.join("records"))?.iter().all(|byte| *byte == 0) {
        return Ok(match remove_entry(root, name)? {
            Evicted::Removed(bytes) => bytes,
            Evicted::InUse | Evicted::Gone => 0,
        });
    }
    punch_holes(&dir.join("data"), spans)
}

/// Makes holes of chunks `spans` in the file at `path`; answers the bytes its blocks shrank by.
#[cfg(target_os = "linux")]
fn punch_holes(path: &Path, spans: &[Range<u64>]) -> io::Result<u64> {
    use rustix::fs::{FallocateFlags, fallocate};
    let data = File::options().write(true).open(path)?;
    let occupied = || {
        data.metadata()
            .map(|meta| meta.blocks().saturating_mul(512))
    };
    let before = occupied()?;
    let flags = FallocateFlags::PUNCH_HOLE | FallocateFlags::KEEP_SIZE;
    for span in spans {
        let (start, length) = (span.start * CHUNK, (span.end - span.start) * CHUNK);
        match fallocate(&data, flags, start, length) {
            Ok(()) => {}
            // The space goes with the entry.
            Err(rustix::io::Errno::OPNOTSUPP) => break,
            Err(error) => return Err(error.into()),
        }
    }
    Ok(before.saturating_sub(occupied()?))
}

/// No hole is made where no node runs: the space goes with the entry.
#[cfg(not(target_os = "linux"))]
fn punch_holes(_path: &Path, _spans: &[Range<u64>]) -> io::Result<u64> {
    Ok(0)
}

/// Writes `slices` to `file` at `offset`, one after another.
fn write_slices_at(file: &File, slices: &mut [IoSlice<'_>], mut offset: u64) -> io::Result<()> {
    let mut left = slices;
    while !left.is_empty() {
        match rustix::io::pwritev(file, left, offset) {
            Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
            Ok(written) => {
                offset += written as u64;
                IoSlice::advance_slices(&mut left, written);
            }
            Err(rustix::io::Errno::INTR) => {}
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
}

/// Whether `path` names the file that `open` has open.
fn is_same_file(open: &File, path: &Path) -> io::Result<bool> {
    let opened = open.metadata()?;
    match fs::metadata(path) {
        Ok(current) => Ok(current.ino() == opened.ino() && current.dev() == opened.dev()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

/// Renames the entry `name` under `root` to a tombstone of a name of its own, and removes it.
fn remove_entry(root: &Path, name: &str) -> io::Result<Evicted> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let dir = root.join(name);
    let bytes = allocated_bytes(&dir);
    let since = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
    let tombstone = root.join(format!(
        "{TOMBSTONE}{name}-{}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed),
        since.map_or(0, |time| time.as_nanos())
    ));
    match fs::rename(&dir, &tombstone) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Evicted::Gone),
        Err(error) => return Err(error),
    }
    match fs::remove_dir_all(&tombstone) {
        Ok(()) => Ok(Evicted::Removed(bytes)),
        // Another process swept it.
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Evicted::Removed(bytes)),
        Err(error) => Err(error),
    }
}

/// Reads what `file` has from `offset` on into `buf`; the rest of `buf` stays as it is.
fn read_up_to(file: &File, offset: u64, buf: &mut [u8]) -> io::Result<()> {
    let mut filled = 0;
    while filled < buf.len() {
        match file.read_at(&mut buf[filled..], offset + filled as u64) {
            Ok(0) => break,
            Ok(read) => filled += read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

/// The chunks of `spans` that the sparse cache at `root` holds of `object`, as runs, by the entry's
/// records alone. Callable from any process: it takes no lock and counts nothing, so what it
/// answers may be gone by the time it is read.
pub fn present_runs(
    root: &Path,
    object: &ObjectRef,
    spans: &[Range<u64>],
) -> io::Result<Vec<Range<u64>>> {
    let records = match File::open(root.join(object.name.to_string()).join("records")) {
        Ok(records) => records,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut present: Vec<Range<u64>> = Vec::new();
    for span in spans {
        let count = usize::try_from(span.end.saturating_sub(span.start)).unwrap_or(0);
        let mut raw = vec![0u8; count.saturating_mul(CHUNK_RECORD_BYTES)];
        let offset = span.start.saturating_mul(CHUNK_RECORD_BYTES as u64);
        read_up_to(&records, offset, &mut raw)?;
        for (chunk, bytes) in (span.start..).zip(raw.chunks_exact(CHUNK_RECORD_BYTES)) {
            let mut record = [0u8; CHUNK_RECORD_BYTES];
            record.copy_from_slice(bytes);
            // One of an unknown kind is not a valid record: the chunk is absent, as those past the
            // file's end are.
            if !ChunkRecord::decode(&record).is_ok_and(|record| record.is_present()) {
                continue;
            }
            match present.last_mut() {
                Some(last) if last.end == chunk => last.end += 1,
                _ => present.push(chunk..chunk + 1),
            }
        }
    }
    Ok(present)
}

/// What a pass of [`evict_oldest`] or [`evict_over`] did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EvictionReport {
    /// The entries removed, tombstones an interrupted eviction left among them.
    pub evicted: u64,
    /// The bytes on disk they freed.
    pub evicted_bytes: u64,
    /// The entries a reader held, or a writer was making, which the pass left.
    pub in_use: u64,
    /// The bytes on disk those occupy: no pass frees them until their readers end.
    pub in_use_bytes: u64,
    /// The entries that could not be removed; the pass went on with the next ones.
    pub failed: u64,
}

/// Evicts the entries of the sparse cache at `root` least recently used first (by the time an
/// open or a close stamped on each entry's lock) until `wanted` bytes on disk are freed. An entry
/// a reader holds is left however old it is; tombstones an interrupted eviction left go first. One
/// that cannot be removed is counted, and the pass goes on: a bad directory fills no disk.
/// The entries that `last` names go after all others. Callable from any process: it reads only the
/// directory and coordinates through the locks.
pub fn evict_oldest(
    root: &Path,
    wanted: u64,
    last: &dyn Fn(&str) -> bool,
) -> io::Result<EvictionReport> {
    let mut report = EvictionReport::default();
    let (after, first): (Vec<_>, Vec<_>) =
        (entries_by_use(root, &mut report)?.into_iter()).partition(|(_, name)| last(name));
    evict_each(root, first.into_iter().chain(after), wanted, &mut report);
    Ok(report)
}

/// Evicts as [`evict_oldest`] does until the entries of the sparse cache at `root` occupy at most
/// `most` bytes on disk; those that `apart` names count nothing and stay.
pub fn evict_over(
    root: &Path,
    most: u64,
    apart: &dyn Fn(&str) -> bool,
) -> io::Result<EvictionReport> {
    let mut report = EvictionReport::default();
    let mut entries = entries_by_use(root, &mut report)?;
    entries.retain(|(_, name)| !apart(name));
    let sizes = entries
        .iter()
        .map(|(_, name)| allocated_bytes(&root.join(name)));
    let over = sizes.fold(0, u64::saturating_add).saturating_sub(most);
    let wanted = report.evicted_bytes.saturating_add(over);
    evict_each(root, entries.into_iter(), wanted, &mut report);
    Ok(report)
}

/// The entries of the sparse cache at `root`, least recently used first. The tombstones that an
/// interrupted eviction left are removed on the way.
fn entries_by_use(
    root: &Path,
    report: &mut EvictionReport,
) -> io::Result<Vec<(SystemTime, String)>> {
    let listing = match fs::read_dir(root) {
        Ok(listing) => listing,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut entries = Vec::new();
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
        entries.push((used, name));
    }
    entries.sort();
    Ok(entries)
}

/// Evicts `entries` in their order until `report` counts `wanted` bytes.
fn evict_each(
    root: &Path,
    entries: impl Iterator<Item = (SystemTime, String)>,
    wanted: u64,
    report: &mut EvictionReport,
) {
    for (_, name) in entries {
        if report.evicted_bytes >= wanted {
            break;
        }
        match evict_entry(root, &name) {
            Ok(Evicted::Removed(bytes)) => {
                report.evicted += 1;
                report.evicted_bytes = report.evicted_bytes.saturating_add(bytes);
            }
            Ok(Evicted::InUse) => {
                report.in_use += 1;
                report.in_use_bytes += allocated_bytes(&root.join(&name));
            }
            Ok(Evicted::Gone) => {}
            Err(error) => {
                if report.failed == 0 {
                    tracing::warn!(name, %error, "a sparse chunk entry cannot be evicted");
                }
                report.failed += 1;
            }
        }
    }
}

impl ChunkStore for SparseCache {
    fn records(&self, object: &ObjectRef, range: Range<u64>) -> io::Result<Vec<ChunkRecord>> {
        let count = (range.end.saturating_sub(range.start)) as usize;
        let Some(entry) = self.entry(&object.name, false)? else {
            return Ok(vec![ChunkRecord::Absent; count]);
        };
        Ok(entry
            .records(object, range, false)?
            .unwrap_or_else(|| vec![ChunkRecord::Absent; count]))
    }

    fn records_now(
        &self,
        object: &ObjectRef,
        range: Range<u64>,
    ) -> io::Result<Option<Vec<ChunkRecord>>> {
        let count = (range.end.saturating_sub(range.start)) as usize;
        let entry = match self.read_entries().get(&object.name) {
            Some(Slot::Open(entry)) => Arc::clone(entry),
            // Found absent a moment ago: every chunk is absent, as a read that opens would say.
            Some(Slot::Absent(at)) if at.elapsed() < ABSENT_MEMORY => {
                return Ok(Some(vec![ChunkRecord::Absent; count]));
            }
            _ => return Ok(None),
        };
        entry.records(object, range, true)
    }

    fn read_now(&self, object: &ObjectRef, offset: u64, buf: &mut [u8]) -> io::Result<bool> {
        match self.resident(&object.name) {
            Some(entry) => pread_now(&entry.data, offset, buf),
            None => Ok(false),
        }
    }

    fn read_known(&self, object: &ObjectRef, offset: u64, buf: &mut [u8]) -> io::Result<bool> {
        match self.resident(&object.name) {
            Some(entry) => entry.read_known(object, offset, buf, false),
            None => Ok(false),
        }
    }

    fn read_known_now(&self, object: &ObjectRef, offset: u64, buf: &mut [u8]) -> io::Result<bool> {
        match self.resident(&object.name) {
            Some(entry) => entry.read_known(object, offset, buf, true),
            None => Ok(false),
        }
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
        let seen = (object.self_checked).then(|| entry.known(object).clears());
        let mut offset = first * CHUNK;
        let mut pieces: Vec<IoSlice<'_>> = Vec::new();
        let mut held = 0;
        let mut write = |pieces: &mut Vec<IoSlice<'_>>, held: &mut usize| {
            let turn = entry.turn.lock();
            write_slices_at(&entry.data, pieces, offset)?;
            drop(turn);
            offset += std::mem::take(held) as u64;
            pieces.clear();
            io::Result::Ok(())
        };
        // The frames that a run came in are written together: a write for each would cost a turn
        // and a call for some KiB.
        for piece in run.iter().flat_map(|segment| segment.chunks(WRITE_PIECE)) {
            if held + piece.len() > WRITE_PIECE || pieces.len() == MOST_SLICES {
                write(&mut pieces, &mut held)?;
            }
            held += piece.len();
            pieces.push(IoSlice::new(piece));
        }
        write(&mut pieces, &mut held)?;
        let records = run_records(object, run);
        let mut at = first * CHUNK_RECORD_BYTES as u64;
        for piece in records.chunks(WRITE_PIECE) {
            let turn = entry.turn.lock();
            entry.records.write_all_at(piece, at)?;
            drop(turn);
            at += piece.len() as u64;
        }
        if let Some(seen) = seen {
            // Known present only once its records are written.
            let run = first..first + (records.len() / CHUNK_RECORD_BYTES) as u64;
            entry.known(object).set(&run, seen);
        }
        Ok(())
    }

    fn forget(&self, object: &ObjectRef, spans: &[Range<u64>]) -> io::Result<Forgotten> {
        let mut gone = Forgotten::default();
        let Some(entry) = self.entry(&object.name, false)? else {
            return Ok(gone);
        };
        let mut spans: Vec<Range<u64>> = (spans.iter())
            .map(|span| span.start..span.end.min(object.chunks()))
            .filter(|span| span.start < span.end)
            .collect();
        spans.sort_unstable_by_key(|span| span.start);
        spans.dedup_by(|next, last| {
            let meets = next.start <= last.end;
            if meets {
                last.end = last.end.max(next.end);
            }
            meets
        });
        for span in &spans {
            let records = entry.records(object, span.clone(), false)?;
            let there = records.unwrap_or_default();
            gone.chunks += there.iter().filter(|record| record.is_present()).count() as u64;
            self.clear(object, span.clone())?;
        }
        drop(entry);
        {
            // Closed under the holders' lock, as in `let_go`.
            let holders = self.holders.lock();
            if holders.contains_key(&object.name) {
                return Ok(gone);
            }
            self.close(&object.name);
        }
        gone.bytes = free_chunks(&self.root, &object.name.to_string(), &spans)?;
        Ok(gone)
    }

    fn clear(&self, object: &ObjectRef, range: Range<u64>) -> io::Result<()> {
        let Some(entry) = self.entry(&object.name, false)? else {
            return Ok(());
        };
        // No reader takes a chunk as known present once its records start to clear.
        if let Some(known) = entry.present.get() {
            known.clear(&range);
        }
        let zeros =
            vec![0u8; (range.end.saturating_sub(range.start)) as usize * CHUNK_RECORD_BYTES];
        entry
            .records
            .write_all_at(&zeros, range.start * CHUNK_RECORD_BYTES as u64)
    }

    fn copy_whole(&self, object: &ObjectRef, to: &File) -> io::Result<WholeCopy> {
        let chunks = object.size.div_ceil(CHUNK);
        if chunks == 0 {
            return Ok(WholeCopy::NotWhole);
        }
        let Some(entry) = self.entry(&object.name, false)? else {
            return Ok(WholeCopy::NotWhole);
        };
        let records = self.records(object, 0..chunks)?;
        if !records.iter().all(ChunkRecord::is_present) {
            return Ok(WholeCopy::NotWhole);
        }
        // A handle of its own, so its position is no other reader's; the entry is held open
        // under its shared lock, so no evictor renames it meanwhile.
        let data = File::open(entry.dir.join("data"))?;
        let mut target = to;
        target.seek(SeekFrom::Start(0))?;
        let copied = io::copy(&mut io::Read::take(&data, object.size), &mut target)?;
        if copied != object.size {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "the entry is shorter than its object",
            ));
        }
        check_copy(to, object.size, &records)
    }

    fn known_present(&self, object: &ObjectRef, range: Range<u64>) -> bool {
        object.self_checked
            && self
                .resident(&object.name)
                .is_some_and(|entry| entry.known(object).all(&range))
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

    fn supersede(&self, name: &ObjectName) -> io::Result<bool> {
        // A reader that comes back for it opens nothing, and reads as if it had never been.
        self.close(name);
        match evict_entry(&self.root, &name.to_string())? {
            Evicted::InUse => Ok(false),
            Evicted::Gone => Ok(true),
            Evicted::Removed(_) => {
                self.counters.evicted.fetch_add(1, Ordering::Relaxed);
                Ok(true)
            }
        }
    }
}

#[cfg(test)]
#[path = "cache.test.rs"]
mod tests;
