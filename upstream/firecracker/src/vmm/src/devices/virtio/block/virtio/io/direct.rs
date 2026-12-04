// Copyright 2026 AgentRun authors.
// SPDX-License-Identifier: Apache-2.0

//! Direct I/O of a drive.
//!
//! With the page cache in front of a host block device, a write the guest saw complete can still
//! wait for writeback, and a failed writeback is lost. With `--direct-io-block-devices`, a
//! process-wide policy that no snapshot records (the restoring process's flag decides), every
//! drive whose file is a block device is reopened by path with `O_DIRECT` at each open, keeping
//! its access mode; the buffered descriptor is closed. The reopened file must be a block device
//! of the same `st_rdev`. Its logical block size comes from `BLKSSZGET`, and a buffer must be
//! aligned to the larger of it and the page size. The guest's block size must be a non-zero
//! multiple of the logical block size.
//!
//! A guest buffer that is not aligned goes through a bounce buffer of 2 MiB, aligned to 2 MiB:
//! the sync engine transfers through one, in 2 MiB pieces; the async engine lends at most seven to
//! the requests in flight, and transfers a larger request, or one that finds none free, on the
//! device's thread through an eighth. A drive's engine holds at most eight (16 MiB), each
//! allocated on its first use.
//!
//! `--direct-io-file <path>` selects one regular file for `O_DIRECT`, with the alignment
//! `statx(STATX_DIOALIGN)` reports when the process starts. It serves benchmarks.

use std::alloc::Layout;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{FileTypeExt, MetadataExt, OpenOptionsExt};
use std::path::Path;
use std::ptr::NonNull;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use vm_memory::{Address, Bytes, GuestMemoryBackend};

use super::FileEngine;
use super::sync_io::SyncIoError;
use crate::arch::host_page_size;
use crate::vstate::memory::{GuestAddress, GuestMemoryMmap};

/// The size and the alignment of a bounce buffer.
pub const BOUNCE_LEN: usize = 2 << 20;
/// The bounce buffers the async engine lends to requests in flight.
pub const LENT_BUFFERS: usize = 7;
/// The tries of a wait for every submission of a ring before it is replaced or dropped.
pub const BARRIER_TRIES: usize = 16;

/// `BLKSSZGET`: the logical block size of a block device.
const BLKSSZGET: libc::Ioctl = 0x1268;
const STATX_DIOALIGN: u32 = 0x2000;

static BLOCK_DEVICES: AtomicBool = AtomicBool::new(false);
static DIRECT_FILE: OnceLock<DirectFile> = OnceLock::new();

/// Errors of direct I/O.
#[derive(Debug, thiserror::Error, displaydoc::Display)]
pub enum DirectError {
    /// {0} was replaced while it was opened for direct I/O
    Replaced(String),
    /// Cannot open {0} for direct I/O: {1}
    Open(String, io::Error),
    /// Cannot query the logical block size of {0}: {1}
    LogicalBlockSize(String, io::Error),
    /// The guest's block size {blk_size} is not a non-zero multiple of the logical block size {logical}
    BlkSize {
        /// The guest's block size.
        blk_size: u32,
        /// The logical block size of the drive's file.
        logical: u32,
    },
    /// {0} has no direct I/O alignment (statx STATX_DIOALIGN): {1}
    DioAlign(String, String),
    /// --direct-io-file was given twice
    FileTwice,
    /// A local delta drive takes no explicit direct I/O: its header decides its payload cache
    LocalCow,
}

/// The alignment direct I/O needs of a transfer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Alignment {
    /// The granularity of a transfer's offset and length.
    pub logical: u32,
    /// The alignment of a transfer's buffer.
    pub memory: usize,
}

impl Alignment {
    /// Whether a transfer of `len` bytes at `buf` meets the alignment.
    pub fn fits(&self, buf: usize, len: u32) -> bool {
        buf.is_multiple_of(self.memory) && len.is_multiple_of(self.logical)
    }
}

#[derive(Debug)]
struct DirectFile {
    dev: u64,
    ino: u64,
    align: Alignment,
}

