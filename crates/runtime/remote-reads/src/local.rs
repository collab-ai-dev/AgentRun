//! Complete local objects: whole object files a node holds, read by extent with no chunk,
//! flight or cache write.
//!
//! One source keeps one descriptor per object while any broker holds it: each broker reads
//! through a [`CompleteDirectory`] of its own, made [`CompleteDirectory::beside`] the others of
//! the directory, which share what any of them has open. An object not found is
//! taken as absent for 500 ms, so a fetch of an object the node does not hold costs no `open`. A
//! file of another size than its object's is not that object. A file whose read failed is let go
//! and taken as absent for [`FAILED_MEMORY`]: its reads go to the cache and the sources.
//!
//! An open file is under a shared lock, by which the store's eviction in another process sees that
//! it is in use; and each reader's first use of it stamps its access time, at most once in
//! [`STAMP_EVERY`], since a data disk's own access times are a day old at best.

use std::fmt;
use std::fs::File;
use std::io;
use std::os::unix::fs::{FileExt, MetadataExt};
use std::path::{Path, PathBuf};
use std::sync::{Arc, PoisonError, RwLock, Weak};
use std::time::{Duration, Instant};

use agentrun_artifact_format::ObjectName;
use agentrun_identity::CopyId;
use agentrun_singleflight::FlightGroup;
use ahash::AHashMap;
use parking_lot::Mutex;

use crate::cache::ABSENT_MEMORY;
use crate::object::ObjectRef;

/// How long a file whose read failed is taken as absent before it is opened again.
pub const FAILED_MEMORY: Duration = Duration::from_secs(600);

/// How often at most the use of an open file is stamped on it.
pub const STAMP_EVERY: Duration = Duration::from_secs(60);

/// A store of complete objects.
pub trait CompleteObjects: Send + Sync + fmt::Debug {
    /// Fills `buf` from `offset` of `object` if the store holds it whole; `false` when it does
    /// not.
    fn read(&self, object: &ObjectRef, offset: u64, buf: &mut [u8]) -> io::Result<bool>;

    /// [`CompleteObjects::read`] from a thread that may not wait: only a file open now, read
    /// without waiting on the disk. `false` where the store does not hold `object`, where its
    /// file is not open, or where the read would wait. The default reads nothing.
    fn read_now(&self, object: &ObjectRef, offset: u64, buf: &mut [u8]) -> io::Result<bool> {
        let _ = (object, offset, buf);
        Ok(false)
    }

    /// Lets go of `object`'s file, whose read failed: the store does not hold it for
    /// [`FAILED_MEMORY`]. The default lets go of nothing.
    fn retire(&self, object: &ObjectRef) {
        let _ = object;
    }

    /// Whether the store holds `object` whole: no byte is read.
    fn holds(&self, object: &ObjectRef) -> bool {
        let _ = object;
        false
    }

    /// [`CompleteObjects::holds`] from a thread that may not wait: only a file open now; `false`
    /// where the store cannot tell without opening one. The default cannot tell.
    fn holds_now(&self, object: &ObjectRef) -> bool {
        let _ = object;
        false
    }

    /// Whether the store holds `object` whole, where it knows without opening a file or waiting:
    /// `Some(true)` for a file open now, `Some(false)` for an object it found absent within the
    /// last 500 ms or cannot name, `None` where it cannot tell. The default cannot tell.
    fn known_now(&self, object: &ObjectRef) -> Option<bool> {
        let _ = object;
        None
    }
}

/// How a directory names its objects.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Naming {
    /// `<root>/<name>`: a hydration or publication store.
    Name,
    /// `<root>/objects/<name>.<copy>`: a filesystem origin's blob directory, by the copy a root
    /// names.
    OriginCopy,
}

#[derive(Clone, Debug)]
enum Slot {
    Open(Arc<File>),
    Absent(Instant),
    /// A read of its file failed at this time.
    Failed(Instant),
}

impl Slot {
    /// Whether the slot still answers that the object is not here.
    fn absent(&self) -> bool {
        match self {
            Slot::Open(_) => false,
            Slot::Absent(at) => at.elapsed() < ABSENT_MEMORY,
            Slot::Failed(at) => at.elapsed() < FAILED_MEMORY,
        }
    }
}

/// One object's file: its name, size and copy.
type FileKey = (ObjectName, u64, Option<CopyId>);

/// The looks a shared table keeps before it first drops those that say nothing any more.
const LOOKS_KEPT: usize = 256;

/// What the readers of one directory know of its files together: they hold each open file, this
/// table only finds it.
#[derive(Debug)]
struct SharedLooks {
    looks: Mutex<LookTable>,
    /// Concurrent first reads of one object, by any of the readers, open its file once.
    opening: FlightGroup<FileKey, Result<Slot, io::ErrorKind>>,
}

