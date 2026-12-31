//! Files on a Unix guest: an upload's file, a download's file and a path's metadata, the parts a
//! Unix platform shares. Only regular files and devices move; no call syncs the disk.
//!
//! An in-place upload writes into the file as bytes arrive. An atomic upload writes
//! `.<name>.agentrun-upload.<id>` beside the target and renames it over the target after the
//! last byte. The target is what a link names, not the link. It keeps the replaced file's owner,
//! and its mode unless the open names one. An upload that ends in any other way leaves no file.

use std::fs::{File, Metadata, OpenOptions};
use std::io::{self, ErrorKind, Seek, SeekFrom};
use std::os::unix::fs::{FileExt, FileTypeExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use agentrun_guest_wire::AgentError;
use agentrun_guest_wire::operations::{
    FileKind, FileStatRequest, FileStatResponse, TransferCommit,
};

use crate::error::{conflict, internal, invalid, not_found, refusal};
use crate::platform::{DownloadSource, UploadOpen, UploadSink};

/// The mode of a file an upload creates when the open names none.
pub const DEFAULT_MODE: u32 = 0o644;

/// The refusal of an I/O error on `path`.
pub fn io_refusal(error: &io::Error, path: &str) -> AgentError {
    match error.kind() {
        ErrorKind::NotFound => not_found(format!("{path}: no such file or directory")),
        ErrorKind::PermissionDenied => refusal(
            agentrun_guest_wire::AgentErrorCode::PermissionDenied,
            format!("{path}: permission denied"),
        ),
        ErrorKind::AlreadyExists => conflict(format!("{path}: exists")),
        _ => internal(format!("{path}: {error}")),
    }
}

fn absolute(path: &str) -> Result<&Path, AgentError> {
    let path = Path::new(path);
    if !path.is_absolute() {
        return Err(invalid("a path is absolute"));
    }
    Ok(path)
}

/// Refuses a type that does not move: a FIFO, a socket, a directory.
pub fn movable(metadata: &Metadata, path: &str) -> Result<(), AgentError> {
    let kind = metadata.file_type();
    if kind.is_file() || kind.is_block_device() || kind.is_char_device() {
        Ok(())
    } else {
        Err(invalid(format!(
            "{path}: only regular files and devices move"
        )))
    }
}

/// An in-place upload's file.
#[derive(Debug)]
struct InPlace {
    file: File,
}

impl UploadSink for InPlace {
    fn write_at(&mut self, offset: u64, data: &[u8]) -> io::Result<()> {
        self.file.write_all_at(data, offset)
    }

    fn commit(self: Box<Self>) -> io::Result<()> {
        Ok(())
    }

    fn abort(self: Box<Self>) {}
}

/// Refuses an atomic upload over `metadata`: a rename would put a file in a device's place.
pub fn replaceable(metadata: &Metadata, path: &str) -> Result<(), AgentError> {
    match metadata.file_type().is_file() {
        true => Ok(()),
        false => Err(invalid(format!(
            "{path}: an atomic upload replaces a regular file"
        ))),
    }
}

/// Gives the file of an atomic upload what it goes on with: the owner of the file it replaces,
/// else `created`, where one is named; and the mode the open named, else the replaced file's.
pub fn settle(
    file: &File,
    replaced: Option<&Metadata>,
    mode: Option<u32>,
    created: Option<(u32, u32)>,
) -> io::Result<()> {
    let owner = replaced.map(|file| (file.uid(), file.gid())).or(created);
    let own = file.metadata()?;
    if let Some((uid, gid)) = owner
        && (uid, gid) != (own.uid(), own.gid())
    {
        std::os::unix::fs::fchown(file, Some(uid), Some(gid))?;
    }
    // After the owner: a change of it takes some bits of the mode away.
    let kept = replaced.map(|file| file.permissions().mode() & 0o7777);
    let mode = mode.or(kept).unwrap_or(DEFAULT_MODE);
    file.set_permissions(std::fs::Permissions::from_mode(mode))
}

/// The most links that lead to an upload's target.
pub const LINKS_MOST: usize = 40;

/// The path that `path` names once its links are followed, whether or not a file is there.
fn landed(path: &Path) -> io::Result<PathBuf> {
    let mut path = path.to_path_buf();
    for _ in 0..LINKS_MOST {
        let Ok(next) = std::fs::read_link(&path) else {
            return Ok(path);
        };
        path = path.parent().unwrap_or(Path::new("/")).join(next);
    }
    Err(io::Error::other("too many links lead to the file"))
}

/// An atomic upload's file beside its target: removed with this unless it was renamed.
#[derive(Debug)]
struct Beside {
    path: PathBuf,
    renamed: bool,
}

impl Beside {
    /// Creates the file at `path`, which nobody else names. One that an agent before this left
    /// there goes; a link is never written through.
    fn create(path: PathBuf) -> io::Result<(Beside, File)> {
        let create = || {
            let mut options = OpenOptions::new();
            options.write(true).create_new(true).mode(0o600);
            options.open(&path)
        };
        let file = match create() {
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                std::fs::remove_file(&path)?;
                create()?
            }
            created => created?,
        };
        let renamed = false;
        Ok((Beside { path, renamed }, file))
    }
}

