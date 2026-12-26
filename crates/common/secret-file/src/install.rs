//! The copy of a mounted Secret.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

use snafu::{ResultExt, ensure};

use crate::error::{Error, ReadSnafu, RefusedSnafu, TooLargeSnafu, WriteSnafu};
use crate::read::{MAX_PUBLIC_BYTES, read_at_most};

/// The largest sum of the files one copy takes: a Secret holds at most 1 MiB, and a pod may mount
/// several into one directory.
pub const MAX_INSTALLED_BYTES: u64 = 4 * 1024 * 1024;

/// Copies every file that a name in `from` leads to into `into`, each with mode 0400 and this
/// process's account as its owner, and answers the names. A file takes the place of one with its
/// name whole or not at all, so the copy can be made again at any time, also while another process
/// reads. Nothing is written when one of the files is refused. A file whose name is gone from
/// `from` stays.
pub fn install_secrets(from: &Path, into: &Path) -> Result<Vec<String>, Error> {
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    let mut total = 0;
    for entry in std::fs::read_dir(from).context(ReadSnafu { path: from })? {
        let entry = entry.context(ReadSnafu { path: from })?;
        let path = entry.path();
        // A name is a link into the directory of the Secret's present version, which itself is one
        // of the names.
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC)
            .open(&path)
            .context(ReadSnafu { path: &path })?;
        let metadata = file.metadata().context(ReadSnafu { path: &path })?;
        if metadata.is_dir() {
            continue;
        }
        ensure!(
            metadata.is_file(),
            RefusedSnafu {
                path: &path,
                reason: "it is not a regular file",
            }
        );
        let Ok(name) = entry.file_name().into_string() else {
            return RefusedSnafu {
                path: &path,
                reason: "its name is not text",
            }
            .fail();
        };
        let bytes = read_at_most(file, &path, MAX_PUBLIC_BYTES)?;
        total += bytes.len() as u64;
        files.push((name, bytes));
        ensure!(
            total <= MAX_INSTALLED_BYTES,
            TooLargeSnafu {
                path: from,
                limit: MAX_INSTALLED_BYTES,
            }
        );
    }
    files.sort_unstable();
    for (name, bytes) in &files {
        replace(into, name, bytes)?;
    }
    Ok(files.into_iter().map(|(name, _)| name).collect())
}

/// Writes one file beside its place, then puts it there.
fn replace(into: &Path, name: &str, bytes: &[u8]) -> Result<(), Error> {
    let path = into.join(name);
    let new = into.join(format!(".{name}.new"));
    // What an earlier copy left when it was interrupted.
    match std::fs::remove_file(&new) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            return Err(error).context(WriteSnafu { path: &new });
        }
        _ => {}
    }
    let written = create(&new)
        .and_then(|mut file| file.write_all(bytes))
        .and_then(|()| std::fs::rename(&new, &path));
    if written.is_err() {
        let _ = std::fs::remove_file(&new);
    }
    written.context(WriteSnafu { path })
}

fn create(path: &Path) -> std::io::Result<File> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o400)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(path)
}

#[cfg(test)]
#[path = "install.test.rs"]
mod tests;
