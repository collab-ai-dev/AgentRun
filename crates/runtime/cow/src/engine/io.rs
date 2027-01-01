//! The I/O the engine issues, behind a trait: positional reads and writes, a punch, an
//! allocation ahead and a data sync of one open file.
//!
//! [`PositionalIo`] runs each call as one system call on the calling thread. A test wraps it to
//! inject failures. The requests of a drive's queue go through the engine's [`Submitter`], which
//! runs these calls or gives the same operations to a ring; the headers, the index and the seal
//! are read and written by these calls alone.

use std::fmt;
use std::fs::File;
use std::io;
use std::os::fd::BorrowedFd;
use std::os::unix::fs::FileExt;
use std::sync::Arc;

use super::submit::{Positional, Submitter};

/// The calls the engine makes on one open file. Each call is one kernel operation; a call
/// that transfers fewer bytes than asked is answered as it is, and the engine fails the request
/// that made it.
pub trait FileIo: Send + Sync + fmt::Debug {
    /// Reads into `buf` at `offset`; returns the bytes read.
    fn read_at(&self, buf: &mut [u8], offset: u64) -> io::Result<usize>;

    /// Writes `buf` at `offset`; returns the bytes written.
    fn write_at(&self, buf: &[u8], offset: u64) -> io::Result<usize>;

    /// Gives back the allocation of `len` bytes at `offset`, keeping the file's size; the range
    /// then reads as zero.
    fn punch_hole(&self, offset: u64, len: u64) -> io::Result<()>;

    /// Allocates `len` bytes at `offset` as unwritten extents, keeping the file's size. A
    /// platform without it answers `Unsupported`, which the engine ignores.
    fn allocate(&self, offset: u64, len: u64) -> io::Result<()>;

    /// Writes the file's data to its device.
    fn sync_data(&self) -> io::Result<()>;

    /// The file, for a ring that runs the calls itself; none for I/O that only its calls run.
    fn descriptor(&self) -> Option<BorrowedFd<'_>> {
        None
    }
}

/// What an open file is to the engine, so that a factory may treat each kind apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FileRole {
    /// The writer through the page cache: its map, its header, and any request that does not
    /// meet the direct alignment.
    Writer,
    /// The writer's payload through direct I/O.
    WriterDirect,
    /// A sealed delta of the chain, read through the page cache.
    Layer,
    /// The chain's base: a raw file or a read-only device.
    Base,
    /// A chain index, read a page at a time.
    Index,
}

/// Wraps each file the engine opens into the I/O it issues.
pub trait IoFactory: Send + Sync + fmt::Debug {
    /// The I/O of `file`, opened for `role`.
    fn wrap(&self, file: File, role: FileRole) -> Arc<dyn FileIo>;

    /// What runs the requests of one engine over the files this factory wraps.
    fn submitter(&self) -> io::Result<Box<dyn Submitter>> {
        Ok(Box::new(Positional::default()))
    }
}

/// The default factory: [`PositionalIo`] for every file.
#[derive(Clone, Copy, Debug, Default)]
pub struct PositionalFactory;

impl IoFactory for PositionalFactory {
    fn wrap(&self, file: File, _role: FileRole) -> Arc<dyn FileIo> {
        Arc::new(PositionalIo::new(file))
    }
}

/// Positional I/O on a file: `pread`, `pwrite`, and `fallocate` where the platform has it.
#[derive(Debug)]
pub struct PositionalIo {
    file: File,
}

impl PositionalIo {
    /// The positional I/O of `file`.
    pub fn new(file: File) -> Self {
        PositionalIo { file }
    }

    /// The file.
    pub fn file(&self) -> &File {
        &self.file
    }
}

impl FileIo for PositionalIo {
    fn read_at(&self, buf: &mut [u8], offset: u64) -> io::Result<usize> {
        retry_interrupted(|| self.file.read_at(buf, offset))
    }

    fn write_at(&self, buf: &[u8], offset: u64) -> io::Result<usize> {
        retry_interrupted(|| self.file.write_at(buf, offset))
    }

    fn punch_hole(&self, offset: u64, len: u64) -> io::Result<()> {
        platform::punch_hole(&self.file, offset, len)
    }

    fn allocate(&self, offset: u64, len: u64) -> io::Result<()> {
        platform::allocate(&self.file, offset, len)
    }

    // A guest's flush of a drive whose policy is `sync`: the guest asks for the data on its
    // device, which is the consistency point of a writer.
    #[allow(clippy::disallowed_methods)]
    fn sync_data(&self) -> io::Result<()> {
        self.file.sync_data()
    }
}

/// Runs `f` again while it is interrupted by a signal.
fn retry_interrupted<T>(mut f: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    loop {
        match f() {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            other => return other,
        }
    }
}

#[cfg(target_os = "linux")]
mod platform {
    use std::fs::File;
    use std::io;

    use rustix::fs::{FallocateFlags, fallocate};

    pub(super) fn punch_hole(file: &File, offset: u64, len: u64) -> io::Result<()> {
        fallocate(
            file,
            FallocateFlags::PUNCH_HOLE | FallocateFlags::KEEP_SIZE,
            offset,
            len,
        )
        .map_err(io::Error::from)
    }

    pub(super) fn allocate(file: &File, offset: u64, len: u64) -> io::Result<()> {
        fallocate(file, FallocateFlags::KEEP_SIZE, offset, len).map_err(io::Error::from)
    }
}

#[cfg(not(target_os = "linux"))]
mod platform {
    //! A platform without `fallocate` modes: a punch writes zeros, which read as the punch
    //! would (the range keeps an allocation), and nothing is allocated ahead.

    use std::fs::File;
    use std::io;
    use std::os::unix::fs::FileExt;

    static ZEROS: [u8; 64 << 10] = [0; 64 << 10];

    pub(super) fn punch_hole(file: &File, offset: u64, len: u64) -> io::Result<()> {
        let mut at = offset;
        let end = offset.saturating_add(len);
        while at < end {
            let n = usize::try_from(end - at).map_or(ZEROS.len(), |n| n.min(ZEROS.len()));
            file.write_all_at(&ZEROS[..n], at)?;
            at += n as u64;
        }
        Ok(())
    }

    pub(super) fn allocate(_file: &File, _offset: u64, _len: u64) -> io::Result<()> {
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }
}

#[cfg(test)]
#[path = "io.test.rs"]
mod tests;
