//! Complete local objects: whole object files a node holds, read by extent with no chunk,
//! flight or cache write.
//!
//! One source keeps one descriptor per object while any broker holds it; an object not found is
//! taken as absent for 500 ms, so a fetch of an object the node does not hold costs no `open`. A
//! file of another size than its object's is not that object.

use std::fmt;
use std::fs::File;
use std::io;
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, PoisonError, RwLock};
use std::time::Instant;

use agentrun_artifact_format::ObjectName;
use agentrun_identity::CopyId;
use agentrun_singleflight::FlightGroup;
use ahash::AHashMap;

use crate::cache::ABSENT_MEMORY;
use crate::object::ObjectRef;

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

#[derive(Debug)]
enum Slot {
    Open(Arc<File>),
    Absent(Instant),
}

/// One object's file: its name, size and copy.
type FileKey = (ObjectName, u64, Option<CopyId>);

/// A directory of complete objects.
#[derive(Debug)]
pub struct CompleteDirectory {
    root: PathBuf,
    naming: Naming,
    /// Every read takes it shared; only an open or a close writes.
    open: RwLock<AHashMap<FileKey, Slot>>,
    /// Concurrent first reads of one object open its file once.
    opening: FlightGroup<FileKey, Result<Option<Arc<File>>, io::ErrorKind>>,
}

impl CompleteDirectory {
    /// A directory at `root` naming its files by `naming`.
    pub fn new(root: &Path, naming: Naming) -> Self {
        CompleteDirectory {
            root: root.to_path_buf(),
            naming,
            open: RwLock::new(AHashMap::new()),
            opening: FlightGroup::new(),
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

    /// Lets every descriptor go (a broker retired).
    pub fn close_all(&self) {
        self.write_open().clear();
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
            Some(Slot::Absent(at)) if at.elapsed() < ABSENT_MEMORY => return Ok(None),
            _ => {}
        }
        self.opening
            .run_blocking(key, || self.open_file(object, key).map_err(|e| e.kind()))
            .map_err(io::Error::from)
    }

    fn open_file(&self, object: &ObjectRef, key: FileKey) -> io::Result<Option<Arc<File>>> {
        let Some(path) = self.path_of(object) else {
            return Ok(None);
        };
        let file = match File::open(&path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                self.write_open().insert(key, Slot::Absent(Instant::now()));
                return Ok(None);
            }
            Err(error) => return Err(error),
        };
        let meta = file.metadata()?;
        if !meta.is_file() || meta.len() != object.size {
            self.write_open().insert(key, Slot::Absent(Instant::now()));
            return Ok(None);
        }
        let file = Arc::new(file);
        self.write_open().insert(key, Slot::Open(Arc::clone(&file)));
        Ok(Some(file))
    }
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
            Some(Slot::Absent(at)) if at.elapsed() < ABSENT_MEMORY => Some(false),
            _ => None,
        }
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
