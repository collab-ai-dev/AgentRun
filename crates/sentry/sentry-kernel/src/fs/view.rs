//! Views: mount namespaces as the sentry keeps them. A view's table holds every mount in mount
//! order and the **visible** set, longest path first; a lookup takes the first visible mount that
//! holds a path. Each real view mount of a directory is a guest mount of its own, whose root
//! descriptor every lookup below it starts from.

use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock, RwLockReadGuard, RwLockWriteGuard};

use super::trees::Tree;
use super::types::{MNT_RDONLY, MNT_SB_RDONLY, O_DIRECTORY, O_PATH, VIEW_SCOPE};
use crate::lock::{Kept, keep};
use crate::map::{FastMap, fast_map};
use crate::platform::{Errno, Host, HostFd, SysResult};

/// The ID of the first view.
pub const FIRST_VIEW_ID: u64 = 0xF000_0001;

/// Mount IDs: even, from 2, adding 2.
static NEXT_MOUNT_ID: AtomicU64 = AtomicU64::new(2);
/// Generations of every view: no two states of any two views share one.
static GENERATION: AtomicU64 = AtomicU64::new(1);

/// A fresh mount ID.
pub fn new_mount_id() -> u64 {
    NEXT_MOUNT_ID.fetch_add(2, Ordering::Relaxed)
}

/// View IDs after the first's.
static NEXT_VIEW_ID: AtomicU64 = AtomicU64::new(FIRST_VIEW_ID + 1);

/// A fresh view ID.
pub fn new_view_id() -> u64 {
    NEXT_VIEW_ID.fetch_add(1, Ordering::Relaxed)
}

/// What a mount shows.
#[derive(Clone, Debug)]
pub enum Source {
    /// A real mount: the `O_PATH` descriptor of its root (its guest mount's root, or the view's
    /// record alone), or, for a mount of one file, of the file's directory with the file's name.
    Real {
        root: HostFd,
        file: Option<Arc<[u8]>>,
    },
    /// A sentry tree, with its path inside the tree.
    Tree { tree: Tree, inner: Arc<[u8]> },
}

/// One mount of a view.
#[derive(Clone, Debug)]
pub struct Mount {
    pub id: u64,
    /// 0 for the root of a namespace.
    pub parent: u64,
    /// Its place in the view: absolute, with no trailing `/` but the root's.
    pub path: Arc<[u8]>,
    pub source: Source,
    /// The `MS_` flags and the internal marks.
    pub flags: u32,
    /// The locked flags among the lockable ones.
    pub locked: u32,
    pub fs_type: Arc<[u8]>,
    /// The source `mountinfo` shows.
    pub src: Arc<[u8]>,
}

impl Mount {
    /// Whether the mount is read-only: its own flag or its superblock's mark.
    pub fn read_only(&self) -> bool {
        self.flags & (MNT_RDONLY | MNT_SB_RDONLY) != 0
    }

    pub fn has(&self, flag: u32) -> bool {
        self.flags & flag != 0
    }

    /// The root descriptor of a real mount.
    pub fn root(&self) -> Option<&HostFd> {
        match &self.source {
            Source::Real { root, .. } => Some(root),
            Source::Tree { .. } => None,
        }
    }

    /// Whether this is a mount of one file.
    pub fn is_file(&self) -> bool {
        matches!(&self.source, Source::Real { file: Some(_), .. })
    }

    pub fn tree(&self) -> Option<Tree> {
        match &self.source {
            Source::Tree { tree, .. } => Some(*tree),
            Source::Real { .. } => None,
        }
    }
}

/// What a lookup in a view answers: the mount that holds a path, and the path below its root.
#[derive(Clone, Debug)]
pub struct Held {
    pub mount: Arc<Mount>,
    /// For a real mount the path relative to its root (empty at the root); for a one-file mount
    /// the file's name; for a tree the path inside the tree.
    pub rel: Vec<u8>,
}

