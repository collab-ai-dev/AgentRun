//! Path resolution: the sentry's own walk, in which no lookup of the guest kernel follows a link
//! of the view.
//!
//! **The fast attempt.** A path call starts from its base (the working directory, a directory
//! descriptor, or nothing for an absolute path). A path with no `..`, of a thread with no root of
//! its own, is used lexically: the view's holder of the lexical path names the mount, and the
//! call is tried from the mount's root (or from the base's own descriptor, the anchor, when the
//! base lies on the holder) under the view scope. `ELOOP` (a link on the way), `EXDEV` (a guest
//! mount crossed) and `EAGAIN` send the call to the walk, and it is tried again on the walked path.
//!
//! **The walk** goes name by name: `.` is skipped; `..` pops lexically down to the walk's floor
//! after checking that the name before it is a directory the caller may search; every other name
//! is probed with no follow from the root of the mount that holds it, and a link that is followed
//! is read and spliced, at most 40 times. **The view mount of the walked path decides** every check
//! of the view.

use std::borrow::Cow;
use std::collections::VecDeque;
use std::sync::Arc;

use super::fd::{FileKind, OpenFile};
use super::trees::{self, Node, Tree};
use super::types::{
    AT_FDCWD, FileId, MAX_LINKS, O_DIRECTORY, O_NOFOLLOW, O_PATH, PATH_MAX, PROBE_SCOPE,
    RESOLVE_BENEATH, RESOLVE_IN_ROOT, RESOLVE_NO_MAGICLINKS, RESOLVE_NO_SYMLINKS, RESOLVE_NO_XDEV,
    S_IFDIR, S_IFLNK, S_IFMT, Stat, VIEW_SCOPE, X_OK,
};
use super::view::{Mount, Plain, Source, View, below, join, place_of};
use super::{FsState, fd, fs_state, fs_state_lent};
use crate::context::ThreadContext;
use crate::platform::{Errno, HostFd, SysResult};

/// The end of the user half: a string read stops there.
const USER_TOP: u64 = (1 << 47) - 4096;
const PAGE: u64 = 4096;

/// Reads a path of at most 4,095 bytes (`ENAMETOOLONG` past it); a null pointer faults. An empty
/// path is answered empty: each call decides what it means.
pub fn read_path(ctx: &ThreadContext, addr: u64) -> SysResult<Vec<u8>> {
    if addr == 0 || addr >= USER_TOP {
        return Err(Errno::EFAULT);
    }
    let mut out = Vec::new();
    if ctx.space.copied_string(addr, &mut out) {
        if out.len() > PATH_MAX {
            return Err(Errno::ENAMETOOLONG);
        }
        return Ok(out);
    }
    let mut at = addr;
    // A read of 256 bytes (or to the page's end), then page by page.
    let mut want = 256u64.min(PAGE - (at % PAGE));
    let mut chunk = [0u8; PAGE as usize];
    loop {
        if at >= USER_TOP {
            return Err(Errno::EFAULT);
        }
        let n = want.min(USER_TOP - at) as usize;
        ctx.space.read(at, &mut chunk[..n])?;
        if let Some(end) = chunk[..n].iter().position(|&b| b == 0) {
            out.extend_from_slice(&chunk[..end]);
            break;
        }
        out.extend_from_slice(&chunk[..n]);
        if out.len() > PATH_MAX {
            return Err(Errno::ENAMETOOLONG);
        }
        at += n as u64;
        want = PAGE - (at % PAGE);
    }
    if out.len() > PATH_MAX {
        return Err(Errno::ENAMETOOLONG);
    }
    Ok(out)
}

/// Reads a path that may not be empty (`ENOENT`).
pub fn read_nonempty(ctx: &ThreadContext, addr: u64) -> SysResult<Vec<u8>> {
    let p = read_path(ctx, addr)?;
    if p.is_empty() {
        return Err(Errno::ENOENT);
    }
    Ok(p)
}

/// The names of a path, empty names dropped.
pub fn names(path: &[u8]) -> impl DoubleEndedIterator<Item = &[u8]> {
    path.split(|&b| b == b'/').filter(|n| !n.is_empty())
}

/// Whether a path has a `..` name.
pub fn has_dotdot(path: &[u8]) -> bool {
    names(path).any(|n| n == b"..")
}

/// Whether a path ends in a `/` (and is longer than one byte).
pub fn trailing_slash(path: &[u8]) -> bool {
    path.len() > 1 && path.ends_with(b"/")
}

/// Whether a path's last name needs a directory: a trailing `/`, or a last name `.` after
/// another name (`file/.` answers `ENOTDIR`, which the lexical path would lose).
pub fn needs_dir(path: &[u8]) -> bool {
    trailing_slash(path) || (path.len() > 1 && path.ends_with(b"/."))
}

/// The lexical path of `path` from `start`: absolute, `.` and empty names dropped. The path holds
/// no `..`.
pub fn lexical(start: &[u8], path: &[u8]) -> Vec<u8> {
    let mut out = if path.starts_with(b"/") {
        Vec::with_capacity(path.len())
    } else {
        let mut v = Vec::with_capacity(start.len() + 1 + path.len());
        v.extend_from_slice(if start == b"/" { b"" } else { start });
        v
    };
    for n in names(path) {
        if n == b"." {
            continue;
        }
        out.push(b'/');
        out.extend_from_slice(n);
    }
    if out.is_empty() {
        out.push(b'/');
    }
    out
}

/// Whether `path` is absolute and normal as given: one `/` between names, none `.` or `..`, no
/// trailing `/`. One pass over the bytes.
pub fn is_normal(path: &[u8]) -> bool {
    let Some((&b'/', rest)) = path.split_first() else {
        return false;
    };
    if rest.is_empty() {
        return true;
    }
    // The current name so far: 0 empty, 1 `.`, 2 `..`, 3 any other. Only 3 ends a name of a
    // normal path.
    let mut name = 0u8;
    for &b in rest {
        if b == b'/' {
            if name < 3 {
                return false;
            }
            name = 0;
        } else {
            name = if b == b'.' && name < 2 { name + 1 } else { 3 };
        }
    }
    name == 3
}

