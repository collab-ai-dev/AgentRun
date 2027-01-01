//! The root's evidence: the writable APFS volume at `/System/Volumes/Data` of the whole disk (the
//! system volume is a sealed read-only snapshot). The evidence names the place as the device and
//! the mounted disk as the source: the disk's number changes from one start to the next. `statfs`
//! gives the source, the filesystem and whether it is mounted read-only; a volume that cannot be
//! read is reported read-only with an empty source, so readiness refuses it.

use agentrun_guest_wire::operations::{RootfsState, RootfsTransport};

/// The writable volume of a macOS root.
pub const DATA_VOLUME: &str = "/System/Volumes/Data";

/// What `statfs` says of a volume.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VolumeView {
    /// The mounted device (`f_mntfromname`).
    pub source: String,
    /// The filesystem (`f_fstypename`).
    pub filesystem: String,
    /// Whether it is mounted read-only (`MNT_RDONLY`).
    pub read_only: bool,
}

/// The evidence `Ready` reports of the root.
pub fn evidence(view: Option<VolumeView>) -> RootfsState {
    let view = view.unwrap_or(VolumeView {
        source: String::new(),
        filesystem: String::new(),
        read_only: true,
    });
    RootfsState {
        transport: RootfsTransport::WholeDisk,
        device: DATA_VOLUME.to_string(),
        source: view.source,
        filesystem: view.filesystem,
        read_only: view.read_only,
        dax: false,
        lower: None,
    }
}

/// The text of a NUL-terminated name `statfs` fills.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn name(field: &[std::ffi::c_char]) -> String {
    let bytes: Vec<u8> = field
        .iter()
        .map(|c| u8::from_ne_bytes(c.to_ne_bytes()))
        .take_while(|b| *b != 0)
        .collect();
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Reads the volume mounted at `path`.
#[cfg(target_os = "macos")]
pub fn read(path: &str) -> Option<VolumeView> {
    let stat = rustix::fs::statfs(path).ok()?;
    Some(VolumeView {
        source: name(&stat.f_mntfromname),
        filesystem: name(&stat.f_fstypename),
        read_only: stat.f_flags & (libc::MNT_RDONLY as u32) != 0,
    })
}

/// Reads the volume mounted at `path`: this system has no macOS volume.
#[cfg(not(target_os = "macos"))]
pub fn read(_path: &str) -> Option<VolumeView> {
    None
}

#[cfg(test)]
#[path = "rootfs.test.rs"]
mod tests;