#[derive(Debug)]
struct LookTable {
    looks: AHashMap<FileKey, Look>,
    /// The number of looks at which those that say nothing any more go.
    purge_at: usize,
}

/// What a look for one file found.
#[derive(Debug)]
enum Look {
    /// A file some reader has open, and when its use was last stamped on it.
    Open(Weak<File>, Instant),
    Absent(Instant),
}

impl Look {
    fn slot(&self) -> Option<Slot> {
        let slot = match self {
            Look::Open(file, _) => return file.upgrade().map(Slot::Open),
            Look::Absent(at) => Slot::Absent(*at),
        };
        slot.absent().then_some(slot)
    }
}

impl SharedLooks {
    fn new() -> Self {
        SharedLooks {
            looks: Mutex::new(LookTable {
                looks: AHashMap::new(),
                purge_at: LOOKS_KEPT,
            }),
            opening: FlightGroup::new(),
        }
    }

    /// What is known of the file `key` now: open for a reader, or not here a moment ago.
    fn known(&self, key: &FileKey) -> Option<Slot> {
        self.looks.lock().looks.get(key).and_then(Look::slot)
    }

    fn found(&self, key: FileKey, slot: &Slot) {
        let look = match slot {
            Slot::Open(file) => {
                stamp_use(file);
                Look::Open(Arc::downgrade(file), Instant::now())
            }
            Slot::Absent(at) => Look::Absent(*at),
            // Its reader alone passes it over: another may find a good file in its place.
            Slot::Failed(_) => return,
        };
        let mut table = self.looks.lock();
        table.looks.insert(key, look);
        if table.looks.len() >= table.purge_at {
            table.looks.retain(|_, look| look.slot().is_some());
            table.purge_at = (table.looks.len() * 2).max(LOOKS_KEPT);
        }
    }

    /// Another reader begins to use the open file `key`.
    fn used(&self, key: &FileKey) {
        let due = match self.looks.lock().looks.get_mut(key) {
            Some(Look::Open(file, stamped)) if stamped.elapsed() >= STAMP_EVERY => {
                *stamped = Instant::now();
                file.upgrade()
            }
            _ => None,
        };
        if let Some(file) = due {
            stamp_use(&file);
        }
    }

    /// Nobody finds `key`'s open file here any more; who has it open keeps it.
    fn forget(&self, key: &FileKey) {
        self.looks.lock().looks.remove(key);
    }
}

/// A directory of complete objects, as one broker reads it.
#[derive(Debug)]
pub struct CompleteDirectory {
    root: PathBuf,
    naming: Naming,
    /// Every read takes it shared; only an open or a close writes.
    open: RwLock<AHashMap<FileKey, Slot>>,
    shared: Arc<SharedLooks>,
}

impl CompleteDirectory {
    /// A directory at `root` naming its files by `naming`.
    pub fn new(root: &Path, naming: Naming) -> Self {
        CompleteDirectory {
            root: root.to_path_buf(),
            naming,
            open: RwLock::new(AHashMap::new()),
            shared: Arc::new(SharedLooks::new()),
        }
    }

    /// The same directory for another reader: it holds the files it reads itself, and a file
    /// that another reader has open is one descriptor for both.
    pub fn beside(&self) -> Self {
        CompleteDirectory {
            root: self.root.clone(),
            naming: self.naming,
            open: RwLock::new(AHashMap::new()),
            shared: Arc::clone(&self.shared),
        }
    }

    /// The file that holds `object`, if the naming can name it.
    pub fn path_of(&self, object: &ObjectRef) -> Option<PathBuf> {
        match self.naming {
            Naming::Name => Some(self.root.join(object.name.to_string())),
            Naming::OriginCopy => {
                let copy = object.copy?;
                Some(
                    self.root
                        .join("objects")
                        .join(format!("{}.{}", object.name, copy)),
                )
            }
        }
    }

    /// Lets every descriptor go (a broker retired); a read after that opens its file again.
    pub fn close_all(&self) {
        let closed = std::mem::take(&mut *self.write_open());
        // The last descriptor of a removed file frees its blocks: not under the lock.
        drop(closed);
    }

    /// The files the reader holds open or remembers as absent.
    pub fn known_files(&self) -> usize {
        self.open
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .len()
    }

