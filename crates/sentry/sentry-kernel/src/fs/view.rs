//! Views: mount namespaces as the sentry keeps them. A view's table holds every mount in mount
//! order and the **visible** set, longest path first; a lookup takes the first visible mount that
//! holds a path. Each real view mount of a directory reads through a guest mount that carries its
//! read-only and noexec flags, whose root descriptor every lookup below it starts from; a copy of a
//! mount shares its source's guest mount until a remount changes its flags.

use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, RwLock, RwLockReadGuard, RwLockWriteGuard, Weak};

use super::trees::Tree;
use super::types::{
    MNT_NOEXEC, MNT_RDONLY, MNT_SB_RDONLY, MNT_UNBINDABLE, O_DIRECTORY, O_PATH, VIEW_SCOPE,
};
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

/// A guest mount the sentry made below its scratch tmpfs (a copy of a mount, a tenant `tmpfs`) or
/// a scratch directory (a tenant `ramfs`): its last drop puts its scratch name in the host's
/// trash, which the host empties at the end of each mount call and before each copy.
pub struct Guest {
    token: u64,
    host: Arc<dyn Host>,
}

impl Guest {
    /// Holds the guest mount or directory `token` names until the last drop.
    pub fn new(token: u64, host: Arc<dyn Host>) -> Arc<Guest> {
        Arc::new(Guest { token, host })
    }

    /// The token the host knows the mount by.
    pub fn token(&self) -> u64 {
        self.token
    }
}

impl fmt::Debug for Guest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Guest").field("token", &self.token).finish()
    }
}

impl Drop for Guest {
    fn drop(&mut self) {
        self.host.mount_release(self.token);
    }
}

/// The flags a guest mount carries for the view mounts that read through it.
pub const GUEST_FLAGS: u32 = MNT_RDONLY | MNT_NOEXEC;

/// The read-only and noexec flags of one guest mount, held by every view mount that reads through
/// it: more than one holder means that a change of the guest mount reaches another view mount.
#[derive(Debug)]
pub struct GuestFlags(AtomicU32);

impl GuestFlags {
    /// The record of a guest mount that carries `flags`.
    pub fn new(flags: u32) -> Arc<GuestFlags> {
        Arc::new(GuestFlags(AtomicU32::new(flags & GUEST_FLAGS)))
    }

    /// The flags the guest mount carries now.
    pub fn get(&self) -> u32 {
        self.0.load(Ordering::Acquire)
    }

    /// The guest mount took `flags`.
    pub fn set(&self, flags: u32) {
        self.0.store(flags & GUEST_FLAGS, Ordering::Release);
    }

    /// Whether a view mount with `flags` may read through the guest mount: it carries the same
    /// read-only and noexec flags.
    pub fn fits(&self, flags: u32) -> bool {
        self.get() == flags & GUEST_FLAGS
    }
}

/// Whether a view mount other than the holder of `guest` reads through the same guest mount (or
/// a value of the holder that a call still holds: a needless own copy, never a missed share).
pub fn guest_shared(guest: &Arc<GuestFlags>) -> bool {
    Arc::strong_count(guest) > 1
}

/// What the view keeps of one view mount across its remounts (a remount's new value holds the
/// same record, a copy a new one): its `noexec` now, which a file opened through it reads at a
/// mapping, and the count of files open for writing through it, which a remount to read-only reads.
#[derive(Debug, Default)]
pub struct MountLive {
    noexec: AtomicBool,
    writers: AtomicU64,
}

impl MountLive {
    /// The record of a new view mount with `flags`.
    pub fn new(flags: u32) -> Arc<MountLive> {
        Arc::new(MountLive {
            noexec: AtomicBool::new(flags & MNT_NOEXEC != 0),
            writers: AtomicU64::new(0),
        })
    }

    /// Whether the mount is `noexec` now.
    pub fn noexec(&self) -> bool {
        self.noexec.load(Ordering::Acquire)
    }

    /// A remount gave the mount `flags`.
    pub fn remounted(&self, flags: u32) {
        self.noexec
            .store(flags & MNT_NOEXEC != 0, Ordering::Release);
    }

    /// The files open for writing through the mount.
    pub fn writers(&self) -> u64 {
        self.writers.load(Ordering::Acquire)
    }
}

