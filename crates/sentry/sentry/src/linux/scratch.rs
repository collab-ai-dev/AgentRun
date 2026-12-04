//! The scratch tmpfs of a confined sentry (`/scratch` in its own root) and what the view's
//! requests make there: `c<id>`, the mount point of a copy of a mount; `m<id>`, the mount point
//! of a tenant `tmpfs` or the directory of a tenant `ramfs`. Each name the view releases goes to
//! a trash list, which the sentry empties in its own identity at the end of each mount call and
//! before each copy: a mounted name is unmounted lazily by the broker and removed, a directory
//! removed with its tree.

use std::collections::BTreeMap;
use std::os::fd::{AsFd, IntoRawFd, OwnedFd};
use std::sync::atomic::{AtomicU64, Ordering};

use agentrun_sentry_kernel::fs::MadeMount;
use agentrun_sentry_kernel::platform::{Errno, SysResult};
use parking_lot::Mutex;

use super::channel::Maker;
use super::sys::{
    self, RESOLVE_BENEATH, RESOLVE_NO_MAGICLINKS, RESOLVE_NO_SYMLINKS, args, call, cpath,
};
use crate::maker::{MountRequest, TmpfsOp, TmpfsRequest};

/// The scratch tmpfs's path in the sentry's own root.
const SCRATCH: &[u8] = b"/scratch";
/// The levels a removal enters at most, and the room of its entry reads.
const REMOVE_DEPTH: usize = 4096;
const ENTRY_BUFFER: usize = 16 * 1024;
/// `d_type` of a directory.
const DT_DIR: u8 = 4;

/// What a scratch name holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// A copy of a mount on `c<id>`: unmounted by name.
    Copy,
    /// A tenant tmpfs on `m<id>`: unmounted by name.
    Tmpfs,
    /// A directory `m<id>` of the scratch tmpfs itself (a tenant ramfs): removed with its tree.
    Directory,
}

/// The names the view's requests made and the trash.
#[derive(Debug, Default)]
pub struct Scratch {
    next: AtomicU64,
    names: Mutex<BTreeMap<u64, Kind>>,
    trash: Mutex<Vec<u64>>,
}

/// The work the sentry does in its own identity, handed in by the host.
pub trait OwnIdentity {
    /// Runs `f` in the sentry's own identity and puts the worn identity back.
    fn as_own(&self, f: &mut dyn FnMut() -> SysResult<()>) -> SysResult<()>;
}

fn name_of(token: u64, kind: char) -> String {
    format!("{kind}{token}")
}

fn path_of(name: &str) -> Vec<u8> {
    let mut p = SCRATCH.to_vec();
    p.push(b'/');
    p.extend_from_slice(name.as_bytes());
    p
}

#[allow(unsafe_code)]
fn mkdir(path: &[u8], mode: u32) -> SysResult<()> {
    let c = cpath(path)?;
    // SAFETY: the path is a NUL-terminated string borrowed for the call.
    unsafe {
        call(
            libc::SYS_mkdirat,
            args(&[
                libc::AT_FDCWD as i64 as u64,
                c.as_ptr() as u64,
                u64::from(mode),
            ]),
        )
    }
    .map(drop)
}

#[allow(unsafe_code)]
fn unlink_at(dir: i32, name: &[u8], flags: u32) -> SysResult<()> {
    let c = cpath(name)?;
    // SAFETY: the name is a NUL-terminated string borrowed for the call.
    unsafe {
        call(
            libc::SYS_unlinkat,
            args(&[dir as i64 as u64, c.as_ptr() as u64, u64::from(flags)]),
        )
    }
    .map(drop)
}

#[allow(unsafe_code)]
fn chown(path: &[u8], uid: u32, gid: u32) -> SysResult<()> {
    let c = cpath(path)?;
    // SAFETY: the path is a NUL-terminated string borrowed for the call.
    unsafe {
        call(
            libc::SYS_fchownat,
            args(&[
                libc::AT_FDCWD as i64 as u64,
                c.as_ptr() as u64,
                u64::from(uid),
                u64::from(gid),
                libc::AT_SYMLINK_NOFOLLOW as u64,
            ]),
        )
    }
    .map(drop)
}

