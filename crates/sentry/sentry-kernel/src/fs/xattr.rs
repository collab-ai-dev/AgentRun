//! Extended attributes: `getxattr`, `setxattr`, `listxattr`, `removexattr` and their `l` and `f`
//! forms.
//!
//! **Names.** Only `user.*`, `system.posix_acl_access`, `system.posix_acl_default` and
//! `system.sockprotoname` reach the guest kernel. Every other name of a known prefix is hidden:
//! `security.*` and `trusted.*` read as absent and refuse a change, so file capabilities are
//! invisible and `setcap` fails; another `system.*` name is not supported. A name of no known
//! prefix asks the object's right first, as the kernel's permission check does, then is not
//! supported. A list leaves every hidden name out, and its size and `ERANGE` count the filtered
//! names alone.
//!
//! **Order.** The kernel's: the flags, the name (empty or longer than 255 bytes `ERANGE`) and a
//! value to set (above 65,536 bytes `E2BIG`) come before the path or the descriptor; then the
//! lookup, whose error answers first; then a read-only view mount (`EROFS`) for a change; then the
//! name's rule. A path resolves as every path call does, so the view mount of the resolved file
//! decides.
//!
//! **Requests.** A hidden name asks one stat of the lookup. An allowed name opens the resolved
//! file `O_PATH` and reaches it through its own descriptor. A list of a real path that is not a
//! mount's root asks `PATH_LISTXATTR` where the space offers it: into 256 bytes of the stack, then
//! once more into 65,536 on `ERANGE`. An object of the sentry's own trees asks the guest nothing.
//!
//! **Descriptor links.** A call that follows a descriptor's link (`/proc/<id>/fd/<n>`) acts on
//! the descriptor's file, on the mount its open went through, through the descriptor's own
//! path; a call that follows no link acts on the link, which keeps no name.

use std::sync::Arc;

use super::fd::{self, FileKind};
use super::meta::{mount_of, mount_with};
use super::path::{self, Target, resolve};
use super::trees::Tree;
use super::types::{AT_FDCWD, O_NOFOLLOW, O_PATH, PROBE_SCOPE, R_OK, Stat, W_OK};
use super::view::Mount;
use crate::context::ThreadContext;
use crate::io::user;
use crate::platform::{Errno, HostFd, SysResult};
use crate::sys::{CallTable, nr};

/// The longest name: 255 bytes.
pub const XATTR_NAME_MAX: usize = 255;
/// The largest value.
pub const XATTR_SIZE_MAX: usize = 65_536;
/// The largest list.
pub const XATTR_LIST_MAX: usize = 65_536;
/// The flags of a set.
pub const XATTR_CREATE: u32 = 1;
pub const XATTR_REPLACE: u32 = 2;
/// The first buffer of a list, on the stack.
pub const LIST_FIRST: usize = 256;
/// `CAP_SYS_ADMIN`.
const CAP_SYS_ADMIN: u32 = 21;

/// Registers the extended attribute calls.
pub(crate) fn register(table: &mut CallTable) {
    table.handle(nr::GETXATTR, sys_getxattr);
    table.handle(nr::LGETXATTR, sys_lgetxattr);
    table.handle(nr::FGETXATTR, sys_fgetxattr);
    table.handle(nr::SETXATTR, sys_setxattr);
    table.handle(nr::LSETXATTR, sys_lsetxattr);
    table.handle(nr::FSETXATTR, sys_fsetxattr);
    table.handle(nr::LISTXATTR, sys_listxattr);
    table.handle(nr::LLISTXATTR, sys_llistxattr);
    table.handle(nr::FLISTXATTR, sys_flistxattr);
    table.handle(nr::REMOVEXATTR, sys_removexattr);
    table.handle(nr::LREMOVEXATTR, sys_lremovexattr);
    table.handle(nr::FREMOVEXATTR, sys_fremovexattr);
}

