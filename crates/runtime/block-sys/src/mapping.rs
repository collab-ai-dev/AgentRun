//! The extents of a file (`FS_IOC_FIEMAP`), and its written allocation.

use std::ops::Range;
use std::os::fd::AsFd;
use std::path::Path;

use snafu::ResultExt;

use crate::error::{IoSnafu, Result};
use crate::extents::DataExtents;

/// One extent of a file, as `FS_IOC_FIEMAP` reports it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Extent {
    /// The extent's first byte in the file.
    pub logical: u64,
    /// The extent's length in bytes.
    pub length: u64,
    /// Allocated and never written (`FIEMAP_EXTENT_UNWRITTEN`): it reads as zero and holds no
    /// data.
    pub unwritten: bool,
    /// The file's last extent (`FIEMAP_EXTENT_LAST`).
    pub last: bool,
}

impl Extent {
    /// The extent's byte range in the file.
    pub fn range(&self) -> Range<u64> {
        self.logical..self.logical.saturating_add(self.length)
    }
}

/// The extent map of a file.
#[derive(Clone, Copy, Debug, Default)]
pub struct FileMapping;

impl FileMapping {
    /// Every extent of `file` that overlaps `range`, read with `FIEMAP_FLAG_SYNC` (the
    /// filesystem writes delayed allocations first, so an extent's state is the one on disk).
    ///
    /// Linux only; elsewhere [`crate::BlockError::Unsupported`].
    pub fn extents(file: &impl AsFd, range: Range<u64>) -> Result<Vec<Extent>> {
        platform::extents(file, range, platform::State::OnDisk)
    }

    /// The data runs of `file` within `range`, in offset order and apart, as [`DataExtents`]
    /// finds them, with one call for many extents where the filesystem maps them: a file of many
    /// short runs costs two seeks for each otherwise. Every byte outside the runs reads as zero.
    /// Nothing is written to the disk for it: an extent allocated and not written there yet may
    /// have its bytes in the page cache alone, and is seeked through.
    pub fn data(file: &impl AsFd, range: Range<u64>) -> Result<Vec<Range<u64>>> {
        let mapped = platform::FIEMAP
            .then(|| platform::extents(file, range.clone(), platform::State::AsItIs).ok());
        let Some(extents) = mapped.flatten() else {
            return DataExtents::collect(file, range);
        };
        let length = rustix::fs::fstat(file)
            .map_err(crate::error::os)
            .context(IoSnafu { op: "fstat" })?
            .st_size;
        let end = range.end.min(u64::try_from(length).unwrap_or(0));
        let mut runs = Vec::with_capacity(extents.len());
        for extent in extents {
            let found = extent.range();
            let part = found.start.max(range.start)..found.end.min(end);
            if part.is_empty() {
                continue;
            }
            if !extent.unwritten {
                push_joined(&mut runs, part);
                continue;
            }
            for run in DataExtents::new(file, part) {
                push_joined(&mut runs, run?);
            }
        }
        Ok(runs)
    }

    /// Whether files made in `dir` map their extents: `Ok` where `FS_IOC_FIEMAP` answers there,
    /// and everywhere off Linux, where nothing asks; else the refusal (tmpfs answers
    /// `EOPNOTSUPP`). A payload whose written allocation is read by its extents needs a directory
    /// that answers. It makes, writes and removes one small file.
    pub fn check_dir(dir: &Path) -> Result<()> {
        if !platform::FIEMAP {
            return Ok(());
        }
        // A name of its own for each probe: tests of one process probe at once.
        static PROBES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = PROBES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let probe = dir.join(format!(".extent-probe-{}-{n}", std::process::id()));
        let made = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&probe)
            .and_then(|file| {
                std::os::unix::fs::FileExt::write_all_at(&file, &[1u8; 4096], 0).map(|()| file)
            })
            .context(IoSnafu {
                op: "make an extent probe",
            });
        let answer = made.and_then(|file| FileMapping::extents(&file, 0..4096).map(drop));
        let _ = std::fs::remove_file(&probe);
        answer
    }

    /// The written allocation of `file` within `range`: each data run found with `SEEK_DATA`
    /// and `SEEK_HOLE`, less the extents allocated and never written.
    ///
    /// `SEEK_DATA` reports an unwritten extent as data once a read has brought its pages into
    /// the page cache, so on Linux each data run's extents are read and the unwritten ones
    /// dropped. Where the platform has no `FS_IOC_FIEMAP` it allocates no unwritten extent
    /// either, and the data runs are the written allocation.
    pub fn written(file: &impl AsFd, range: Range<u64>) -> Result<Vec<Range<u64>>> {
        let mut written = Vec::new();
        for run in DataExtents::new(file, range) {
            let run = run?;
            if platform::FIEMAP {
                let extents = FileMapping::extents(file, run.clone())?;
                subtract_unwritten(&run, &extents, &mut written);
            } else {
                push_joined(&mut written, run);
            }
        }
        Ok(written)
    }
}

/// Pushes the parts of `run` that no unwritten extent covers.
pub(crate) fn subtract_unwritten(run: &Range<u64>, extents: &[Extent], out: &mut Vec<Range<u64>>) {
    let mut at = run.start;
    let mut unwritten: Vec<Range<u64>> = extents
        .iter()
        .filter(|e| e.unwritten)
        .map(Extent::range)
        .collect();
    unwritten.sort_by_key(|r| r.start);
    for gap in unwritten {
        let gap = gap.start.max(run.start)..gap.end.min(run.end);
        if gap.is_empty() {
            continue;
        }
        if gap.start > at {
            push_joined(out, at..gap.start);
        }
        at = at.max(gap.end);
    }
    if at < run.end {
        push_joined(out, at..run.end);
    }
}