/// `path` in its normal form: as it is when already normal, else built anew from `/`. The path
/// holds no `..`.
pub fn normal_form(path: Vec<u8>) -> Vec<u8> {
    if is_normal(&path) {
        path
    } else {
        lexical(b"/", &path)
    }
}

/// The parent of a normal absolute path; the root's parent is the root.
pub fn parent_path(path: &[u8]) -> &[u8] {
    match path.iter().rposition(|&b| b == b'/') {
        Some(0) | None => b"/",
        Some(i) => &path[..i],
    }
}

/// The directory a relative path starts at: its view path, and the descriptor and view mount
/// its open recorded (the anchor).
#[derive(Clone, Debug)]
pub struct Base {
    pub path: Arc<[u8]>,
    pub anchor: Option<(HostFd, u64)>,
}

/// The base of `dirfd`: the working directory for `AT_FDCWD`, else the directory a descriptor
/// names (`EBADF` when free, `ENOTDIR` for a file that is no directory or has no path).
pub fn base(ctx: &mut ThreadContext, state: &FsState, dirfd: i32) -> SysResult<Base> {
    let mut base = if dirfd == AT_FDCWD {
        Base {
            path: Arc::clone(&state.cwd),
            anchor: state.cwd_fd.clone().map(|fd| (fd, state.cwd_mount)),
        }
    } else {
        let file = fd::file(ctx, dirfd)?;
        let mut base = dir_base(&file)?;
        // A directory of a tree names its place below the mount its open went through, where
        // that mount still is; else where a mount of the whole tree holds it now.
        if file.kind == FileKind::PseudoDir {
            let below = state
                .view
                .mount(file.mount)
                .and_then(|m| crate::pseudo::trees::place_below(&m, &base.path));
            base.path = match below {
                Some(place) => place.into(),
                None => tree_place(&state.view, base.path),
            };
        }
        base
    };
    base.path = followed(&state.view, base.path);
    Ok(base)
}

/// Where a path of `/proc` or `/sys` lies now: unchanged where a mount of that tree holds it
/// (the common case, one lookup); else at the same place below a mount of the whole tree; else
/// unchanged.
fn tree_place(view: &View, path: Arc<[u8]>) -> Arc<[u8]> {
    let (tree, rest) = if let Some(rest) = below(b"/proc", &path) {
        (Tree::Proc, rest)
    } else if let Some(rest) = below(b"/sys", &path) {
        (Tree::Sys, rest)
    } else {
        return path;
    };
    if view
        .holder(&path)
        .is_ok_and(|h| h.mount.tree() == Some(tree))
    {
        return path;
    }
    let whole = view.mounts().into_iter().find(|m| {
        !m.detached()
            && matches!(&m.source, Source::Tree { tree: t, inner }
                if *t == tree && (inner.is_empty() || **inner == *b"/"))
    });
    match whole {
        Some(m) => join(&m.path, rest).into(),
        None => path,
    }
}

/// `path`, or where it lies now when it lies in a detached tree that `move_mount` attached since.
pub fn followed(view: &View, path: Arc<[u8]>) -> Arc<[u8]> {
    if !super::view::is_detached(&path) {
        return path;
    }
    view.follow_attached(&path).map_or(path, Into::into)
}

/// The base of an open directory.
pub fn dir_base(file: &OpenFile) -> SysResult<Base> {
    if !matches!(file.kind, FileKind::Directory | FileKind::PseudoDir) {
        return Err(Errno::ENOTDIR);
    }
    // A directory of a process that was reaped names nothing below it.
    if crate::io::file::sentry_of(file).is_some_and(|o| o.gone()) {
        return Err(Errno::ESRCH);
    }
    let path = file.view_path().ok_or(Errno::ENOTDIR)?;
    Ok(Base {
        path,
        anchor: file.real.clone().map(|fd| (fd, file.mount)),
    })
}

/// Where a guest lookup of a path starts and what it names below that start.
#[derive(Clone, Debug)]
pub struct Target {
    /// The view path: absolute and normal.
    pub path: Vec<u8>,
    /// The view mount that holds it.
    pub mount: Arc<Mount>,
    /// The directory a guest lookup starts at (the mount's root, or an anchor); -1 for a tree.
    pub dir: i32,
    /// The path below `dir`: empty for `dir` itself; a tree's path inside the tree.
    pub rel: Vec<u8>,
    /// Keeps an anchor's descriptor for the lookup.
    _anchor: Option<HostFd>,
}

impl Target {
    /// Whether the path is the root of its view mount (a mount of one file has no root).
    pub fn at_mount_root(&self) -> bool {
        &*self.mount.path == self.path.as_slice() && !self.mount.is_file()
    }

    /// The tree that holds the path.
    pub fn tree(&self) -> Option<Tree> {
        self.mount.tree()
    }

    /// The guest lookup's directory and path, for a real mount; a tree answers `fallback`.
    pub fn real(&self, fallback: Errno) -> SysResult<(i32, &[u8])> {
        if self.dir < 0 {
            return Err(fallback);
        }
        Ok((self.dir, &self.rel))
    }

    /// The path a guest open takes: `.` for the directory itself.
    pub fn open_rel(&self) -> &[u8] {
        if self.rel.is_empty() { b"." } else { &self.rel }
    }
}