/// A file's hold on the view mount its open went through: the mount's `noexec` now, and, for a
/// file open for writing, one writer of the mount until the file's last drop.
#[derive(Debug)]
pub struct Through {
    live: Arc<MountLive>,
    writes: bool,
}

impl Through {
    /// The hold of a file opened through the mount of `live`, for writing where `writes`.
    pub fn new(live: &Arc<MountLive>, writes: bool) -> Through {
        if writes {
            live.writers.fetch_add(1, Ordering::AcqRel);
        }
        Through {
            live: Arc::clone(live),
            writes,
        }
    }

    /// Whether the mount the file's open went through is `noexec` now.
    pub fn noexec(&self) -> bool {
        self.live.noexec()
    }

    /// The record of the mount the file's open went through.
    pub fn live(&self) -> &Arc<MountLive> {
        &self.live
    }
}

impl Drop for Through {
    fn drop(&mut self) {
        if self.writes {
            self.live.writers.fetch_sub(1, Ordering::AcqRel);
        }
    }
}

/// The guest mount of a copy with `flags` of mount `m` whose real directory `root` it shows (`m`'s
/// root, or a directory below it): `m`'s own while `flags` carry its read-only and noexec, held
/// alive by the copy as by `m`; else the broker's copy with `flags`, where a call's stale value of
/// `m` meets a guest mount a remount changed (`ENODEV`: the root, the view alone holding the
/// flags). Decided under the remount lock, after the copy holds the guest mount's record: a
/// remount then either sees the copy share the guest mount and takes one of its own, or changed
/// the guest mount before the copy looks at its flags.
pub fn copy_guest(
    host: &Arc<dyn Host>,
    remount_lock: &crate::lock::Lock<()>,
    m: &Mount,
    root: &HostFd,
    flags: u32,
) -> SysResult<(HostFd, Option<Arc<Guest>>, Arc<GuestFlags>)> {
    let guest = Arc::clone(&m.guest);
    let held = remount_lock.lock();
    if guest.fits(flags) {
        drop(held);
        return Ok((root.clone(), m.own.clone(), guest));
    }
    drop(guest);
    let made = host.mount_copy(root.raw(), flags & MNT_RDONLY != 0, flags & MNT_NOEXEC != 0);
    drop(held);
    match made {
        Ok(made) => Ok((
            HostFd::new(made.root, Arc::clone(host)),
            Some(Guest::new(made.token, Arc::clone(host))),
            GuestFlags::new(flags),
        )),
        Err(e) if e == Errno::ENODEV => Ok((root.clone(), m.own.clone(), GuestFlags::new(flags))),
        Err(e) => Err(e),
    }
}

/// The kind of a filesystem a tenant made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MadeKind {
    /// A real tmpfs the broker mounts: the guest enforces its size.
    Tmpfs,
    /// A directory of the scratch tmpfs.
    Ramfs,
}

/// A filesystem a tenant made, shared by every mount of it.
#[derive(Debug)]
pub struct MadeFs {
    pub kind: MadeKind,
    /// The scratch name that holds it: the mount point of a `tmpfs`, the directory of a `ramfs`.
    pub scratch: Arc<Guest>,
    /// The user namespace that made it.
    pub userns: u64,
    /// The superblock is read-only: every mount of it is read-only whatever its own flag. A
    /// `tmpfs` alone changes it after its mount (a `ramfs` keeps the mark of its mount on each
    /// mount of it).
    pub sb_rdonly: AtomicBool,
    /// The options a `tmpfs` was mounted with, as the guest took them, which `mounts` shows.
    pub opts: String,
}