/// Pushes `range`, joined to the last range where they touch.
fn push_joined(out: &mut Vec<Range<u64>>, range: Range<u64>) {
    if range.is_empty() {
        return;
    }
    match out.last_mut() {
        Some(last) if last.end >= range.start => last.end = last.end.max(range.end),
        _ => out.push(range),
    }
}

#[cfg(target_os = "linux")]
mod platform {
    //! `FS_IOC_FIEMAP` through rustix's ioctl interface.

    use std::ffi::c_void;
    use std::ops::Range;
    use std::os::fd::AsFd;

    use rustix::ioctl::{Ioctl, IoctlOutput, Opcode, opcode};
    use snafu::ResultExt;

    use super::Extent;
    use crate::error::{IoSnafu, Result, os};

    pub(super) const FIEMAP: bool = true;

    /// Which state of the extents is asked.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(super) enum State {
        /// The one on the disk, once the filesystem has written its delayed allocations.
        OnDisk,
        /// The one of now: an extent whose bytes wait in the page cache is reported too.
        AsItIs,
    }

    const FIEMAP_FLAG_SYNC: u32 = 0x1;
    const FIEMAP_EXTENT_LAST: u32 = 0x1;
    const FIEMAP_EXTENT_UNWRITTEN: u32 = 0x800;
    const EXTENTS: usize = 256;

    /// `struct fiemap` without its trailing extents.
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Header {
        fm_start: u64,
        fm_length: u64,
        fm_flags: u32,
        fm_mapped_extents: u32,
        fm_extent_count: u32,
        fm_reserved: u32,
    }

    /// `struct fiemap_extent`.
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct RawExtent {
        fe_logical: u64,
        fe_physical: u64,
        fe_length: u64,
        fe_reserved64: [u64; 2],
        fe_flags: u32,
        fe_reserved: [u32; 3],
    }

    /// A `struct fiemap` followed by room for `EXTENTS` extents, as the kernel writes them.
    #[repr(C)]
    struct Request {
        header: Header,
        extents: [RawExtent; EXTENTS],
    }

    /// `FS_IOC_FIEMAP`: `_IOWR('f', 11, struct fiemap)`.
    const FS_IOC_FIEMAP: Opcode = opcode::read_write::<Header>(b'f', 11);

    struct Fiemap<'a>(&'a mut Request);

    // SAFETY: the opcode is `FS_IOC_FIEMAP`, and the pointer is to a `struct fiemap` whose
    // `fm_extent_count` is the number of `struct fiemap_extent` that follow it in the same
    // allocation, which is all the kernel reads or writes.
    #[allow(unsafe_code)]
    unsafe impl Ioctl for Fiemap<'_> {
        type Output = ();
        const IS_MUTATING: bool = true;

        fn opcode(&self) -> Opcode {
            FS_IOC_FIEMAP
        }

        fn as_ptr(&mut self) -> *mut c_void {
            std::ptr::from_mut::<Request>(self.0).cast()
        }

        unsafe fn output_from_ptr(
            _: IoctlOutput,
            _: *mut c_void,
        ) -> rustix::io::Result<Self::Output> {
            Ok(())
        }
    }

    #[allow(unsafe_code)]
    pub(super) fn extents(
        file: &impl AsFd,
        range: Range<u64>,
        state: State,
    ) -> Result<Vec<Extent>> {
        let mut out = Vec::new();
        let mut request = Box::new(Request {
            header: Header::default(),
            extents: [RawExtent::default(); EXTENTS],
        });
        let mut at = range.start;
        while at < range.end {
            request.header = Header {
                fm_start: at,
                fm_length: range.end - at,
                fm_flags: match state {
                    State::OnDisk => FIEMAP_FLAG_SYNC,
                    State::AsItIs => 0,
                },
                fm_mapped_extents: 0,
                fm_extent_count: EXTENTS as u32,
                fm_reserved: 0,
            };
            // SAFETY: `Fiemap` upholds the contract of `Ioctl` (see its impl); the request
            // lives across the call.
            unsafe { rustix::ioctl::ioctl(file.as_fd(), Fiemap(&mut request)) }
                .map_err(os)
                .context(IoSnafu {
                    op: "FS_IOC_FIEMAP",
                })?;
            let mapped = (request.header.fm_mapped_extents as usize).min(EXTENTS);
            if mapped == 0 {
                break;
            }
            let mut last = false;
            for raw in &request.extents[..mapped] {
                last |= raw.fe_flags & FIEMAP_EXTENT_LAST != 0;
                out.push(Extent {
                    logical: raw.fe_logical,
                    length: raw.fe_length,
                    unwritten: raw.fe_flags & FIEMAP_EXTENT_UNWRITTEN != 0,
                    last: raw.fe_flags & FIEMAP_EXTENT_LAST != 0,
                });
                at = at.max(raw.fe_logical.saturating_add(raw.fe_length));
            }
            if last {
                break;
            }
        }
        Ok(out)
    }
}

#[cfg(not(target_os = "linux"))]
mod platform {
    use std::ops::Range;
    use std::os::fd::AsFd;

    use super::Extent;
    use crate::error::{Result, UnsupportedSnafu};

    pub(super) const FIEMAP: bool = false;

    /// Which state of the extents is asked, where there is a call to ask by.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(super) enum State {
        OnDisk,
        AsItIs,
    }

    pub(super) fn extents(
        _file: &impl AsFd,
        _range: Range<u64>,
        _state: State,
    ) -> Result<Vec<Extent>> {
        UnsupportedSnafu {
            what: "FS_IOC_FIEMAP",
        }
        .fail()
    }
}

#[cfg(test)]
#[path = "mapping.test.rs"]
mod tests;