/// An `O_PATH` descriptor of a scratch name, following no link.
fn open_path(path: &[u8]) -> SysResult<OwnedFd> {
    let fd = sys::openat2(
        libc::AT_FDCWD,
        path,
        (libc::O_PATH | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC) as u64,
        0,
        RESOLVE_NO_SYMLINKS | RESOLVE_NO_MAGICLINKS,
    )?;
    #[allow(unsafe_code)]
    // SAFETY: the call answered a new descriptor that nothing else owns.
    Ok(unsafe { std::os::fd::FromRawFd::from_raw_fd(fd) })
}

/// The names of a directory and whether each is a directory, read with a 16 KiB buffer.
#[allow(unsafe_code)]
fn entries(fd: i32) -> Vec<(Vec<u8>, bool)> {
    let mut out = Vec::new();
    let mut buf = vec![0u8; ENTRY_BUFFER];
    loop {
        // SAFETY: the call writes at most `buf.len()` bytes at `buf`, borrowed mutably.
        let n = match unsafe {
            call(
                libc::SYS_getdents64,
                args(&[fd as u64, buf.as_mut_ptr() as u64, buf.len() as u64]),
            )
        } {
            Ok(0) | Err(_) => return out,
            Ok(n) => n as usize,
        };
        let mut at = 0;
        while at + 19 <= n {
            let reclen = usize::from(u16::from_ne_bytes([buf[at + 16], buf[at + 17]]));
            if reclen == 0 || at + reclen > n {
                break;
            }
            let kind = buf[at + 18];
            let name = &buf[at + 19..at + reclen];
            let end = name.iter().position(|&b| b == 0).unwrap_or(name.len());
            let name = &name[..end];
            if name != b"." && name != b".." {
                out.push((name.to_vec(), kind == DT_DIR));
            }
            at += reclen;
        }
    }
}

/// Removes `name` below `dir` with its tree: no link followed, each directory entered once, at
/// most 4,096 levels deep. What cannot be removed stays.
fn remove_tree(dir: i32, name: &[u8], depth: usize) {
    if unlink_at(dir, name, libc::AT_REMOVEDIR as u32).is_ok() || depth >= REMOVE_DEPTH {
        return;
    }
    let Ok(fd) = sys::openat2(
        dir,
        name,
        (libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC) as u64,
        0,
        RESOLVE_BENEATH | RESOLVE_NO_SYMLINKS | RESOLVE_NO_MAGICLINKS,
    ) else {
        return;
    };
    for (entry, is_dir) in entries(fd) {
        if is_dir {
            remove_tree(fd, &entry, depth + 1);
        } else {
            let _ = unlink_at(fd, &entry, 0);
        }
    }
    let _ = sys::close(fd);
    let _ = unlink_at(dir, name, libc::AT_REMOVEDIR as u32);
}

impl Scratch {
    fn token(&self) -> u64 {
        self.next.fetch_add(1, Ordering::Relaxed) + 1
    }

    /// A copy of the guest mount of `source` on `c<id>`, with `ro` and `noexec` as asked; the
    /// trash is emptied first. `ENODEV` for a sentry with no mount namespace of its own.
    pub fn copy(
        &self,
        maker: &Maker,
        own: &dyn OwnIdentity,
        source: i32,
        ro: bool,
        noexec: bool,
    ) -> SysResult<MadeMount> {
        if !maker.confined() {
            return Err(Errno::ENODEV);
        }
        self.empty(maker, own);
        let token = self.token();
        let path = path_of(&name_of(token, 'c'));
        own.as_own(&mut || mkdir(&path, 0o700))?;
        let made = (|| {
            let point = open_path(&path)?;
            #[allow(unsafe_code)]
            // SAFETY: the view holds the source's descriptor for the length of this request.
            let source = unsafe { std::os::fd::BorrowedFd::borrow_raw(source) };
            let r = MountRequest {
                copy: true,
                set: if ro { 0x1 } else { 0 } | if noexec { 0x8 } else { 0 },
                clear: 0,
            };
            maker
                .mount(&r, &[source, point.as_fd()])?
                .ok_or(Errno::ENOMEM)
        })();
        match made {
            Ok(root) => {
                self.names.lock().insert(token, Kind::Copy);
                Ok(MadeMount {
                    root: root.into_raw_fd(),
                    token,
                })
            }
            Err(e) => {
                let _ =
                    own.as_own(&mut || unlink_at(libc::AT_FDCWD, &path, libc::AT_REMOVEDIR as u32));
                Err(e)
            }
        }
    }