/// The target of a normal absolute view path; `anchor` (a base's descriptor, its view mount and
/// its path) stands in for the mount's root when the holder is the anchor's own mount, the anchor
/// is not that mount's root, the mount holds a directory, and the path lies at or below it.
pub fn target_of(
    view: &View,
    path: &[u8],
    anchor: Option<(&HostFd, u64, &[u8])>,
) -> SysResult<Target> {
    let mut held = view.holder(path)?;
    // A cover of a place above the anchor since its open: the lookup meets the mounts the
    // anchor's own mount holds below it.
    if let Some((_, recorded, at)) = anchor
        && held.mount.id != recorded
        && below(at, path).is_some()
        && view.holder(at).is_ok_and(|h| h.mount.id != recorded)
        && let Some(seen) = view.seen_holder(recorded, at, path)
    {
        held = seen?;
    }
    let (dir, rel, keep) = match &held.mount.source {
        Source::Real { root, file } => match anchor {
            Some((fd, mount, at))
                if mount == held.mount.id
                    && file.is_none()
                    && at != &*held.mount.path
                    && below(at, path).is_some() =>
            {
                let rel = below(at, path).unwrap_or_default().to_vec();
                (fd.raw(), rel, Some(fd.clone()))
            }
            _ => (root.raw(), held.rel, None),
        },
        Source::Tree { .. } => (-1, held.rel, None),
    };
    Ok(Target {
        path: path.to_vec(),
        mount: held.mount,
        dir,
        rel,
        _anchor: keep,
    })
}

/// What a probe found at a name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Dir,
    Link,
    /// A magic link of a tree, which names an object.
    Magic,
    Other,
}

fn kind_of(stat: &Stat) -> Kind {
    match stat.kind() {
        S_IFDIR => Kind::Dir,
        S_IFLNK => Kind::Link,
        _ => Kind::Other,
    }
}

/// The stat of a target, following no link and asking no right of a mount's root.
pub fn lstat_target(ctx: &ThreadContext, t: &Target) -> SysResult<Stat> {
    stat_target(ctx, t, false)
}

/// The stat of a target: one probe with no descriptor from the mount's root or the anchor (the
/// root itself answers by `fstat` of its descriptor). A followed link answers `ELOOP`, which sends
/// the call to the walk.
pub fn stat_target(ctx: &ThreadContext, t: &Target, follow: bool) -> SysResult<Stat> {
    if let Some(tree) = t.tree() {
        return match trees::lookup(ctx, tree, &tree_path(&t.rel))? {
            Node::Plain(s) => Ok(s),
            Node::Object { stat, .. } if follow => Ok(stat),
            // A followed namespace link (`pid:[4026531836]`) is the namespace's file.
            Node::Magic(Some(text)) if follow && !text.starts_with(b"/") => {
                match trees::namespace_node(&text)? {
                    Node::Plain(s) => Ok(s),
                    _ => Err(Errno::ELOOP),
                }
            }
            Node::Link(_) | Node::Magic(_) if follow => Err(Errno::ELOOP),
            Node::Link(text) => Ok(link_stat(text.len())),
            // A magic link (`exe`, a namespace's, a descriptor's) has size 0, whatever it names.
            Node::Object { .. } | Node::Magic(_) => Ok(link_stat(0)),
        };
    }
    stat_below(ctx, t.dir, &t.rel, follow)
}

/// The stat of `rel` below the real directory `dir`: `dir` itself for an empty `rel`; else one
/// probe that follows no link on the way and crosses no mount.
pub fn stat_below(ctx: &ThreadContext, dir: i32, rel: &[u8], follow: bool) -> SysResult<Stat> {
    let host = &**ctx.kernel.host();
    if rel.is_empty() {
        return host.fstat(dir);
    }
    if let Some(r) = ctx.space.path_stat(dir, rel, PROBE_SCOPE, follow) {
        return r;
    }
    host.stat_at(dir, rel, PROBE_SCOPE, follow)
}

/// The text of the link a target names.
pub fn readlink_target(ctx: &ThreadContext, t: &Target) -> SysResult<Vec<u8>> {
    if let Some(tree) = t.tree() {
        return match trees::lookup(ctx, tree, &tree_path(&t.rel))? {
            Node::Link(text) | Node::Object { text, .. } => Ok(text),
            // A magic link keeps its object's view path for the walk; a reader with a root of
            // its own reads it below that root.
            Node::Magic(path) => Ok(crate::pseudo::trees::below_reader_root(
                ctx,
                path.unwrap_or_default(),
            )),
            Node::Plain(_) => Err(Errno::EINVAL),
        };
    }
    readlink_below(ctx, t.dir, &t.rel)
}

/// The text of the link `rel` names below the real directory `dir`: one request with no link
/// followed and no mount crossed, then one of a page for a text of 256 bytes or more.
pub fn readlink_below(ctx: &ThreadContext, dir: i32, rel: &[u8]) -> SysResult<Vec<u8>> {
    let host = &**ctx.kernel.host();
    let mut small = [0u8; 256];
    let n = match ctx.space.path_readlink(dir, rel, PROBE_SCOPE, &mut small) {
        Some(r) => r?,
        None => host.readlink_at(dir, rel, PROBE_SCOPE, &mut small)?,
    };
    if n < small.len() {
        return Ok(small[..n].to_vec());
    }
    let mut big = vec![0u8; 4096];
    let n = match ctx.space.path_readlink(dir, rel, PROBE_SCOPE, &mut big) {
        Some(r) => r?,
        None => host.readlink_at(dir, rel, PROBE_SCOPE, &mut big)?,
    };
    big.truncate(n);
    Ok(big)
}

/// The kind of the directory a run of names ends at and the refusal of its search right, in the
/// worn identity: one request where the switcher offers it, else a stat and a check.
fn search_kind(ctx: &ThreadContext, dir: i32, rel: &[u8]) -> SysResult<(Kind, Option<Errno>)> {
    if let Some(r) = ctx.space.path_access_kind(dir, rel, X_OK, PROBE_SCOPE) {
        let (mode, refused) = r?;
        let kind = kind_of(&Stat {
            mode: mode & S_IFMT,
            ..Stat::default()
        });
        return Ok((kind, refused));
    }
    let s = stat_below(ctx, dir, rel, false)?;
    let kind = kind_of(&s);
    if kind != Kind::Dir {
        return Ok((kind, None));
    }
    let host = &**ctx.kernel.host();
    Ok((kind, host.access_at(dir, rel, X_OK, PROBE_SCOPE).err()))
}

