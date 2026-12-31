//! The mount calls: `mount` (remounts, binds, propagation, moves, new mounts), `umount2` (with
//! busy mounts, expiry and detaching unmounts into detached places) and `pivot_root`.
//!
//! Every call needs `CAP_SYS_ADMIN` over the view's owner and changes the caller's view. Each
//! real directory mount a call makes is a guest mount of its own (a copy by the broker, or a
//! tenant `tmpfs`), which its last view mount releases. The trash of released scratch names is
//! emptied at the end of each `mount` and `umount2`.

use std::sync::Arc;

use super::cwd::FsState;
use super::fd::OpenFile;
use super::path::{self, Target, target_of};
use super::trees::{self, Node, Tree};
use super::types::{
    MNT_NOATIME, MNT_NODEV, MNT_NODIRATIME, MNT_NOEXEC, MNT_NOSUID, MNT_RDONLY, MNT_RELATIME,
    MNT_SB_RDONLY, MNT_UNBINDABLE, Stat,
};
use super::view::{
    GUEST_FLAGS, Guest, GuestFlags, LOCKABLE, LOCKED_MOUNT, MadeFs, MadeKind, Mount, Source, View,
    below, copy_guest, detached_place, guest_shared, is_detached, join, new_mount_id,
};
use super::{FsContext, mounts};
use crate::context::ThreadContext;
use crate::mm::record::Backing;
use crate::platform::{Errno, HostFd, SysResult};
use crate::sys::{CallTable, nr};
use crate::task::cred::CAP_SYS_ADMIN;

/// Registers the mount calls.
pub(crate) fn register(table: &mut CallTable) {
    table.handle(nr::MOUNT, sys_mount);
    table.handle(nr::UMOUNT2, sys_umount2);
    table.handle(nr::PIVOT_ROOT, sys_pivot_root);
}

pub const MS_RDONLY: u32 = 1;
pub const MS_NOSUID: u32 = 2;
pub const MS_NODEV: u32 = 4;
pub const MS_NOEXEC: u32 = 8;
pub const MS_REMOUNT: u32 = 32;
pub const MS_NOSYMFOLLOW: u32 = 256;
pub const MS_NOATIME: u32 = 1024;
pub const MS_NODIRATIME: u32 = 2048;
pub const MS_BIND: u32 = 4096;
pub const MS_MOVE: u32 = 8192;
pub const MS_REC: u32 = 16384;
pub const MS_SILENT: u32 = 32768;
pub const MS_UNBINDABLE: u32 = 1 << 17;
pub const MS_PRIVATE: u32 = 1 << 18;
pub const MS_SLAVE: u32 = 1 << 19;
pub const MS_SHARED: u32 = 1 << 20;
pub const MS_RELATIME: u32 = 1 << 21;
pub const MS_STRICTATIME: u32 = 1 << 24;
pub const MS_NOUSER: u64 = 1 << 31;
/// The magic of the flags' top 16 bits, and its mask.
const MS_MGC_VAL: u64 = 0xC0ED_0000;
const MS_MGC_MSK: u64 = 0xFFFF_0000;
/// The propagation kinds.
const PROPAGATION: u32 = MS_SHARED | MS_PRIVATE | MS_SLAVE | MS_UNBINDABLE;
/// The time flags a mount keeps.
const TIME: u32 = MNT_NOATIME | MNT_NODIRATIME | MNT_RELATIME;

pub const MNT_FORCE: u32 = 1;
pub const MNT_DETACH: u32 = 2;
pub const MNT_EXPIRE: u32 = 4;
pub const UMOUNT_NOFOLLOW: u32 = 8;

/// `statfs` flags of the guest: `ST_NOATIME`, `ST_RELATIME`.
const ST_NOATIME: i64 = 1024;
const ST_RELATIME: i64 = 4096;

/// The data of a mount: at most 4,095 bytes.
const DATA_MAX: usize = 4095;

/// The 25 filesystem types of the guest kernel that a tenant may not mount (`EPERM`).
pub(super) const KERNEL_TYPES: [&str; 25] = [
    "ext2", "ext3", "ext4", "xfs", "btrfs", "vfat", "msdos", "exfat", "ntfs", "ntfs3", "fuse",
    "fuseblk", "nfs", "nfs4", "cifs", "smb3", "overlay", "squashfs", "erofs", "iso9660", "9p",
    "virtiofs", "devtmpfs", "cgroup", "cgroup2",
];

/// The `tmpfs` keys that pass to the broker.
pub(super) const TMPFS_KEYS: [&str; 16] = [
    "size",
    "nr_blocks",
    "nr_inodes",
    "mode",
    "huge",
    "mpol",
    "inode32",
    "inode64",
    "noswap",
    "quota",
    "usrquota",
    "grpquota",
    "usrquota_block_hardlimit",
    "usrquota_inode_hardlimit",
    "grpquota_block_hardlimit",
    "grpquota_inode_hardlimit",
];

/// The `ramfs` keys taken and ignored.
const RAMFS_IGNORED: [&str; 11] = [
    "size",
    "nr_blocks",
    "nr_inodes",
    "huge",
    "mpol",
    "inode32",
    "inode64",
    "noswap",
    "quota",
    "usrquota",
    "grpquota",
];

/// The generic options a filesystem's data may name, taken with no change.
pub(crate) const GENERIC_TAKEN: [&str; 4] = ["rw", "async", "nolazytime", "nomand"];

/// Whether the caller holds `CAP_SYS_ADMIN` over the user namespace `owner`.
pub(super) fn admin_over(ctx: &ThreadContext, owner: u64) -> bool {
    crate::proc::userns::capable_over_id(&ctx.creds(), owner, CAP_SYS_ADMIN)
}

/// A walked place of the view: the context's state, the target and its stat (no link followed
/// at the end).
pub(super) struct Place {
    pub(super) state: Arc<FsState>,
    pub(super) target: Target,
    pub(super) stat: Stat,
}

impl Place {
    pub(super) fn mount(&self) -> &Arc<Mount> {
        &self.target.mount
    }

    /// Whether the place is the root of its mount (a mount of one file at its place too).
    pub(super) fn is_root(&self) -> bool {
        *self.target.mount.path == *self.target.path
    }

    pub(super) fn path(&self) -> &[u8] {
        &self.target.path
    }
}

/// Walks `p` from the working directory, following every link (the last too when `follow`). The
/// object must exist (`ENOENT`); a place in a detached tree answers `EINVAL`; a descriptor link
/// that still names an object with no path (a pipe, a socket) answers `ENOENT`.
fn walk_place(ctx: &mut ThreadContext, p: &[u8], follow: bool) -> SysResult<Place> {
    walk_at(ctx, super::types::AT_FDCWD, p, follow, false)
}

