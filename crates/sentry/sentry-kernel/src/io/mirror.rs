//! inotify watches of `/proc` and `/sys` nodes, through **mirrors** in the scratch tmpfs: the
//! host makes, as the sentry, the mirror directories along a node's path and the node (a file of
//! one newline byte, or a directory with a mirror file of each entry), and the guest kernel
//! watches the mirror. While any mirror watch lives, an open of a mirrored node also opens its
//! mirror, and a read, a write, a listing and the close repeat on it, so the guest raises the
//! events a watch of the node would see. A mirror no live watch sees is removed.

use std::sync::RwLock;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::map::{FastMap, fast_map};

/// The live mirror watches, by the instance's real descriptor and the watch descriptor.
#[derive(Debug)]
pub struct Mirrors {
    watches: RwLock<FastMap<(i32, i32), Vec<u8>>>,
    live: AtomicUsize,
}

impl Default for Mirrors {
    fn default() -> Mirrors {
        Mirrors {
            watches: RwLock::new(fast_map()),
            live: AtomicUsize::new(0),
        }
    }
}

/// The parent of an absolute path (`/` for a name below the root).
fn parent(path: &[u8]) -> &[u8] {
    match path.iter().rposition(|&b| b == b'/') {
        Some(0) | None => b"/",
        Some(i) => &path[..i],
    }
}

impl Mirrors {
    /// Whether any mirror watch lives: one load decides the common case.
    pub fn any(&self) -> bool {
        self.live.load(Ordering::Acquire) > 0
    }

    /// Records watch `wd` of instance `ifd` on the mirror of `path`.
    pub fn add(&self, ifd: i32, wd: i32, path: &[u8]) {
        let mut w = self.watches.write().unwrap_or_else(|e| e.into_inner());
        if w.insert((ifd, wd), path.to_vec()).is_none() {
            self.live.fetch_add(1, Ordering::AcqRel);
        }
    }

    /// Forgets watch `wd` of instance `ifd`: the path of its mirror when no live watch sees that
    /// mirror any more (not watched, not an entry of a watched directory, not above a watched
    /// node), for the host to remove.
    pub fn remove(&self, ifd: i32, wd: i32) -> Option<Vec<u8>> {
        let mut w = self.watches.write().unwrap_or_else(|e| e.into_inner());
        let path = w.remove(&(ifd, wd))?;
        self.live.fetch_sub(1, Ordering::AcqRel);
        let seen = w.values().any(|p| {
            *p == path
                || parent(&path) == p.as_slice()
                || (p.starts_with(&path) && p.get(path.len()) == Some(&b'/'))
        });
        (!seen).then_some(path)
    }

    /// Forgets the watches of instance `ifd` that the guest no longer holds (an `IN_ONESHOT`
    /// watch the guest ended at its first event): the paths of the mirrors no live watch sees
    /// any more, for the host to remove.
    pub fn drop_ended(&self, ifd: i32, live: &[i32]) -> Vec<Vec<u8>> {
        let ended: Vec<i32> = {
            let w = self.watches.read().unwrap_or_else(|e| e.into_inner());
            w.keys()
                .filter(|(i, wd)| *i == ifd && !live.contains(wd))
                .map(|&(_, wd)| wd)
                .collect()
        };
        ended
            .into_iter()
            .filter_map(|wd| self.remove(ifd, wd))
            .collect()
    }

    /// Whether an open of the node at `path` also opens its mirror: a watched node, or an entry
    /// of a watched directory.
    pub fn mirrored(&self, path: &[u8]) -> bool {
        if !self.any() {
            return false;
        }
        let w = self.watches.read().unwrap_or_else(|e| e.into_inner());
        w.values()
            .any(|p| p.as_slice() == path || p.as_slice() == parent(path))
    }
}

/// Whether a canonical tree path is of `/proc` or `/sys`, the trees a mirror serves.
pub fn mirrors_tree(path: &[u8]) -> bool {
    [&b"/proc"[..], b"/sys"]
        .iter()
        .any(|t| path.starts_with(t) && matches!(path.get(t.len()), None | Some(b'/')))
}

#[cfg(test)]
#[path = "mirror.test.rs"]
mod tests;