/// What the sentry makes of a name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    /// `user.*`: the guest decides.
    User,
    /// `system.posix_acl_access` or `system.posix_acl_default`: the guest decides.
    Acl,
    /// `system.sockprotoname`: the guest decides.
    SockProto,
    /// `security.*`: hidden.
    Security,
    /// `trusted.*`: hidden.
    Trusted,
    /// Another `system.*` name: hidden.
    System,
    /// A name of no known prefix.
    Unknown,
}

impl Class {
    /// Whether the guest kernel sees the name.
    pub fn allowed(self) -> bool {
        matches!(self, Class::User | Class::Acl | Class::SockProto)
    }
}

/// The class of a name.
pub fn class(name: &[u8]) -> Class {
    if name.starts_with(b"user.") {
        Class::User
    } else if name == b"system.posix_acl_access" || name == b"system.posix_acl_default" {
        Class::Acl
    } else if name == b"system.sockprotoname" {
        Class::SockProto
    } else if name.starts_with(b"system.") {
        Class::System
    } else if name.starts_with(b"security.") {
        Class::Security
    } else if name.starts_with(b"trusted.") {
        Class::Trusted
    } else {
        Class::Unknown
    }
}

/// Reads a name as the kernel does: at most 256 bytes are read; empty, or no NUL among them,
/// `ERANGE`; a fault `EFAULT`.
pub fn read_name(ctx: &ThreadContext, addr: u64) -> SysResult<Vec<u8>> {
    let mut out = Vec::new();
    if ctx.space.copied_string(addr, &mut out) {
        if out.is_empty() || out.len() > XATTR_NAME_MAX {
            return Err(Errno::ERANGE);
        }
        return Ok(out);
    }
    out.clear();
    let mut at = addr;
    let mut chunk = [0u8; XATTR_NAME_MAX + 1];
    while out.len() <= XATTR_NAME_MAX {
        let room = XATTR_NAME_MAX + 1 - out.len();
        let n = room.min(4096 - (at % 4096) as usize);
        user::read(ctx, at, &mut chunk[..n])?;
        if let Some(end) = chunk[..n].iter().position(|&b| b == 0) {
            out.extend_from_slice(&chunk[..end]);
            if out.is_empty() {
                return Err(Errno::ERANGE);
            }
            return Ok(out);
        }
        out.extend_from_slice(&chunk[..n]);
        at += n as u64;
    }
    Err(Errno::ERANGE)
}

/// Whether the caller holds `CAP_SYS_ADMIN`.
fn admin(ctx: &ThreadContext) -> bool {
    ctx.creds().has(CAP_SYS_ADMIN)
}

/// Whether a node is a regular file or a directory, the only kinds with `user.*` names.
fn plain(st: &Stat) -> bool {
    st.is_reg() || st.is_dir()
}

/// Whether a sentry tree's filesystem keeps names of this class: `/dev` (a tmpfs) and the
/// cover of a masked path keep `security`, `trusted`, `user` and the ACLs; `/sys` (sysfs and
/// cgroup2) all but the ACLs; the others none.
fn tree_keeps(tree: Option<Tree>, st: &Stat, class: Class) -> bool {
    // A node's filesystem is its own device's, not the tree's that shows it: devpts keeps none.
    if crate::pseudo::trees::is_devpts(st.dev) {
        return false;
    }
    match tree {
        Some(Tree::Dev | Tree::Empty) => matches!(
            class,
            Class::Security | Class::Trusted | Class::User | Class::Acl
        ),
        Some(Tree::Sys) => matches!(class, Class::Security | Class::Trusted | Class::User),
        _ => false,
    }
}

/// A get of an object of the sentry's own: `user.*` on a node that is no regular file or
/// directory, and `trusted.*` without `CAP_SYS_ADMIN`, `ENODATA`; then `ENODATA` where the tree
/// keeps names of the kind, else `EOPNOTSUPP`. No object of the sentry holds a name.
fn sentry_get(ctx: &ThreadContext, tree: Option<Tree>, st: &Stat, class: Class) -> Errno {
    if (class == Class::User && !plain(st)) || (class == Class::Trusted && !admin(ctx)) {
        return Errno::ENODATA;
    }
    if tree_keeps(tree, st, class) {
        Errno::ENODATA
    } else {
        Errno::EOPNOTSUPP
    }
}