impl Drop for Beside {
    fn drop(&mut self) {
        if !self.renamed {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

#[derive(Debug)]
struct Atomic {
    file: File,
    beside: Beside,
    target: PathBuf,
    mode: Option<u32>,
}

impl UploadSink for Atomic {
    fn write_at(&mut self, offset: u64, data: &[u8]) -> io::Result<()> {
        self.file.write_all_at(data, offset)
    }

    fn commit(mut self: Box<Self>) -> io::Result<()> {
        let replaced = std::fs::metadata(&self.target).ok();
        settle(&self.file, replaced.as_ref(), self.mode, None)?;
        std::fs::rename(&self.beside.path, &self.target)?;
        self.beside.renamed = true;
        Ok(())
    }

    fn abort(self: Box<Self>) {}
}

/// An in-place upload's sink over its open file.
pub fn in_place(file: File) -> Box<dyn UploadSink> {
    Box::new(InPlace { file })
}

/// Opens an upload's file.
pub fn open_upload(open: &UploadOpen) -> Result<Box<dyn UploadSink>, AgentError> {
    let target = absolute(&open.path)?;
    match std::fs::metadata(target) {
        Ok(metadata) => {
            movable(&metadata, &open.path)?;
            if open.commit == TransferCommit::Atomic {
                replaceable(&metadata, &open.path)?;
            }
        }
        Err(error) if error.kind() == ErrorKind::NotFound => {
            if !open.create {
                return Err(io_refusal(&error, &open.path));
            }
        }
        Err(error) => return Err(io_refusal(&error, &open.path)),
    }
    match open.commit {
        TransferCommit::InPlace => {
            let file = OpenOptions::new()
                .write(true)
                .create(open.create)
                .truncate(open.truncate)
                .mode(open.mode.unwrap_or(DEFAULT_MODE))
                .open(target)
                .map_err(|error| io_refusal(&error, &open.path))?;
            if let Some(mode) = open.mode {
                file.set_permissions(std::fs::Permissions::from_mode(mode))
                    .map_err(|error| io_refusal(&error, &open.path))?;
            }
            Ok(in_place(file))
        }
        TransferCommit::Atomic => {
            let target = landed(target).map_err(|error| io_refusal(&error, &open.path))?;
            let name = target
                .file_name()
                .ok_or_else(|| invalid("an atomic upload names a file"))?;
            let parent = target.parent().unwrap_or(Path::new("/"));
            let mut temporary_name = std::ffi::OsString::from(".");
            temporary_name.push(name);
            temporary_name.push(format!(".agentrun-upload.{}", open.transfer_id));
            let (beside, file) = Beside::create(parent.join(temporary_name))
                .map_err(|error| io_refusal(&error, &open.path))?;
            Ok(Box::new(Atomic {
                file,
                beside,
                target,
                mode: open.mode,
            }))
        }
    }
}

/// A download's file.
#[derive(Debug)]
struct Source {
    file: File,
}

/// A download's source over its open file, and its size (a device's by its end).
pub fn download_of(
    mut file: File,
    metadata: &Metadata,
    path: &str,
) -> Result<(Box<dyn DownloadSource>, u64), AgentError> {
    let size = if metadata.file_type().is_file() {
        metadata.len()
    } else {
        let end = file
            .seek(SeekFrom::End(0))
            .map_err(|error| io_refusal(&error, path))?;
        file.seek(SeekFrom::Start(0))
            .map_err(|error| io_refusal(&error, path))?;
        end
    };
    Ok((Box::new(Source { file }), size))
}

impl DownloadSource for Source {
    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> io::Result<usize> {
        self.file.read_at(buf, offset)
    }
}

/// Opens a download's file: the source and its size (a device's by its end).
pub fn open_download(path: &str) -> Result<(Box<dyn DownloadSource>, u64), AgentError> {
    let target = absolute(path)?;
    let metadata = std::fs::metadata(target).map_err(|error| io_refusal(&error, path))?;
    movable(&metadata, path)?;
    let file = File::open(target).map_err(|error| io_refusal(&error, path))?;
    download_of(file, &metadata, path)
}

/// A path's metadata.
pub fn stat(request: &FileStatRequest) -> Result<FileStatResponse, AgentError> {
    let path = absolute(&request.path)?;
    let metadata = if request.follow_symlinks.unwrap_or(false) {
        std::fs::metadata(path)
    } else {
        std::fs::symlink_metadata(path)
    }
    .map_err(|error| io_refusal(&error, &request.path))?;
    Ok(stat_answer(&request.path, &metadata))
}

/// The answer to a stat of `path` whose metadata is `metadata`.
pub fn stat_answer(path: &str, metadata: &Metadata) -> FileStatResponse {
    let kind = metadata.file_type();
    let kind = if kind.is_file() {
        FileKind::Regular
    } else if kind.is_dir() {
        FileKind::Directory
    } else if kind.is_symlink() {
        FileKind::Symlink
    } else {
        FileKind::Other
    };
    let seconds = u64::try_from(metadata.mtime()).unwrap_or(0);
    let nanos = u64::try_from(metadata.mtime_nsec()).unwrap_or(0);
    FileStatResponse {
        path: path.to_owned(),
        kind,
        size: metadata.len(),
        mode: Some(u64::from(metadata.mode() & 0o7777)),
        modified_unix_nanos: seconds.saturating_mul(1_000_000_000).saturating_add(nanos),
        windows_attributes: None,
    }
}

#[cfg(test)]
#[path = "files.test.rs"]
mod tests;