/// One mount of a view.
#[derive(Clone, Debug)]
pub struct Mount {
    pub id: u64,
    /// 0 for the root of a namespace.
    pub parent: u64,
    /// Its place in the view: absolute, with no trailing `/` but the root's.
    pub path: Arc<[u8]>,
    /// The path of its root in its filesystem, as `mountinfo` shows it: `/` for a mount of a
    /// filesystem, the bound directory's for a bind.
    pub root_path: Arc<[u8]>,
    pub source: Source,
    /// The `MS_` flags and the internal marks.
    pub flags: u32,
    /// The locked flags among the lockable ones.
    pub locked: u32,
    pub fs_type: Arc<[u8]>,
    /// The source `mountinfo` shows.
    pub src: Arc<[u8]>,
    /// The guest mount the sentry made that this view mount holds alive (a copy, its source's
    /// that it shares, or a tenant `tmpfs`).
    pub own: Option<Arc<Guest>>,
    /// The flags of the guest mount it reads through, shared with every view mount that reads
    /// through the same one.
    pub guest: Arc<GuestFlags>,
    /// Its own record across its remounts.
    pub live: Arc<MountLive>,
    /// The filesystem a tenant made, for a mount of one.
    pub made: Option<Arc<MadeFs>>,
    /// A mount the launcher binds while the sentry runs, or a bind or copy of one: it stays the
    /// launcher's own guest mount in every view.
    pub held: bool,
    /// For a bind of a namespace's file: the namespace file it holds alive while it is mounted.
    pub holds: Option<Arc<super::fd::OpenFile>>,
    /// For a mount of a devpts instance a mount made (or a bind of one): the instance it holds.
    pub devpts: Option<Arc<crate::pseudo::pty::Devpts>>,
}

impl Mount {
    /// A mount with no guest mount of its own, of no filesystem a tenant made.
    pub fn plain(path: &[u8], source: Source, flags: u32, fs_type: &[u8], src: &[u8]) -> Mount {
        Mount {
            id: 0,
            parent: 0,
            path: path.into(),
            root_path: Arc::from(&b"/"[..]),
            source,
            flags,
            locked: 0,
            fs_type: fs_type.into(),
            src: src.into(),
            own: None,
            made: None,
            guest: GuestFlags::new(flags),
            live: MountLive::new(flags),
            held: false,
            holds: None,
            devpts: None,
        }
    }

    /// A new view mount made from this one's value: the same guest mount, a record of its own.
    pub fn copied(&self) -> Mount {
        let mut c = self.clone();
        c.live = MountLive::new(c.flags);
        c
    }

    /// Whether the mount is read-only: its own flag or its superblock's mark.
    pub fn read_only(&self) -> bool {
        self.flags & (MNT_RDONLY | MNT_SB_RDONLY) != 0
            || self
                .made
                .as_ref()
                .is_some_and(|m| m.sb_rdonly.load(Ordering::Acquire))
    }

    /// Whether the mount's superblock is read-only: the mark of a guest mount the sentry did not
    /// make, or a reconfigure of a filesystem the sentry made. A bind's own read-only flag is not
    /// the superblock's.
    pub fn sb_read_only(&self) -> bool {
        self.flags & MNT_SB_RDONLY != 0
            || self
                .made
                .as_ref()
                .is_some_and(|m| m.sb_rdonly.load(Ordering::Acquire))
    }

    /// Whether the mount lies in a detached place.
    pub fn detached(&self) -> bool {
        is_detached(&self.path)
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

/// The plain place of a path on a real mount of a directory: the directory a lookup starts at
/// and the path below it, both borrowed from the caller's path.
#[derive(Debug)]
pub struct Plain<'a> {
    /// The view path: absolute and normal.
    pub path: &'a [u8],
    pub mount: Arc<Mount>,
    /// The mount's root descriptor, or the anchor's.
    pub dir: i32,
    /// The path below `dir`: empty for `dir` itself.
    pub rel: &'a [u8],
}

impl Plain<'_> {
    /// Whether the path is its mount's root.
    pub fn at_mount_root(&self) -> bool {
        &*self.mount.path == self.path
    }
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

    /// The ID of the mount `holder` answers for `path`; none where it answers an error.
    pub fn holder_id(&self, path: &[u8]) -> Option<u64> {
        let m = self
            .visible
            .iter()
            .find(|m| below(&m.path, path).is_some())?;
        let rest = below(&m.path, path)?;
        match &m.source {
            Source::Real { file: Some(_), .. } if !rest.is_empty() => None,
            Source::Tree {
                tree: Tree::Namespace,
                ..
            } if !rest.is_empty() => None,
            _ => Some(m.id),
        }
    }