/// [`walk_place`] from `dirfd`; `detached` takes a place in a detached tree.
pub(super) fn walk_at(
    ctx: &mut ThreadContext,
    dirfd: i32,
    p: &[u8],
    follow: bool,
    detached: bool,
) -> SysResult<Place> {
    let state = path::state(ctx);
    let floor = path::floor(&state).to_vec();
    let start: Vec<u8> = if p.starts_with(b"/") {
        floor.clone()
    } else {
        path::base(ctx, &state, dirfd)?.path.to_vec()
    };
    let walked = path::walk(ctx, &state.view, &floor, &start, p, follow)?;
    if is_detached(&walked.path) && !detached {
        return Err(Errno::EINVAL);
    }
    if !walked.exists {
        return Err(Errno::ENOENT);
    }
    let mut target = target_of(&state.view, &walked.path, None)?;
    if let Some(tree) = target.tree()
        && follow
    {
        match trees::lookup(ctx, tree, &path::tree_path(&target.rel))? {
            // A descriptor's file of a view path (`/proc/self/fd/N` of a regular file) is that
            // place.
            Node::Object {
                text,
                stat,
                in_tree: false,
            } if text.starts_with(b"/") && !text.ends_with(b" (deleted)") => {
                // A descriptor in a detached tree: its place there, for a call that takes one.
                let held =
                    crate::pseudo::trees::file_of_link(ctx, tree, &path::tree_path(&target.rel))
                        .and_then(|f| f.view_path())
                        .filter(|p| is_detached(p));
                if let Some(at) = held {
                    if !detached {
                        return Err(Errno::EINVAL);
                    }
                    let target = target_of(&state.view, &at, None)?;
                    let stat = path::stat_target(ctx, &target, false)?;
                    return Ok(Place {
                        state,
                        target,
                        stat,
                    });
                }
                let again = path::walk(ctx, &state.view, &floor, &floor, &text, false)?;
                if !again.exists || (is_detached(&again.path) && !detached) {
                    return Err(Errno::ENOENT);
                }
                let t = target_of(&state.view, &again.path, None)?;
                // The place must hold the descriptor's own file: one a detaching unmount took
                // out of the view is in no tree of it.
                let found = path::stat_target(ctx, &t, false)?;
                if (found.dev, found.ino) != (stat.dev, stat.ino) {
                    return Err(Errno::EINVAL);
                }
                target = t;
            }
            Node::Magic(_) | Node::Object { .. } => return Err(Errno::ENOENT),
            _ => {}
        }
    }
    let stat = path::stat_target(ctx, &target, false)?;
    Ok(Place {
        state,
        target,
        stat,
    })
}

/// The flags a mount keeps of a call's: without `MS_NOATIME`, `MS_RELATIME` is added;
/// `MS_STRICTATIME` clears both.
pub fn kept_flags(raw: u32) -> u32 {
    let mut f =
        raw & (MNT_RDONLY | MNT_NOSUID | MNT_NODEV | MNT_NOEXEC | MNT_NOATIME | MNT_NODIRATIME);
    if raw & MS_NOATIME == 0 {
        f |= MNT_RELATIME;
    }
    if raw & MS_STRICTATIME != 0 {
        f &= !(MNT_RELATIME | MNT_NOATIME);
    }
    f
}

/// The time mode of a mount's flags: `noatime`, `relatime` or neither (strict).
pub(super) fn time_mode(flags: u32) -> u32 {
    flags & (MNT_NOATIME | MNT_RELATIME)
}

/// The time mode a guest mount holds, read by `statfs` of its root.
pub(super) fn guest_time_mode(ctx: &ThreadContext, root: &HostFd) -> SysResult<u32> {
    let f = ctx.kernel.host().fstatfs(root.raw())?.flags;
    Ok(if f & ST_NOATIME != 0 { MNT_NOATIME } else { 0 }
        | if f & ST_RELATIME != 0 {
            MNT_RELATIME
        } else {
            0
        })
}

/// Whether a mount is a real mount of a directory that has a guest mount the sentry may change:
/// neither a mount of one file nor a launcher-held one.
pub(super) fn has_guest(m: &Mount) -> bool {
    matches!(m.source, Source::Real { file: None, .. }) && !m.held
}

/// The read of a string argument with room for 4,095 bytes; a longer one answers `long`.
pub(super) fn read_string(ctx: &ThreadContext, addr: u64, long: Errno) -> SysResult<Vec<u8>> {
    path::read_path(ctx, addr).map_err(|e| if e == Errno::ENAMETOOLONG { long } else { e })
}

/// The data of a mount call: none for a null pointer, at most 4,095 bytes (`ENAMETOOLONG`).
fn read_data(ctx: &ThreadContext, addr: u64) -> SysResult<Vec<u8>> {
    if addr == 0 {
        return Ok(Vec::new());
    }
    let d = path::read_path(ctx, addr)?;
    if d.len() > DATA_MAX {
        return Err(Errno::ENAMETOOLONG);
    }
    Ok(d)
}

/// The options of a mount's data: each comma-separated part that is not empty, a `key=value`
/// with its value, a `key` alone as a flag.
pub(super) fn options(data: &[u8]) -> SysResult<Vec<(String, Option<String>)>> {
    let text = std::str::from_utf8(data).map_err(|_| Errno::EINVAL)?;
    Ok(text
        .split(',')
        .filter(|p| !p.is_empty())
        .map(|p| match p.split_once('=') {
            Some((k, v)) => (k.to_owned(), Some(v.to_owned())),
            None => (p.to_owned(), None),
        })
        .collect())
}

/// A user or group ID of an option as the caller wrote it: decimal, and not -1.
pub(super) fn option_id(value: Option<&str>) -> SysResult<u32> {
    let v: u32 = value
        .ok_or(Errno::EINVAL)?
        .parse()
        .map_err(|_| Errno::EINVAL)?;
    if v == u32::MAX {
        return Err(Errno::EINVAL);
    }
    Ok(v)
}

/// The checked options of a tenant `tmpfs`: the 16 keys, `uid` and `gid` (the caller's filesystem
/// IDs without them), and the generic options it takes; `ro` asks a read-only superblock.
/// Answers the options the broker sets and whether `ro` was named (`Some(true)`) or `rw`.
pub(super) fn tmpfs_options(ctx: &ThreadContext, data: &[u8]) -> SysResult<(String, Option<bool>)> {
    let creds = ctx.creds();
    let (mut uid, mut gid) = (creds.fsuid, creds.fsgid);
    let mut out: Vec<String> = Vec::new();
    let mut ro = None;
    for (key, value) in options(data)? {
        match key.as_str() {
            "uid" => uid = crate::proc::userns::uid_in(ctx, option_id(value.as_deref())?)?,
            "gid" => gid = crate::proc::userns::gid_in(ctx, option_id(value.as_deref())?)?,
            "noswap" if !creds.has(CAP_SYS_ADMIN) => return Err(Errno::EINVAL),
            "quota" | "usrquota" | "grpquota" if creds.userns.is_some() => {
                return Err(Errno::EINVAL);
            }
            "ro" if value.is_none() => ro = Some(true),
            "rw" if value.is_none() => ro = Some(false),
            k if GENERIC_TAKEN.contains(&k) && value.is_none() => {}
            k if TMPFS_KEYS.contains(&k) => out.push(match value {
                Some(v) => format!("{k}={v}"),
                None => k.to_owned(),
            }),
            _ => return Err(Errno::EINVAL),
        }
    }
    out.push(format!("uid={uid}"));
    out.push(format!("gid={gid}"));
    Ok((out.join(","), ro))
}

/// A `ramfs` owner named by its options: the user, the group, each where named.
pub(super) type NamedOwner = Option<(Option<u32>, Option<u32>)>;

/// The checked options of a tenant `ramfs`: its mode (default `1777`) and its owner when named,
/// as the caller wrote the IDs.
pub(super) fn ramfs_options(data: &[u8]) -> SysResult<(u32, NamedOwner)> {
    let mut mode = 0o1777;
    let (mut uid, mut gid) = (None, None);
    for (key, value) in options(data)? {
        match key.as_str() {
            "mode" => {
                let v = value.ok_or(Errno::EINVAL)?;
                mode = u32::from_str_radix(&v, 8).map_err(|_| Errno::EINVAL)? & 0o7777;
            }
            "uid" => uid = Some(option_id(value.as_deref())?),
            "gid" => gid = Some(option_id(value.as_deref())?),
            k if RAMFS_IGNORED.contains(&k) => {}
            k if GENERIC_TAKEN.contains(&k) && value.is_none() => {}
            _ => return Err(Errno::EINVAL),
        }
    }
    let owner = (uid.is_some() || gid.is_some()).then_some((uid, gid));
    Ok((mode, owner))
}

