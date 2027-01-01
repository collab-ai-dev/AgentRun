//! The data runs of a file, found with `SEEK_DATA` and `SEEK_HOLE`.

use std::ops::Range;
use std::os::fd::{AsFd, BorrowedFd};

use snafu::ResultExt;

use crate::error::{IoSnafu, Result, os};

/// An iterator over the data runs of a file within a byte range, in offset order and apart.
///
/// Each run is found with one `SEEK_DATA` and one `SEEK_HOLE`, so a file of holes costs nothing
/// in its size. Where the platform or the filesystem offers no `SEEK_DATA`, the range (up to the
/// file's end) is one data run: every byte outside the runs reads as zero either way, which is
/// all a caller may rely on.
///
/// The seeks move the descriptor's file offset; positional I/O on the same descriptor is not
/// affected, but two scans of one descriptor must not run at once.
#[derive(Debug)]
pub struct DataExtents<'f> {
    fd: BorrowedFd<'f>,
    cursor: u64,
    end: u64,
    state: State,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    /// Not seeked yet: the first seek decides whether the platform seeks for data.
    First,
    Seeking,
    Done,
}

impl<'f> DataExtents<'f> {
    /// The data runs of `file` within `range`.
    pub fn new(file: &'f impl AsFd, range: Range<u64>) -> Self {
        DataExtents {
            fd: file.as_fd(),
            cursor: range.start,
            end: range.end,
            state: if range.start < range.end {
                State::First
            } else {
                State::Done
            },
        }
    }

    /// Every data run of `file` within `range`.
    pub fn collect(file: &'f impl AsFd, range: Range<u64>) -> Result<Vec<Range<u64>>> {
        DataExtents::new(file, range).collect()
    }

    /// The whole rest of the range up to the file's end, as one run.
    fn whole(&mut self) -> Result<Option<Range<u64>>> {
        self.state = State::Done;
        let length = rustix::fs::fstat(self.fd)
            .map_err(os)
            .context(IoSnafu { op: "fstat" })?
            .st_size;
        let end = self.end.min(u64::try_from(length).unwrap_or(0));
        Ok((self.cursor < end).then_some(self.cursor..end))
    }

    fn next_run(&mut self) -> Result<Option<Range<u64>>> {
        if self.state == State::Done || self.cursor >= self.end {
            self.state = State::Done;
            return Ok(None);
        }
        let start = match seek_data(self.fd, self.cursor) {
            Seek::Found(start) => start,
            Seek::End => {
                self.state = State::Done;
                return Ok(None);
            }
            Seek::Unsupported if self.state == State::First => return self.whole(),
            Seek::Unsupported => {
                return Err(os(rustix::io::Errno::INVAL)).context(IoSnafu { op: "SEEK_DATA" });
            }
            Seek::Failed(errno) => return Err(os(errno)).context(IoSnafu { op: "SEEK_DATA" }),
        };
        self.state = State::Seeking;
        if start >= self.end {
            self.state = State::Done;
            return Ok(None);
        }
        let hole = match seek_hole(self.fd, start) {
            Seek::Found(hole) => hole,
            // The data run reaches the file's end.
            Seek::End | Seek::Unsupported => self.end,
            Seek::Failed(errno) => return Err(os(errno)).context(IoSnafu { op: "SEEK_HOLE" }),
        };
        let stop = hole.min(self.end).max(start);
        self.cursor = stop;
        if stop >= self.end {
            self.state = State::Done;
        }
        Ok(Some(start..stop))
    }
}

/// The first byte at or after `from` and before `end` that `file` holds data at: one seek. None
/// where only a hole is left; `from` itself on a filesystem that does not tell holes.
pub fn data_from(file: &impl AsFd, from: u64, end: u64) -> Result<Option<u64>> {
    if from >= end {
        return Ok(None);
    }
    match seek_data(file.as_fd(), from) {
        Seek::Found(start) => Ok((start < end).then_some(start)),
        Seek::End => Ok(None),
        Seek::Unsupported => Ok(Some(from)),
        Seek::Failed(errno) => Err(os(errno)).context(IoSnafu { op: "SEEK_DATA" }),
    }
}

impl Iterator for DataExtents<'_> {
    type Item = Result<Range<u64>>;

    fn next(&mut self) -> Option<Self::Item> {
        match self.next_run() {
            Ok(Some(run)) if run.is_empty() => self.next(),
            Ok(Some(run)) => Some(Ok(run)),
            Ok(None) => None,
            Err(error) => {
                self.state = State::Done;
                Some(Err(error))
            }
        }
    }
}

/// What a seek found.
enum Seek {
    Found(u64),
    /// No data (or no hole) at or after the offset: the file's end.
    End,
    /// The platform or the filesystem does not seek for data.
    Unsupported,
    Failed(rustix::io::Errno),
}

#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_vendor = "apple",
    target_os = "freebsd"
))]
fn seek(fd: BorrowedFd<'_>, pos: rustix::fs::SeekFrom) -> Seek {
    use rustix::io::Errno;
    match rustix::fs::seek(fd, pos) {
        Ok(at) => Seek::Found(at),
        Err(Errno::NXIO) => Seek::End,
        Err(Errno::INVAL | Errno::NOTSUP | Errno::NOSYS) => Seek::Unsupported,
        Err(errno) => Seek::Failed(errno),
    }
}

#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_vendor = "apple",
    target_os = "freebsd"
))]
fn seek_data(fd: BorrowedFd<'_>, offset: u64) -> Seek {
    seek(fd, rustix::fs::SeekFrom::Data(offset))
}

#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_vendor = "apple",
    target_os = "freebsd"
))]
fn seek_hole(fd: BorrowedFd<'_>, offset: u64) -> Seek {
    seek(fd, rustix::fs::SeekFrom::Hole(offset))
}

// A platform with no SEEK_DATA: the whole file is one data run.
#[cfg(not(any(
    target_os = "linux",
    target_os = "android",
    target_vendor = "apple",
    target_os = "freebsd"
)))]
fn seek_data(_fd: BorrowedFd<'_>, _offset: u64) -> Seek {
    Seek::Unsupported
}

#[cfg(not(any(
    target_os = "linux",
    target_os = "android",
    target_vendor = "apple",
    target_os = "freebsd"
)))]
fn seek_hole(_fd: BorrowedFd<'_>, _offset: u64) -> Seek {
    Seek::Unsupported
}

#[cfg(test)]
#[path = "extents.test.rs"]
mod tests;