/// The search check of a directory target, in the worn identity; a tree answers for its own.
pub fn search_target(ctx: &ThreadContext, t: &Target) -> SysResult<()> {
    if t.tree().is_some() {
        return Ok(());
    }
    let host = &**ctx.kernel.host();
    if let Some(r) = ctx.space.path_access(t.dir, &t.rel, X_OK, PROBE_SCOPE) {
        return r.map(|_| ());
    }
    host.access_at(t.dir, &t.rel, X_OK, PROBE_SCOPE)
}

/// Opens a target under the view scope; answers the new descriptor and its type and inode.
pub fn open_target(
    ctx: &ThreadContext,
    t: &Target,
    flags: u32,
    mode: u32,
) -> SysResult<(HostFd, FileId)> {
    let (dir, rel) = t.real(Errno::EACCES)?;
    open_below(ctx, dir, rel, flags, mode)
}

/// Opens `rel` below the real directory `dir` under the view scope. A path-only open of `dir`
/// itself reopens its descriptor, which asks no right.
pub fn open_below(
    ctx: &ThreadContext,
    dir: i32,
    rel: &[u8],
    flags: u32,
    mode: u32,
) -> SysResult<(HostFd, FileId)> {
    let host = ctx.kernel.host();
    if rel.is_empty() && flags & O_PATH != 0 {
        let (fd, id) = host.reopen(dir, flags & !O_NOFOLLOW)?;
        return Ok((HostFd::new(fd, Arc::clone(host)), id));
    }
    let rel = if rel.is_empty() { b".".as_slice() } else { rel };
    let (fd, id) = host.open_at(dir, rel, flags, mode, VIEW_SCOPE)?;
    Ok((HostFd::new(fd, Arc::clone(host)), id))
}

/// The path of a tree target as the tree reads it: absolute inside the tree.
pub fn tree_path(rel: &[u8]) -> Vec<u8> {
    if rel.starts_with(b"/") {
        rel.to_vec()
    } else {
        let mut v = Vec::with_capacity(rel.len() + 1);
        v.push(b'/');
        v.extend_from_slice(rel);
        v
    }
}

/// The stat of a tree's link.
fn link_stat(len: usize) -> Stat {
    Stat {
        mode: S_IFLNK | 0o777,
        nlink: 1,
        size: len as i64,
        blksize: 4096,
        ..Stat::default()
    }
}

/// A base's anchor as a target takes it: its descriptor, its view mount and its path.
pub type Anchor<'a> = Option<(&'a HostFd, u64, &'a [u8])>;

/// The node at a view path, following no link, looked up below the anchor where it lies there.
fn probe(
    ctx: &ThreadContext,
    view: &View,
    path: &[u8],
    anchor: Anchor,
) -> SysResult<(Kind, Target)> {
    let t = target_of(view, path, anchor)?;
    if let Some(tree) = t.tree() {
        let kind = match trees::lookup(ctx, tree, &tree_path(&t.rel))? {
            Node::Plain(s) => kind_of(&s),
            Node::Link(_) => Kind::Link,
            Node::Magic(_) | Node::Object { .. } => Kind::Magic,
        };
        return Ok((kind, t));
    }
    let s = lstat_target(ctx, &t)?;
    Ok((kind_of(&s), t))
}

/// What a walk answers: the resolved path, and whether its last name exists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Walked {
    pub path: Vec<u8>,
    pub exists: bool,
}

/// The rules of a scoped walk (`openat2`); the plain walk has none.
#[derive(Clone, Copy, Debug, Default)]
pub struct Scope {
    pub resolve: u64,
    /// The move counters' sum at the call's start.
    pub moves: u64,
    /// The view's generation at the call's start: a mount change since makes a scoped `..`
    /// answer `EAGAIN` too. 0 checks none.
    pub mounts: u64,
}

impl Scope {
    fn scoped(&self) -> bool {
        self.resolve & (RESOLVE_BENEATH | RESOLVE_IN_ROOT) != 0
    }
}

/// The walk: name by name from `start` (an absolute path is restarted at `floor`), every followed
/// link read and spliced; `follow` follows a last name that is a link.
pub fn walk(
    ctx: &ThreadContext,
    view: &View,
    floor: &[u8],
    start: &[u8],
    path: &[u8],
    follow: bool,
) -> SysResult<Walked> {
    walk_scoped_at(
        ctx,
        view,
        floor,
        start,
        path,
        follow,
        Scope::default(),
        None,
    )
}

/// The walk with the base's anchor: each name at or below the anchor is looked up below the
/// anchor's descriptor, so no host lookup carries more than the names below it.
pub fn walk_at(
    ctx: &ThreadContext,
    view: &View,
    floor: &[u8],
    start: &[u8],
    path: &[u8],
    follow: bool,
    anchor: Anchor,
) -> SysResult<Walked> {
    walk_scoped_at(
        ctx,
        view,
        floor,
        start,
        path,
        follow,
        Scope::default(),
        anchor,
    )
}

/// The walk under `openat2`'s resolve rules: `RESOLVE_BENEATH` answers `EXDEV` for an absolute
/// path or link and a `..` at the floor; `RESOLVE_IN_ROOT` restarts them at the floor;
/// `RESOLVE_NO_XDEV` answers `EXDEV` at a mount crossing; `RESOLVE_NO_SYMLINKS` answers `ELOOP`
/// at any followed link; a `..` under a scope after any move answers `EAGAIN`.
pub fn walk_scoped(
    ctx: &ThreadContext,
    view: &View,
    floor: &[u8],
    start: &[u8],
    path: &[u8],
    follow: bool,
    scope: Scope,
) -> SysResult<Walked> {
    walk_scoped_at(ctx, view, floor, start, path, follow, scope, None)
}