/// The options of `proc`, `sysfs` and `mqueue`: the generic ones change nothing, `proc` takes a
/// `hidepid` that hides nothing; every other option answers `EINVAL`.
pub(super) fn tree_options(data: &[u8], proc: bool) -> SysResult<()> {
    for (key, value) in options(data)? {
        let hides_nothing = |v: &str| v == "off" || v.parse::<u64>().is_ok_and(|n| n == 0);
        match (key.as_str(), value.as_deref()) {
            (k, None) if GENERIC_TAKEN.contains(&k) => {}
            ("hidepid", Some(v)) if proc && hides_nothing(v) => {}
            _ => return Err(Errno::EINVAL),
        }
    }
    Ok(())
}

/// The bound of attached mounts, `fs.mount-max`; the detached mounts of a view have a bound of
/// the same size, apart. Answers `ENOSPC` when the mounts are at the bound or the new ones
/// exceed what is left.
pub(super) fn check_bound(
    ctx: &ThreadContext,
    view: &View,
    new: usize,
    detached: bool,
) -> SysResult<()> {
    let max = ctx.kernel.pseudo.sysctl_value(b"fs/mount-max") as usize;
    let (attached, held) = view.counts();
    let count = if detached { held } else { attached };
    if count >= max || new > max - count {
        return Err(Errno::ENOSPC);
    }
    Ok(())
}

/// The operation a mount call's flags name, by the first that applies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op {
    Remount,
    Bind,
    Propagation,
    Move,
    New,
}

fn op_of(raw: u32) -> Op {
    if raw & MS_REMOUNT != 0 {
        Op::Remount
    } else if raw & MS_BIND != 0 {
        Op::Bind
    } else if raw & PROPAGATION != 0 {
        Op::Propagation
    } else if raw & MS_MOVE != 0 {
        Op::Move
    } else {
        Op::New
    }
}

/// `mount(source, target, type, flags, data)`.
pub fn sys_mount(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (src_addr, target_addr, type_addr, data_addr) =
        (ctx.arg(0), ctx.arg(1), ctx.arg(2), ctx.arg(4));
    let mut raw = ctx.arg(3);
    if raw & MS_MGC_MSK == MS_MGC_VAL {
        raw &= !MS_MGC_MSK;
    }
    if raw & MS_NOUSER != 0 {
        return Err(Errno::EINVAL);
    }
    let raw = raw as u32;
    let target = path::read_nonempty(ctx, target_addr)?;
    let owner = path::state(ctx).view.owner();
    if !admin_over(ctx, owner) {
        return Err(Errno::EPERM);
    }
    let place = walk_place(ctx, &target, true)?;
    let op = op_of(raw);
    if raw & MS_NOSYMFOLLOW != 0 && matches!(op, Op::Remount | Op::New) {
        return Err(Errno::EINVAL);
    }
    let kept = kept_flags(raw);
    let answer = match op {
        Op::Remount => remount(ctx, &place, raw, kept, data_addr),
        Op::Bind => bind(ctx, &place, src_addr, raw & MS_REC != 0),
        Op::Propagation => propagation(&place, raw),
        Op::Move => move_mount(ctx, &place, src_addr),
        Op::New => new_mount(ctx, &place, src_addr, type_addr, data_addr, kept),
    };
    ctx.kernel.host().empty_trash();
    answer?;
    ctx.kernel.fs.moved(ctx.thread.id());
    Ok(0)
}

/// A remount: the guest kernel's mount changes first, then the view mount takes the flags.
fn remount(
    ctx: &mut ThreadContext,
    place: &Place,
    raw: u32,
    kept: u32,
    data_addr: u64,
) -> SysResult<()> {
    let m = Arc::clone(place.mount());
    // 1. The current time flags stay when the call names none.
    let mut want = kept;
    if raw & (MS_NOATIME | MS_NODIRATIME | MS_RELATIME | MS_STRICTATIME) == 0 {
        want = (want & !TIME) | (m.flags & TIME);
    }
    // 3. A real mount must hold the asked time mode: the guest kernel updates access times.
    if let Some(root) = m.root()
        && guest_time_mode(ctx, root)? != time_mode(want)
    {
        return Err(Errno::EPERM);
    }
    // 4. A mount root, and no locked flag cleared. The guest's cgroup2 line of a sysfs mount
    // has no mount of its own: a bind remount that keeps what the line shows changes nothing,
    // one that would change a flag is refused.
    if !place.is_root() {
        let point = String::from_utf8_lossy(&m.path);
        if raw & MS_BIND != 0
            && crate::pseudo::proc::cgroup_point(&m, &point)
                .is_some_and(|at| at.as_bytes() == place.path())
        {
            const SHOWN: u32 = MNT_RDONLY | MNT_NOSUID | MNT_NODEV | MNT_NOEXEC | TIME;
            return if want & SHOWN == (m.flags | MNT_NOEXEC) & SHOWN {
                Ok(())
            } else {
                Err(Errno::EPERM)
            };
        }
        return Err(Errno::EINVAL);
    }
    if m.locked & LOCKABLE & !want != 0 {
        return Err(Errno::EPERM);
    }
    // 5. A remount of the superblock: the data is read before the caller is checked.
    let superblock = raw & MS_BIND == 0;
    let mut reconfigure = None;
    if superblock {
        let data = read_data(ctx, data_addr)?;
        match &m.made {
            None => {
                if !ctx.creds().has(CAP_SYS_ADMIN) {
                    return Err(Errno::EPERM);
                }
            }
            Some(made) => {
                if made.kind == MadeKind::Tmpfs {
                    let (opts, _) = tmpfs_options(ctx, &data)?;
                    reconfigure = Some((Arc::clone(made), opts));
                }
                if !admin_over(ctx, made.userns) {
                    return Err(Errno::EPERM);
                }
            }
        }
    }
    // 6. Under the remount lock, the guest kernel changes first.
    let host = Arc::clone(ctx.kernel.host());
    let _held = ctx.kernel.fs.remount_lock.lock();
    let ro = want & MNT_RDONLY != 0;
    if let Some((made, opts)) = reconfigure {
        let opts = if opts.is_empty() {
            if ro { "ro" } else { "rw" }.to_owned()
        } else {
            format!("{opts},{}", if ro { "ro" } else { "rw" })
        };
        match host.tmpfs_reconfigure(made.scratch.token(), opts.as_bytes()) {
            Ok(()) => made
                .sb_rdonly
                .store(ro, std::sync::atomic::Ordering::Release),
            Err(e) if e == Errno::ENODEV => {}
            Err(e) => return Err(e),
        }
    }
    let mut own_guest = None;
    if has_guest(&m)
        && let Some(root) = m.root()
    {
        let (old, new) = (m.guest.get(), want & GUEST_FLAGS);
        // The view counts the files open for writing through the mount: the guest kernel counts
        // them by guest mount, which other view mounts may share.
        if new & !old & MNT_RDONLY != 0 && m.live.writers() > 0 {
            return Err(Errno::EBUSY);
        }
        if old != new {
            own_guest = change_guest(&host, &m, root, old, new)?;
        }
    }
    let mut next = Mount::clone(&m);
    next.flags = want | (m.flags & (MNT_SB_RDONLY | MNT_UNBINDABLE));
    if let Some((root, own, guest)) = own_guest {
        next.source = Source::Real { root, file: None };
        next.own = Some(own);
        next.guest = guest;
    }
    m.live.remounted(next.flags);
    let old = place.state.view.replace(next);
    drop(_held);
    drop(old);
    Ok(())
}