/// A change of an object of the sentry's own: `user.*` on a node that is no regular file or
/// directory `EPERM`, else `EOPNOTSUPP`.
fn sentry_change(st: &Stat, class: Class) -> Errno {
    if class == Class::User && !plain(st) {
        Errno::EPERM
    } else {
        Errno::EOPNOTSUPP
    }
}

/// Whether a descriptor of this kind names an object of no disk: a get of `security.*`, and of
/// `trusted.*` with `CAP_SYS_ADMIN`, finds no handler there (`EOPNOTSUPP`).
fn anonymous(kind: FileKind) -> bool {
    matches!(
        kind,
        FileKind::Pipe
            | FileKind::Socket
            | FileKind::EventFd
            | FileKind::TimerFd
            | FileKind::Inotify
    )
}

/// The answer of a get of a hidden name on a real object.
fn hidden_get(ctx: &ThreadContext, class: Class, anon: bool) -> Errno {
    match class {
        Class::Trusted if !admin(ctx) => Errno::ENODATA,
        Class::Security | Class::Trusted if anon => Errno::EOPNOTSUPP,
        Class::Security | Class::Trusted => Errno::ENODATA,
        _ => Errno::EOPNOTSUPP,
    }
}

/// The answer of a change of a hidden name on a real object: `security.*` and `trusted.*`
/// `EPERM`, another `EOPNOTSUPP`.
fn hidden_change(class: Class) -> Errno {
    match class {
        Class::Security | Class::Trusted => Errno::EPERM,
        _ => Errno::EOPNOTSUPP,
    }
}

/// The right `mode` on a resolved target, in the worn identity; a link (reached with no follow)
/// takes none, as a link's mode grants every right.
fn right(ctx: &ThreadContext, t: &Target, st: &Stat, mode: u32) -> SysResult<()> {
    if st.is_link() {
        return Ok(());
    }
    if let Some(r) = ctx.space.path_access(t.dir, &t.rel, mode, PROBE_SCOPE) {
        return r.map(|_| ());
    }
    ctx.kernel
        .host()
        .access_at(t.dir, &t.rel, mode, PROBE_SCOPE)
}

/// An `O_PATH` descriptor of a resolved target: the mount's root itself, else an open under the
/// view scope that follows no last link unless `follow` (a link on the way answers `ELOOP`, which
/// sends the call to the walk).
fn opath(ctx: &ThreadContext, t: &Target, follow: bool) -> SysResult<HostFd> {
    if t.rel.is_empty()
        && t.at_mount_root()
        && let Some(root) = t.mount.root()
    {
        return Ok(root.clone());
    }
    let flags = O_PATH | if follow { 0 } else { O_NOFOLLOW };
    Ok(path::open_target(ctx, t, flags, 0)?.0)
}

/// The value size a get takes: at most 65,536 bytes.
fn get_room(size: u64) -> usize {
    usize::try_from(size).map_or(XATTR_SIZE_MAX, |s| s.min(XATTR_SIZE_MAX))
}

/// Writes a value the guest answered, or answers its length for a size of 0. An ACL's IDs are
/// read in the caller's user namespace.
fn answer_value(
    ctx: &ThreadContext,
    addr: u64,
    buf: &mut [u8],
    n: usize,
    room: usize,
    name: &[u8],
) -> SysResult<u64> {
    if room > 0 {
        if super::acl::is_acl(name) {
            super::acl::ids_out(&super::acl::caller_ns(ctx), &mut buf[..n]);
        }
        user::write(ctx, addr, &buf[..n])?;
    }
    Ok(n as u64)
}