    /// The plain place of `path` (absolute and normal) where its first visible holder is a real
    /// mount of a directory; none for a tree, a mount of one file, and a path below an anchor
    /// whose mount a newer mount covers above it. An anchor `(descriptor, its view mount, its
    /// path)` stands in for the mount's root when it is the holder and not that mount's root.
    pub fn real_dir<'a>(
        &self,
        path: &'a [u8],
        anchor: Option<(i32, u64, &[u8])>,
    ) -> Option<Plain<'a>> {
        let m = self
            .visible
            .iter()
            .find(|m| below(&m.path, path).is_some())?;
        let rel = below(&m.path, path)?;
        let Source::Real { root, file: None } = &m.source else {
            return None;
        };
        let mut dir = (root.raw(), rel);
        if let Some((fd, recorded, at)) = anchor
            && let Some(under) = below(at, path)
        {
            if m.id != recorded {
                // A cover of a place above the anchor since its open: the full resolve answers.
                if self.holder_id(at).is_some_and(|id| id != recorded) {
                    return None;
                }
            } else if at != &*m.path {
                dir = (fd, under);
            }
        }
        Some(Plain {
            path,
            mount: Arc::clone(m),
            dir: dir.0,
            rel: dir.1,
        })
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

/// The ID of the first user namespace, which owns the first view.
pub const FIRST_USERNS: u64 = crate::task::userns::FIRST_USERNS_ID;

/// The detached place of a tree: `"/\0<id>"`, a path no process can name.
pub fn detached_place(id: u64) -> Vec<u8> {
    let mut p = b"/\0".to_vec();
    p.extend_from_slice(id.to_string().as_bytes());
    p
}

/// Whether a view path lies in a detached place.
pub fn is_detached(path: &[u8]) -> bool {
    path.starts_with(b"/\0")
}

/// The detached place a path lies in: its first name with the leading `/`.
pub fn place_of(path: &[u8]) -> Option<&[u8]> {
    if !is_detached(path) {
        return None;
    }
    let end = path[1..]
        .iter()
        .position(|&b| b == b'/')
        .map_or(path.len(), |i| i + 1);
    Some(&path[..end])
}

/// `path` below `place`, without its leading `/`; `None` when `place` does not hold `path`. The
/// root holds no path of a detached place.
pub fn below<'a>(place: &[u8], path: &'a [u8]) -> Option<&'a [u8]> {
    if place == b"/" {
        if is_detached(path) {
            return None;
        }
        return path.strip_prefix(b"/".as_slice());
    }
    let rest = path.strip_prefix(place)?;
    if rest.is_empty() {
        Some(rest)
    } else {
        rest.strip_prefix(b"/".as_slice())
    }
}

/// The lockable flags: read-only, nosuid, nodev, noexec.
pub const LOCKABLE: u32 = 0xF;
/// The mark of a locked mount, beside its locked flags: it may not be unmounted, moved or
/// pivoted onto, and what it covers stays hidden.
pub const LOCKED_MOUNT: u32 = 1 << 31;

/// Whether `path` lies strictly below the detached place `place`.
fn below_detached(place: &[u8], path: &[u8]) -> bool {
    path.strip_prefix(place)
        .is_some_and(|rest| rest.first() == Some(&b'/'))
}

