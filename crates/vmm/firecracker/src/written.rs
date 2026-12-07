//! Written pages: where a VMM learns the pages its guest wrote, and the ranges a guest mapped
//! privately from files gave back.
//!
//! A VM restored from a file takes its written pages from pagemap until its first capture after
//! which it runs on; it then moves to KVM's dirty log while still paused. The record of the
//! source commits last: the owner manifest says `dirty_log` before the VMM is asked, so a switch
//! that succeeded and a scan that failed after it never lose pages.
//!
//! The ranges a guest gave back are read from the paused VMM's `/proc/<pid>/maps`, matched by
//! device and inode, never by path: a matched mapping of file bytes `[start, end)` covers image
//! bytes `[start - shift, end - shift)`; what no mapping covers is unmapped, and given back is
//! unmapped less written.

use std::ops::Range;

use agentrun_vmm_driver::FileIdentity;

use crate::error::{FirecrackerError, Result};

/// One line of `/proc/<pid>/maps` that maps a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MapsLine {
    pub start: u64,
    pub end: u64,
    /// The file offset of `start`.
    pub offset: u64,
    pub major: u32,
    pub minor: u32,
    pub inode: u64,
}

impl MapsLine {
    /// The file bytes the line maps.
    pub fn file_range(&self) -> Range<u64> {
        self.offset..self.offset.saturating_add(self.end - self.start)
    }
}

/// Parses the lines of a maps text that map a file (inode not 0); other lines are skipped, and a
/// line that does not parse refuses the text.
pub fn parse_maps(text: &str) -> Result<Vec<MapsLine>> {
    let refuse = |line: &str| {
        FirecrackerError::refused(format!("a maps line that does not parse: `{line}`"))
    };
    let mut out = Vec::new();
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        let mut fields = line.split_ascii_whitespace();
        let (Some(range), Some(_perms), Some(offset), Some(dev), Some(inode)) = (
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
        ) else {
            return Err(refuse(line));
        };
        let (start, end) = range.split_once('-').ok_or_else(|| refuse(line))?;
        let (major, minor) = dev.split_once(':').ok_or_else(|| refuse(line))?;
        let hex = |text: &str| u64::from_str_radix(text, 16).map_err(|_| refuse(line));
        let inode: u64 = inode.parse().map_err(|_| refuse(line))?;
        if inode == 0 {
            continue;
        }
        let start = hex(start)?;
        let end = hex(end)?;
        if end <= start {
            return Err(refuse(line));
        }
        out.push(MapsLine {
            start,
            end,
            offset: hex(offset)?,
            major: u32::try_from(hex(major)?).map_err(|_| refuse(line))?,
            minor: u32::try_from(hex(minor)?).map_err(|_| refuse(line))?,
            inode,
        });
    }
    Ok(out)
}

/// The major and minor of a device number as Linux encodes `st_dev`.
pub fn split_dev(dev: u64) -> (u32, u32) {
    let major = ((dev >> 8) & 0xfff) | ((dev >> 32) & !0xfff);
    let minor = (dev & 0xff) | ((dev >> 12) & !0xff);
    (
        u32::try_from(major).unwrap_or(u32::MAX),
        u32::try_from(minor).unwrap_or(u32::MAX),
    )
}

/// A file whose mappings cover image bytes: the base (shift 0), or a local layer (shift its
/// payload offset).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MappedSource {
    pub identity: FileIdentity,
    /// File offset less image offset.
    pub shift: u64,
    /// Whether the file holds data the VMM must map (a base with data).
    pub holds_data: bool,
}

/// The files whose mappings cover image bytes of a VM restored over the base `base`: the base,
/// then each layer the restore lent, which the VMM maps runs of. `None` where the lent layers are
/// not known: a range a layer maps would read as given back, so none is read.
pub fn mapped_sources(
    base: FileIdentity,
    layers: Option<&[MappedSource]>,
) -> Option<Vec<MappedSource>> {
    let layers = layers?;
    Some(
        std::iter::once(MappedSource {
            identity: base,
            shift: 0,
            holds_data: true,
        })
        .chain(layers.iter().copied())
        .collect(),
    )
}

