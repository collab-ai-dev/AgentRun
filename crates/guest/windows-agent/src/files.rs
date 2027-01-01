//! The file operations of a transfer and a stat, over the standard library: positional writes and
//! reads, an atomic upload written beside its target and moved over it (a move that replaces the
//! target), and a stat with the native attributes and no POSIX mode.

use std::fs::{File, Metadata, OpenOptions, Permissions};
use std::io;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::UNIX_EPOCH;

use agentrun_guest_wire::AgentError;
use agentrun_guest_wire::operations::{
    FileKind, FileStatRequest, FileStatResponse, TransferCommit,
};

use crate::platform::{DownloadSource, UploadOpen, UploadSink};
use crate::refusal::{invalid, io as io_refusal, not_found};

#[cfg(unix)]
fn write_at(file: &File, offset: u64, data: &[u8]) -> io::Result<()> {
    std::os::unix::fs::FileExt::write_all_at(file, data, offset)
}

#[cfg(windows)]
fn write_at(file: &File, mut offset: u64, mut data: &[u8]) -> io::Result<()> {
    while !data.is_empty() {
        let written = std::os::windows::fs::FileExt::seek_write(file, data, offset)?;
        if written == 0 {
            return Err(io::ErrorKind::WriteZero.into());
        }
        data = &data[written..];
        offset += written as u64;
    }
    Ok(())
}

#[cfg(unix)]
fn read_at(file: &File, offset: u64, buf: &mut [u8]) -> io::Result<usize> {
    std::os::unix::fs::FileExt::read_at(file, buf, offset)
}

#[cfg(windows)]
fn read_at(file: &File, offset: u64, buf: &mut [u8]) -> io::Result<usize> {
    std::os::windows::fs::FileExt::seek_read(file, buf, offset)
}

/// A file's native attributes.
#[cfg(windows)]
pub fn attributes(metadata: &Metadata) -> Option<u64> {
    Some(u64::from(
        std::os::windows::fs::MetadataExt::file_attributes(metadata),
    ))
}

/// A file's native attributes: none outside Windows.
#[cfg(not(windows))]
pub fn attributes(_metadata: &Metadata) -> Option<u64> {
    None
}

/// How often an upload takes another name for its staging file: an agent that ended without
/// removing its own, under the process ID of this one, left one behind.
const STAGING_ATTEMPTS: usize = 64;

/// Creates the file an atomic upload writes before it replaces `path`: beside it, under a name
/// that no other upload has, and never a file or a link that is there already.
fn create_staging(path: &str) -> io::Result<(File, String)> {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let mut attempts = 0;
    loop {
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let staging = format!("{path}.agentrun-upload-{}-{number}", std::process::id());
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&staging)
        {
            Ok(file) => return Ok((file, staging)),
            Err(error)
                if error.kind() == io::ErrorKind::AlreadyExists && attempts < STAGING_ATTEMPTS =>
            {
                attempts += 1;
            }
            Err(error) => return Err(error),
        }
    }
}

struct InPlace {
    file: File,
}

impl UploadSink for InPlace {
    fn write_at(&mut self, offset: u64, data: &[u8]) -> io::Result<()> {
        write_at(&self.file, offset, data)
    }

    fn commit(self: Box<Self>) -> io::Result<()> {
        Ok(())
    }

    fn abort(self: Box<Self>) {}
}

/// The file an atomic upload writes: removed with this unless it was moved.
struct Atomic {
    file: Option<File>,
    staging: String,
    target: String,
    keep: Option<Permissions>,
    moved: bool,
}

impl Drop for Atomic {
    fn drop(&mut self) {
        // An open file is not removed.
        drop(self.file.take());
        if !self.moved {
            let _ = std::fs::remove_file(&self.staging);
        }
    }
}

impl UploadSink for Atomic {
    fn write_at(&mut self, offset: u64, data: &[u8]) -> io::Result<()> {
        match &self.file {
            Some(file) => write_at(file, offset, data),
            None => Err(io::ErrorKind::NotConnected.into()),
        }
    }

    fn commit(mut self: Box<Self>) -> io::Result<()> {
        drop(self.file.take());
        if let Some(permissions) = self.keep.take() {
            std::fs::set_permissions(&self.staging, permissions)?;
        }
        std::fs::rename(&self.staging, &self.target)?;
        self.moved = true;
        Ok(())
    }

    fn abort(self: Box<Self>) {}
}