/// Opens every drive that is a block device with `O_DIRECT` from now on.
pub fn set_block_devices() {
    BLOCK_DEVICES.store(true, Ordering::Release);
}

/// Opens the regular file at `path` with `O_DIRECT` from now on, with the alignment
/// `statx(STATX_DIOALIGN)` reports now.
pub fn set_file(path: &Path) -> Result<(), DirectError> {
    let name = path.display().to_string();
    let file = File::open(path).map_err(|err| DirectError::Open(name.clone(), err))?;
    let meta = file
        .metadata()
        .map_err(|err| DirectError::Open(name.clone(), err))?;
    if !meta.file_type().is_file() {
        return Err(DirectError::DioAlign(name, "not a regular file".into()));
    }
    let align = dio_align(&file).map_err(|reason| DirectError::DioAlign(name, reason))?;
    DIRECT_FILE
        .set(DirectFile {
            dev: meta.dev(),
            ino: meta.ino(),
            align,
        })
        .map_err(|_| DirectError::FileTwice)
}

/// The direct I/O alignment of a regular file, from `statx(STATX_DIOALIGN)`.
fn dio_align(file: &File) -> Result<Alignment, String> {
    // `struct statx` is 256 bytes; `stx_mask` is at 0, `stx_dio_mem_align` at 0x98 and
    // `stx_dio_offset_align` at 0x9c.
    let mut buf = [0u64; 32];
    // SAFETY: statx writes at most 256 bytes into the buffer it is given, which is 256 bytes, and
    // reads the empty, nul-terminated path.
    let ret = unsafe {
        libc::syscall(
            libc::SYS_statx,
            file.as_raw_fd(),
            c"".as_ptr(),
            libc::AT_EMPTY_PATH,
            STATX_DIOALIGN,
            buf.as_mut_ptr(),
        )
    };
    if ret < 0 {
        return Err(io::Error::last_os_error().to_string());
    }
    let word = |byte: usize| {
        let pair = buf[byte / 8];
        u32::try_from(if byte % 8 == 0 {
            pair & 0xffff_ffff
        } else {
            pair >> 32
        })
        .unwrap_or(0)
    };
    if word(0) & STATX_DIOALIGN == 0 {
        return Err("the filesystem reports no alignment".into());
    }
    let (memory, logical) = (word(0x98), word(0x9c));
    if memory == 0 || logical == 0 {
        return Err("the filesystem does not support direct I/O of this file".into());
    }
    Ok(Alignment {
        logical,
        memory: usize::try_from(memory).unwrap_or(usize::MAX),
    })
}

/// The logical block size of a block device.
fn logical_block_size(file: &File) -> io::Result<u32> {
    let mut size: libc::c_int = 0;
    // SAFETY: BLKSSZGET writes one int into the pointer it is given.
    if unsafe { libc::ioctl(file.as_raw_fd(), BLKSSZGET, &mut size) } < 0 {
        return Err(io::Error::last_os_error());
    }
    u32::try_from(size)
        .ok()
        .filter(|&size| size > 0)
        .ok_or_else(|| io::Error::from_raw_os_error(libc::EINVAL))
}

/// What the policy makes of a drive's file: whether it takes direct I/O, and the open to apply.
fn policy(file: &File) -> io::Result<Option<(bool, Option<Alignment>)>> {
    let meta = file.metadata()?;
    if meta.file_type().is_block_device() && BLOCK_DEVICES.load(Ordering::Acquire) {
        return Ok(Some((true, None)));
    }
    if let Some(direct) = DIRECT_FILE.get()
        && meta.file_type().is_file()
        && meta.dev() == direct.dev
        && meta.ino() == direct.ino
    {
        return Ok(Some((false, Some(direct.align))));
    }
    Ok(None)
}