/// A guest mount of a view mount's own: its root, its hold, its flags.
type OwnGuest = (HostFd, Arc<Guest>, Arc<GuestFlags>);

/// The guest mount of `m` (whose root `root` it shows) changes from flags `old` to `new`. One no
/// other view mount reads through changes in place; a shared one stays as it is, and `m` takes a
/// guest mount of its own, the broker's copy with `old` changed to `new`, which the answer holds.
/// `ENODEV`: no guest mount of the sentry's own, the view alone changes.
fn change_guest(
    host: &Arc<dyn crate::platform::Host>,
    m: &Mount,
    root: &HostFd,
    old: u32,
    new: u32,
) -> SysResult<Option<OwnGuest>> {
    if !guest_shared(&m.guest) {
        return match host.mount_change(root.raw(), new & !old, old & !new) {
            Ok(()) => {
                m.guest.set(new);
                Ok(None)
            }
            Err(e) if e == Errno::ENODEV => Ok(None),
            Err(e) => Err(e),
        };
    }
    let made = match host.mount_copy(root.raw(), old & MNT_RDONLY != 0, old & MNT_NOEXEC != 0) {
        Ok(made) => made,
        Err(e) if e == Errno::ENODEV => return Ok(None),
        Err(e) => return Err(e),
    };
    // The copy is released at its drop when the change fails.
    let (root, own) = (
        HostFd::new(made.root, Arc::clone(host)),
        Guest::new(made.token, Arc::clone(host)),
    );
    match host.mount_change(root.raw(), new & !old, old & !new) {
        Ok(()) => Ok(Some((root, own, GuestFlags::new(new)))),
        // The copy keeps `old`; the view alone changes.
        Err(e) if e == Errno::ENODEV => Ok(Some((root, own, GuestFlags::new(old)))),
        Err(e) => Err(e),
    }
}

/// Whether a locked mount lies below `path` on the mount `m`'s tree.
pub(super) fn locked_below(view: &View, m: &Mount, path: &[u8]) -> bool {
    view.subtree(m.id)
        .iter()
        .skip(1)
        .any(|c| c.locked & LOCKED_MOUNT != 0 && below(path, &c.path).is_some())
}

/// A copy of mount `m` at `place` with ID `id`: a real mount of a directory reads through `m`'s
/// guest mount ([`copy_guest`]), a launcher-held one stays the launcher's, a mount of one file and
/// a tree are the view's records.
pub(super) fn copy_mount(
    ctx: &ThreadContext,
    m: &Mount,
    place: &[u8],
    id: u64,
) -> SysResult<Mount> {
    let mut c = m.copied();
    c.id = id;
    c.path = place.into();
    c.flags &= !MNT_UNBINDABLE;
    if let Source::Real { root, file: None } = &m.source
        && !m.held
    {
        let (root, own, guest) = copy_guest(
            ctx.kernel.host(),
            &ctx.kernel.fs.remount_lock,
            m,
            root,
            c.flags,
        )?;
        c.source = Source::Real { root, file: None };
        c.own = own;
        c.guest = guest;
    }
    Ok(c)
}

/// The copies a recursive bind makes of the mounts of the source mount's tree below `src`, at
/// the same places below `dst`, each on the copy of its parent: the highest unbindable mount of
/// each branch is left out with everything below it (`EPERM` where it is also locked); each copy
/// keeps the lock of its source.
pub(super) fn copies_below(
    ctx: &ThreadContext,
    view: &View,
    source: &Mount,
    root_id: u64,
    src: &[u8],
    dst: &[u8],
) -> SysResult<Vec<Mount>> {
    let tree = view.subtree(source.id);
    let mut ids: crate::map::FastMap<u64, u64> = crate::map::fast_map();
    ids.insert(source.id, root_id);
    let mut left_out: crate::map::FastMap<u64, ()> = crate::map::fast_map();
    let mut out = Vec::new();
    for m in tree.iter().skip(1) {
        let Some(rest) = below(src, &m.path) else {
            continue;
        };
        if left_out.contains_key(&m.parent) {
            left_out.insert(m.id, ());
            continue;
        }
        if m.has(MNT_UNBINDABLE) {
            if m.locked & LOCKED_MOUNT != 0 {
                return Err(Errno::EPERM);
            }
            left_out.insert(m.id, ());
            continue;
        }
        let Some(&parent) = ids.get(&m.parent) else {
            continue;
        };
        let id = new_mount_id();
        ids.insert(m.id, id);
        let mut c = copy_mount(ctx, m, &join(dst, rest), id)?;
        c.parent = parent;
        out.push(c);
    }
    Ok(out)
}

/// `MS_BIND`: the source walked with every link followed; the new mount keeps the source
/// mount's flags and inherits its locked flags, unlocked itself.
fn bind(ctx: &mut ThreadContext, place: &Place, src_addr: u64, rec: bool) -> SysResult<()> {
    if src_addr == 0 {
        return Err(Errno::EINVAL);
    }
    let src = path::read_path(ctx, src_addr)?;
    if src.is_empty() {
        return Err(Errno::EINVAL);
    }
    if let Some(m) = namespace_bind(ctx, place, &src)? {
        let view = Arc::clone(&place.state.view);
        check_bound(ctx, &view, 1, false)?;
        view.change(|mounts| mounts.push(Arc::new(m)));
        return Ok(());
    }
    let s = walk_place(ctx, &src, true)?;
    let view = Arc::clone(&place.state.view);
    let sm = Arc::clone(s.mount());
    if sm.has(MNT_UNBINDABLE) {
        return Err(Errno::EINVAL);
    }
    if s.stat.is_dir() != place.stat.is_dir() {
        return Err(Errno::ENOTDIR);
    }
    if !rec && locked_below(&view, &sm, s.path()) {
        return Err(Errno::EINVAL);
    }
    let flags = sm.flags & !MNT_UNBINDABLE;
    let mut m = mounts::bind_of(ctx, &s.target, place.path(), s.stat.is_dir(), flags)?;
    m.locked = sm.locked & LOCKABLE;
    let mut all = Vec::new();
    if rec && s.stat.is_dir() {
        all = copies_below(ctx, &view, &sm, m.id, s.path(), place.path())?;
    }
    check_bound(ctx, &view, 1 + all.len(), false)?;
    m.parent = place.mount().id;
    let mut new = vec![m];
    new.extend(all);
    view.change(|mounts| mounts.extend(new.into_iter().map(Arc::new)));
    Ok(())
}