    /// A tenant tmpfs on `m<id>`.
    pub fn tmpfs(
        &self,
        maker: &Maker,
        own: &dyn OwnIdentity,
        attrs: u32,
        options: &[u8],
    ) -> SysResult<MadeMount> {
        if !maker.confined() {
            return Err(Errno::ENODEV);
        }
        let options = std::str::from_utf8(options).map_err(|_| Errno::EINVAL)?;
        self.empty(maker, own);
        let token = self.token();
        let name = name_of(token, 'm');
        let path = path_of(&name);
        own.as_own(&mut || mkdir(&path, 0o700))?;
        let r = TmpfsRequest {
            op: TmpfsOp::Mount,
            attrs,
            name,
            options: options.to_owned(),
        };
        match maker.tmpfs(&r).and_then(|fd| fd.ok_or(Errno::ENOMEM)) {
            Ok(root) => {
                self.names.lock().insert(token, Kind::Tmpfs);
                Ok(MadeMount {
                    root: root.into_raw_fd(),
                    token,
                })
            }
            Err(e) => {
                let _ =
                    own.as_own(&mut || unlink_at(libc::AT_FDCWD, &path, libc::AT_REMOVEDIR as u32));
                Err(e)
            }
        }
    }

    /// Reconfigures the tenant tmpfs of `token` by name.
    pub fn reconfigure(&self, maker: &Maker, token: u64, options: &[u8]) -> SysResult<()> {
        if self.names.lock().get(&token) != Some(&Kind::Tmpfs) {
            return Err(Errno::EINVAL);
        }
        let options = std::str::from_utf8(options).map_err(|_| Errno::EINVAL)?;
        let r = TmpfsRequest {
            op: TmpfsOp::Reconfigure,
            attrs: 0,
            name: name_of(token, 'm'),
            options: options.to_owned(),
        };
        maker.tmpfs(&r).map(drop)
    }

    /// A tenant ramfs: the directory `m<id>` made in the worn identity with `mode`, given to
    /// `owner` in the sentry's own identity.
    pub fn ramfs(
        &self,
        maker: &Maker,
        own: &dyn OwnIdentity,
        mode: u32,
        owner: Option<(u32, u32)>,
    ) -> SysResult<MadeMount> {
        if !maker.confined() {
            return Err(Errno::ENODEV);
        }
        let token = self.token();
        let path = path_of(&name_of(token, 'm'));
        mkdir(&path, mode)?;
        self.names.lock().insert(token, Kind::Directory);
        let made = (|| {
            if let Some((uid, gid)) = owner {
                own.as_own(&mut || chown(&path, uid, gid))?;
            }
            open_path(&path)
        })();
        match made {
            Ok(fd) => Ok(MadeMount {
                root: fd.into_raw_fd(),
                token,
            }),
            Err(e) => {
                self.release(token);
                Err(e)
            }
        }
    }

    /// The last view mount that showed `token`'s name dropped: the name goes to the trash.
    pub fn release(&self, token: u64) {
        self.trash.lock().push(token);
    }

    /// Empties the trash in the sentry's own identity.
    pub fn empty(&self, maker: &Maker, own: &dyn OwnIdentity) {
        let tokens = std::mem::take(&mut *self.trash.lock());
        for token in tokens {
            let Some(kind) = self.names.lock().remove(&token) else {
                continue;
            };
            match kind {
                Kind::Copy | Kind::Tmpfs => {
                    let name = name_of(token, if kind == Kind::Copy { 'c' } else { 'm' });
                    let r = TmpfsRequest {
                        op: TmpfsOp::Unmount,
                        attrs: 0,
                        name: name.clone(),
                        options: String::new(),
                    };
                    let _ = maker.tmpfs(&r);
                    let path = path_of(&name);
                    let _ = own.as_own(&mut || {
                        unlink_at(libc::AT_FDCWD, &path, libc::AT_REMOVEDIR as u32)
                    });
                }
                Kind::Directory => {
                    let name = name_of(token, 'm');
                    let _ = own.as_own(&mut || {
                        if let Ok(dir) = open_path(SCRATCH) {
                            use std::os::fd::AsRawFd;
                            remove_tree(dir.as_raw_fd(), name.as_bytes(), 0);
                        }
                        Ok(())
                    });
                }
            }
        }
    }
}