/// Reopens the drive at `path`, which the caller opened as `file`, with `O_DIRECT` where the
/// policy says, keeping its access mode; the buffered descriptor is closed. Answers the file the
/// drive uses and the alignment of its transfers (none where it is buffered).
pub fn open_drive(
    path: &str,
    file: File,
    read_only: bool,
) -> Result<(File, Option<Alignment>), DirectError> {
    let open_err = |err| DirectError::Open(path.to_string(), err);
    let Some((block_device, file_align)) = policy(&file).map_err(open_err)? else {
        return Ok((file, None));
    };
    let direct = OpenOptions::new()
        .read(true)
        .write(!read_only)
        .custom_flags(libc::O_DIRECT)
        .open(path)
        .map_err(open_err)?;
    let (old, new) = (
        file.metadata().map_err(open_err)?,
        direct.metadata().map_err(open_err)?,
    );
    let same = if block_device {
        new.file_type().is_block_device() && new.rdev() == old.rdev()
    } else {
        new.file_type().is_file() && new.dev() == old.dev() && new.ino() == old.ino()
    };
    if !same {
        return Err(DirectError::Replaced(path.to_string()));
    }
    let align = match file_align {
        Some(align) => align,
        None => {
            let logical = logical_block_size(&direct)
                .map_err(|err| DirectError::LogicalBlockSize(path.to_string(), err))?;
            Alignment {
                logical,
                memory: usize::try_from(logical)
                    .unwrap_or(usize::MAX)
                    .max(host_page_size()),
            }
        }
    };
    drop(file);
    Ok((direct, Some(align)))
}

/// Refuses an explicit direct I/O policy on a local delta drive: its header decides.
pub fn check_engine(
    engine: crate::devices::virtio::block::virtio::device::FileEngineType,
    direct: Option<Alignment>,
) -> Result<(), DirectError> {
    #[cfg(feature = "local-cow")]
    if engine == crate::devices::virtio::block::virtio::device::FileEngineType::LocalCow
        && direct.is_some()
    {
        return Err(DirectError::LocalCow);
    }
    let _ = (engine, direct);
    Ok(())
}

/// Checks that the guest's block size is a non-zero multiple of the logical block size of a drive
/// that takes direct I/O.
pub fn check_blk_size(direct: Option<Alignment>, blk_size: u32) -> Result<(), DirectError> {
    match direct {
        Some(align) if blk_size == 0 || !blk_size.is_multiple_of(align.logical) => {
            Err(DirectError::BlkSize {
                blk_size,
                logical: align.logical,
            })
        }
        _ => Ok(()),
    }
}

/// Checks, before a drive moves to the file at `path`, that the guest's block size suits the
/// direct I/O the file will take.
pub fn check_update(path: &str, blk_size: u32) -> Result<(), DirectError> {
    let file = File::open(path).map_err(|err| DirectError::Open(path.to_string(), err))?;
    let align = match policy(&file).map_err(|err| DirectError::Open(path.to_string(), err))? {
        None => return Ok(()),
        Some((_, Some(align))) => align,
        Some((_, None)) => {
            let logical = logical_block_size(&file)
                .map_err(|err| DirectError::LogicalBlockSize(path.to_string(), err))?;
            Alignment {
                logical,
                memory: host_page_size(),
            }
        }
    };
    check_blk_size(Some(align), blk_size)
}

/// A bounce buffer: 2 MiB, aligned to 2 MiB.
#[derive(Debug)]
pub struct Buffer(NonNull<u8>);

// SAFETY: the buffer owns its allocation, which no other object aliases.
unsafe impl Send for Buffer {}

impl Buffer {
    fn layout() -> Layout {
        // 2 MiB is a power of two.
        Layout::from_size_align(BOUNCE_LEN, BOUNCE_LEN).unwrap()
    }

    /// Allocates a buffer.
    pub fn new() -> io::Result<Self> {
        // SAFETY: the layout has a non-zero size.
        let ptr = unsafe { std::alloc::alloc(Self::layout()) };
        NonNull::new(ptr)
            .map(Buffer)
            .ok_or_else(|| io::Error::from_raw_os_error(libc::ENOMEM))
    }

    /// The buffer's address.
    pub fn addr(&self) -> usize {
        self.0.as_ptr() as usize
    }

