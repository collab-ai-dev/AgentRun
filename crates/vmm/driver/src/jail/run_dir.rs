//! The run directory of one VM.
//!
//! | Path | Owner | Holds |
//! |---|---|---|
//! | `vms/<id>/` | user 0, `0711` | The VM's sockets (moved there by the node), `owner.json`, drive symlinks, device nodes, `vmm.log` |
//! | `vms/<id>/vmm/` | The VMM's account | Where the VMM makes its API socket and log at start; the node moves each into `vms/<id>` before the guest runs, checks it, and removes `vmm/` |
//! | `vms/<id>/capture.<name>` | The VMM's account, per request | Pause outputs, made empty where the VMM cannot reach and hard-linked in for the request |

use std::fs;
use std::io;
use std::os::unix::fs::{FileTypeExt, PermissionsExt};
use std::path::{Path, PathBuf};

use agentrun_identity::BackendId;
use agentrun_vmm_ir::OWNER_MANIFEST_FILE;

use crate::error::{DriverError, Result};
use crate::pool::POOL_MARKER_FILE;
use crate::vmm_log::VMM_LOG_FILE;

/// The directory of every run directory, under the system directory.
pub const VMS_DIR: &str = "vms";
/// Where the VMM makes its files at start.
pub const VMM_SUBDIR: &str = "vmm";
/// The VMM's API socket.
pub const API_SOCKET: &str = "api.sock";
/// The VMM's hybrid vsock socket.
pub const VSOCK_SOCKET: &str = "vsock.sock";
/// The run directory's mode.
pub const RUN_DIR_MODE: u32 = 0o711;
/// The `vmm/` directory's mode.
pub const VMM_SUBDIR_MODE: u32 = 0o700;

/// One VM's run directory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunDir {
    backend_id: BackendId,
    path: PathBuf,
}

impl RunDir {
    /// The run directory of a backend ID under a system directory.
    pub fn new(system_dir: &Path, backend_id: BackendId) -> Self {
        RunDir {
            backend_id,
            path: system_dir.join(VMS_DIR).join(backend_id.to_string()),
        }
    }

    /// The backend ID.
    pub fn backend_id(&self) -> BackendId {
        self.backend_id
    }

    /// The directory.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The owner manifest.
    pub fn owner_manifest(&self) -> PathBuf {
        self.path.join(OWNER_MANIFEST_FILE)
    }

    /// The pool marker.
    pub fn pool_marker(&self) -> PathBuf {
        self.path.join(POOL_MARKER_FILE)
    }

    /// The VMM log.
    pub fn vmm_log(&self) -> PathBuf {
        self.path.join(VMM_LOG_FILE)
    }

    /// The API socket, once moved.
    pub fn api_socket(&self) -> PathBuf {
        self.path.join(API_SOCKET)
    }

    /// The vsock socket, once moved.
    pub fn vsock_socket(&self) -> PathBuf {
        self.path.join(VSOCK_SOCKET)
    }

    /// Where the VMM makes its files at start.
    pub fn vmm_dir(&self) -> PathBuf {
        self.path.join(VMM_SUBDIR)
    }

    /// The directory of a capture's outputs: `capture.<name>`, `name` one normal component.
    pub fn capture_dir(&self, name: &str) -> Result<PathBuf> {
        if name.is_empty()
            || name == "."
            || name == ".."
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        {
            return Err(DriverError::unsupported(
                "a capture directory",
                format!("`{name}` is not one normal name"),
            ));
        }
        Ok(self.path.join(format!("capture.{name}")))
    }

    /// Makes the run directory, mode 0711, and its `vmm/` directory, mode 0700, owned by the
    /// VMM's account where one is given (only user 0 can give it).
    pub fn create(&self, vmm_owner: Option<(u32, u32)>) -> io::Result<()> {
        fs::create_dir_all(self.path.parent().unwrap_or(Path::new("/")))?;
        fs::create_dir(&self.path)?;
        fs::set_permissions(&self.path, fs::Permissions::from_mode(RUN_DIR_MODE))?;
        let vmm = self.vmm_dir();
        fs::create_dir(&vmm)?;
        fs::set_permissions(&vmm, fs::Permissions::from_mode(VMM_SUBDIR_MODE))?;
        if let Some((uid, gid)) = vmm_owner {
            std::os::unix::fs::chown(&vmm, Some(uid), Some(gid))?;
        }
        Ok(())
    }

    /// Moves each file the VMM made in `vmm/` into the run directory before the guest runs,
    /// checking that each is a socket or a regular file and no link, then removes `vmm/`. A
    /// socket's `<name>.lock`, which a VMM that locks its socket's path keeps beside it, moves
    /// with it.
    pub fn take_vmm_files(&self, names: &[&str]) -> io::Result<()> {
        let vmm = self.vmm_dir();
        let take = |name: &str| -> io::Result<()> {
            let from = vmm.join(name);
            let kind = fs::symlink_metadata(&from)?.file_type();
            if !(kind.is_socket() || kind.is_file()) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("{} is neither a socket nor a file", from.display()),
                ));
            }
            fs::rename(&from, self.path.join(name))
        };
        for name in names {
            take(name)?;
            let lock = format!("{name}.lock");
            if fs::symlink_metadata(vmm.join(&lock)).is_ok() {
                take(&lock)?;
            }
        }
        fs::remove_dir(&vmm)
    }

    /// Removes the run directory and everything in it.
    pub fn remove(&self) -> io::Result<()> {
        crate::discovery::remove_run_dir(&self.path)
    }
}

#[cfg(test)]
#[path = "run_dir.test.rs"]
mod tests;