/// The namespace's file a path names (a link of `/proc/<pid>/ns`, or a bind of one): its link
/// text and the open namespace file. `None` when the path names no namespace's file.
pub(super) fn namespace_source(
    ctx: &mut ThreadContext,
    src: &[u8],
) -> SysResult<Option<(Vec<u8>, Arc<super::fd::OpenFile>)>> {
    let state = path::state(ctx);
    let floor = path::floor(&state).to_vec();
    let start: Vec<u8> = if src.starts_with(b"/") {
        floor.clone()
    } else {
        state.cwd.to_vec()
    };
    let Ok(walked) = path::walk(ctx, &state.view, &floor, &start, src, true) else {
        return Ok(None);
    };
    let Ok(t) = target_of(&state.view, &walked.path, None) else {
        return Ok(None);
    };
    let Some(tree) = t.tree() else {
        return Ok(None);
    };
    let inner = path::tree_path(&t.rel);
    let text = match trees::lookup(ctx, tree, &inner) {
        Ok(Node::Magic(Some(text))) if !text.starts_with(b"/") => text,
        Ok(Node::Plain(_)) if tree == Tree::Namespace => t.rel.clone(),
        _ => return Ok(None),
    };
    let file = trees::open(ctx, tree, &inner, 0, 0)?;
    if crate::io::file::object_as::<crate::proc::ns::NsFile>(&file).is_none() {
        return Ok(None);
    }
    Ok(Some((text, file)))
}

/// Whether an open namespace file is a mount namespace no newer than `view`: a mount of it in
/// that view would hold a namespace inside itself, which is never freed.
pub(super) fn holds_own_view(file: &super::fd::OpenFile, view: &View) -> bool {
    crate::io::file::object_as::<crate::proc::ns::NsFile>(file)
        .is_some_and(|ns| matches!(&ns.ns, crate::proc::ns::NsRef::Mnt(v) if v.id() <= view.id()))
}

/// A namespace mount of a namespace's file at `path`, holding the namespace alive while it is
/// mounted.
pub(super) fn namespace_mount(path: &[u8], text: &[u8], file: Arc<super::fd::OpenFile>) -> Mount {
    let mut m = Mount::plain(
        path,
        Source::Tree {
            tree: Tree::Namespace,
            inner: text.into(),
        },
        0,
        b"nsfs",
        b"nsfs",
    );
    m.id = new_mount_id();
    m.holds = Some(file);
    m
}

/// A bind whose source is a namespace's file: a namespace mount that holds the namespace alive
/// while it is mounted. The caller's own mount namespace or an older one answers `EINVAL` (a
/// namespace inside itself is never freed); a directory target `ENOTDIR`. `None` when the source
/// is no namespace's file.
fn namespace_bind(ctx: &mut ThreadContext, place: &Place, src: &[u8]) -> SysResult<Option<Mount>> {
    let Some((text, file)) = namespace_source(ctx, src)? else {
        return Ok(None);
    };
    if holds_own_view(&file, &place.state.view) {
        return Err(Errno::EINVAL);
    }
    if place.stat.is_dir() {
        return Err(Errno::ENOTDIR);
    }
    let mut m = namespace_mount(place.path(), &text, file);
    m.parent = place.mount().id;
    Ok(Some(m))
}

/// A change of propagation: every mount is private. Exactly one kind with only `MS_REC` and
/// `MS_SILENT` beside it, on a mount root; `MS_SHARED` answers `EINVAL`, `MS_SLAVE` changes
/// nothing, `MS_PRIVATE` clears the unbindable mark and `MS_UNBINDABLE` sets it (on the subtree
/// with `MS_REC`).
fn propagation(place: &Place, raw: u32) -> SysResult<()> {
    if !place.is_root() {
        return Err(Errno::EINVAL);
    }
    let kind = raw & !(MS_REC | MS_SILENT);
    if !kind.is_power_of_two() || kind & PROPAGATION == 0 {
        return Err(Errno::EINVAL);
    }
    let set = match kind {
        MS_SHARED => return Err(Errno::EINVAL),
        MS_SLAVE => return Ok(()),
        MS_UNBINDABLE => true,
        _ => false,
    };
    let view = &place.state.view;
    let ids: Vec<u64> = if raw & MS_REC != 0 {
        view.subtree(place.mount().id)
            .iter()
            .map(|m| m.id)
            .collect()
    } else {
        vec![place.mount().id]
    };
    let old: Vec<Arc<Mount>> = view.change(|mounts| {
        let mut old = Vec::new();
        for slot in mounts.iter_mut().filter(|m| ids.contains(&m.id)) {
            let mut next = Mount::clone(slot);
            if set {
                next.flags |= MNT_UNBINDABLE;
            } else {
                next.flags &= !MNT_UNBINDABLE;
            }
            old.push(std::mem::replace(slot, Arc::new(next)));
        }
        old
    });
    drop(old);
    Ok(())
}

/// `MS_MOVE`: the source mount's tree takes the target's place; no guest mount moves.
fn move_mount(ctx: &mut ThreadContext, place: &Place, src_addr: u64) -> SysResult<()> {
    if src_addr == 0 {
        return Err(Errno::EINVAL);
    }
    let src = path::read_path(ctx, src_addr)?;
    if src.is_empty() {
        return Err(Errno::EINVAL);
    }
    let s = walk_place(ctx, &src, true)?;
    if s.stat.is_dir() != place.stat.is_dir() {
        return Err(Errno::EINVAL);
    }
    let sm = Arc::clone(s.mount());
    if !s.is_root() || sm.parent == 0 {
        return Err(Errno::EINVAL);
    }
    if below(s.path(), place.path()).is_some() {
        return Err(Errno::ELOOP);
    }
    if sm.locked & LOCKED_MOUNT != 0 {
        return Err(Errno::EINVAL);
    }
    let view = &place.state.view;
    move_tree(view, &sm, s.path(), place.path(), place.mount().id);
    Ok(())
}

/// Moves the tree of mount `m` from `from` to `to`, its root onto the mount `parent`.
pub(super) fn move_tree(view: &View, m: &Mount, from: &[u8], to: &[u8], parent: u64) {
    let ids: Vec<u64> = view.subtree(m.id).iter().map(|c| c.id).collect();
    let root = m.id;
    let old: Vec<Arc<Mount>> = view.change(|mounts| {
        let mut old = Vec::new();
        for slot in mounts.iter_mut().filter(|c| ids.contains(&c.id)) {
            let mut next = Mount::clone(slot);
            let rest = below(from, &slot.path)
                .map(<[u8]>::to_vec)
                .or_else(|| {
                    slot.path
                        .strip_prefix(from)
                        .map(|r| r.strip_prefix(b"/").unwrap_or(r).to_vec())
                })
                .unwrap_or_default();
            next.path = join(to, &rest).into();
            if next.id == root {
                next.parent = parent;
            }
            old.push(std::mem::replace(slot, Arc::new(next)));
        }
        old
    });
    drop(old);
}