/// The mount of `id` and every mount on it, each parent before its children.
pub fn subtree_of(mounts: &[Arc<Mount>], id: u64) -> Vec<Arc<Mount>> {
    let mut out: Vec<Arc<Mount>> = mounts.iter().filter(|m| m.id == id).cloned().collect();
    if out.is_empty() {
        return out;
    }
    // The children of each mount, in mount order: one pass, so a tree of many mounts (a
    // recursive bind's copies) costs a walk of the table, not a walk for each mount.
    let mut children: FastMap<u64, Vec<usize>> = fast_map();
    for (i, m) in mounts.iter().enumerate() {
        if m.parent != m.id {
            children.entry(m.parent).or_default().push(i);
        }
    }
    let mut seen: FastMap<u64, ()> = fast_map();
    seen.insert(id, ());
    let mut i = 0;
    while i < out.len() {
        let parent = out[i].id;
        if let Some(kids) = children.get(&parent) {
            for &k in kids {
                let m = &mounts[k];
                if seen.insert(m.id, ()).is_none() {
                    out.push(Arc::clone(m));
                }
            }
        }
        i += 1;
    }
    out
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

/// The top-link hints of a view: up to four names of at most 8 bytes right below `/` that are
/// links (such as `/lib` of a merged `/usr`), each a word of its bytes. A hint holds no target and
/// is never trusted for safety: the guest kernel's bound still applies.
#[derive(Debug, Default)]
pub struct TopLinks {
    words: [AtomicU64; 4],
}

/// The bytes of `/` in each byte of a word.
const SLASHES: u64 = 0x2f2f_2f2f_2f2f_2f2f;
const LOW_BITS: u64 = 0x0101_0101_0101_0101;
const HIGH_BITS: u64 = 0x8080_8080_8080_8080;

/// The high bit of each zero byte of `x`: exact for the lowest zero byte, which is all a search
/// for the first one reads.
const fn zero_bytes(x: u64) -> u64 {
    x.wrapping_sub(LOW_BITS) & !x & HIGH_BITS
}

/// The word of a name of 1 to 8 bytes: its bytes, little-endian, zero-padded.
fn top_word(name: &[u8]) -> Option<u64> {
    if name.is_empty() || name.len() > 8 || name.contains(&0) {
        return None;
    }
    let mut b = [0u8; 8];
    b[..name.len()].copy_from_slice(name);
    Some(u64::from_le_bytes(b))
}

impl TopLinks {
    /// The length of the first name of absolute path `path` when it is a hint and a name follows
    /// it: the word of the path's first 8 bytes, masked to the name, plus a `/` after it.
    pub fn find(&self, path: &[u8]) -> Option<usize> {
        let rest = path.strip_prefix(b"/")?;
        let (n, w) = match rest.first_chunk::<8>() {
            Some(first) => {
                let word = u64::from_le_bytes(*first);
                let slashes = zero_bytes(word ^ SLASHES);
                let n = if slashes == 0 {
                    // A name of exactly 8 bytes, followed by its `/`.
                    if rest.get(8) != Some(&b'/') {
                        return None;
                    }
                    8
                } else {
                    (slashes.trailing_zeros() / 8) as usize
                };
                // The name's bytes alone: the bytes past its end are set, so only a NUL inside
                // the name reads as a zero byte.
                let keep = if n == 8 {
                    u64::MAX
                } else {
                    (1u64 << (8 * n)) - 1
                };
                if zero_bytes(word | !keep) != 0 {
                    return None;
                }
                (n, word & keep)
            }
            None => {
                let n = rest.iter().position(|&b| b == b'/')?;
                (n, top_word(&rest[..n])?)
            }
        };
        if n == 0 || rest.len() <= n + 1 {
            return None;
        }
        self.words
            .iter()
            .any(|x| x.load(Ordering::Relaxed) == w)
            .then_some(n)
    }

    /// Notes `name` (right below `/`) as a link: a free word, else the word its value picks.
    pub fn note(&self, name: &[u8]) {
        let Some(w) = top_word(name) else {
            return;
        };
        if self.words.iter().any(|x| x.load(Ordering::Relaxed) == w) {
            return;
        }
        for x in &self.words {
            if x.compare_exchange(0, w, Ordering::Relaxed, Ordering::Relaxed)
                .is_ok()
            {
                return;
            }
        }
        self.words[(w % 4) as usize].store(w, Ordering::Relaxed);
    }

    /// Forgets `name`: a read found no link there.
    pub fn forget(&self, name: &[u8]) {
        let Some(w) = top_word(name) else {
            return;
        };
        for x in &self.words {
            let _ = x.compare_exchange(w, 0, Ordering::Relaxed, Ordering::Relaxed);
        }
    }
}

/// A detached place that a detaching unmount left while files and contexts held it: each holder
/// keeps a pin, and the last pin's drop removes the place's tree from its view.
pub struct Pin {
    view: Weak<View>,
    place: Arc<[u8]>,
    /// A tree of the descriptor mount API, held by the file `fsmount` or `open_tree` answered,
    /// which `move_mount` may attach; else a place a detaching unmount left.
    tree: bool,
}

impl Pin {
    pub fn new(view: &Arc<View>, place: &[u8]) -> Arc<Pin> {
        Arc::new(Pin {
            view: Arc::downgrade(view),
            place: place.into(),
            tree: false,
        })
    }

    /// The pin of a detached tree a descriptor holds.
    pub fn tree(view: &Arc<View>, place: &[u8]) -> Arc<Pin> {
        Arc::new(Pin {
            view: Arc::downgrade(view),
            place: place.into(),
            tree: true,
        })
    }

    /// Whether this is a tree a descriptor holds.
    pub fn is_tree(&self) -> bool {
        self.tree
    }

    /// The view the place lies in, while it lives.
    pub fn view(&self) -> Option<Arc<View>> {
        self.view.upgrade()
    }

    /// The place: `"/\0<id>"`.
    pub fn place(&self) -> &[u8] {
        &self.place
    }
}

impl fmt::Debug for Pin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Pin")
            .field("place", &String::from_utf8_lossy(&self.place[2..]))
            .finish()
    }
}