    /// The buffer's first `len` bytes.
    pub fn slice(&self, len: usize) -> &[u8] {
        // SAFETY: the buffer is BOUNCE_LEN bytes, initialized by the transfers that wrote it
        // (a read from the file or a copy from the guest) before any slice of it is read.
        unsafe { std::slice::from_raw_parts(self.0.as_ptr(), len.min(BOUNCE_LEN)) }
    }

    /// The buffer's first `len` bytes, to write.
    pub fn slice_mut(&mut self, len: usize) -> &mut [u8] {
        // SAFETY: as above; the buffer is borrowed mutably.
        unsafe { std::slice::from_raw_parts_mut(self.0.as_ptr(), len.min(BOUNCE_LEN)) }
    }
}

impl Drop for Buffer {
    fn drop(&mut self) {
        // SAFETY: allocated with the same layout.
        unsafe { std::alloc::dealloc(self.0.as_ptr(), Self::layout()) }
    }
}

/// The direct I/O of a drive's sync transfers: its alignment and the one buffer they bounce
/// through.
#[derive(Debug)]
pub struct SyncDirect {
    align: Alignment,
    buffer: Option<Buffer>,
}

impl SyncDirect {
    /// The direct I/O of a drive with `align`.
    pub fn new(align: Alignment) -> Self {
        SyncDirect {
            align,
            buffer: None,
        }
    }

    /// The transfers' alignment.
    pub fn align(&self) -> Alignment {
        self.align
    }

    /// Whether the guest buffer of `count` bytes at `addr` can take direct I/O as it is.
    pub fn fits(&self, mem: &GuestMemoryMmap, addr: GuestAddress, count: u32) -> bool {
        match mem.get_slice(addr, count as usize) {
            // A buffer of guest memory that a request names whole; any other is refused by the
            // transfer itself.
            Ok(slice) => self.align.fits(slice.ptr_guard().as_ptr() as usize, count),
            Err(_) => true,
        }
    }

    fn buffer(&mut self) -> Result<&mut Buffer, SyncIoError> {
        if self.buffer.is_none() {
            self.buffer = Some(Buffer::new().map_err(SyncIoError::Bounce)?);
        }
        Ok(self.buffer.as_mut().unwrap())
    }

    /// Reads `count` bytes at `offset` of `file` into the guest's memory at `addr` through the
    /// bounce buffer, in 2 MiB pieces. A piece that cannot be copied answers `EFAULT`.
    pub fn read(
        &mut self,
        file: &mut File,
        offset: u64,
        mem: &GuestMemoryMmap,
        addr: GuestAddress,
        count: u32,
    ) -> Result<u32, SyncIoError> {
        let buffer = self.buffer()?;
        let mut done: u32 = 0;
        while done < count {
            let piece = (count - done).min(BOUNCE_LEN as u32);
            file.seek(SeekFrom::Start(offset + u64::from(done)))
                .map_err(SyncIoError::Seek)?;
            read_exact(file, buffer.slice_mut(piece as usize)).map_err(SyncIoError::Bounce)?;
            mem.write_slice(
                buffer.slice(piece as usize),
                addr.unchecked_add(u64::from(done)),
            )
            .map_err(|_| SyncIoError::Bounce(io::Error::from_raw_os_error(libc::EFAULT)))?;
            done += piece;
        }
        Ok(count)
    }

    /// Writes `count` bytes of the guest's memory at `addr` to `offset` of `file` through the
    /// bounce buffer, in 2 MiB pieces.
    pub fn write(
        &mut self,
        file: &mut File,
        offset: u64,
        mem: &GuestMemoryMmap,
        addr: GuestAddress,
        count: u32,
    ) -> Result<u32, SyncIoError> {
        let buffer = self.buffer()?;
        let mut done: u32 = 0;
        while done < count {
            let piece = (count - done).min(BOUNCE_LEN as u32);
            mem.read_slice(
                buffer.slice_mut(piece as usize),
                addr.unchecked_add(u64::from(done)),
            )
            .map_err(SyncIoError::Transfer)?;
            file.seek(SeekFrom::Start(offset + u64::from(done)))
                .map_err(SyncIoError::Seek)?;
            file.write_all(buffer.slice(piece as usize))
                .map_err(SyncIoError::Bounce)?;
            done += piece;
        }
        Ok(count)
    }
}