    fn write_open(&self) -> std::sync::RwLockWriteGuard<'_, AHashMap<FileKey, Slot>> {
        self.open.write().unwrap_or_else(PoisonError::into_inner)
    }

    fn file(&self, object: &ObjectRef) -> io::Result<Option<Arc<File>>> {
        let key = (object.name, object.size, object.copy);
        match self
            .open
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&key)
        {
            Some(Slot::Open(file)) => return Ok(Some(Arc::clone(file))),
            Some(slot) if slot.absent() => return Ok(None),
            _ => {}
        }
        let Some(path) = self.path_of(object) else {
            return Ok(None);
        };
        let looked = || {
            // Whoever asked just before may have looked already.
            if let Some(slot) = self.shared.known(&key) {
                return Ok(slot);
            }
            let slot = look_for(&path, object.size).map_err(|error| error.kind())?;
            self.shared.found(key, &slot);
            Ok(slot)
        };
        let slot = match self.shared.known(&key) {
            Some(slot) => {
                self.shared.used(&key);
                slot
            }
            None => self.shared.opening.run_blocking(key, looked)?,
        };
        self.write_open().insert(key, slot.clone());
        Ok(match slot {
            Slot::Open(file) => Some(file),
            Slot::Absent(_) | Slot::Failed(_) => None,
        })
    }
}

/// Stamps `file` as used now, for the eviction that takes the longest unused first. A file whose
/// times cannot be set keeps its old ones.
fn stamp_use(file: &File) {
    use rustix::fs::{Timespec, Timestamps, UTIME_NOW, UTIME_OMIT, futimens};
    let at = |tv_nsec| Timespec { tv_sec: 0, tv_nsec };
    let times = Timestamps {
        last_access: at(UTIME_NOW),
        last_modification: at(UTIME_OMIT),
    };
    if let Err(error) = futimens(file, &times) {
        tracing::debug!(%error, "the use of a stored object is not stamped");
    }
}

/// Opens the file at `path`, under a shared lock, which is absent where it is no file of `size`
/// bytes.
fn look_for(path: &Path, size: u64) -> io::Result<Slot> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok(Slot::Absent(Instant::now()));
        }
        Err(error) => return Err(error),
    };
    // One that is not locked is read all the same: its writer publishes it now, or its eviction
    // began, and then its blocks are free once it is closed.
    let _ = rustix::fs::flock(&file, rustix::fs::FlockOperation::NonBlockingLockShared);
    let meta = file.metadata()?;
    if !meta.is_file() || meta.len() != size || meta.nlink() == 0 {
        return Ok(Slot::Absent(Instant::now()));
    }
    Ok(Slot::Open(Arc::new(file)))
}

impl CompleteObjects for CompleteDirectory {
    fn read(&self, object: &ObjectRef, offset: u64, buf: &mut [u8]) -> io::Result<bool> {
        let Some(file) = self.file(object)? else {
            return Ok(false);
        };
        file.read_exact_at(buf, offset)?;
        Ok(true)
    }

    fn read_now(&self, object: &ObjectRef, offset: u64, buf: &mut [u8]) -> io::Result<bool> {
        let key = (object.name, object.size, object.copy);
        let file = match self
            .open
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&key)
        {
            Some(Slot::Open(file)) => Arc::clone(file),
            _ => return Ok(false),
        };
        read_file_now(&file, offset, buf)
    }

    fn holds(&self, object: &ObjectRef) -> bool {
        self.file(object).is_ok_and(|file| file.is_some())
    }

    fn holds_now(&self, object: &ObjectRef) -> bool {
        let key = (object.name, object.size, object.copy);
        matches!(
            self.open
                .read()
                .unwrap_or_else(PoisonError::into_inner)
                .get(&key),
            Some(Slot::Open(_))
        )
    }

    fn known_now(&self, object: &ObjectRef) -> Option<bool> {
        if self.path_of(object).is_none() {
            return Some(false);
        }
        let key = (object.name, object.size, object.copy);
        match self
            .open
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&key)
        {
            Some(Slot::Open(_)) => Some(true),
            Some(slot) if slot.absent() => Some(false),
            _ => None,
        }
    }

    fn retire(&self, object: &ObjectRef) {
        let key = (object.name, object.size, object.copy);
        self.shared.forget(&key);
        self.write_open().insert(key, Slot::Failed(Instant::now()));
    }
}

/// Fills `buf` from `offset` of `file` without waiting on the disk: `false` where it would. A
/// platform with no such read reads plainly: none of its threads serves a guest's device.
fn read_file_now(file: &File, offset: u64, buf: &mut [u8]) -> io::Result<bool> {
    #[cfg(target_os = "linux")]
    {
        crate::nowait::read_exact_nowait(file, offset, buf)
    }
    #[cfg(not(target_os = "linux"))]
    {
        file.read_exact_at(buf, offset).map(|()| true)
    }
}

#[cfg(test)]
#[path = "local.test.rs"]
mod tests;
