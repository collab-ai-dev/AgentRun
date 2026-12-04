//! The guest's sysfs trees the sentry's `/sys` shows: `/sys/devices/system/cpu` and `node`, and
//! the sentry's own cgroup2 directory, each through a descriptor opened before the confinement.
//! A node is opened beneath its tree's descriptor with no link followed; a name outside
//! `[A-Za-z0-9_.:-]` is none; a file is read once, at most 64 KiB; a directory lists only its
//! files and directories.

use std::os::fd::{AsRawFd, OwnedFd};

use agentrun_sentry_kernel::io::{GuestSys, SysTree};
use agentrun_sentry_kernel::platform::{Errno, SysResult};

use super::sys;

/// The most bytes a file of a tree reads.
const FILE_MAX: usize = 64 << 10;

/// The trees' descriptors; a tree that did not open is none.
#[derive(Debug, Default)]
pub struct SysTrees {
    pub cpu: Option<OwnedFd>,
    pub node: Option<OwnedFd>,
    pub cgroup: Option<OwnedFd>,
}

/// Whether each name of `path` is plain: `[A-Za-z0-9_.:-]`, not `.` or `..`.
pub fn plain_path(path: &[u8]) -> bool {
    path.split(|&b| b == b'/').all(|n| {
        !n.is_empty()
            && n != b"."
            && n != b".."
            && n.iter()
                .all(|&b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b':' | b'-'))
    })
}

impl SysTrees {
    /// The node at `path` below `tree`'s root (empty: the root).
    pub fn node(&self, tree: SysTree, path: &[u8]) -> SysResult<GuestSys> {
        let root = match tree {
            SysTree::Cpu => &self.cpu,
            SysTree::Node => &self.node,
            SysTree::Cgroup => &self.cgroup,
        }
        .as_ref()
        .ok_or(Errno::ENOENT)?;
        if !path.is_empty() && !plain_path(path) {
            return Err(Errno::ENOENT);
        }
        let at: &[u8] = if path.is_empty() { b"." } else { path };
        let fd = sys::openat2(
            root.as_raw_fd(),
            at,
            (libc::O_RDONLY | libc::O_NONBLOCK | libc::O_CLOEXEC) as u64,
            0,
            sys::RESOLVE_BENEATH | sys::RESOLVE_NO_SYMLINKS | sys::RESOLVE_NO_MAGICLINKS,
        )?;
        let answer = match sys::fstat(fd) {
            Ok(st) if st.st_mode & libc::S_IFMT == libc::S_IFDIR => list(fd).map(GuestSys::Dir),
            Ok(st) if st.st_mode & libc::S_IFMT == libc::S_IFREG => {
                read_all(fd).map(GuestSys::File)
            }
            Ok(_) => Err(Errno::ENOENT),
            Err(e) => Err(e),
        };
        let _ = sys::close(fd);
        answer
    }
}

fn read_all(fd: i32) -> SysResult<Vec<u8>> {
    let mut out = vec![0u8; FILE_MAX];
    let mut at = 0;
    while at < out.len() {
        match sys::pread(fd, &mut out[at..], at as u64) {
            Ok(0) => break,
            Ok(n) => at += n,
            Err(e) if e == Errno::EINTR => {}
            Err(e) => return Err(e),
        }
    }
    out.truncate(at);
    Ok(out)
}

/// The files and directories of an open directory, by `getdents64`.
#[allow(unsafe_code)]
fn list(fd: i32) -> SysResult<Vec<(Vec<u8>, bool)>> {
    let mut out = Vec::new();
    let mut buf = vec![0u8; 16 << 10];
    loop {
        // SAFETY: the call writes at most `buf.len()` bytes at `buf`, borrowed mutably.
        let n = unsafe {
            sys::call(
                libc::SYS_getdents64,
                sys::args(&[fd as u64, buf.as_mut_ptr() as u64, buf.len() as u64]),
            )
        }? as usize;
        if n == 0 {
            return Ok(out);
        }
        out.extend(entries(&buf[..n]));
    }
}

/// The plain files and directories of a `getdents64` buffer.
pub fn entries(buf: &[u8]) -> Vec<(Vec<u8>, bool)> {
    let mut out = Vec::new();
    let mut at = 0;
    while at + 19 <= buf.len() {
        let reclen = u16::from_ne_bytes([buf[at + 16], buf[at + 17]]) as usize;
        if reclen == 0 || at + reclen > buf.len() {
            break;
        }
        let kind = buf[at + 18];
        let name = &buf[at + 19..at + reclen];
        let name = &name[..name.iter().position(|&b| b == 0).unwrap_or(name.len())];
        if (kind == libc::DT_DIR || kind == libc::DT_REG) && name != b"." && name != b".." {
            out.push((name.to_vec(), kind == libc::DT_DIR));
        }
        at += reclen;
    }
    out
}

#[cfg(test)]
#[path = "sysfs.test.rs"]
mod tests;
