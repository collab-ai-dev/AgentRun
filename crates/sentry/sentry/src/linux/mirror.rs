//! The mirrors of `/proc` and `/sys` nodes that inotify watches, in `/scratch/i` of a confined
//! sentry: the sentry makes them in its own identity, each directory mode 0755 and each file of
//! one newline byte mode 0666, so the tenant's identity opens them and the guest kernel raises
//! their events.

use agentrun_sentry_kernel::platform::{Errno, SysResult};

use super::scratch::OwnIdentity;
use super::sys::{self, RESOLVE_NO_MAGICLINKS, RESOLVE_NO_SYMLINKS, args, call, cpath};

/// The mirrors' root.
const ROOT: &[u8] = b"/scratch/i";

/// The mirror path of a node's absolute path of plain names.
pub fn mirror_path(path: &[u8]) -> Option<Vec<u8>> {
    let rest = path.strip_prefix(b"/")?;
    if !super::sysfs::plain_path(rest) {
        return None;
    }
    let mut out = ROOT.to_vec();
    out.push(b'/');
    out.extend_from_slice(rest);
    Some(out)
}

#[allow(unsafe_code)]
fn mkdir(path: &[u8]) -> SysResult<()> {
    let c = cpath(path)?;
    // SAFETY: the path is a NUL-terminated string borrowed for the call.
    match unsafe {
        call(
            libc::SYS_mkdirat,
            args(&[libc::AT_FDCWD as i64 as u64, c.as_ptr() as u64, 0o755]),
        )
    } {
        Ok(_) => Ok(()),
        Err(e) if e == Errno::EEXIST => Ok(()),
        Err(e) => Err(e),
    }
}

/// `fchmod`, one of the calls the sentry's own filter allows.
fn fchmod(fd: i32, mode: u32) -> SysResult<()> {
    sys::plain(libc::SYS_fchmod, args(&[fd as u64, u64::from(mode)])).map(drop)
}

/// A mirror file of one newline byte, mode 0666.
fn file(path: &[u8]) -> SysResult<()> {
    let fd = sys::openat2(
        libc::AT_FDCWD,
        path,
        (libc::O_WRONLY | libc::O_CREAT | libc::O_CLOEXEC | libc::O_NOFOLLOW) as u64,
        0o666,
        RESOLVE_NO_SYMLINKS | RESOLVE_NO_MAGICLINKS,
    )?;
    let written = newline(fd).and_then(|()| fchmod(fd, 0o666));
    let _ = sys::close(fd);
    written
}

/// Writes the one newline byte at offset 0.
#[allow(unsafe_code)]
fn newline(fd: i32) -> SysResult<()> {
    let b = b"\n";
    // SAFETY: the call reads one byte at `b`, borrowed for the call.
    unsafe {
        call(
            libc::SYS_pwrite64,
            args(&[fd as u64, b.as_ptr() as u64, 1, 0]),
        )
    }
    .map(drop)
}

#[allow(unsafe_code)]
fn unlink(path: &[u8], dir: bool) -> SysResult<()> {
    let c = cpath(path)?;
    let flags = if dir { libc::AT_REMOVEDIR } else { 0 };
    // SAFETY: the path is a NUL-terminated string borrowed for the call.
    unsafe {
        call(
            libc::SYS_unlinkat,
            args(&[
                libc::AT_FDCWD as i64 as u64,
                c.as_ptr() as u64,
                flags as u64,
            ]),
        )
    }
    .map(drop)
}

/// Makes the mirror of `path`; answers an `O_PATH` descriptor of its node.
pub fn make(own: &dyn OwnIdentity, path: &[u8], entries: Option<&[Vec<u8>]>) -> SysResult<i32> {
    let full = mirror_path(path).ok_or(Errno::ENOENT)?;
    own.as_own(&mut || {
        // The directories along the path, the root's own among them.
        let mut at = b"/scratch".len();
        while let Some(i) = full[at + 1..].iter().position(|&b| b == b'/') {
            at += 1 + i;
            mkdir(&full[..at])?;
        }
        match entries {
            Some(names) => {
                mkdir(&full)?;
                for n in names.iter().filter(|n| super::sysfs::plain_path(n)) {
                    let mut p = full.clone();
                    p.push(b'/');
                    p.extend_from_slice(n);
                    // An entry whose own mirror is a directory already stays one.
                    match file(&p) {
                        Err(e) if e == Errno::EISDIR => {}
                        r => r?,
                    }
                }
                Ok(())
            }
            None => file(&full),
        }
    })?;
    open(&full, libc::O_PATH)
}

fn open(full: &[u8], flags: i32) -> SysResult<i32> {
    // `openat2` refuses `O_NONBLOCK` beside `O_PATH`.
    let nonblock = if flags & libc::O_PATH != 0 {
        0
    } else {
        libc::O_NONBLOCK
    };
    let fd = sys::openat2(
        libc::AT_FDCWD,
        full,
        (flags | libc::O_CLOEXEC | nonblock) as u64,
        0,
        RESOLVE_NO_SYMLINKS | RESOLVE_NO_MAGICLINKS,
    )?;
    Ok(fd)
}

/// Opens the mirror of `path` with `flags`, in the worn identity.
pub fn open_mirror(path: &[u8], flags: u32) -> SysResult<i32> {
    let full = mirror_path(path).ok_or(Errno::ENOENT)?;
    open(&full, flags as i32)
}

/// Removes the mirror of `path` with its entries, then each empty directory above it.
#[allow(unsafe_code)]
pub fn remove(own: &dyn OwnIdentity, path: &[u8]) {
    let Some(full) = mirror_path(path) else {
        return;
    };
    let _ = own.as_own(&mut || {
        if unlink(&full, false).is_err() {
            if let Ok(dir) = sys::openat2(
                libc::AT_FDCWD,
                &full,
                (libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC) as u64,
                0,
                0,
            ) {
                let mut buf = vec![0u8; 16 << 10];
                // SAFETY: the call writes at most `buf.len()` bytes at `buf`, borrowed mutably.
                let n = unsafe {
                    call(
                        libc::SYS_getdents64,
                        args(&[dir as u64, buf.as_mut_ptr() as u64, buf.len() as u64]),
                    )
                }
                .unwrap_or(0) as usize;
                let _ = sys::close(dir);
                for (name, _) in super::sysfs::entries(&buf[..n]) {
                    let mut p = full.clone();
                    p.push(b'/');
                    p.extend_from_slice(&name);
                    let _ = unlink(&p, false);
                }
            }
            let _ = unlink(&full, true);
        }
        // Each directory above that holds nothing else.
        let mut end = full.len();
        while let Some(i) = full[..end].iter().rposition(|&b| b == b'/') {
            if i <= ROOT.len() {
                break;
            }
            end = i;
            if unlink(&full[..end], true).is_err() {
                break;
            }
        }
        Ok(())
    });
}

/// The watch descriptors of an inotify instance's `fdinfo`: the hex number after `wd:` of each
/// `inotify` line.
pub fn watch_descriptors(text: &[u8]) -> Vec<i32> {
    String::from_utf8_lossy(text)
        .lines()
        .filter_map(|l| l.strip_prefix("inotify wd:"))
        .filter_map(|r| r.split_whitespace().next())
        .filter_map(|n| i32::from_str_radix(n, 16).ok())
        .collect()
}

#[cfg(test)]
#[path = "mirror.test.rs"]
mod tests;
