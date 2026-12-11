//! Sockets lent to a jailed VMM's account while it connects to them.
//!
//! A jailed VMM runs under an account of its own and cannot connect to a socket only the node
//! may reach, such as a node-owned virtiofsd's. A device that connects by path is lent the
//! socket: its group becomes the VMM account's and its mode [`LENT_MODE`] for the calls that
//! connect, and both go back as they were once the guard drops.

use std::io;
use std::os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

/// The mode of a lent socket: the owner and the group read and write it.
pub const LENT_MODE: u32 = 0o660;

#[derive(Debug)]
struct Lent {
    path: PathBuf,
    gid: u32,
    mode: u32,
}

/// The sockets lent, given back as they were when dropped.
#[must_use = "the sockets are given back when the guard drops"]
#[derive(Debug, Default)]
pub struct LentSockets {
    lent: Vec<Lent>,
}

impl LentSockets {
    /// Lends each of `paths` to the group `gid`; none lends nothing. A path that is not a
    /// socket is refused, and what was lent before it goes back.
    pub fn lend<'a>(
        paths: impl IntoIterator<Item = &'a Path>,
        gid: Option<u32>,
    ) -> io::Result<LentSockets> {
        let mut lent = LentSockets::default();
        let Some(gid) = gid else {
            return Ok(lent);
        };
        for path in paths {
            let metadata = std::fs::symlink_metadata(path)?;
            if !metadata.file_type().is_socket() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("{} is not a socket", path.display()),
                ));
            }
            // What is given back is recorded before anything changes.
            lent.lent.push(Lent {
                path: path.to_path_buf(),
                gid: metadata.gid(),
                mode: metadata.permissions().mode() & 0o7777,
            });
            std::os::unix::fs::chown(path, None, Some(gid))?;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(LENT_MODE))?;
        }
        Ok(lent)
    }

    /// The sockets lent.
    pub fn len(&self) -> usize {
        self.lent.len()
    }

    /// Whether nothing is lent.
    pub fn is_empty(&self) -> bool {
        self.lent.is_empty()
    }
}

impl Drop for LentSockets {
    fn drop(&mut self) {
        for lent in self.lent.drain(..) {
            let given =
                std::fs::set_permissions(&lent.path, std::fs::Permissions::from_mode(lent.mode))
                    .and_then(|()| std::os::unix::fs::chown(&lent.path, None, Some(lent.gid)));
            match given {
                Ok(()) => {}
                // The daemon removed its socket.
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => tracing::warn!(
                    path = %lent.path.display(),
                    %error,
                    "a lent socket was not given back: that VMM's account may still connect to it"
                ),
            }
        }
    }
}

#[cfg(test)]
#[path = "sockets.test.rs"]
mod tests;