fn sys_getxattr(ctx: &mut ThreadContext) -> SysResult<u64> {
    get_path(ctx, true)
}

fn sys_lgetxattr(ctx: &mut ThreadContext) -> SysResult<u64> {
    get_path(ctx, false)
}

/// `getxattr(path, name, value, size)` and `lgetxattr`.
fn get_path(ctx: &mut ThreadContext, follow: bool) -> SysResult<u64> {
    let (path_addr, name_addr, value, size) = (ctx.arg(0), ctx.arg(1), ctx.arg(2), ctx.arg(3));
    let name = read_name(ctx, name_addr)?;
    let p = path::read_nonempty(ctx, path_addr)?;
    let class = class(&name);
    let room = get_room(size);
    let mut buf = Vec::new();
    // A followed descriptor's link answers its file, outside the lookup.
    let got = resolve(ctx, AT_FDCWD, &p, follow, |ctx, t| {
        if let Some(tree) = t.tree() {
            if follow
                && let Some(file) =
                    crate::pseudo::trees::file_of_link(ctx, tree, &path::tree_path(&t.rel))
            {
                return Ok(Err(file));
            }
            let st = path::stat_target(ctx, t, follow)?;
            return Err(sentry_get(ctx, Some(tree), &st, class));
        }
        if class.allowed() {
            let fd = opath(ctx, t, follow)?;
            buf.resize(room, 0);
            return ctx
                .kernel
                .host()
                .xattr_get(fd.raw(), true, &name, &mut buf)
                .map(Ok);
        }
        let st = path::stat_target(ctx, t, follow)?;
        if class == Class::Unknown {
            right(ctx, t, &st, R_OK)?;
        }
        Err(hidden_get(ctx, class, false))
    })?;
    match got {
        Ok(n) => answer_value(ctx, value, &mut buf, n, room, &name),
        Err(file) => get_file(ctx, &file, &name, value, room, true),
    }
}

/// `fgetxattr(fd, name, value, size)`: the name first, then the descriptor (`O_PATH` `EBADF`).
fn sys_fgetxattr(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (fd, name_addr, value, size) = (ctx.arg_i32(0), ctx.arg(1), ctx.arg(2), ctx.arg(3));
    let name = read_name(ctx, name_addr)?;
    let file = fd::file(ctx, fd)?;
    if file.is_path() {
        return Err(Errno::EBADF);
    }
    get_file(ctx, &file, &name, value, get_room(size), false)
}

/// A get of a name of an open file: a file of the sentry answers by its stat and tree; an
/// allowed name is the guest's (`by_path`: through the descriptor's own path, which an `O_PATH`
/// descriptor allows); an unknown name asks the read right, then the hidden rule.
fn get_file(
    ctx: &mut ThreadContext,
    file: &fd::OpenFile,
    name: &[u8],
    value: u64,
    room: usize,
    by_path: bool,
) -> SysResult<u64> {
    let class = class(name);
    let Some(real) = file.raw() else {
        let st = fd_stat(ctx, file)?;
        let tree = file_tree(ctx, file);
        return Err(sentry_get(ctx, tree, &st, class));
    };
    if class.allowed() {
        let mut buf = vec![0u8; room];
        let n = ctx.kernel.host().xattr_get(real, by_path, name, &mut buf)?;
        return answer_value(ctx, value, &mut buf, n, room, name);
    }
    if class == Class::Unknown {
        ctx.kernel.host().access_at(real, b"", R_OK, 0)?;
    }
    Err(hidden_get(ctx, class, anonymous(file.kind)))
}

/// The stat of an open file with no real descriptor.
fn fd_stat(ctx: &ThreadContext, file: &fd::OpenFile) -> SysResult<Stat> {
    match &file.object {
        Some(o) => o.stat(),
        None => match &file.path {
            Some(p) => {
                let state = ctx.thread.fs.context.get().state();
                let t = path::target_of(&state.view, p, None)?;
                path::stat_target(ctx, &t, true)
            }
            None => Err(Errno::EBADF),
        },
    }
}