/// A view's table.
#[derive(Clone, Debug, Default)]
pub struct MountTable {
    /// Every mount, in mount order.
    mounts: Vec<Arc<Mount>>,
    /// The visible mounts, longest path first.
    visible: Vec<Arc<Mount>>,
}

impl MountTable {
    /// Every mount, in mount order.
    pub fn mounts(&self) -> &[Arc<Mount>] {
        &self.mounts
    }

    /// The visible mounts, longest path first.
    pub fn visible(&self) -> &[Arc<Mount>] {
        &self.visible
    }

    /// Recomputes the visible set after a change.
    fn recompute(&mut self) {
        self.visible = visible_of(&self.mounts);
    }

    /// The first visible mount that holds `path`.
    pub fn holder(&self, path: &[u8]) -> SysResult<Held> {
        for m in &self.visible {
            let Some(below) = below(&m.path, path) else {
                continue;
            };
            return match &m.source {
                Source::Real {
                    file: Some(name), ..
                } => {
                    if below.is_empty() {
                        Ok(Held {
                            mount: Arc::clone(m),
                            rel: name.to_vec(),
                        })
                    } else {
                        Err(Errno::ENOTDIR)
                    }
                }
                Source::Real { file: None, .. } => Ok(Held {
                    mount: Arc::clone(m),
                    rel: below.to_vec(),
                }),
                Source::Tree { tree, inner } => {
                    if *tree == Tree::Namespace && !below.is_empty() {
                        return Err(Errno::ENOTDIR);
                    }
                    Ok(Held {
                        mount: Arc::clone(m),
                        rel: join(inner, below),
                    })
                }
            };
        }
        Err(Errno::ENOENT)
    }
}

/// `path` below `place`, without its leading `/`; `None` when `place` does not hold `path`.
pub fn below<'a>(place: &[u8], path: &'a [u8]) -> Option<&'a [u8]> {
    if place == b"/" {
        return path.strip_prefix(b"/".as_slice());
    }
    let rest = path.strip_prefix(place)?;
    if rest.is_empty() {
        Some(rest)
    } else {
        rest.strip_prefix(b"/".as_slice())
    }
}

/// `a` and `b` joined by one `/`; an empty `b` is `a`.
pub fn join(a: &[u8], b: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(a.len() + 1 + b.len());
    out.extend_from_slice(a);
    if !b.is_empty() {
        if !out.ends_with(b"/") {
            out.push(b'/');
        }
        out.extend_from_slice(b);
    }
    out
}

/// The recompute: the roots (walking newest first, the newest entry at each path whose parent is
/// 0 or not in the table); then from each mount, a child at the mount's own path covers it,
/// otherwise the mount is visible, at each place on it the newest child wins, and a child below
/// another child's place is hidden. The visible set is sorted longest path first.
fn visible_of(mounts: &[Arc<Mount>]) -> Vec<Arc<Mount>> {
    let mut by_id: FastMap<u64, usize> = fast_map();
    for (i, m) in mounts.iter().enumerate() {
        by_id.insert(m.id, i);
    }
    let mut children: FastMap<u64, Vec<usize>> = fast_map();
    let mut roots: Vec<usize> = Vec::new();
    for (i, m) in mounts.iter().enumerate().rev() {
        if m.parent == 0 || !by_id.contains_key(&m.parent) {
            if !roots.iter().any(|&r| mounts[r].path == m.path) {
                roots.push(i);
            }
        } else {
            children.entry(m.parent).or_default().push(i);
        }
    }
    let mut visible = Vec::new();
    let mut stack = roots;
    let mut seen = 0usize;
    while let Some(i) = stack.pop() {
        seen += 1;
        if seen > mounts.len() * 2 + 1 {
            break;
        }
        let m = &mounts[i];
        // Children newest first (they were pushed walking newest first).
        let kids: &[usize] = children.get(&m.id).map_or(&[], Vec::as_slice);
        if let Some(&cover) = kids.iter().find(|&&k| mounts[k].path == m.path) {
            stack.push(cover);
            continue;
        }
        visible.push(Arc::clone(m));
        let mut places: Vec<usize> = Vec::new();
        for &k in kids {
            if !places.iter().any(|&p| mounts[p].path == mounts[k].path) {
                places.push(k);
            }
        }
        for &k in &places {
            let hidden = places.iter().any(|&p| {
                p != k
                    && mounts[p].path != mounts[k].path
                    && below(&mounts[p].path, &mounts[k].path).is_some()
            });
            if !hidden {
                stack.push(k);
            }
        }
    }
    visible.sort_by_key(|m| std::cmp::Reverse(m.path.len()));
    visible
}