/// The most links that lead to an upload's target.
const LINKS_MOST: usize = 40;

/// The path that `path` names once its links are followed, whether or not a file is there.
fn landed(path: &str) -> io::Result<String> {
    let mut path = std::path::PathBuf::from(path);
    for _ in 0..LINKS_MOST {
        let Ok(next) = std::fs::read_link(&path) else {
            return (path.into_os_string().into_string())
                .map_err(|_| io::Error::other("a link to a name that is not Unicode"));
        };
        path = match path.parent() {
            Some(parent) => parent.join(next),
            None => next,
        };
    }
    Err(io::Error::other("too many links lead to the file"))
}

/// Opens an upload's file.
pub fn open_upload(open: &UploadOpen) -> Result<Box<dyn UploadSink>, AgentError> {
    let existing = match std::fs::metadata(&open.path) {
        Ok(metadata) => Some(metadata),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(io_refusal("read the upload's target", &error)),
    };
    if existing.as_ref().is_some_and(Metadata::is_dir) {
        return Err(invalid(format!("{} is a directory", open.path)));
    }
    if existing.is_none() && !open.create {
        return Err(not_found(format!("{} does not exist", open.path)));
    }
    match open.commit {
        TransferCommit::InPlace => {
            let file = OpenOptions::new()
                .write(true)
                .create(open.create)
                .truncate(open.truncate)
                .open(&open.path)
                .map_err(|error| io_refusal("open the upload's file", &error))?;
            Ok(Box::new(InPlace { file }))
        }
        TransferCommit::Atomic => {
            if existing.as_ref().is_some_and(|found| !found.is_file()) {
                let path = &open.path;
                return Err(invalid(format!("{path} is not a file to replace")));
            }
            let target = landed(&open.path)
                .map_err(|error| io_refusal("follow the upload's target", &error))?;
            let (file, staging) = create_staging(&target)
                .map_err(|error| io_refusal("create the upload's staging file", &error))?;
            Ok(Box::new(Atomic {
                file: Some(file),
                staging,
                target,
                keep: existing.map(|metadata| metadata.permissions()),
                moved: false,
            }))
        }
    }
}

struct Source {
    file: File,
}

impl DownloadSource for Source {
    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> io::Result<usize> {
        read_at(&self.file, offset, buf)
    }
}

/// Whether a file is a FIFO or a socket, which a transfer refuses.
#[cfg(unix)]
fn is_stream(metadata: &Metadata) -> bool {
    use std::os::unix::fs::FileTypeExt;
    let kind = metadata.file_type();
    kind.is_fifo() || kind.is_socket()
}

#[cfg(not(unix))]
fn is_stream(_metadata: &Metadata) -> bool {
    false
}

/// Opens a download's file: its source and its size.
pub fn open_download(path: &str) -> Result<(Box<dyn DownloadSource>, u64), AgentError> {
    let file = File::open(path).map_err(|error| io_refusal("open the file", &error))?;
    let metadata = file
        .metadata()
        .map_err(|error| io_refusal("read the file's metadata", &error))?;
    if metadata.is_dir() {
        return Err(invalid(format!("{path} is a directory")));
    }
    if is_stream(&metadata) {
        return Err(invalid(format!("{path} is a FIFO or a socket")));
    }
    Ok((Box::new(Source { file }), metadata.len()))
}

/// A path's metadata: its kind, size, modification time and native attributes, with no POSIX
/// mode.
pub fn stat(request: &FileStatRequest) -> Result<FileStatResponse, AgentError> {
    let metadata = if request.follow_symlinks.unwrap_or(true) {
        std::fs::metadata(&request.path)
    } else {
        std::fs::symlink_metadata(&request.path)
    }
    .map_err(|error| io_refusal("read the path's metadata", &error))?;
    let kind = metadata.file_type();
    let kind = if kind.is_symlink() {
        FileKind::Symlink
    } else if kind.is_dir() {
        FileKind::Directory
    } else if kind.is_file() {
        FileKind::Regular
    } else {
        FileKind::Other
    };
    let modified_unix_nanos = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |since| {
            u64::try_from(since.as_nanos()).unwrap_or(u64::MAX)
        });
    Ok(FileStatResponse {
        kind,
        mode: None,
        modified_unix_nanos,
        path: request.path.clone(),
        size: metadata.len(),
        windows_attributes: attributes(&metadata),
    })
}

#[cfg(test)]
#[path = "files.test.rs"]
mod tests;