/// A new mount of a filesystem type.
fn new_mount(
    ctx: &mut ThreadContext,
    place: &Place,
    src_addr: u64,
    type_addr: u64,
    data_addr: u64,
    kept: u32,
) -> SysResult<()> {
    if type_addr == 0 {
        return Err(Errno::EINVAL);
    }
    let fs_type = read_string(ctx, type_addr, Errno::EINVAL)?;
    let data = read_data(ctx, data_addr)?;
    let source = if src_addr == 0 {
        b"none".to_vec()
    } else {
        read_string(ctx, src_addr, Errno::EINVAL)?
    };
    if !place.stat.is_dir() {
        return Err(Errno::ENOTDIR);
    }
    let fs_type = std::str::from_utf8(&fs_type).map_err(|_| Errno::ENODEV)?;
    let view = Arc::clone(&place.state.view);
    let m = match fs_type {
        "tmpfs" => tmpfs(ctx, kept, &data)?,
        "ramfs" => ramfs(ctx, kept, &data)?,
        "proc" => {
            tree_options(&data, true)?;
            if !admin_over(ctx, instance_owner(ctx, Shown::Processes)) {
                return Err(Errno::EPERM);
            }
            let mut m = tree_mount(Tree::Proc, kept);
            m.locked |= reveal_rule(&view, Tree::Proc, kept)?;
            m
        }
        "sysfs" => {
            if !admin_over(ctx, instance_owner(ctx, Shown::Network)) {
                return Err(Errno::EPERM);
            }
            tree_options(&data, false)?;
            let mut m = tree_mount(Tree::Sys, kept);
            m.locked |= reveal_rule(&view, Tree::Sys, kept)?;
            m
        }
        "mqueue" => {
            tree_options(&data, false)?;
            if !admin_over(ctx, instance_owner(ctx, Shown::Ipc)) {
                return Err(Errno::EPERM);
            }
            tree_mount(Tree::Mqueue, kept)
        }
        "devpts" => {
            let (tree, devpts) = crate::pseudo::devpts::new_mount(ctx, &data)?;
            let mut m = tree_mount(tree, kept);
            m.devpts = Some(devpts);
            m
        }
        t if KERNEL_TYPES.contains(&t) || t.starts_with("fuse.") => return Err(Errno::EPERM),
        _ => return Err(Errno::ENODEV),
    };
    check_bound(ctx, &view, 1, false)?;
    let mut m = m;
    m.id = new_mount_id();
    m.parent = place.mount().id;
    m.path = place.path().into();
    m.src = source.into();
    view.change(|mounts| mounts.push(Arc::new(m)));
    Ok(())
}

/// The reveal rule of a fresh `proc` or `sysfs` in a view a child user namespace owns: some mount
/// of the tree's root must show it whole, its locked flags no stricter than the new mount's and
/// no locked mount below it covering anything (an empty directory of the tree aside), else
/// `EPERM`. Answers the locked flags the new mount keeps from the one that qualified.
/// Whether a mount at `rest` below a tree's root covers a permanently empty directory of the
/// tree, which hides nothing: proc's `fs` and sysfs's `fs/cgroup`.
fn hides_nothing(tree: Tree, rest: &[u8]) -> bool {
    matches!(
        (tree, rest),
        (Tree::Proc, b"fs") | (Tree::Sys, b"fs/cgroup")
    )
}

pub(super) fn reveal_rule(view: &View, tree: Tree, flags: u32) -> SysResult<u32> {
    if view.owner() == super::view::FIRST_USERNS {
        return Ok(0);
    }
    let mounts = view.mounts();
    let atime = super::types::MNT_NOATIME
        | super::types::MNT_NODIRATIME
        | super::types::MNT_RELATIME
        | super::types::MNT_STRICTATIME;
    for m in &mounts {
        let whole = matches!(&m.source, Source::Tree { tree: t, inner } if *t == tree
            && inner.iter().all(|&b| b == b'/'));
        if !whole || super::view::is_detached(&m.path) {
            continue;
        }
        let locked = m.locked
            | if m.flags & MNT_SB_RDONLY != 0 {
                MNT_RDONLY
            } else {
                0
            };
        if locked & MNT_RDONLY != 0 && flags & MNT_RDONLY == 0 {
            continue;
        }
        if locked & atime != 0 && m.flags & atime != flags & atime {
            continue;
        }
        let covered = mounts.iter().any(|c| {
            c.parent == m.id
                && c.id != m.id
                && c.locked & super::view::LOCKED_MOUNT != 0
                && !below(&m.path, &c.path).is_some_and(|rest| hides_nothing(tree, rest))
        });
        if covered {
            continue;
        }
        return Ok(locked & (MNT_RDONLY | atime));
    }
    Err(Errno::EPERM)
}

/// A mount of a sentry tree.
pub(super) fn tree_mount(tree: Tree, flags: u32) -> Mount {
    Mount::plain(
        b"/",
        Source::Tree {
            tree,
            inner: b"/".as_slice().into(),
        },
        flags,
        tree.fs_type(),
        tree.fs_type(),
    )
}

/// A tenant `tmpfs`: a real tmpfs the broker mounts below the scratch tmpfs with the time mode
/// and the `ro` and `noexec` of the call, so the guest enforces its size.
pub(super) fn tmpfs(ctx: &ThreadContext, kept: u32, data: &[u8]) -> SysResult<Mount> {
    let (opts, ro_option) = tmpfs_options(ctx, data)?;
    let ro = kept & MNT_RDONLY != 0 || ro_option == Some(true);
    let attrs = time_attrs(kept) | u32::from(ro) | if kept & MNT_NOEXEC != 0 { 0x8 } else { 0 };
    let host = Arc::clone(ctx.kernel.host());
    let made = host.mount_tmpfs(attrs, opts.as_bytes())?;
    let fs = Arc::new(MadeFs {
        kind: MadeKind::Tmpfs,
        scratch: Guest::new(made.token, Arc::clone(&host)),
        userns: path_owner(ctx),
        sb_rdonly: std::sync::atomic::AtomicBool::new(ro),
        opts: opts.clone(),
    });
    let mut m = Mount::plain(
        b"/",
        Source::Real {
            root: HostFd::new(made.root, host),
            file: None,
        },
        kept | if ro { MNT_RDONLY } else { 0 },
        b"tmpfs",
        b"tmpfs",
    );
    m.made = Some(fs);
    Ok(m)
}

/// A tenant `ramfs`: a directory of the scratch tmpfs with a guest copy of its own. The scratch
/// tmpfs holds `relatime`, so another time mode answers `EPERM` before any option is read.
pub(super) fn ramfs(ctx: &ThreadContext, kept: u32, data: &[u8]) -> SysResult<Mount> {
    if time_mode(kept) != MNT_RELATIME {
        return Err(Errno::EPERM);
    }
    let (mode, owner) = ramfs_options(data)?;
    let owner = owner_in(ctx, owner)?;
    let creds = ctx.creds();
    let owner = owner.map(|(u, g)| (u.unwrap_or(creds.fsuid), g.unwrap_or(creds.fsgid)));
    let owner = owner.filter(|&(u, g)| (u, g) != (creds.fsuid, creds.fsgid));
    let host = Arc::clone(ctx.kernel.host());
    let dir = host.mount_ramfs(mode, owner)?;
    let scratch = Guest::new(dir.token, Arc::clone(&host));
    let dir_fd = HostFd::new(dir.root, Arc::clone(&host));
    let ro = kept & MNT_RDONLY != 0;
    let (root, own) = match host.mount_copy(dir_fd.raw(), ro, kept & MNT_NOEXEC != 0) {
        Ok(copy) => (
            HostFd::new(copy.root, Arc::clone(&host)),
            Some(Guest::new(copy.token, Arc::clone(&host))),
        ),
        Err(e) if e == Errno::ENODEV => (dir_fd, None),
        Err(e) => return Err(e),
    };
    let fs = Arc::new(MadeFs {
        kind: MadeKind::Ramfs,
        scratch,
        userns: path_owner(ctx),
        sb_rdonly: std::sync::atomic::AtomicBool::new(false),
        opts: String::new(),
    });
    let mut m = Mount::plain(
        b"/",
        Source::Real { root, file: None },
        kept | if ro { MNT_SB_RDONLY } else { 0 },
        b"tmpfs",
        b"ramfs",
    );
    m.own = own;
    m.made = Some(fs);
    Ok(m)
}

/// A named owner's IDs as the sentry's users and groups: `EINVAL` where the caller's namespace maps
/// none.
pub(super) fn owner_in(ctx: &ThreadContext, owner: NamedOwner) -> SysResult<NamedOwner> {
    let Some((u, g)) = owner else {
        return Ok(None);
    };
    let u = u.map(|u| crate::proc::userns::uid_in(ctx, u)).transpose()?;
    let g = g.map(|g| crate::proc::userns::gid_in(ctx, g)).transpose()?;
    Ok(Some((u, g)))
}

