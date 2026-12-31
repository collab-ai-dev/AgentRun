//! The file a flatten writes to: one that it makes, which goes again unless the flatten ends well,
//! or one that the node made for it. Its path comes from another process, so a flatten removes
//! nothing that it finds there, follows no link, and writes to nothing but a file of the image.

use std::fs::{File, OpenOptions};
use std::io;
use std::os::unix::fs::{FileExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use rustix::fs::OFlags;
use rustix::io::Errno;

use super::io_failed;
use crate::records::jobs::FlattenEnd;

/// A flatten's open output.
#[derive(Debug)]
pub(super) struct Output {
    file: File,
    /// Where this flatten made the file, until it ended well.
    made: Option<Made>,
}

#[derive(Debug)]
struct Made {
    path: PathBuf,
    device: u64,
    inode: u64,
}

fn refused(path: &Path, why: impl std::fmt::Display) -> FlattenEnd {
    FlattenEnd::Failed {
        reason: format!("the output {}: {why}", path.display()),
        retryable: false,
        out_of_space: false,
    }
}

impl Output {
    /// Makes the file at `path`, `bytes` long and all holes. A name that is taken is refused.
    pub(super) fn create(path: &Path, bytes: u64) -> Result<Self, FlattenEnd> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|error| io_failed("cannot make the output's directory", &error))?;
        }
        let file = (OpenOptions::new().write(true).create_new(true).mode(0o600))
            .open(path)
            .map_err(|error| match error.kind() {
                io::ErrorKind::AlreadyExists => refused(path, "the name is taken"),
                _ => io_failed("cannot open the output", &error),
            })?;
        let meta = file
            .metadata()
            .map_err(|error| io_failed("cannot read the output", &error))?;
        let output = Output {
            file,
            made: Some(Made {
                path: path.to_path_buf(),
                device: meta.dev(),
                inode: meta.ino(),
            }),
        };
        (output.file.set_len(bytes))
            .map_err(|error| io_failed("cannot size the output", &error))?;
        Ok(output)
    }

    /// Opens the file at `path` that the node made: a regular file of one name and, where
    /// `bytes` names a length, of that length.
    pub(super) fn existing(path: &Path, bytes: Option<u64>) -> Result<Self, FlattenEnd> {
        let flags = OFlags::NOFOLLOW | OFlags::NONBLOCK;
        let file = (OpenOptions::new().read(true).write(true))
            .custom_flags(flags.bits() as i32)
            .open(path)
            .map_err(|error| match Errno::from_io_error(&error) {
                Some(Errno::LOOP) => refused(path, "it is a symbolic link"),
                _ => io_failed("cannot open the output", &error),
            })?;
        let meta = file
            .metadata()
            .map_err(|error| io_failed("cannot read the output", &error))?;
        if !meta.is_file() {
            return Err(refused(path, "it is no regular file"));
        }
        if meta.nlink() != 1 {
            return Err(refused(path, format!("it has {} names", meta.nlink())));
        }
        if let Some(bytes) = bytes
            && meta.len() != bytes
        {
            let len = meta.len();
            return Err(refused(
                path,
                format!("it is of {len} bytes, and the image of {bytes}"),
            ));
        }
        Ok(Output { file, made: None })
    }

    /// The open file.
    pub(super) fn file(&self) -> &File {
        &self.file
    }

    /// Makes the bytes at `offset` read as `zeros`, which is as long as they are: a hole, or
    /// zeros where the filesystem makes none. Answers the bytes written.
    pub(super) fn zero(&self, offset: u64, zeros: &[u8]) -> io::Result<u64> {
        if punch(&self.file, offset, zeros.len() as u64)? {
            return Ok(0);
        }
        self.file.write_all_at(zeros, offset)?;
        Ok(zeros.len() as u64)
    }

    /// The flatten ended well: what it made stays.
    pub(super) fn keep(mut self) {
        self.made = None;
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        let Some(made) = self.made.take() else {
            return;
        };
        // Another file may have the name by now: it is not this flatten's.
        let is_ours = std::fs::symlink_metadata(&made.path)
            .is_ok_and(|meta| (meta.dev(), meta.ino()) == (made.device, made.inode));
        if is_ours && let Err(error) = std::fs::remove_file(&made.path) {
            tracing::warn!(path = %made.path.display(), %error, "an unfinished flatten's output was not removed");
        }
    }
}

/// Makes a hole of the bytes; `false` where the filesystem makes none.
#[cfg(target_os = "linux")]
fn punch(file: &File, offset: u64, len: u64) -> io::Result<bool> {
    use rustix::fs::{FallocateFlags, fallocate};
    let flags = FallocateFlags::PUNCH_HOLE | FallocateFlags::KEEP_SIZE;
    match fallocate(file, flags, offset, len) {
        Ok(()) => Ok(true),
        Err(Errno::OPNOTSUPP | Errno::NOSYS) => Ok(false),
        Err(error) => Err(error.into()),
    }
}

/// No hole is made where no node runs.
#[cfg(not(target_os = "linux"))]
fn punch(_file: &File, _offset: u64, _len: u64) -> io::Result<bool> {
    Ok(false)
}
