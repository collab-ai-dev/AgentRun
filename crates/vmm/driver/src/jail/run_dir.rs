//! The run directory of one VM.
//!
//! | Path | Owner | Holds |
//! |---|---|---|
//! | `vms/<id>/` | user 0, `0711` | The VM's sockets (moved there by the node), `owner.json`, drive symlinks, device nodes, `vmm.log` |
//! | `vms/<id>/vmm/` | The VMM's account | Where the VMM makes its API socket and log at start; the node moves each into `vms/<id>`, checks it there, and removes `vmm/` |
//!
//! A capture's outputs and a restore's staged checkpoint are reached in the VM's delta directory,
//! on the checkpoint's filesystem, never here: the run directory is on the system directory's.

use std::fs;
use std::io;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

use agentrun_identity::BackendId;
use agentrun_vmm_ir::OWNER_MANIFEST_FILE;

use super::capture_dir::{Made, check_made};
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
/// A desktop guest's tablet: the datagram socket that takes absolute moves, buttons and touch.
pub const TABLET_SOCKET: &str = "tablet.sock";
/// A desktop guest's mouse: the datagram socket that takes relative moves and the wheel.
pub const MOUSE_SOCKET: &str = "mouse.sock";
/// The run directory's mode.
pub const RUN_DIR_MODE: u32 = 0o711;
/// The `vmm/` directory's mode.
pub const VMM_SUBDIR_MODE: u32 = 0o700;
/// A desktop guest's framebuffer: a link to the file its VMM maps, which lies in the VM's own
/// directory of the node's displays.
pub const FRAMEBUFFER_LINK: &str = "framebuffer";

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

    /// The link to a desktop guest's framebuffer.
    pub fn framebuffer(&self) -> PathBuf {
        self.path.join(FRAMEBUFFER_LINK)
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

    /// Moves the sockets and the files the VMM made in `vmm/` into the run directory, then removes
    /// `vmm/`, which holds nothing else. A socket's `<name>.lock`, which a VMM that locks its
    /// socket's path keeps beside it, moves with it.
    ///
    /// Each is checked once it is moved: `vmm/` is the VMM's, which can put another in its place
    /// until then. One that is not of its kind, has another name or is another account's is
    /// removed, and the VM refused.
    pub fn take_vmm_files(&self, sockets: &[&str], files: &[&str]) -> io::Result<()> {
        let vmm = self.vmm_dir();
        // The node gave the directory to the VMM's account, and holds it in one of its own.
        let made_by = fs::symlink_metadata(&vmm)?.uid();
        let take = |name: &str, made: Made| -> io::Result<()> {
            let to = self.path.join(name);
            fs::rename(vmm.join(name), &to)?;
            check_made(&to, made, made_by).inspect_err(|_| {
                let _ = fs::remove_file(&to);
            })
        };
        for name in sockets {
            take(name, Made::Socket)?;
            let lock = format!("{name}.lock");
            if fs::symlink_metadata(vmm.join(&lock)).is_ok() {
                take(&lock, Made::File)?;
            }
        }
        for name in files {
            take(name, Made::File)?;
        }
        fs::remove_dir(&vmm)
    }

    /// Removes the run directory and everything in it, and the framebuffer its link names: the
    /// file is the run's, and holds its memory until it goes.
    pub fn remove(&self) -> io::Result<()> {
        crate::discovery::remove_run_dir(&self.path)
    }
}

#[cfg(test)]
#[path = "run_dir.test.rs"]
mod tests;