/// The user namespace of the caller, which owns what it makes.
pub(super) fn path_owner(ctx: &ThreadContext) -> u64 {
    crate::proc::userns::thread_userns_id(&ctx.thread)
}

/// The namespace of the caller that a new instance of a file system shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Shown {
    /// `proc`.
    Processes,
    /// `sysfs`.
    Network,
    /// `mqueue`.
    Ipc,
}

/// The user namespace whose `CAP_SYS_ADMIN` such an instance needs: the owner of the namespace it
/// shows, whoever owns the mount namespace it goes into.
pub(super) fn instance_owner(ctx: &ThreadContext, shown: Shown) -> u64 {
    let owner = match shown {
        Shown::Processes => ctx.process.pidns().owner(),
        Shown::Network => crate::net::namespace_of(&ctx.kernel, &ctx.thread).owner(),
        Shown::Ipc => crate::ipc::namespace_of(&ctx.kernel, &ctx.thread).owner(),
    };
    crate::task::userns::id_of(&owner)
}

/// The time mode of flags as `mount_setattr` attributes: `relatime` 0, `noatime` `0x10`,
/// `strictatime` `0x20`, with `nodiratime` `0x80`.
pub(super) fn time_attrs(flags: u32) -> u32 {
    let mode = match time_mode(flags) {
        MNT_RELATIME => 0,
        MNT_NOATIME => 0x10,
        _ => 0x20,
    };
    mode | if flags & MNT_NODIRATIME != 0 { 0x80 } else { 0 }
}

/// What holds a place: the contexts whose working directory or root lie there, the open files
/// whose path lies there, and whether a mapping does.
#[derive(Default)]
struct Holders {
    contexts: Vec<Arc<FsContext>>,
    files: Vec<Arc<OpenFile>>,
    mapped: bool,
}

impl Holders {
    fn any(&self) -> bool {
        !self.contexts.is_empty() || !self.files.is_empty() || self.mapped
    }
}

/// The holders of the mounts `ids` at or below `place` among the threads of `view`: a working
/// directory or an open file counts when its open went through one of the mounts (or recorded
/// none), so a file opened before the mount covered its directory is the covered filesystem's;
/// a mapping counts on a device of one of the mounts.
fn holders(
    ctx: &ThreadContext,
    view: &Arc<View>,
    place: &[u8],
    ids: &[u64],
    devs: &[u64],
) -> Holders {
    let mut out = Holders::default();
    let processes: Vec<_> = ctx.kernel.table.lock().processes().cloned().collect();
    let at = |p: &[u8]| below(place, p).is_some();
    let mut tables = Vec::new();
    for p in processes {
        let threads = p.state.lock().threads.clone();
        let mut in_view = false;
        for t in &threads {
            let context = t.fs.context.get();
            let state = context.state();
            if !Arc::ptr_eq(&state.view, view) {
                continue;
            }
            in_view = true;
            let cwd_holds =
                at(&state.cwd) && (state.cwd_mount == 0 || ids.contains(&state.cwd_mount));
            let root_holds = state.root.as_deref().is_some_and(at);
            if (cwd_holds || root_holds) && !out.contexts.iter().any(|c| Arc::ptr_eq(c, &context)) {
                out.contexts.push(context);
            }
            let table = t.fs.files.get();
            if !tables
                .iter()
                .any(|x: &Arc<super::FdTable>| Arc::ptr_eq(x, &table))
            {
                tables.push(table);
            }
        }
        if in_view && !out.mapped {
            let map = p.mm.map.get();
            out.mapped = map.lock().iter().any(|m| match &m.backing {
                Backing::File(f) => at(&f.path) && devs.contains(&f.dev),
                _ => false,
            });
        }
    }
    for table in tables {
        for n in table.numbers() {
            if let Some(f) = table.get(n) {
                let holds = f.view_path().is_some_and(|p| at(&p))
                    && (f.mount == 0 || ids.contains(&f.mount));
                if holds && !out.files.iter().any(|x| Arc::ptr_eq(x, &f)) {
                    out.files.push(f);
                }
            }
        }
    }
    out
}

/// The devices of the real mounts among `mounts`.
fn devices(ctx: &ThreadContext, mounts: &[Arc<Mount>]) -> Vec<u64> {
    let host = ctx.kernel.host();
    mounts
        .iter()
        .filter_map(|m| m.root())
        .filter_map(|r| host.fstat(r.raw()).ok())
        .map(|s| s.dev)
        .collect()
}

/// `umount2(target, flags)`.
pub fn sys_umount2(ctx: &mut ThreadContext) -> SysResult<u64> {
    let flags = ctx.arg_u32(1);
    if flags & !(MNT_FORCE | MNT_DETACH | MNT_EXPIRE | UMOUNT_NOFOLLOW) != 0
        || (flags & MNT_EXPIRE != 0 && flags & (MNT_FORCE | MNT_DETACH) != 0)
    {
        return Err(Errno::EINVAL);
    }
    let p = path::read_nonempty(ctx, ctx.arg(0))?;
    let owner = path::state(ctx).view.owner();
    if !admin_over(ctx, owner) {
        return Err(Errno::EPERM);
    }
    let answer = umount(ctx, &p, flags);
    ctx.kernel.host().empty_trash();
    answer?;
    ctx.kernel.fs.moved(ctx.thread.id());
    Ok(0)
}

fn umount(ctx: &mut ThreadContext, p: &[u8], flags: u32) -> SysResult<()> {
    let place = walk_place(ctx, p, flags & UMOUNT_NOFOLLOW == 0)?;
    let m = Arc::clone(place.mount());
    if !place.is_root() || m.locked & LOCKED_MOUNT != 0 {
        return Err(Errno::EINVAL);
    }
    let view = Arc::clone(&place.state.view);
    if flags & MNT_FORCE != 0 {
        let sb_owner = m
            .made
            .as_ref()
            .map_or(super::view::FIRST_USERNS, |f| f.userns);
        if !admin_over(ctx, sb_owner) {
            return Err(Errno::EPERM);
        }
    }
    let ns_root = m.parent == 0;
    let has_children = view.subtree(m.id).len() > 1;
    if flags & MNT_EXPIRE != 0 {
        let root_path = path::floor(&place.state).to_vec();
        let root_mount = view.holder(&root_path).map(|h| h.mount.id).ok();
        if ns_root || root_mount == Some(m.id) {
            return Err(Errno::EINVAL);
        }
        let devs = devices(ctx, std::slice::from_ref(&m));
        if has_children || holders(ctx, &view, &m.path, &[m.id], &devs).any() {
            return Err(Errno::EBUSY);
        }
        return Err(Errno::EAGAIN);
    }
    if flags & MNT_DETACH == 0 {
        let devs = devices(ctx, std::slice::from_ref(&m));
        if holders(ctx, &view, &m.path, &[m.id], &devs).any() {
            return Err(Errno::EBUSY);
        }
        if ns_root {
            return Err(Errno::EINVAL);
        }
        if has_children {
            return Err(Errno::EBUSY);
        }
        drop(view.remove(m.id));
        return Ok(());
    }
    // A detaching unmount: the tree goes, or moves to a detached place its holders pin.
    let tree = view.subtree(m.id);
    let ids: Vec<u64> = tree.iter().map(|c| c.id).collect();
    let devs = devices(ctx, &tree);
    let found = holders(ctx, &view, &m.path, &ids, &devs);
    if found.contexts.is_empty() && found.files.is_empty() {
        let gone: Vec<Arc<Mount>> = view.change(|mounts| {
            let (gone, keep): (Vec<_>, Vec<_>) = std::mem::take(mounts)
                .into_iter()
                .partition(|c| ids.contains(&c.id));
            *mounts = keep;
            gone
        });
        drop(tree);
        drop(gone);
        return Ok(());
    }
    let to = detached_place(m.id);
    move_tree(&view, &m, &m.path, &to, 0);
    let pin = super::view::Pin::new(&view, &to);
    let moved = |p: &[u8]| -> Option<Arc<[u8]>> {
        below(&m.path, p).map(|rest| Arc::from(join(&to, rest).as_slice()))
    };
    for c in &found.contexts {
        c.update(|s| {
            let mut pinned = false;
            if (s.cwd_mount == 0 || ids.contains(&s.cwd_mount))
                && let Some(p) = moved(&s.cwd)
            {
                s.cwd = p;
                pinned = true;
            }
            if let Some(p) = s.root.as_deref().and_then(moved) {
                s.root = Some(p);
                pinned = true;
            }
            if pinned {
                s.pins.push(Arc::clone(&pin));
            }
        });
    }
    for f in &found.files {
        if let Some(p) = f.view_path().and_then(|p| moved(&p)) {
            let _ = f.detached.set((p, Arc::clone(&pin)));
        }
    }
    drop(pin);
    Ok(())
}