impl SyncDirect {
    /// Transfers a request of several segments, `to_memory` (a read) or from it (a write), at
    /// `offset` through the bounce buffer, in 2 MiB pieces of the request: a write gathers the
    /// segments of a piece, a read scatters a piece into them.
    pub fn transfer_segments(
        &mut self,
        file: &mut File,
        offset: u64,
        mem: &GuestMemoryMmap,
        segments: &[(GuestAddress, u32)],
        to_memory: bool,
    ) -> Result<u32, SyncIoError> {
        let total: u64 = segments.iter().map(|s| u64::from(s.1)).sum();
        let buffer = self.buffer()?;
        let mut done = 0u64;
        while done < total {
            let piece = (total - done).min(BOUNCE_LEN as u64);
            file.seek(SeekFrom::Start(offset + done))
                .map_err(SyncIoError::Seek)?;
            let bytes = buffer.slice_mut(piece as usize);
            if to_memory {
                read_exact(file, bytes).map_err(SyncIoError::Bounce)?;
                copy_piece(mem, segments, done, bytes, true)?;
            } else {
                copy_piece(mem, segments, done, bytes, false)?;
                file.write_all(bytes).map_err(SyncIoError::Bounce)?;
            }
            done += piece;
        }
        u32::try_from(total)
            .map_err(|_| SyncIoError::Bounce(io::Error::from_raw_os_error(libc::EINVAL)))
    }
}

/// Copies the bytes of a piece that starts `at` bytes into a request of `segments` between the
/// piece's buffer `bytes` and guest memory: into the guest where `to_memory`, out of it otherwise.
fn copy_piece(
    mem: &GuestMemoryMmap,
    segments: &[(GuestAddress, u32)],
    at: u64,
    bytes: &mut [u8],
    to_memory: bool,
) -> Result<(), SyncIoError> {
    let fault = || SyncIoError::Bounce(io::Error::from_raw_os_error(libc::EFAULT));
    let end = at + bytes.len() as u64;
    let mut seg_start = 0u64;
    for &(addr, len) in segments {
        let seg_end = seg_start + u64::from(len);
        let (from, to) = (seg_start.max(at), seg_end.min(end));
        if from < to {
            let guest = addr.unchecked_add(from - seg_start);
            let piece = &mut bytes[(from - at) as usize..(to - at) as usize];
            if to_memory {
                mem.write_slice(piece, guest).map_err(|_| fault())?;
            } else {
                mem.read_slice(piece, guest).map_err(|_| fault())?;
            }
        }
        seg_start = seg_end;
    }
    Ok(())
}

/// Reads exactly `buf.len()` bytes, retrying an interrupted read.
fn read_exact(file: &mut File, buf: &mut [u8]) -> io::Result<()> {
    let mut filled = 0;
    while filled < buf.len() {
        match file.read(&mut buf[filled..]) {
            Ok(0) => return Err(io::Error::from(io::ErrorKind::UnexpectedEof)),
            Ok(read) => filled += read,
            Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
            Err(err) => return Err(err),
        }
    }
    Ok(())
}