/// The tree of an open file of the sentry: the tree of the view mount its path names.
fn file_tree(ctx: &mut ThreadContext, file: &fd::OpenFile) -> Option<Tree> {
    mount_of(ctx, file.mount, file.path.as_deref()).and_then(|m| m.tree())
}

/// A value to set: above 65,536 bytes `E2BIG`, then read whole (`EFAULT`).
fn read_value(ctx: &ThreadContext, addr: u64, size: u64) -> SysResult<Vec<u8>> {
    if size > XATTR_SIZE_MAX as u64 {
        return Err(Errno::E2BIG);
    }
    let mut v = vec![0u8; size as usize];
    user::read(ctx, addr, &mut v)?;
    Ok(v)
}

/// The flags, the name and the value of a set, in the kernel's order.
fn set_args(
    ctx: &ThreadContext,
    name: u64,
    value: u64,
    size: u64,
    flags: u64,
) -> SysResult<(Vec<u8>, Vec<u8>, u32)> {
    if flags & !u64::from(XATTR_CREATE | XATTR_REPLACE) != 0 {
        return Err(Errno::EINVAL);
    }
    let name = read_name(ctx, name)?;
    let mut value = read_value(ctx, value, size)?;
    if super::acl::is_acl(&name) {
        super::acl::ids_in(&super::acl::caller_ns(ctx), &mut value)?;
    }
    Ok((name, value, flags as u32))
}

fn sys_setxattr(ctx: &mut ThreadContext) -> SysResult<u64> {
    set_path(ctx, true)
}

fn sys_lsetxattr(ctx: &mut ThreadContext) -> SysResult<u64> {
    set_path(ctx, false)
}

/// What a change by path does once the lookup and the view's checks passed.
enum Change<'a> {
    Set(&'a [u8], u32),
    Remove,
}

/// A change of the name of the file `path` resolves to: the lookup; a read-only view mount
/// `EROFS`; a followed descriptor's link changes its file; then the name's rule.
fn change_path(
    ctx: &mut ThreadContext,
    p: &[u8],
    follow: bool,
    name: &[u8],
    change: &Change<'_>,
) -> SysResult<u64> {
    let class = class(name);
    let linked = resolve(ctx, AT_FDCWD, p, follow, |ctx, t| {
        let host = ctx.kernel.host();
        if let Some(tree) = t.tree() {
            // A followed descriptor's link changes its file, outside the lookup: the mount of
            // the file's open decides, not the tree's.
            if follow
                && let Some(file) =
                    crate::pseudo::trees::file_of_link(ctx, tree, &path::tree_path(&t.rel))
            {
                return Ok(Some(file));
            }
            let st = path::stat_target(ctx, t, follow)?;
            if t.mount.read_only() {
                return Err(Errno::EROFS);
            }
            return Err(sentry_change(&st, class));
        }
        if class.allowed() {
            let fd = opath(ctx, t, follow)?;
            if t.mount.read_only() {
                return Err(Errno::EROFS);
            }
            return match change {
                Change::Set(value, flags) => host.xattr_set(fd.raw(), true, name, value, *flags),
                Change::Remove => host.xattr_remove(fd.raw(), true, name),
            }
            .map(|()| None);
        }
        let st = path::stat_target(ctx, t, follow)?;
        if t.mount.read_only() {
            return Err(Errno::EROFS);
        }
        if class == Class::Unknown {
            right(ctx, t, &st, W_OK)?;
        }
        Err(hidden_change(class))
    })?;
    match linked {
        None => Ok(0),
        Some(file) => change_file(ctx, &file, name, change, true),
    }
}