/// A view (a mount namespace).
pub struct View {
    id: u64,
    table: RwLock<MountTable>,
    generation: AtomicU64,
    /// What the view keeps while it lives: a copy's place among the live copies.
    kept: std::sync::OnceLock<Box<dyn std::any::Any + Send + Sync>>,
}

impl Default for View {
    fn default() -> View {
        View::empty()
    }
}

impl fmt::Debug for View {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("View")
            .field("id", &self.id)
            .field("generation", &self.generation())
            .finish_non_exhaustive()
    }
}

impl View {
    /// A view with no mount: nothing opens in it.
    pub fn empty() -> View {
        View::new(FIRST_VIEW_ID, Vec::new())
    }

    /// A view of `id` with these mounts, in mount order.
    pub fn new(id: u64, mounts: Vec<Mount>) -> View {
        let mut table = MountTable {
            mounts: mounts.into_iter().map(Arc::new).collect(),
            visible: Vec::new(),
        };
        table.recompute();
        View {
            id,
            table: RwLock::new(table),
            generation: AtomicU64::new(GENERATION.fetch_add(1, Ordering::Relaxed)),
            kept: std::sync::OnceLock::new(),
        }
    }

    /// Keeps `value` as long as the view lives (once).
    pub fn hold_counted(&self, value: Box<dyn std::any::Any + Send + Sync>) {
        let _ = self.kept.set(value);
    }

    pub fn id(&self) -> u64 {
        self.id
    }

