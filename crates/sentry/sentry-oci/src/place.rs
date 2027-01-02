//! Places: a destination resolved through the links of the container's root, as a process's walk
//! reaches it, and the making of mount points and of the working directory.

use std::collections::VecDeque;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};

use rustix::fs::{AtFlags, Mode, OFlags};
use rustix::io::Errno;

use crate::error::{Error, io, refused};

/// The most links one resolution follows.
pub const MAX_LINKS: u32 = 40;

/// A place of the view: an absolute clean path whose every part is a directory or missing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place(pub String);

impl Place {
    /// The place's path.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Its parts below `/`.
    pub fn parts(&self) -> impl Iterator<Item = &str> {
        self.0.split('/').filter(|p| !p.is_empty())
    }
}

/// Resolves `path` against the root's descriptor: each `.` dropped, each `..` drops the last
/// resolved part and stops at the root, and each link read (`readlinkat` on the root) puts its
/// target's parts in front of the parts still to take, an absolute target emptying the resolved
/// parts. A missing part, or one below a file, is resolved as named.
pub fn resolve(root: BorrowedFd<'_>, path: &str) -> Result<Place, Error> {
    let mut todo: VecDeque<String> = path
        .split('/')
        .filter(|p| !p.is_empty())
        .map(str::to_owned)
        .collect();
    let mut resolved: Vec<String> = Vec::new();
    let mut links = 0u32;
    while let Some(part) = todo.pop_front() {
        match part.as_str() {
            "." => continue,
            ".." => {
                resolved.pop();
                continue;
            }
            _ => {}
        }
        let mut candidate = resolved.join("/");
        if !candidate.is_empty() {
            candidate.push('/');
        }
        candidate.push_str(&part);
        match rustix::fs::readlinkat(root, candidate.as_str(), Vec::new()) {
            Ok(target) => {
                links += 1;
                if links > MAX_LINKS {
                    return Err(refused(format!("resolve {path}: too many links")));
                }
                let target = target.to_string_lossy().into_owned();
                if target.starts_with('/') {
                    resolved.clear();
                }
                for p in target.split('/').filter(|p| !p.is_empty()).rev() {
                    todo.push_front(p.to_owned());
                }
            }
            Err(Errno::INVAL | Errno::NOENT | Errno::NOTDIR) => resolved.push(part),
            Err(e) => return Err(io(format!("resolve {path}"), e.into())),
        }
    }
    let mut out = String::with_capacity(path.len() + 1);
    for p in &resolved {
        out.push('/');
        out.push_str(p);
    }
    if out.is_empty() {
        out.push('/');
    }
    Ok(Place(out))
}

/// What the last part of a made path is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Last {
    /// A directory, mode 0755.
    Directory,
    /// An empty file, mode 0644 (the point of a bind of one file).
    File,
}

/// How a make ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Made {
    /// The path exists.
    Ready,
    /// The root answered `EROFS` to a missing part.
    ReadOnly,
}

/// Makes each missing directory of `parts` below `base` (mode 0755) and, for a file, an empty
/// file at the last part. Each step opens the next directory within its own directory, follows
/// no link out of it, and an existing part or a link at the last part stays. `owner` gives each
/// made directory to that user and group, following no link.
pub fn make(
    base: BorrowedFd<'_>,
    parts: &[&str],
    last: Last,
    owner: Option<(u32, u32)>,
) -> Result<Made, Errno> {
    let Some((final_part, dirs)) = parts.split_last() else {
        return Ok(Made::Ready);
    };
    let mut current: Option<OwnedFd> = None;
    for part in dirs {
        let dir = current.as_ref().map_or(base, AsFd::as_fd);
        if make_dir(dir, part, owner)? == Made::ReadOnly {
            return Ok(Made::ReadOnly);
        }
        current = Some(open_dir(dir, part)?);
    }
    let dir = current.as_ref().map_or(base, AsFd::as_fd);
    match last {
        Last::Directory => {
            let made = make_dir(dir, final_part, owner)?;
            // A file that is there already is no directory to enter or to mount on.
            if made == Made::Ready {
                open_dir(dir, final_part)?;
            }
            Ok(made)
        }
        Last::File => match rustix::fs::openat(
            dir,
            *final_part,
            OFlags::RDONLY | OFlags::CREATE | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::from_raw_mode(0o644),
        ) {
            Ok(_) | Err(Errno::LOOP) => Ok(Made::Ready),
            Err(Errno::ROFS) => Ok(Made::ReadOnly),
            Err(e) => Err(e),
        },
    }
}

fn make_dir(dir: BorrowedFd<'_>, part: &str, owner: Option<(u32, u32)>) -> Result<Made, Errno> {
    match rustix::fs::mkdirat(dir, part, Mode::from_raw_mode(0o755)) {
        Ok(()) => {
            // The mode is 0755 whatever the umask.
            rustix::fs::chmodat(dir, part, Mode::from_raw_mode(0o755), AtFlags::empty())?;
            if let Some((uid, gid)) = owner {
                rustix::fs::chownat(
                    dir,
                    part,
                    Some(rustix::process::Uid::from_raw(uid)),
                    Some(rustix::process::Gid::from_raw(gid)),
                    AtFlags::SYMLINK_NOFOLLOW,
                )?;
            }
            Ok(Made::Ready)
        }
        Err(Errno::EXIST) => Ok(Made::Ready),
        Err(Errno::ROFS) => {
            // A read-only root holds what its image holds: an existing part is fine.
            match rustix::fs::statat(dir, part, AtFlags::SYMLINK_NOFOLLOW) {
                Ok(_) => Ok(Made::Ready),
                Err(_) => Ok(Made::ReadOnly),
            }
        }
        Err(e) => Err(e),
    }
}

/// Opens the next directory within `dir`, which the open takes as its root.
#[cfg(any(target_os = "linux", target_os = "android"))]
fn open_dir(dir: BorrowedFd<'_>, part: &str) -> Result<OwnedFd, Errno> {
    use rustix::fs::ResolveFlags;
    rustix::fs::openat2(
        dir,
        part,
        OFlags::PATH | OFlags::DIRECTORY | OFlags::CLOEXEC,
        Mode::empty(),
        ResolveFlags::IN_ROOT | ResolveFlags::NO_MAGICLINKS,
    )
}

/// Opens the next directory within `dir`, following no link.
#[cfg(not(any(target_os = "linux", target_os = "android")))]
fn open_dir(dir: BorrowedFd<'_>, part: &str) -> Result<OwnedFd, Errno> {
    rustix::fs::openat(
        dir,
        part,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
}

/// Opens a directory to resolve or make places against.
pub fn open_root(path: &std::path::Path) -> Result<OwnedFd, Error> {
    #[cfg(any(target_os = "linux", target_os = "android"))]
    let flags = OFlags::PATH | OFlags::DIRECTORY | OFlags::CLOEXEC;
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC;
    rustix::fs::open(path, flags, Mode::empty())
        .map_err(|e| io(format!("open {}", path.display()), e.into()))
}

#[cfg(test)]
#[path = "place.test.rs"]
mod tests;