/// `setxattr(path, name, value, size, flags)` and `lsetxattr`.
fn set_path(ctx: &mut ThreadContext, follow: bool) -> SysResult<u64> {
    let (path_addr, name, value, size, flags) =
        (ctx.arg(0), ctx.arg(1), ctx.arg(2), ctx.arg(3), ctx.arg(4));
    let (name, value, flags) = set_args(ctx, name, value, size, flags)?;
    let p = path::read_nonempty(ctx, path_addr)?;
    change_path(ctx, &p, follow, &name, &Change::Set(&value, flags))
}

/// A change of a name of the file `fd` names: `O_PATH` `EBADF`; then as [`change_file`].
fn change_fd(ctx: &mut ThreadContext, fd: i32, name: &[u8], change: &Change<'_>) -> SysResult<u64> {
    let file = fd::file(ctx, fd)?;
    if file.is_path() {
        return Err(Errno::EBADF);
    }
    change_file(ctx, &file, name, change, false)
}

/// A change of a name of an open file: the view mount of the file's open read-only `EROFS`; a
/// file of the sentry by its stat; then the name's rule (`by_path`: through the descriptor's own
/// path, which an `O_PATH` descriptor allows).
fn change_file(
    ctx: &mut ThreadContext,
    file: &fd::OpenFile,
    name: &[u8],
    change: &Change<'_>,
    by_path: bool,
) -> SysResult<u64> {
    if mount_with(ctx, file.mount, file.path.as_deref(), Mount::read_only) == Some(true) {
        return Err(Errno::EROFS);
    }
    let class = class(name);
    let Some(real) = file.raw() else {
        let st = fd_stat(ctx, file)?;
        return Err(sentry_change(&st, class));
    };
    let host = Arc::clone(ctx.kernel.host());
    if class.allowed() {
        return match change {
            Change::Set(value, flags) => host.xattr_set(real, by_path, name, value, *flags),
            Change::Remove => host.xattr_remove(real, by_path, name),
        }
        .map(|()| 0);
    }
    if class == Class::Unknown {
        host.access_at(real, b"", W_OK, 0)?;
    }
    Err(hidden_change(class))
}

/// `fsetxattr(fd, name, value, size, flags)`: the flags, the name and the value before the
/// descriptor.
fn sys_fsetxattr(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (fd, name, value, size, flags) = (
        ctx.arg_i32(0),
        ctx.arg(1),
        ctx.arg(2),
        ctx.arg(3),
        ctx.arg(4),
    );
    let (name, value, flags) = set_args(ctx, name, value, size, flags)?;
    change_fd(ctx, fd, &name, &Change::Set(&value, flags))
}

fn sys_removexattr(ctx: &mut ThreadContext) -> SysResult<u64> {
    remove_path(ctx, true)
}

fn sys_lremovexattr(ctx: &mut ThreadContext) -> SysResult<u64> {
    remove_path(ctx, false)
}

/// `removexattr(path, name)` and `lremovexattr`: the name before the lookup.
fn remove_path(ctx: &mut ThreadContext, follow: bool) -> SysResult<u64> {
    let (path_addr, name) = (ctx.arg(0), ctx.arg(1));
    let name = read_name(ctx, name)?;
    let p = path::read_nonempty(ctx, path_addr)?;
    change_path(ctx, &p, follow, &name, &Change::Remove)
}

/// `fremovexattr(fd, name)`: the name before the descriptor.
fn sys_fremovexattr(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (fd, name) = (ctx.arg_i32(0), ctx.arg(1));
    let name = read_name(ctx, name)?;
    change_fd(ctx, fd, &name, &Change::Remove)
}

/// The names of a list that reach the caller: the allowed ones, in the guest's order.
pub fn filter_list(list: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(list.len());
    for name in list.split(|&b| b == 0).filter(|n| !n.is_empty()) {
        if class(name).allowed() {
            out.extend_from_slice(name);
            out.push(0);
        }
    }
    out
}

