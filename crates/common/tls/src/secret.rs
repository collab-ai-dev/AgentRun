//! Secret files: a regular file of at most 16 KiB with no group or other permission, opened
//! without following a symbolic link.

use std::fs::{File, OpenOptions};
use std::io::Read;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;

use snafu::{ResultExt, ensure};

use crate::error::{Error, FileTooLargeSnafu, ReadFileSnafu, SecretFileSnafu};

/// The largest secret file.
pub const MAX_SECRET_BYTES: u64 = 16 * 1024;

/// The largest certificate or CA file: public material, bounded so a wrong path cannot fill the
/// process's memory.
pub(crate) const MAX_PUBLIC_BYTES: u64 = 1024 * 1024;

/// Reads a secret file under the secret-file rules. The final component is opened without
/// following a symbolic link and without waiting on a FIFO; the opened file must be a regular
/// file of at most 16 KiB that its group and others can neither read nor write.
pub fn read_secret_file(path: &Path) -> Result<Vec<u8>, Error> {
    let file = match OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC)
        .open(path)
    {
        Ok(file) => file,
        Err(error) if error.raw_os_error() == Some(libc::ELOOP) => {
            return SecretFileSnafu {
                path,
                reason: "it is a symbolic link",
            }
            .fail();
        }
        Err(error) => return Err(error).context(ReadFileSnafu { path }),
    };
    let metadata = file.metadata().context(ReadFileSnafu { path })?;
    ensure!(
        metadata.is_file(),
        SecretFileSnafu {
            path,
            reason: "it is not a regular file",
        }
    );
    ensure!(
        metadata.mode() & 0o077 == 0,
        SecretFileSnafu {
            path,
            reason: format!(
                "its group or others have permissions (mode {:o})",
                metadata.mode() & 0o777
            ),
        }
    );
    ensure!(
        metadata.len() <= MAX_SECRET_BYTES,
        SecretFileSnafu {
            path,
            reason: format!("it is larger than {MAX_SECRET_BYTES} bytes"),
        }
    );
    read_at_most(file, path, MAX_SECRET_BYTES).map_err(|error| match error {
        Error::FileTooLarge { .. } => Error::SecretFile {
            path: path.to_owned(),
            reason: format!("it is larger than {MAX_SECRET_BYTES} bytes"),
            location: snafu::location!(),
        },
        other => other,
    })
}

/// Reads a public file (a certificate, a CA) of at most [`MAX_PUBLIC_BYTES`].
pub(crate) fn read_public_file(path: &Path) -> Result<Vec<u8>, Error> {
    let file = File::open(path).context(ReadFileSnafu { path })?;
    read_at_most(file, path, MAX_PUBLIC_BYTES)
}

fn read_at_most(file: File, path: &Path, limit: u64) -> Result<Vec<u8>, Error> {
    let mut bytes = Vec::new();
    file.take(limit + 1)
        .read_to_end(&mut bytes)
        .context(ReadFileSnafu { path })?;
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > limit {
        bytes.fill(0);
        return FileTooLargeSnafu { path, limit }.fail();
    }
    Ok(bytes)
}

#[cfg(test)]
#[path = "secret.test.rs"]
mod tests;
