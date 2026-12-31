//! The desktop of a macOS guest: a display whose framebuffer is a file that the node reads, and
//! a tablet and a mouse whose events the node sends to sockets that the VMM binds.

use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt as _;
use std::os::unix::net::UnixDatagram;
use std::path::{Path, PathBuf};

use agentrun_identity::BackendId;
use agentrun_vmm_driver::jail::run_dir::{MOUSE_SOCKET, RunDir, TABLET_SOCKET};

use crate::api::model::{DisplayConfig, InputConfig, InputKind};

/// The display's device ID.
pub const DISPLAY_ID: &str = "display0";

/// One pointer device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pointer {
    pub id: &'static str,
    pub kind: InputKind,
    /// Its socket, in the VMM's directory and then in the VM's run directory.
    pub socket: &'static str,
}

/// The pointers of a desktop guest, in the order of their slots. A checkpoint is restored into
/// the same devices, so another list is another guest.
pub const POINTERS: [Pointer; 2] = [
    Pointer {
        id: "pointer0",
        kind: InputKind::Tablet,
        socket: TABLET_SOCKET,
    },
    Pointer {
        id: "pointer1",
        kind: InputKind::Mouse,
        socket: MOUSE_SOCKET,
    },
];

/// The framebuffer's file in its VM's display directory.
const FRAMEBUFFER: &str = "framebuffer";
/// A display directory's mode: its VMM opens the file it is told of and lists nothing.
const DISPLAY_DIR_MODE: u32 = 0o711;

/// The display directory of the VMM `backend_id` under `root`, the node's: the one its ruleset
/// grants.
pub fn own_display_dir(root: &Path, backend_id: BackendId) -> PathBuf {
    root.join(backend_id.to_string())
}

/// The framebuffer that the VMM `backend_id` maps.
pub(crate) fn framebuffer(root: &Path, backend_id: BackendId) -> PathBuf {
    own_display_dir(root, backend_id).join(FRAMEBUFFER)
}

/// Makes the display directory of `run_dir`'s VMM before its spawn, so that its ruleset can name
/// it. The run directory's link to the framebuffer comes first: whatever ends the VMM, with or
/// without a VM, finds the display by it and removes both.
pub(crate) fn make_display_dir(root: &Path, run_dir: &RunDir) -> io::Result<()> {
    let backend_id = run_dir.backend_id();
    std::os::unix::fs::symlink(framebuffer(root, backend_id), run_dir.framebuffer())?;
    let own = own_display_dir(root, backend_id);
    fs::create_dir(&own)?;
    fs::set_permissions(&own, fs::Permissions::from_mode(DISPLAY_DIR_MODE))
}

/// Where a desktop guest's devices are for its VMM.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DesktopDevices {
    pub framebuffer: PathBuf,
    pub framebuffer_bytes: u64,
    /// The VMM's own directory, where it binds each pointer's socket.
    pub vmm_dir: PathBuf,
}

impl DesktopDevices {
    /// The display that the VMM is given.
    pub fn display(&self) -> DisplayConfig {
        DisplayConfig {
            id: DISPLAY_ID.to_string(),
            path: self.framebuffer.clone(),
            size: self.framebuffer_bytes,
        }
    }

    /// The pointers that the VMM is given.
    pub fn inputs(&self) -> Vec<InputConfig> {
        POINTERS
            .iter()
            .map(|pointer| InputConfig {
                id: pointer.id.to_string(),
                kind: pointer.kind,
                socket: self.vmm_dir.join(pointer.socket),
            })
            .collect()
    }
}

/// The events that move the pointer one place to the right and back, each its type, its code and
/// its value, little-endian: a guest's screen is not in its checkpoint, and macOS draws only
/// what changes, so a restored desktop is black until its pointer moves.
fn redraw_events() -> [u8; 32] {
    const EV_SYN: u16 = 0;
    const EV_REL: u16 = 2;
    const REL_X: u16 = 0;
    let mut bytes = [0; 32];
    let events: [(u16, u16, i32); 4] = [
        (EV_REL, REL_X, 1),
        (EV_SYN, 0, 0),
        (EV_REL, REL_X, -1),
        (EV_SYN, 0, 0),
    ];
    for (event, (kind, code, value)) in bytes.chunks_exact_mut(8).zip(events) {
        event[..2].copy_from_slice(&kind.to_le_bytes());
        event[2..4].copy_from_slice(&code.to_le_bytes());
        event[4..].copy_from_slice(&value.to_le_bytes());
    }
    bytes
}

/// Asks a restored desktop guest to draw its screen again, before it runs: the events wait in
/// its mouse's socket until its driver reads them, so its first moments see them and no restore
/// waits for them. One datagram, which a full socket takes whole or not at all.
pub(crate) fn redraw(run_dir: &RunDir) {
    let socket = run_dir.path().join(MOUSE_SOCKET);
    if let Err(error) = send(&socket, &redraw_events()) {
        tracing::warn!(
            backend_id = %run_dir.backend_id(),
            %error,
            "a restored desktop was not asked to draw its screen: it stays black until its \
             pointer moves"
        );
    }
}

fn send(socket: &Path, events: &[u8]) -> io::Result<()> {
    let sender = UnixDatagram::unbound()?;
    sender.set_nonblocking(true)?;
    sender.send_to(events, socket).map(drop)
}

#[cfg(test)]
#[path = "desktop.test.rs"]
mod tests;