/// A whole list from `get`, which fills a buffer: 256 bytes of the stack first, then once more
/// 65,536 bytes on `ERANGE`. Answers the filtered names.
fn whole_list(mut get: impl FnMut(&mut [u8]) -> SysResult<usize>) -> SysResult<Vec<u8>> {
    let mut small = [0u8; LIST_FIRST];
    match get(&mut small) {
        Ok(n) => return Ok(filter_list(&small[..n.min(LIST_FIRST)])),
        Err(e) if e != Errno::ERANGE => return Err(e),
        Err(_) => {}
    }
    let mut big = vec![0u8; XATTR_LIST_MAX];
    let n = get(&mut big)?;
    Ok(filter_list(&big[..n.min(XATTR_LIST_MAX)]))
}

/// Answers a filtered list: a size of 0 its length; a smaller size `ERANGE`; else the names.
fn answer_list(ctx: &ThreadContext, addr: u64, size: u64, list: &[u8]) -> SysResult<u64> {
    let size = usize::try_from(size).map_or(XATTR_LIST_MAX, |s| s.min(XATTR_LIST_MAX));
    if size == 0 {
        return Ok(list.len() as u64);
    }
    if list.len() > size {
        return Err(Errno::ERANGE);
    }
    user::write(ctx, addr, list)?;
    Ok(list.len() as u64)
}

fn sys_listxattr(ctx: &mut ThreadContext) -> SysResult<u64> {
    list_path(ctx, true)
}

fn sys_llistxattr(ctx: &mut ThreadContext) -> SysResult<u64> {
    list_path(ctx, false)
}

/// `listxattr(path, list, size)` and `llistxattr`: the lookup; an object of the sentry an empty
/// list; a real path below a mount's root one `PATH_LISTXATTR` where the space offers it, else an
/// `O_PATH` open and a list through the descriptor.
fn list_path(ctx: &mut ThreadContext, follow: bool) -> SysResult<u64> {
    let (path_addr, list, size) = (ctx.arg(0), ctx.arg(1), ctx.arg(2));
    let p = path::read_nonempty(ctx, path_addr)?;
    let names = resolve(ctx, AT_FDCWD, &p, follow, |ctx, t| {
        if let Some(tree) = t.tree() {
            // A followed descriptor's link lists its file's names, outside the lookup; a file
            // of the sentry has none.
            if follow
                && let Some(file) =
                    crate::pseudo::trees::file_of_link(ctx, tree, &path::tree_path(&t.rel))
            {
                let Some(real) = file.raw() else {
                    return Ok(Vec::new());
                };
                let host = ctx.kernel.host();
                return whole_list(|buf| host.xattr_list(real, true, buf));
            }
            path::stat_target(ctx, t, follow)?;
            return Ok(Vec::new());
        }
        if !t.rel.is_empty() && !t.at_mount_root() {
            let mut offered = true;
            let got = whole_list(|buf| {
                match ctx
                    .space
                    .path_listxattr(t.dir, &t.rel, PROBE_SCOPE, follow, buf)
                {
                    Some(r) => r,
                    None => {
                        offered = false;
                        Ok(0)
                    }
                }
            });
            if offered {
                return got;
            }
        }
        let fd = opath(ctx, t, follow)?;
        let host = ctx.kernel.host();
        whole_list(|buf| host.xattr_list(fd.raw(), true, buf))
    })?;
    answer_list(ctx, list, size, &names)
}

/// `flistxattr(fd, list, size)`: `O_PATH` `EBADF`; a file of the sentry an empty list.
fn sys_flistxattr(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (fd, list, size) = (ctx.arg_i32(0), ctx.arg(1), ctx.arg(2));
    let file = fd::file(ctx, fd)?;
    if file.is_path() {
        return Err(Errno::EBADF);
    }
    let names = match file.raw() {
        Some(real) => {
            let host = ctx.kernel.host();
            whole_list(|buf| host.xattr_list(real, false, buf))?
        }
        None => Vec::new(),
    };
    answer_list(ctx, list, size, &names)
}

#[cfg(test)]
#[path = "xattr.test.rs"]
mod tests;