/// The scoped walk with the base's anchor.
#[allow(clippy::too_many_arguments)]
pub fn walk_scoped_at(
    ctx: &ThreadContext,
    view: &View,
    floor: &[u8],
    start: &[u8],
    path: &[u8],
    follow: bool,
    scope: Scope,
    anchor: Anchor,
) -> SysResult<Walked> {
    let r = scope.resolve;
    let mut cur: Vec<u8> = if path.starts_with(b"/") {
        if r & RESOLVE_BENEATH != 0 {
            return Err(Errno::EXDEV);
        }
        floor.to_vec()
    } else {
        start.to_vec()
    };
    // Whether a lookup of this walk passed each directory of `cur` (its search right shown).
    let mut searched: Vec<bool> = vec![false; depth(&cur) + 1];
    let mut todo: VecDeque<Vec<u8>> = names(path).map(<[u8]>::to_vec).collect();
    // Whether a `..` may still come, which a run of names needs.
    let mut dotdots = has_dotdot(path);
    let mut links = 0u32;
    // The descriptor a magic link with no path led to: the names below go from it.
    let mut held: Option<(HostFd, u64, Vec<u8>)> = None;
    while let Some(name) = todo.pop_front() {
        let last = todo.is_empty();
        let anchor: Anchor = match &held {
            Some((fd, m, at)) => Some((fd, *m, at.as_slice())),
            None => anchor,
        };
        if name == b"." {
            continue;
        }
        if name == b".." {
            // Under a scope, a rename or a mount change since the call's start may have moved
            // `..` above the floor: `EAGAIN`, at the floor too, as the kernel checks.
            if scope.scoped()
                && (ctx.kernel.fs.moves() != scope.moves
                    || (scope.mounts != 0 && view.generation() != scope.mounts))
            {
                return Err(Errno::EAGAIN);
            }
            if !searched.last().copied().unwrap_or(false) {
                let (kind, t) = probe(ctx, view, &cur, anchor)?;
                if kind != Kind::Dir {
                    return Err(Errno::ENOTDIR);
                }
                search_target(ctx, &t)?;
            }
            if cur.as_slice() == floor || place_of(&cur) == Some(cur.as_slice()) {
                if r & RESOLVE_BENEATH != 0 {
                    return Err(Errno::EXDEV);
                }
                continue;
            }
            if r & RESOLVE_NO_XDEV != 0 && view.is_mount_root(&cur) {
                return Err(Errno::EXDEV);
            }
            let up = parent_path(&cur).to_vec();
            cur = up;
            searched.pop();
            if searched.is_empty() {
                searched.push(false);
            }
            continue;
        }
        // A run of plain names that a `..` ends, on one real mount: one lookup passes it.
        if let Some(run) = dotdots
            .then(|| pass_run(ctx, view, &cur, &name, &todo, anchor))
            .flatten()
        {
            for _ in 1..run.names {
                todo.pop_front();
            }
            if let Some(s) = searched.last_mut() {
                *s = true;
            }
            searched.extend(std::iter::repeat_n(true, run.names - 1));
            searched.push(run.searched);
            cur = run.path;
            continue;
        }
        let cand = join(&cur, &name);
        if r & RESOLVE_NO_XDEV != 0 {
            let here = view.holder(&cur)?.mount.id;
            if view.holder(&cand)?.mount.id != here {
                return Err(Errno::EXDEV);
            }
        }
        let (kind, t) = match probe(ctx, view, &cand, anchor) {
            Ok(found) => found,
            Err(e) if e == Errno::ENOENT && last => {
                return Ok(Walked {
                    path: cand,
                    exists: false,
                });
            }
            Err(e) if e == Errno::ELOOP && scope.scoped() => return Err(Errno::EAGAIN),
            Err(e) => return Err(e),
        };
        if let Some(s) = searched.last_mut() {
            *s = true;
        }
        if kind == Kind::Magic && (!last || follow) {
            if r & RESOLVE_NO_MAGICLINKS != 0 || r & RESOLVE_NO_SYMLINKS != 0 {
                return Err(if scope.scoped() {
                    Errno::EXDEV
                } else {
                    Errno::ELOOP
                });
            }
            if scope.scoped() || (r & RESOLVE_NO_XDEV != 0 && magic_crosses(ctx, view, &t, &cur)) {
                return Err(Errno::EXDEV);
            }
            links += 1;
            if links > MAX_LINKS {
                return Err(Errno::ELOOP);
            }
            // A magic link continues from its object, which must be a directory when names
            // follow; an object with no path ends a walk that names more.
            match magic_path(ctx, &t)? {
                Some(object) => {
                    cur = object;
                    searched = vec![false; depth(&cur) + 1];
                }
                None if last => {
                    return Ok(Walked {
                        path: cand,
                        exists: true,
                    });
                }
                // A descriptor's file: the walk goes on below its own descriptor.
                None => {
                    let Some(file) = t
                        .tree()
                        .and_then(|tree| crate::pseudo::trees::file_of_link(ctx, tree, &t.rel))
                    else {
                        return Err(Errno::ENOTDIR);
                    };
                    let (Some(real), Some(at)) = (file.real.clone(), file.view_path()) else {
                        return Err(Errno::ENOTDIR);
                    };
                    cur = at.to_vec();
                    held = Some((real, file.mount, cur.clone()));
                    searched = vec![false; depth(&cur) + 1];
                }
            }
            continue;
        }
        if kind == Kind::Link && (!last || follow) {
            if r & RESOLVE_NO_SYMLINKS != 0 {
                return Err(Errno::ELOOP);
            }
            // A link right below the root is noted as a top link.
            if cur.as_slice() == b"/" && floor == b"/" {
                view.top().note(&name);
            }
            links += 1;
            if links > MAX_LINKS {
                return Err(Errno::ELOOP);
            }
            let text = readlink_target(ctx, &t)?;
            if text.is_empty() {
                return Err(Errno::ENOENT);
            }
            if text.starts_with(b"/") {
                if r & RESOLVE_BENEATH != 0 {
                    return Err(Errno::EXDEV);
                }
                cur = floor.to_vec();
                searched = vec![false; depth(&cur) + 1];
            }
            dotdots |= has_dotdot(&text);
            // A last link whose text ends in a `/` leads to a directory or nowhere: a name behind
            // the text asks it of whatever its last name leads to.
            if last && trailing_slash(&text) {
                todo.push_front(b".".to_vec());
            }
            for n in names(&text).rev() {
                todo.push_front(n.to_vec());
            }
            continue;
        }
        if !last && kind != Kind::Dir {
            return Err(Errno::ENOTDIR);
        }
        cur = cand;
        searched.push(false);
    }
    Ok(Walked {
        path: cur,
        exists: true,
    })
}

