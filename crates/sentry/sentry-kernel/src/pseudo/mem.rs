//! `/proc/<pid>/mem`: the address space of a process, read and written through the switcher.
//!
//! The open holds the address space and its map weakly, as the kernel's open holds the memory
//! descriptor and not its pages: a read once the space is gone answers 0, and an open file never
//! keeps an ended process's memory. A read stops at the first address no mapping holds (`EIO`
//! when it is the first byte); a write also stops at a page that may not be written (`EIO` when it
//! is the first byte), so a write into read-only text fails. Every offset is taken; `lseek` takes
//! `SEEK_SET` and `SEEK_CUR`, wrapping, and answers `EINVAL` to `SEEK_END`.

use std::sync::{Arc, Weak};

use crate::context::ThreadContext;
use crate::fs::OpenFile;
use crate::fs::types::{S_IFREG, Stat};
use crate::io::file::{FileRef, SentryFile, SentryKind, Sink};
use crate::io::ioctl::{FIONREAD, fionread_of};
use crate::io::rw::{SEEK_CUR, SEEK_SET};
use crate::lock::Lock;
use crate::mm::record::{AddressMap, PROT_WRITE};
use crate::platform::{Errno, Space, SysResult};
use crate::task::Process;

/// The most bytes one step moves.
const PIECE: usize = 1 << 20;

/// An open `/proc/<pid>/mem`.
pub struct ProcMem {
    space: Option<Weak<dyn Space>>,
    map: Weak<Lock<AddressMap>>,
    pos: Lock<u64>,
    /// The stat of the node it was opened at, which `fstat` answers.
    stat: Option<Stat>,
}

impl std::fmt::Debug for ProcMem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProcMem")
            .field("pos", &*self.pos.lock())
            .finish_non_exhaustive()
    }
}

impl ProcMem {
    /// The open of `process`'s memory: its first thread's address space, as it is now. A process
    /// with no space left opens a file that reads nothing.
    pub fn open(process: &Arc<Process>) -> ProcMem {
        let space = process.threads().into_iter().find_map(|t| t.space());
        ProcMem {
            space: space.as_ref().map(Arc::downgrade),
            map: Arc::downgrade(&process.mm.map.get()),
            pos: Lock::with_class(0, "pseudo::mem position"),
            stat: None,
        }
    }

    /// The file with the stat of the node it was opened at.
    pub fn with_stat(self, stat: Option<Stat>) -> ProcMem {
        ProcMem { stat, ..self }
    }

    /// Moves at most `count` bytes from `at`, one mapping piece at a time: `step` moves a piece
    /// at an address. Answers the bytes moved; `EIO` when the first byte has no mapping the way
    /// asks; 0 once the space is gone.
    fn each(
        &self,
        at: u64,
        count: usize,
        write: bool,
        mut step: impl FnMut(&dyn Space, u64, usize, usize) -> SysResult<()>,
    ) -> SysResult<usize> {
        let (Some(space), Some(map)) = (
            self.space.as_ref().and_then(Weak::upgrade),
            self.map.upgrade(),
        ) else {
            return Ok(0);
        };
        let mut done = 0usize;
        while done < count {
            let addr = at.wrapping_add(done as u64);
            let end = {
                let m = map.lock();
                match m.find(addr) {
                    Some(r) if !write || r.prot & PROT_WRITE != 0 => r.end,
                    _ => break,
                }
            };
            let n = (count - done)
                .min(PIECE)
                .min(usize::try_from(end - addr).unwrap_or(usize::MAX));
            if step(&*space, addr, done, n).is_err() {
                break;
            }
            done += n;
        }
        if done == 0 && count > 0 {
            return Err(Errno::EIO);
        }
        Ok(done)
    }
}

impl SentryFile for ProcMem {
    fn kind(&self) -> SentryKind {
        SentryKind::ProcMem
    }

    fn read(
        &self,
        _ctx: &mut ThreadContext,
        _file: &OpenFile,
        sink: &mut dyn Sink,
        count: usize,
        offset: Option<u64>,
    ) -> SysResult<usize> {
        let at = offset.unwrap_or_else(|| *self.pos.lock());
        let count = count.min(sink.room());
        let mut buf = vec![0u8; count.min(PIECE)];
        let mut taken = 0usize;
        let got = self.each(at, count, false, |space, addr, _, n| {
            let b = &mut buf[..n.min(PIECE)];
            space.read(addr, b)?;
            let t = sink.take(b)?;
            taken += t;
            if t < b.len() {
                return Err(Errno::EAGAIN);
            }
            Ok(())
        });
        let moved = match got {
            Ok(_) | Err(_) if taken > 0 => taken,
            Ok(n) => n,
            Err(e) => return Err(e),
        };
        if offset.is_none() {
            let mut p = self.pos.lock();
            *p = p.wrapping_add(moved as u64);
        }
        Ok(moved)
    }

    fn write(
        &self,
        _ctx: &mut ThreadContext,
        _file: &OpenFile,
        data: &[u8],
        offset: Option<u64>,
    ) -> SysResult<usize> {
        let at = offset.unwrap_or_else(|| *self.pos.lock());
        let moved = self.each(at, data.len(), true, |space, addr, done, n| {
            space.write(addr, &data[done..done + n])
        })?;
        if offset.is_none() {
            let mut p = self.pos.lock();
            *p = p.wrapping_add(moved as u64);
        }
        Ok(moved)
    }

    fn unread(&self, n: u64) {
        let mut p = self.pos.lock();
        *p = p.wrapping_sub(n);
    }

    fn seek(&self, offset: i64, whence: u32) -> SysResult<u64> {
        let mut p = self.pos.lock();
        *p = match whence {
            SEEK_SET => offset as u64,
            SEEK_CUR => p.wrapping_add(offset as u64),
            _ => return Err(Errno::EINVAL),
        };
        Ok(*p)
    }

    fn ioctl(
        &self,
        ctx: &mut ThreadContext,
        _file: &FileRef,
        request: u32,
        arg: u64,
    ) -> SysResult<u64> {
        if request == FIONREAD {
            return fionread_of(ctx, arg, 0, *self.pos.lock());
        }
        Err(Errno::ENOTTY)
    }

    fn link(&self, _fd: i32) -> Vec<u8> {
        b"/proc/mem".to_vec()
    }

    fn stat(&self) -> SysResult<Stat> {
        if let Some(st) = self.stat {
            return Ok(st);
        }
        Ok(Stat {
            mode: S_IFREG | 0o600,
            nlink: 1,
            blksize: 4096,
            ..Stat::default()
        })
    }
}

#[cfg(test)]
#[path = "mem.test.rs"]
mod tests;