impl Drop for Pin {
    fn drop(&mut self) {
        if let Some(view) = self.view.upgrade() {
            view.remove_place(&self.place);
        }
    }
}

/// A view (a mount namespace).
pub struct View {
    id: u64,
    number: crate::task::nsnum::NsNumber,
    /// The user namespace whose `CAP_SYS_ADMIN` changes the table.
    owner: u64,
    /// The top-link hints, an allocation of their own so no write of another field shares a
    /// cache line with them.
    top: Box<TopLinks>,
    table: RwLock<MountTable>,
    generation: AtomicU64,
    /// The change source of the view's mounts, which `mounts` and `mountinfo` watch.
    changes: Arc<crate::change::ChangeSource>,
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
            number: Default::default(),
            owner: FIRST_USERNS,
            top: Box::default(),
            table: RwLock::new(table),
            generation: AtomicU64::new(GENERATION.fetch_add(1, Ordering::Relaxed)),
            changes: Arc::default(),
            kept: std::sync::OnceLock::new(),
        }
    }

    /// Keeps `value` as long as the view lives (once).
    pub fn hold_counted(&self, value: Box<dyn std::any::Any + Send + Sync>) {
        let _ = self.kept.set(value);
    }

    /// Its place in the order in which views were made.
    pub fn id(&self) -> u64 {
        self.id
    }

    /// The number `/proc/<pid>/ns/mnt` shows of a view a process made.
    pub fn number(&self) -> u32 {
        self.number.get()
    }

    /// The top-link hints.
    pub fn top(&self) -> &TopLinks {
        &self.top
    }

    /// The user namespace that owns the view.
    pub fn owner(&self) -> u64 {
        self.owner
    }

    /// The view, owned by `owner`.
    pub fn with_owner(mut self, owner: u64) -> View {
        self.owner = owner;
        self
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

    /// The plain place of `path` (absolute and normal) on a real mount of a directory, with no
    /// copy of the path: see [`MountTable::real_dir`].
    pub fn real_dir<'a>(
        &self,
        path: &'a [u8],
        anchor: Option<(i32, u64, &[u8])>,
    ) -> Option<Plain<'a>> {
        self.read().real_dir(path, anchor)
    }

    /// Runs `f` on the mount of `id` under the table's read lock, with no reference taken; a
    /// table that no longer holds `id` answers the holder of `path`.
    pub fn mount_with<T>(&self, id: u64, path: &[u8], f: impl FnOnce(&Mount) -> T) -> SysResult<T> {
        let t = self.read();
        if let Some(m) = t.mounts.iter().find(|m| m.id == id) {
            return Ok(f(m));
        }
        let held = t.holder(path)?;
        drop(t);
        Ok(f(&held.mount))
    }

    /// The mount of `id`, as the table holds it now.
    pub fn mount(&self, id: u64) -> Option<Arc<Mount>> {
        self.read().mounts.iter().find(|m| m.id == id).cloned()
    }

    /// The holder of `path` among the mounts a descriptor of the directory `dir`, opened through
    /// the mount `recorded`, meets: the recorded mount, the newest mounts on it at places strictly
    /// below `dir`, and the mounts on those, by the cover rules of the visible set. None where the
    /// table no longer holds the recorded mount, or holds it where `dir` does not lie below it.
    pub fn seen_holder(&self, recorded: u64, dir: &[u8], path: &[u8]) -> Option<SysResult<Held>> {
        let t = self.read();
        let m = t.mounts.iter().find(|m| m.id == recorded)?;
        below(&m.path, dir)?;
        let mut seen: Vec<Arc<Mount>> = Vec::new();
        for c in subtree_of(&t.mounts, recorded) {
            let on_seen = seen.iter().any(|s| s.id == c.parent);
            let keep = c.id == recorded
                || (on_seen
                    && (c.parent != recorded
                        || below(dir, &c.path).is_some_and(|r| !r.is_empty())));
            if keep {
                seen.push(c);
            }
        }
        drop(t);
        let table = MountTable {
            visible: visible_of(&seen),
            mounts: seen,
        };
        Some(table.holder(path))
    }

    /// A path in the detached place of a tree that `move_mount` has attached since: the same path
    /// below the tree's root where the root is mounted now. A detached place is named by its
    /// root's mount ID, so the root is followed through later moves as well; none for a path in
    /// no detached place, or in a place whose root is still detached or gone.
    pub fn follow_attached(&self, path: &[u8]) -> Option<Vec<u8>> {
        let place = place_of(path)?;
        let id: u64 = std::str::from_utf8(&place[2..]).ok()?.parse().ok()?;
        let root = self.mount(id)?;
        if root.detached() {
            return None;
        }
        let rest = &path[place.len()..];
        Some(join(&root.path, rest.strip_prefix(b"/").unwrap_or(rest)))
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

    /// The mounts of the namespace (no detached one), in mount order.
    pub fn attached(&self) -> Vec<Arc<Mount>> {
        self.read()
            .mounts
            .iter()
            .filter(|m| !m.detached())
            .cloned()
            .collect()
    }

    /// The counts of the attached mounts and of the detached ones.
    pub fn counts(&self) -> (usize, usize) {
        let t = self.read();
        let detached = t.mounts.iter().filter(|m| m.detached()).count();
        (t.mounts.len() - detached, detached)
    }

    /// The mount of `id` and every mount on it, by the parent links, the mount first and each
    /// parent before its children.
    pub fn subtree(&self, id: u64) -> Vec<Arc<Mount>> {
        subtree_of(&self.read().mounts, id)
    }

    /// Changes the table in one step: `change` edits the mounts in mount order; the visible set
    /// is recomputed and the generation raised. Whatever `change` answers is dropped after the
    /// lock is released.
    pub fn change<T>(&self, change: impl FnOnce(&mut Vec<Arc<Mount>>) -> T) -> T {
        let mut t = self.write();
        let out = change(&mut t.mounts);
        t.recompute();
        drop(t);
        self.bump();
        out
    }

    /// Removes every mount at or below `place` (a detached place); the removed mounts drop with
    /// no lock held.
    pub fn remove_place(&self, place: &[u8]) {
        let gone: Vec<Arc<Mount>> = self.change(|mounts| {
            let (gone, keep): (Vec<_>, Vec<_>) = std::mem::take(mounts)
                .into_iter()
                .partition(|m| m.path.as_ref() == place || below_detached(place, &m.path));
            *mounts = keep;
            gone
        });
        drop(gone);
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

    /// A copy for a new mount namespace, with a new ID, owned by `owner`. Each mount keeps its ID;
    /// detached trees and each bind of a mount namespace's file are left out; the unbindable mark
    /// is cleared; where the owner differs from this view's every mount is locked. Each real
    /// directory mount reads through its source's guest mount ([`copy_guest`]). Answers the copy
    /// and the map from each old mount ID to its copy's.
    pub fn copy(
        &self,
        host: &Arc<dyn Host>,
        remount_lock: &crate::lock::Lock<()>,
        owner: u64,
    ) -> SysResult<(View, FastMap<u64, u64>)> {
        let mounts = self.mounts();
        let lock_all = owner != self.owner;
        let mut ids: FastMap<u64, u64> = fast_map();
        let mut copies = Vec::with_capacity(mounts.len());
        for m in &mounts {
            if m.detached() || m.tree() == Some(Tree::Namespace) {
                continue;
            }
            ids.insert(m.id, m.id);
            let mut c = m.copied();
            c.flags &= !MNT_UNBINDABLE;
            if lock_all {
                c.locked |= LOCKED_MOUNT | (c.flags & LOCKABLE);
            }
            if let Source::Real { root, file: None } = &m.source
                && !m.held
            {
                let (root, own, guest) = copy_guest(host, remount_lock, m, root, c.flags)?;
                c.source = Source::Real { root, file: None };
                c.own = own;
                c.guest = guest;
            }
            copies.push(c);
        }
        Ok((View::new(new_view_id(), copies).with_owner(owner), ids))
    }

    fn bump(&self) {
        self.generation.store(
            GENERATION.fetch_add(1, Ordering::Relaxed),
            Ordering::Release,
        );
        self.changes.changed();
    }

    /// The change source of the view's mounts.
    pub fn changes(&self) -> &Arc<crate::change::ChangeSource> {
        &self.changes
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