/// A run of names the walk passed with one lookup: how many, the path it ends at, and whether the
/// caller may search that directory.
#[derive(Debug)]
struct Run {
    names: usize,
    path: Vec<u8>,
    searched: bool,
}

/// Passes `name` and the plain names after it up to a `..` with one lookup, when they lie on the
/// real mount of a directory that holds `cur` and no mount lies at or below the first: the lookup
/// follows no link and crosses no mount, so it answers what the names one by one would. Answers
/// none, for the walk to go name by name, on any other answer: a link, a mount, a refusal on
/// the way, a last name that is no directory.
fn pass_run(
    ctx: &ThreadContext,
    view: &View,
    cur: &[u8],
    name: &[u8],
    todo: &VecDeque<Vec<u8>>,
    anchor: Anchor,
) -> Option<Run> {
    let more = todo
        .iter()
        .position(|n| n.as_slice() == b".." || n.as_slice() == b".")?;
    if todo[more].as_slice() != b".." {
        return None;
    }
    let mut path = join(cur, name);
    if view.mount_at_or_below(&path) {
        return None;
    }
    for n in todo.iter().take(more) {
        path.push(b'/');
        path.extend_from_slice(n);
    }
    let p = view.real_dir(&path, anchor.map(|(fd, m, at)| (fd.raw(), m, at)))?;
    if p.rel.is_empty() {
        return None;
    }
    let (kind, refused) = search_kind(ctx, p.dir, p.rel).ok()?;
    if kind != Kind::Dir {
        return None;
    }
    Some(Run {
        names: more + 1,
        path,
        searched: refused.is_none(),
    })
}

/// Whether a magic link's object lies on another mount than the walk's place `cur`: a file of the
/// same tree does not; an object with a path does where another mount holds the path; any
/// other object does.
fn magic_crosses(ctx: &ThreadContext, view: &View, t: &Target, cur: &[u8]) -> bool {
    let Some(tree) = t.tree() else {
        return true;
    };
    match trees::lookup(ctx, tree, &tree_path(&t.rel)) {
        Ok(Node::Object { in_tree, .. }) => !in_tree,
        Ok(Node::Magic(Some(p))) if p.starts_with(b"/") => {
            let here = view.holder(cur).map(|h| h.mount.id);
            let there = view.holder(&p).map(|h| h.mount.id);
            here.is_err() || here != there
        }
        _ => true,
    }
}

/// The view path of a magic link's object, `None` for an object with no path: a text that is no
/// absolute path (`net:[4026531840]`) names an object the tree opens itself.
fn magic_path(ctx: &ThreadContext, t: &Target) -> SysResult<Option<Vec<u8>>> {
    match t.tree() {
        Some(tree) => match trees::lookup(ctx, tree, &tree_path(&t.rel))? {
            Node::Magic(path) => Ok(path.filter(|p| p.starts_with(b"/"))),
            Node::Object { .. } => Ok(None),
            _ => Err(Errno::ENOENT),
        },
        None => Err(Errno::ENOENT),
    }
}

fn depth(path: &[u8]) -> usize {
    names(path).count()
}

/// The walk's floor: the thread's root, or `/`.
pub fn floor(state: &FsState) -> &[u8] {
    state.root.as_deref().unwrap_or(b"/")
}