/// `pivot_root(new_root, put_old)`: the new root takes the root's place and the old root moves
/// to `put_old`; every filesystem context of the view is rebased.
pub fn sys_pivot_root(ctx: &mut ThreadContext) -> SysResult<u64> {
    let new_root = path::read_nonempty(ctx, ctx.arg(0))?;
    let put_old = path::read_nonempty(ctx, ctx.arg(1))?;
    let owner = path::state(ctx).view.owner();
    if !admin_over(ctx, owner) {
        return Err(Errno::EPERM);
    }
    let n = walk_place(ctx, &new_root, true)?;
    let o = walk_place(ctx, &put_old, true)?;
    if !n.stat.is_dir() || !o.stat.is_dir() {
        return Err(Errno::ENOTDIR);
    }
    if below(n.path(), o.path()).is_none() {
        return Err(Errno::EINVAL);
    }
    let view = Arc::clone(&n.state.view);
    let root_path: Vec<u8> = path::floor(&n.state).to_vec();
    let root_mount = view.holder(&root_path)?.mount;
    if n.mount().id == root_mount.id || o.mount().id == root_mount.id {
        return Err(Errno::EBUSY);
    }
    if *root_mount.path != *root_path
        || !n.is_root()
        || below(&root_path, n.path()).is_none()
        || n.mount().locked & LOCKED_MOUNT != 0
        || below(n.path(), &o.mount().path).is_none()
    {
        return Err(Errno::EINVAL);
    }
    pivot(
        ctx,
        &view,
        &root_path,
        &root_mount,
        n.mount(),
        n.path(),
        o.path(),
        o.mount().id,
    );
    ctx.kernel.fs.moved(ctx.thread.id());
    Ok(0)
}

/// The view path of `p` after a pivot of root `r` to new root `n` with the old root at `o`, by
/// path: below the new root, from the root; else below the root, from `put_old`; else unchanged.
fn pivoted(r: &[u8], n: &[u8], o: &[u8], p: &[u8]) -> Vec<u8> {
    if below(n, p).is_some() {
        in_new_root(r, n, p)
    } else {
        in_old_root(r, n, o, p)
    }
}

/// A path of the new root's tree after a pivot: below the new root `n`, from the root `r`.
fn in_new_root(r: &[u8], n: &[u8], p: &[u8]) -> Vec<u8> {
    below(n, p).map_or_else(|| p.to_vec(), |rest| join(r, rest))
}

/// A path outside the new root's tree after a pivot: below the root `r`, from `put_old` (`o`);
/// else unchanged.
fn in_old_root(r: &[u8], n: &[u8], o: &[u8], p: &[u8]) -> Vec<u8> {
    match below(r, p) {
        Some(rest) => {
            let old = join(r, below(n, o).unwrap_or_default());
            join(&old, rest)
        }
        None => p.to_vec(),
    }
}

/// The new root's mount and every mount that descends from it by parent: the tree a pivot makes
/// the root's. A mount the new root covers is not in it.
fn new_root_tree(mounts: &[Arc<Mount>], new_id: u64) -> Vec<u64> {
    let mut tree = vec![new_id];
    loop {
        let before = tree.len();
        for m in mounts.iter().filter(|m| !m.detached()) {
            if !tree.contains(&m.id) && tree.contains(&m.parent) {
                tree.push(m.id);
            }
        }
        if tree.len() == before {
            return tree;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn pivot(
    ctx: &ThreadContext,
    view: &Arc<View>,
    r: &[u8],
    root_mount: &Mount,
    new_mount: &Mount,
    n: &[u8],
    o: &[u8],
    old_holder: u64,
) {
    let (root_id, new_id) = (root_mount.id, new_mount.id);
    let lock = root_mount.locked & LOCKED_MOUNT;
    // Mounts move as objects: the new root's tree goes below the root, every other mount (one
    // the new root covers too) below `put_old`.
    let (old, tree): (Vec<Arc<Mount>>, Vec<u64>) = view.change(|mounts| {
        let tree = new_root_tree(mounts, new_id);
        let mut old = Vec::new();
        for slot in mounts.iter_mut().filter(|m| !m.detached()) {
            let mut next = Mount::clone(slot);
            next.path = if tree.contains(&slot.id) {
                in_new_root(r, n, &slot.path)
            } else {
                in_old_root(r, n, o, &slot.path)
            }
            .into();
            if next.id == new_id {
                next.parent = root_mount.parent;
                next.locked |= lock;
            }
            if next.id == root_id {
                next.parent = old_holder;
                next.locked &= !LOCKED_MOUNT;
            }
            old.push(std::mem::replace(slot, Arc::new(next)));
        }
        (old, tree)
    });
    drop(old);
    // Every filesystem context of the view: a working directory or root at the old root takes
    // the new root; any other moves with its mount.
    let new_root_fd = new_mount.root().cloned();
    let processes: Vec<_> = ctx.kernel.table.lock().processes().cloned().collect();
    let mut seen: Vec<Arc<FsContext>> = Vec::new();
    for p in processes {
        let threads = p.state.lock().threads.clone();
        for t in threads {
            let c = t.fs.context.get();
            if seen.iter().any(|s| Arc::ptr_eq(s, &c)) || !Arc::ptr_eq(&c.state().view, view) {
                continue;
            }
            c.update(|s| {
                if *s.cwd == *r && (s.cwd_mount == root_id || s.cwd_mount == 0) {
                    s.cwd_fd.clone_from(&new_root_fd);
                    s.cwd_mount = new_id;
                } else if s.cwd_mount == 0 {
                    s.cwd = pivoted(r, n, o, &s.cwd).into();
                } else if tree.contains(&s.cwd_mount) {
                    s.cwd = in_new_root(r, n, &s.cwd).into();
                } else {
                    s.cwd = in_old_root(r, n, o, &s.cwd).into();
                }
                if let Some(root) = &s.root
                    && **root != *r
                {
                    s.root = Some(pivoted(r, n, o, root).into());
                }
            });
            seen.push(c);
        }
    }
}

#[cfg(test)]
#[path = "mount.test.rs"]
mod tests;
