//! The copy of a file by its data extents.

use std::fs::{self, File};
use std::os::unix::fs::{FileExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use snafu::{OptionExt, ResultExt, ensure};

use crate::error::{IoSnafu, PathSnafu, Result, ShortReadSnafu};
use crate::extents::DataExtents;

/// What a copy wrote.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct CopyReport {
    /// The copy's length, the source's.
    pub length: u64,
    /// The bytes of the data extents copied.
    pub data_bytes: u64,
    /// The data extents copied.
    pub extents: u64,
}

/// A copy of a file by its data extents through a buffer: the copy keeps the source's holes,
/// and never shares an extent with it (no clone, no `copy_file_range`, which a filesystem with
/// reflinks answers by sharing extents under the source's inode locks).
#[derive(Clone, Copy, Debug)]
pub struct ExtentCopy {
    buffer: usize,
}

impl Default for ExtentCopy {
    fn default() -> Self {
        ExtentCopy {
            buffer: Self::BUFFER,
        }
    }
}

/// Distinguishes the staged names of the copies of one process.
static STAGED: AtomicU64 = AtomicU64::new(0);

impl ExtentCopy {
    /// The copy buffer: 1 MiB.
    pub const BUFFER: usize = 1 << 20;

    /// A copy through a buffer of [`ExtentCopy::BUFFER`] bytes.
    pub fn new() -> Self {
        Self::default()
    }

    /// A copy through a buffer of `bytes` bytes, at least 4096.
    pub fn with_buffer(bytes: usize) -> Self {
        ExtentCopy {
            buffer: bytes.max(4096),
        }
    }

    /// Copies `source` into `target`, which is open for writing: sets the target's length to
    /// the source's, then copies each data extent at its offset. Nothing is synced.
    pub fn copy(&self, source: &File, target: &File) -> Result<CopyReport> {
        let length = source
            .metadata()
            .context(IoSnafu {
                op: "stat the source",
            })?
            .len();
        target.set_len(length).context(IoSnafu {
            op: "set the copy's length",
        })?;
        let mut report = CopyReport {
            length,
            ..CopyReport::default()
        };
        let mut buffer = vec![0u8; self.buffer];
        for run in DataExtents::new(source, 0..length) {
            let run = run?;
            report.extents += 1;
            let mut at = run.start;
            while at < run.end {
                let n = usize::try_from(run.end - at).map_or(buffer.len(), |n| n.min(buffer.len()));
                let read = read_full(source, &mut buffer[..n], at)?;
                ensure!(
                    read == n,
                    ShortReadSnafu {
                        offset: at,
                        expected: n as u64,
                        actual: read as u64,
                    }
                );
                target.write_all_at(&buffer[..n], at).context(IoSnafu {
                    op: "write the copy",
                })?;
                at += n as u64;
                report.data_bytes += n as u64;
            }
        }
        Ok(report)
    }

    /// Copies the file at `source` to `target`: into a staged name beside the target, created
    /// new with mode 0600, then gives it the source's mode and renames it onto the target. A
    /// failure removes the staged name only. Nothing is synced.
    pub fn copy_to(&self, source: &Path, target: &Path) -> Result<CopyReport> {
        let staged = staged_name(target)?;
        let result = self.copy_staged(source, &staged, target);
        if result.is_err() {
            let _ = fs::remove_file(&staged);
        }
        result
    }

    fn copy_staged(&self, source: &Path, staged: &Path, target: &Path) -> Result<CopyReport> {
        let from = File::open(source).context(IoSnafu {
            op: "open the source",
        })?;
        let to = File::options()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(staged)
            .context(IoSnafu {
                op: "create the staged copy",
            })?;
        let report = self.copy(&from, &to)?;
        let permissions = from
            .metadata()
            .context(IoSnafu {
                op: "stat the source",
            })?
            .permissions();
        to.set_permissions(permissions).context(IoSnafu {
            op: "set the copy's mode",
        })?;
        drop(to);
        fs::rename(staged, target).context(IoSnafu {
            op: "rename the copy into place",
        })?;
        Ok(report)
    }
}

/// `.<name>.copy.<pid>.<n>` beside `target`.
fn staged_name(target: &Path) -> Result<PathBuf> {
    let display = || PathSnafu {
        path: target.display().to_string(),
    };
    let name = target.file_name().context(display())?;
    let dir = target.parent().context(display())?;
    let n = STAGED.fetch_add(1, Ordering::Relaxed);
    let mut staged = std::ffi::OsString::from(".");
    staged.push(name);
    staged.push(format!(".copy.{}.{n}", std::process::id()));
    Ok(dir.join(staged))
}

/// Reads until `buf` is full or the file ends; returns the bytes read.
pub(crate) fn read_full(file: &File, buf: &mut [u8], offset: u64) -> Result<usize> {
    let mut done = 0;
    while done < buf.len() {
        match file.read_at(&mut buf[done..], offset + done as u64) {
            Ok(0) => break,
            Ok(n) => done += n,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(error) => {
                return Err(error).context(IoSnafu {
                    op: "read the source",
                });
            }
        }
    }
    Ok(done)
}

#[cfg(test)]
#[path = "copy.test.rs"]
mod tests;