impl FileEngine {
    /// Sets the direct I/O of the engine's file: its alignment where the file was opened with
    /// `O_DIRECT`, none where it is buffered.
    pub fn set_direct(&mut self, align: Option<Alignment>) {
        match self {
            FileEngine::Sync(engine) => engine.direct = align.map(SyncDirect::new),
            FileEngine::Async(engine) => engine.set_direct(align),
            FileEngine::Vmdk(_) => {}
            #[cfg(feature = "local-cow")]
            FileEngine::LocalCow(_) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use vmm_sys_util::tempfile::TempFile;

    use super::*;
    use crate::vmm_config::machine_config::HugePageConfig;
    use crate::vstate::memory::{self, GuestRegionMmapExt};

    fn mem(len: usize) -> GuestMemoryMmap {
        GuestMemoryMmap::from_regions(
            memory::anonymous(&[(GuestAddress(0), len)], true, HugePageConfig::None)
                .unwrap()
                .into_iter()
                .map(|region| GuestRegionMmapExt::dram_from_mmap_region(region, 0))
                .collect(),
        )
        .unwrap()
    }

    #[test]
    fn test_alignment_fits() {
        let align = Alignment {
            logical: 512,
            memory: 4096,
        };
        assert!(align.fits(0x1000, 512));
        assert!(!align.fits(0x1200, 512));
        assert!(!align.fits(0x1000, 100));
    }

    #[test]
    fn test_check_blk_size() {
        let align = Alignment {
            logical: 4096,
            memory: 4096,
        };
        check_blk_size(None, 512).unwrap();
        check_blk_size(Some(align), 4096).unwrap();
        check_blk_size(Some(align), 8192).unwrap();
        check_blk_size(Some(align), 512).unwrap_err();
        check_blk_size(Some(align), 0).unwrap_err();
    }

    #[test]
    fn test_buffered_drive_is_not_reopened() {
        let file = TempFile::new().unwrap();
        let path = file.as_path().to_str().unwrap().to_string();
        let (_, align) = open_drive(&path, File::open(&path).unwrap(), true).unwrap();
        assert_eq!(align, None);
        check_update(&path, 512).unwrap();
    }

    #[test]
    fn test_buffer_alignment() {
        let buffer = Buffer::new().unwrap();
        assert_eq!(buffer.addr() % BOUNCE_LEN, 0);
    }

    #[test]
    fn test_sync_bounce_round_trip() {
        // The bounce path is the same whatever the file's flags: a buffered file shows it.
        let mem = mem(8 << 20);
        let tmp = TempFile::new().unwrap();
        let mut file = tmp.into_file();
        file.set_len(6 << 20).unwrap();
        let mut direct = SyncDirect::new(Alignment {
            logical: 512,
            memory: 4096,
        });
        let pattern: Vec<u8> = (0..(5u32 << 20) + 512).map(|i| (i % 251) as u8).collect();
        let count = u32::try_from(pattern.len()).unwrap();
        mem.write_slice(&pattern, GuestAddress(0x200)).unwrap();
        assert!(!direct.fits(&mem, GuestAddress(0x200), count));
        assert!(direct.fits(&mem, GuestAddress(0x1000), 4096));

        direct
            .write(&mut file, 4096, &mem, GuestAddress(0x200), count)
            .unwrap();
        mem.write_slice(&vec![0u8; pattern.len()], GuestAddress(0x200))
            .unwrap();
        direct
            .read(&mut file, 4096, &mem, GuestAddress(0x200), count)
            .unwrap();
        let mut back = vec![0u8; pattern.len()];
        mem.read_slice(&mut back, GuestAddress(0x200)).unwrap();
        assert_eq!(back, pattern);
        // One buffer serves every piece.
        assert!(direct.buffer.is_some());
    }

    #[test]
    fn test_sync_bounce_read_outside_guest_memory_faults() {
        let mem = mem(1 << 20);
        let tmp = TempFile::new().unwrap();
        let mut file = tmp.into_file();
        file.set_len(1 << 20).unwrap();
        let mut direct = SyncDirect::new(Alignment {
            logical: 512,
            memory: 4096,
        });
        let err = direct
            .read(&mut file, 0, &mem, GuestAddress((1 << 20) - 512), 4096)
            .unwrap_err();
        assert!(
            matches!(&err, SyncIoError::Bounce(e) if e.raw_os_error() == Some(libc::EFAULT)),
            "{err:?}"
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn test_dio_align_of_a_regular_file() {
        // tmpfs reports no direct I/O; a filesystem that does answers a non-zero alignment.
        let file = TempFile::new().unwrap();
        match dio_align(file.as_file()) {
            Ok(align) => assert!(align.logical > 0 && align.memory > 0),
            Err(reason) => assert!(!reason.is_empty()),
        }
    }
}