    /// The generation of the table's current state.
    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }

    /// The table, read.
    #[track_caller]
    pub fn read(&self) -> Kept<RwLockReadGuard<'_, MountTable>> {
        keep("view mount table", &self.table, |t| {
            t.read().unwrap_or_else(std::sync::PoisonError::into_inner)
        })
    }

    #[track_caller]
    fn write(&self) -> Kept<RwLockWriteGuard<'_, MountTable>> {
        keep("view mount table", &self.table, |t| {
            t.write().unwrap_or_else(std::sync::PoisonError::into_inner)
        })
    }

    /// Whether the view has no mount.
    pub fn is_empty(&self) -> bool {
        self.read().mounts.is_empty()
    }

    /// The first visible mount that holds `path` (absolute and normal).
    pub fn holder(&self, path: &[u8]) -> SysResult<Held> {
        self.read().holder(path)
    }

    /// The mount of `id`, as the table holds it now.
    pub fn mount(&self, id: u64) -> Option<Arc<Mount>> {
        self.read().mounts.iter().find(|m| m.id == id).cloned()
    }

    /// Whether a visible mount's root is at `path`.
    pub fn is_mount_root(&self, path: &[u8]) -> bool {
        self.read().visible.iter().any(|m| &*m.path == path)
    }

    /// Whether a visible mount lies at or below `path`.
    pub fn mount_at_or_below(&self, path: &[u8]) -> bool {
        self.read()
            .visible
            .iter()
            .any(|m| below(path, &m.path).is_some())
    }

    /// Every mount, in mount order.
    pub fn mounts(&self) -> Vec<Arc<Mount>> {
        self.read().mounts.clone()
    }

    /// Adds a mount; its parent is the holder of its path when it names none.
    pub fn add(&self, mut mount: Mount) -> u64 {
        let mut t = self.write();
        if mount.parent == 0
            && &*mount.path != b"/"
            && let Ok(h) = t.holder(&mount.path)
        {
            mount.parent = h.mount.id;
        }
        let id = mount.id;
        t.mounts.push(Arc::new(mount));
        t.recompute();
        drop(t);
        self.bump();
        id
    }

    /// Replaces the mount of the same ID (a remount); answers the old one.
    pub fn replace(&self, mount: Mount) -> Option<Arc<Mount>> {
        let mut t = self.write();
        let i = t.mounts.iter().position(|m| m.id == mount.id)?;
        let old = std::mem::replace(&mut t.mounts[i], Arc::new(mount));
        t.recompute();
        drop(t);
        self.bump();
        Some(old)
    }

    /// Takes the mount of `id` out; answers it.
    pub fn remove(&self, id: u64) -> Option<Arc<Mount>> {
        let mut t = self.write();
        let i = t.mounts.iter().position(|m| m.id == id)?;
        let old = t.mounts.remove(i);
        t.recompute();
        drop(t);
        self.bump();
        Some(old)
    }

    /// A copy for a new mount namespace, with a new ID: each mount takes a new mount ID, and
    /// each real directory mount a guest mount of its own (the broker's copy, with the mount's
    /// read-only and no-exec flags); where the broker makes none (`ENODEV`) the copy shares the
    /// root. Answers the copy and the map from each old mount ID to its copy's.
    pub fn copy(&self, host: &dyn Host) -> SysResult<(View, FastMap<u64, u64>)> {
        let mounts = self.mounts();
        let mut ids: FastMap<u64, u64> = fast_map();
        for m in &mounts {
            ids.insert(m.id, new_mount_id());
        }
        let mut copies = Vec::with_capacity(mounts.len());
        for m in &mounts {
            let mut c = Mount::clone(m);
            c.id = ids.get(&m.id).copied().unwrap_or(m.id);
            c.parent = ids.get(&m.parent).copied().unwrap_or(0);
            if let Source::Real { root, file: None } = &m.source {
                match host.mount_copy(root.raw(), m.read_only(), m.has(super::types::MNT_NOEXEC)) {
                    Ok(fd) => {
                        c.source = Source::Real {
                            root: HostFd::new(fd, Arc::clone(root.number().host())),
                            file: None,
                        };
                    }
                    Err(e) if e == Errno::ENODEV => {}
                    Err(e) => return Err(e),
                }
            }
            copies.push(c);
        }
        Ok((View::new(new_view_id(), copies), ids))
    }

    fn bump(&self) {
        self.generation.store(
            GENERATION.fetch_add(1, Ordering::Relaxed),
            Ordering::Release,
        );
    }

    /// Opens a directory of the view for a working directory: the root's descriptor itself at a
    /// mount root, else an `O_PATH` open under the view scope; an empty view, or a path that does
    /// not open, opens nothing. Answers the descriptor and the view mount's ID.
    pub fn open_dir(&self, host: &dyn Host, path: &[u8]) -> Option<(HostFd, u64)> {
        let held = self.holder(path).ok()?;
        let root = held.mount.root()?;
        if held.mount.is_file() {
            return None;
        }
        if held.rel.is_empty() {
            return Some((root.clone(), held.mount.id));
        }
        let (fd, id) = host
            .open_at(root.raw(), &held.rel, O_PATH | O_DIRECTORY, 0, VIEW_SCOPE)
            .ok()?;
        if id.kind != super::types::S_IFDIR {
            host.close(fd);
            return None;
        }
        Some((
            HostFd::new(fd, Arc::clone(root.number().host())),
            held.mount.id,
        ))
    }
}

#[cfg(test)]
#[path = "view.test.rs"]
mod tests;