/// The image ranges a guest gave back: `[0, image_bytes)` less what every source's mappings cover,
/// less `written`. A source that holds data and of which nothing is mapped refuses the read.
pub fn given_back(
    lines: &[MapsLine],
    sources: &[MappedSource],
    image_bytes: u64,
    written: &[Range<u64>],
) -> Result<Vec<Range<u64>>> {
    let mut covered: Vec<Range<u64>> = Vec::new();
    for source in sources {
        let (major, minor) = split_dev(source.identity.dev);
        let mut any = false;
        for line in lines
            .iter()
            .filter(|l| l.major == major && l.minor == minor && l.inode == source.identity.ino)
        {
            let file = line.file_range();
            if file.end <= source.shift {
                continue;
            }
            any = true;
            let start = file.start.saturating_sub(source.shift);
            let end = (file.end - source.shift).min(image_bytes);
            if start < end {
                covered.push(start..end);
            }
        }
        if !any && source.holds_data {
            return Err(FirecrackerError::refused(
                "the VMM maps nothing of a memory file that holds data",
            ));
        }
    }
    let unmapped = subtract(std::slice::from_ref(&(0..image_bytes)), &covered);
    Ok(subtract(&unmapped, written))
}

/// `from` less every range of `less`, both as sorted disjoint ranges in the result.
pub fn subtract(from: &[Range<u64>], less: &[Range<u64>]) -> Vec<Range<u64>> {
    let mut less: Vec<Range<u64>> = less.iter().filter(|r| r.start < r.end).cloned().collect();
    less.sort_by_key(|r| r.start);
    let mut out = Vec::new();
    for range in from.iter().filter(|r| r.start < r.end) {
        let mut cursor = range.start;
        for cut in &less {
            if cut.end <= cursor || cut.start >= range.end {
                continue;
            }
            if cut.start > cursor {
                out.push(cursor..cut.start);
            }
            cursor = cursor.max(cut.end);
            if cursor >= range.end {
                break;
            }
        }
        if cursor < range.end {
            out.push(cursor..range.end);
        }
    }
    out
}

/// Opens a VMM's `/proc/<pid>/pagemap` with `CAP_SYS_ADMIN` lowered on this thread for the
/// open, so the descriptor shows no page frame number.
#[cfg(target_os = "linux")]
pub fn open_pagemap(pid: u32) -> std::io::Result<std::os::fd::OwnedFd> {
    caps::without_sys_admin(|| {
        std::fs::File::open(format!("/proc/{pid}/pagemap")).map(std::os::fd::OwnedFd::from)
    })
}

/// Off Linux there is no pagemap.
#[cfg(not(target_os = "linux"))]
pub fn open_pagemap(pid: u32) -> std::io::Result<std::os::fd::OwnedFd> {
    let _ = pid;
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "a pagemap is opened only on Linux",
    ))
}

#[cfg(target_os = "linux")]
mod caps {
    use std::io;

    const CAP_SYS_ADMIN: u32 = 21;
    const VERSION_3: u32 = 0x2008_0522;

    #[repr(C)]
    struct Header {
        version: u32,
        pid: i32,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Data {
        effective: u32,
        permitted: u32,
        inheritable: u32,
    }

    #[allow(unsafe_code)]
    fn get() -> io::Result<[Data; 2]> {
        let mut header = Header {
            version: VERSION_3,
            pid: 0,
        };
        let mut data = [Data::default(); 2];
        // SAFETY: `capget` writes two `Data` records (version 3) into `data` and reads `header`;
        // both are live, exclusive and of the kernel's layout for the duration of the call.
        let answer = unsafe {
            libc::syscall(
                libc::SYS_capget,
                &mut header as *mut Header,
                data.as_mut_ptr(),
            )
        };
        if answer != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(data)
    }

    #[allow(unsafe_code)]
    fn set(data: &[Data; 2]) -> io::Result<()> {
        let mut header = Header {
            version: VERSION_3,
            pid: 0,
        };
        // SAFETY: `capset` reads `header` and two `Data` records of the kernel's version-3
        // layout; pid 0 names this thread only.
        let answer =
            unsafe { libc::syscall(libc::SYS_capset, &mut header as *mut Header, data.as_ptr()) };
        if answer != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    /// Runs `open` with `CAP_SYS_ADMIN` out of this thread's effective set, then puts it back.
    pub(super) fn without_sys_admin<T>(open: impl FnOnce() -> io::Result<T>) -> io::Result<T> {
        let before = get()?;
        let had = before[0].effective & (1 << CAP_SYS_ADMIN) != 0;
        if had {
            let mut lowered = before;
            lowered[0].effective &= !(1 << CAP_SYS_ADMIN);
            set(&lowered)?;
        }
        let opened = open();
        if had {
            set(&before)?;
        }
        opened
    }
}

#[cfg(test)]
#[path = "written.test.rs"]
mod tests;