/// Resolves `path` from `dirfd` and runs `op` on its target: the fast attempt on the lexical
/// path, then the walk when the attempt answers `ELOOP`, `EXDEV` or `EAGAIN`. `follow` follows a
/// last name that is a link; a trailing `/` follows it too and needs a directory (`ENOTDIR`),
/// stated before `op` runs on the walked path.
pub fn resolve<T>(
    ctx: &mut ThreadContext,
    dirfd: i32,
    path: &[u8],
    follow: bool,
    op: impl FnMut(&ThreadContext, &Target) -> SysResult<T>,
) -> SysResult<T> {
    resolve_plain(
        ctx,
        dirfd,
        path,
        follow,
        None::<fn(&ThreadContext, &Plain<'_>) -> Option<SysResult<T>>>,
        op,
    )
}

/// [`resolve`], where the fast attempt first offers the path's plain place on a real mount of a
/// directory to `plain`, with no target built; `plain` answering none (or no plain place) falls
/// back to the target and `op`.
pub fn resolve_plain<T, P, F>(
    ctx: &mut ThreadContext,
    dirfd: i32,
    path: &[u8],
    follow: bool,
    plain: Option<P>,
    op: F,
) -> SysResult<T>
where
    P: FnOnce(&ThreadContext, &Plain<'_>) -> Option<SysResult<T>>,
    F: FnMut(&ThreadContext, &Target) -> SysResult<T>,
{
    if path.starts_with(b"/") {
        // An absolute path needs no base: the thread's copy of its state is lent, not cloned.
        let (ctx, state) = fs_state_lent(ctx);
        return resolve_in(ctx, &state, None, path, follow, plain, op);
    }
    let state = fs_state(ctx);
    let base = base(ctx, &state, dirfd)?;
    resolve_in(ctx, &state, Some(&base), path, follow, plain, op)
}

/// The resolve of a path from its base (none for an absolute path).
fn resolve_in<T, P, F>(
    ctx: &ThreadContext,
    state: &FsState,
    base: Option<&Base>,
    path: &[u8],
    follow: bool,
    plain: Option<P>,
    mut op: F,
) -> SysResult<T>
where
    P: FnOnce(&ThreadContext, &Plain<'_>) -> Option<SysResult<T>>,
    F: FnMut(&ThreadContext, &Target) -> SysResult<T>,
{
    let floor = floor(state);
    let start: &[u8] = base.map_or(floor, |b| &b.path);
    let anchor: Anchor = base.and_then(|b| b.anchor.as_ref().map(|(fd, m)| (fd, *m, &*b.path)));
    let absolute = path.starts_with(b"/");
    // A normal path has no `..`, no trailing `/` and no `.` name.
    let normal = absolute && is_normal(path);
    let trailing = !normal && needs_dir(path);
    if state.root.is_some() || (!normal && has_dotdot(path)) {
        return walk_then(ctx, state, floor, start, path, follow, trailing, anchor, op);
    }
    if trailing {
        // A directory named with a last `/` or `/.`: one followed stat of the lexical target
        // decides, and a link or a mount on the way goes to the walk. A view that holds no
        // target for the lexical path leaves the answer to the walk as well.
        let lex = lexical(start, path);
        if let Ok(t) = target_of(&state.view, &lex, anchor) {
            match stat_target(ctx, &t, true) {
                Ok(s) if s.is_dir() => match op(ctx, &t) {
                    Err(e) if e == Errno::ELOOP || e == Errno::EXDEV || e == Errno::EAGAIN => {}
                    answer => return answer,
                },
                Ok(_) => return Err(Errno::ENOTDIR),
                Err(_) => {}
            }
        }
        return walk_then(ctx, state, floor, start, path, follow, trailing, anchor, op);
    }
    let lex: Cow<'_, [u8]> = if absolute {
        let given: Cow<'_, [u8]> = if normal {
            Cow::Borrowed(path)
        } else {
            Cow::Owned(lexical(start, path))
        };
        match splice_top(ctx, &state.view, &given) {
            Some(spliced) => Cow::Owned(spliced),
            None => given,
        }
    } else {
        Cow::Owned(lexical(start, path))
    };
    let found = match plain.and_then(|plain| {
        let p = state
            .view
            .real_dir(&lex, anchor.map(|(fd, m, at)| (fd.raw(), m, at)))?;
        plain(ctx, &p)
    }) {
        Some(answer) => answer,
        None => {
            let t = target_of(&state.view, &lex, anchor)?;
            // A followed magic link to an object with a path goes to the walk, which acts on
            // the object's own mount.
            if follow && matches!(magic_path(ctx, &t), Ok(Some(_))) {
                Err(Errno::ELOOP)
            } else {
                op(ctx, &t)
            }
        }
    };
    match found {
        Err(e) if e == Errno::ELOOP && follow && absolute => {
            match last_link(ctx, &state.view, &lex, op) {
                Ok(answer) => return answer,
                Err(back) => op = back,
            }
        }
        Err(e) if e == Errno::ELOOP || e == Errno::EXDEV || e == Errno::EAGAIN => {}
        answer => return answer,
    }
    walk_then(ctx, state, floor, start, path, follow, false, anchor, op)
}

/// The walk of a resolve, then `op` on the walked target; a trailing `/` needs a directory.
#[allow(clippy::too_many_arguments)]
fn walk_then<T>(
    ctx: &ThreadContext,
    state: &FsState,
    floor: &[u8],
    start: &[u8],
    path: &[u8],
    follow: bool,
    trailing: bool,
    anchor: Anchor,
    mut op: impl FnMut(&ThreadContext, &Target) -> SysResult<T>,
) -> SysResult<T> {
    let walked = walk_at(
        ctx,
        &state.view,
        floor,
        start,
        path,
        follow || trailing,
        anchor,
    )?;
    let t = target_of(&state.view, &walked.path, anchor)?;
    if trailing && walked.exists && !stat_target(ctx, &t, t.tree().is_some())?.is_dir() {
        return Err(Errno::ENOTDIR);
    }
    op(ctx, &t)
}

/// The retry of a fast attempt whose last name is a link: the link read once below the
/// directory the plain lookup holds, and `op` run on the path it leads to. `op` comes back for
/// the walk where the splice does not apply, or where the path it leads to needs the walk.
#[cold]
#[inline(never)]
fn last_link<T, F>(
    ctx: &ThreadContext,
    view: &View,
    lex: &[u8],
    mut op: F,
) -> Result<SysResult<T>, F>
where
    F: FnMut(&ThreadContext, &Target) -> SysResult<T>,
{
    let Some(spliced) = splice_last(ctx, view, lex) else {
        return Err(op);
    };
    let t = match target_of(view, &spliced, None) {
        Ok(t) => t,
        Err(e) => return Ok(Err(e)),
    };
    if matches!(magic_path(ctx, &t), Ok(Some(_))) {
        return Err(op);
    }
    match op(ctx, &t) {
        Err(e) if e == Errno::ELOOP || e == Errno::EXDEV || e == Errno::EAGAIN => Err(op),
        answer => Ok(answer),
    }
}

/// The path a last-name link leads to: its text read with one request below the plain place of
/// the path (a link earlier on the way answers `ELOOP`, so none), an absolute text as it is and a
/// relative one from the link's directory, in normal form. None for an empty text, a text with
/// `..` or one that only a directory fits, or a path with no plain place.
fn splice_last(ctx: &ThreadContext, view: &View, lex: &[u8]) -> Option<Vec<u8>> {
    let p = view.real_dir(lex, None)?;
    if p.rel.is_empty() {
        return None;
    }
    let text = readlink_below(ctx, p.dir, p.rel).ok()?;
    if text.is_empty() || has_dotdot(&text) || needs_dir(&text) {
        return None;
    }
    let joined = if text.starts_with(b"/") {
        text
    } else {
        join(parent_path(lex), &text)
    };
    Some(normal_form(joined))
}

/// The fast attempt's top link: an absolute path whose first name is a top-link hint takes the
/// link's text, read with one request, in that name's place. A read that finds no link forgets
/// the hint; a target with `..`, or any other error, leaves the path as it is (none).
fn splice_top(ctx: &ThreadContext, view: &View, lex: &[u8]) -> Option<Vec<u8>> {
    let n = view.top().find(lex)?;
    let name = &lex[1..=n];
    let t = target_of(view, &lex[..=n], None).ok()?;
    match readlink_target(ctx, &t) {
        Ok(text) if !text.is_empty() && !has_dotdot(&text) => {
            let rest = &lex[n + 2..];
            let mut joined = Vec::with_capacity(text.len() + 1 + rest.len());
            joined.extend_from_slice(&text);
            if !rest.is_empty() {
                joined.push(b'/');
                joined.extend_from_slice(rest);
            }
            Some(normal_form(joined))
        }
        Err(e) if e == Errno::EINVAL => {
            view.top().forget(name);
            None
        }
        _ => None,
    }
}

/// Resolves a path to its target, every link of its way resolved and its last name followed
/// when `follow`.
pub fn resolve_target(
    ctx: &mut ThreadContext,
    dirfd: i32,
    path: &[u8],
    follow: bool,
) -> SysResult<Target> {
    resolve(ctx, dirfd, path, follow, |ctx, t| {
        // The probe answers `ELOOP` for a link on the way (and a followed last link).
        match stat_target(ctx, t, follow) {
            Ok(_) => Ok(t.clone()),
            Err(e) if e == Errno::ENOENT => Ok(t.clone()),
            Err(e) => Err(e),
        }
    })
}

/// A parent directory opened for a name change: the descriptor a guest call takes (the mount's
/// own root descriptor for a name right below a mount's root; none for a tree) and the parent's
/// target.
#[derive(Debug)]
pub struct Parent {
    pub target: Target,
    pub fd: Option<HostFd>,
    /// The last name; empty, `.` or `..` stay as given.
    pub name: Vec<u8>,
    /// Whether the path had a trailing `/`.
    pub trailing: bool,
}

impl Parent {
    /// The view path of the name.
    pub fn path(&self) -> Vec<u8> {
        join(&self.target.path, &self.name)
    }

    /// Whether the name is empty, `.` or `..`.
    pub fn dotted(&self) -> bool {
        self.name.is_empty() || self.name == b"." || self.name == b".."
    }

    /// The parent's descriptor; a tree answers `tree_answer`.
    pub fn dir(&self, tree_answer: Errno) -> SysResult<i32> {
        self.fd.as_ref().map(HostFd::raw).ok_or(tree_answer)
    }

    /// The target of the name itself.
    pub fn name_target(&self, view: &View) -> SysResult<Target> {
        let t = target_of(view, &self.path(), None)?;
        // A name right below the parent: the guest looks it up from the parent's descriptor.
        match &self.fd {
            Some(fd) if t.mount.id == self.target.mount.id && t.tree().is_none() => Ok(Target {
                dir: fd.raw(),
                rel: self.name.clone(),
                _anchor: Some(fd.clone()),
                ..t
            }),
            _ => Ok(t),
        }
    }
}

/// Splits a path into its parent's path and its last name, trailing slashes trimmed; answers
/// whether one was trimmed.
pub fn split(path: &[u8]) -> (&[u8], &[u8], bool) {
    let mut end = path.len();
    while end > 1 && path[end - 1] == b'/' {
        end -= 1;
    }
    let trailing = end < path.len();
    let p = &path[..end];
    if p == b"/" {
        return (b"/", b"", trailing);
    }
    match p.iter().rposition(|&b| b == b'/') {
        Some(0) => (b"/", &p[1..], trailing),
        Some(i) => (&p[..i], &p[i + 1..], trailing),
        None => (b".", p, trailing),
    }
}

/// The parent of a name, resolved with every link followed and opened `O_PATH | O_DIRECTORY`
/// under the view scope; a parent at its mount's root takes the mount's own descriptor, an
/// anchor its own.
pub fn parent(ctx: &mut ThreadContext, dirfd: i32, path: &[u8]) -> SysResult<Parent> {
    let (dir, name, trailing) = split(path);
    let (dir, name) = (dir.to_vec(), name.to_vec());
    let (target, fd) = resolve(ctx, dirfd, &dir, true, |ctx, t| {
        if t.tree().is_some() || t.rel.is_empty() {
            // The root of a real mount of a directory, or an anchor, is a directory.
            let known_dir = t.tree().is_none() && !t.mount.is_file();
            if !known_dir && !stat_target(ctx, t, true)?.is_dir() {
                return Err(Errno::ENOTDIR);
            }
            let fd = match (t.tree(), t.at_mount_root(), t.mount.root(), &t._anchor) {
                (Some(_), ..) => None,
                (None, true, Some(root), _) => Some(root.clone()),
                (None, false, _, Some(anchor)) => Some(anchor.clone()),
                _ => Some(open_target(ctx, t, O_PATH | O_DIRECTORY, 0)?.0),
            };
            return Ok((t.clone(), fd));
        }
        let (fd, id) = open_target(ctx, t, O_PATH | O_DIRECTORY, 0)?;
        if id.kind != S_IFDIR {
            return Err(Errno::ENOTDIR);
        }
        Ok((t.clone(), Some(fd)))
    })?;
    Ok(Parent {
        target,
        fd,
        name,
        trailing,
    })
}

/// The process's view, root and working directory.
pub fn state(ctx: &mut ThreadContext) -> Arc<FsState> {
    fs_state(ctx)
}

#[cfg(test)]
#[path = "path.test.rs"]
mod tests;
