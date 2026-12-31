//! The descriptor mount API: `fsopen`, `fsconfig` and `fsmount` (a filesystem context and the
//! detached mount it makes), `open_tree` (an `O_PATH` open, or a clone of a mount as a detached
//! tree) and `move_mount` (a detached tree attached, or a mount moved). A detached tree lies in a
//! detached place of the caller's view, held by the `O_PATH` file the call answered; the last
//! close of that file dissolves it. `fspick` and `mount_setattr` are not served.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use super::fd::{self, FileKind, OpenFile, OpenFileInit};
use super::mount::{
    self, Place, Shown, admin_over, check_bound, copies_below, instance_owner, move_tree,
    option_id, path_owner, read_string, time_mode, tree_mount, walk_at,
};
use super::path;
use super::trees::Tree;
use super::types::{
    AT_EMPTY_PATH, AT_NO_AUTOMOUNT, AT_SYMLINK_NOFOLLOW, FileId, MNT_NOATIME, MNT_NODEV,
    MNT_NODIRATIME, MNT_NOEXEC, MNT_NOSUID, MNT_RDONLY, MNT_RELATIME, MNT_SB_RDONLY,
    MNT_UNBINDABLE, O_CLOEXEC, O_DIRECTORY, O_NOFOLLOW, O_PATH,
};
use super::view::{
    Guest, LOCKABLE, MadeFs, MadeKind, Mount, Pin, Source, View, below, detached_place,
    is_detached, new_mount_id, place_of,
};
use crate::context::ThreadContext;
use crate::io::file::{FileRef, SentryFile, SentryKind, object_arc, sentry_file};
use crate::lock::Lock;
use crate::platform::{Errno, HostFd, SysResult};
use crate::sys::{CallTable, nr};

/// Registers the descriptor mount calls.
pub(crate) fn register(table: &mut CallTable) {
    table.handle(nr::OPEN_TREE, sys_open_tree);
    table.handle(nr::MOVE_MOUNT, sys_move_mount);
    table.handle(nr::FSOPEN, sys_fsopen);
    table.handle(nr::FSCONFIG, sys_fsconfig);
    table.handle(nr::FSMOUNT, sys_fsmount);
}

pub const FSOPEN_CLOEXEC: u32 = 1;
pub const FSMOUNT_CLOEXEC: u32 = 1;
pub const FSCONFIG_SET_FLAG: u32 = 0;
pub const FSCONFIG_SET_STRING: u32 = 1;
pub const FSCONFIG_SET_BINARY: u32 = 2;
pub const FSCONFIG_SET_PATH: u32 = 3;
pub const FSCONFIG_SET_PATH_EMPTY: u32 = 4;
pub const FSCONFIG_SET_FD: u32 = 5;
pub const FSCONFIG_CMD_CREATE: u32 = 6;
pub const FSCONFIG_CMD_RECONFIGURE: u32 = 7;
pub const FSCONFIG_CMD_CREATE_EXCL: u32 = 8;
pub const MOUNT_ATTR_RDONLY: u32 = 0x1;
pub const MOUNT_ATTR_NOSUID: u32 = 0x2;
pub const MOUNT_ATTR_NODEV: u32 = 0x4;
pub const MOUNT_ATTR_NOEXEC: u32 = 0x8;
pub const MOUNT_ATTR_ATIME: u32 = 0x70;
pub const MOUNT_ATTR_NOATIME: u32 = 0x10;
pub const MOUNT_ATTR_STRICTATIME: u32 = 0x20;
pub const MOUNT_ATTR_NODIRATIME: u32 = 0x80;
pub const OPEN_TREE_CLONE: u32 = 1;
pub const AT_RECURSIVE: u32 = 0x8000;
pub const MOVE_MOUNT_F_SYMLINKS: u32 = 0x1;
pub const MOVE_MOUNT_F_AUTOMOUNTS: u32 = 0x2;
pub const MOVE_MOUNT_F_EMPTY_PATH: u32 = 0x4;
pub const MOVE_MOUNT_T_SYMLINKS: u32 = 0x10;
pub const MOVE_MOUNT_T_AUTOMOUNTS: u32 = 0x20;
pub const MOVE_MOUNT_T_EMPTY_PATH: u32 = 0x40;
pub const MOVE_MOUNT_SET_GROUP: u32 = 0x100;
pub const MOVE_MOUNT_BENEATH: u32 = 0x200;

/// The longest key, value and type of a context: 255 bytes; its kept options: one page.
const PARAM_MAX: usize = 255;
const OPTIONS_MAX: usize = 4096;

/// The six filesystem types a context serves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FsType {
    Tmpfs,
    Ramfs,
    Proc,
    Sysfs,
    Devpts,
    Mqueue,
}

impl FsType {
    fn of(name: &str) -> Option<FsType> {
        Some(match name {
            "tmpfs" => FsType::Tmpfs,
            "ramfs" => FsType::Ramfs,
            "proc" => FsType::Proc,
            "sysfs" => FsType::Sysfs,
            "devpts" => FsType::Devpts,
            "mqueue" => FsType::Mqueue,
            _ => return None,
        })
    }
}

/// The phase of a context.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    /// Taking parameters before its create.
    Params,
    /// Created, not yet mounted.
    Created,
    /// Mounted: taking parameters for a reconfigure.
    Mounted,
    /// Failed for good.
    Failed,
}

/// What a context's create made.
#[derive(Debug)]
struct Made {
    /// The filesystem a tenant made, for a `tmpfs` or a `ramfs`.
    fs: Option<Arc<MadeFs>>,
    /// The root of a `tmpfs`, or the directory of a `ramfs`.
    root: Option<HostFd>,
    /// The new devpts instance of a `devpts` context, with its number.
    devpts: Option<(u32, Arc<crate::pseudo::pty::Devpts>)>,
}

#[derive(Debug)]
struct ContextState {
    phase: Phase,
    source: Option<String>,
    /// The kept options, `key` or `key=value`.
    options: Vec<String>,
    /// `ro` (true) or `rw` (false) where named.
    ro: Option<bool>,
    made: Option<Made>,
}

/// A filesystem context file.
#[derive(Debug)]
pub struct FsContextFile {
    ty: FsType,
    /// The user namespace of its filesystem.
    userns: u64,
    state: Lock<ContextState>,
}

impl SentryFile for FsContextFile {
    fn kind(&self) -> SentryKind {
        SentryKind::Other
    }
}

/// `fsopen(name, flags)`.
pub fn sys_fsopen(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (addr, flags) = (ctx.arg(0), ctx.arg_u32(1));
    let owner = path::state(ctx).view.owner();
    if !admin_over(ctx, owner) {
        return Err(Errno::EPERM);
    }
    if flags & !FSOPEN_CLOEXEC != 0 {
        return Err(Errno::EINVAL);
    }
    let name = path::read_path(ctx, addr)?;
    if name.len() > PARAM_MAX {
        return Err(Errno::ENAMETOOLONG);
    }
    let name = std::str::from_utf8(&name).map_err(|_| Errno::ENODEV)?;
    let ty = match FsType::of(name) {
        Some(t) => t,
        None if mount::KERNEL_TYPES.contains(&name) || name.starts_with("fuse.") => {
            return Err(Errno::EPERM);
        }
        None => return Err(Errno::ENODEV),
    };
    // The create checks the capability over this owner.
    let userns = match ty {
        FsType::Proc => instance_owner(ctx, Shown::Processes),
        FsType::Sysfs => instance_owner(ctx, Shown::Network),
        FsType::Mqueue => instance_owner(ctx, Shown::Ipc),
        FsType::Tmpfs | FsType::Ramfs | FsType::Devpts => path_owner(ctx),
    };
    if ty == FsType::Sysfs && !admin_over(ctx, userns) {
        return Err(Errno::EPERM);
    }
    let object = Arc::new(FsContextFile {
        ty,
        userns,
        state: Lock::with_class(
            ContextState {
                phase: Phase::Params,
                source: None,
                options: Vec::new(),
                ro: None,
                made: None,
            },
            "filesystem context",
        ),
    });
    let file = sentry_file(FileKind::FsContext, 2, object, None);
    fd::install(ctx, file, 0, flags & FSOPEN_CLOEXEC != 0).map(|n| n as u64)
}

/// The context object of descriptor `fd`: an `O_PATH` descriptor `EBADF`, another file `EINVAL`.
fn context_of(ctx: &mut ThreadContext, fd_num: i32) -> SysResult<Arc<FsContextFile>> {
    let file = fd::file(ctx, fd_num)?;
    if file.status() & O_PATH != 0 {
        return Err(Errno::EBADF);
    }
    object_arc::<FsContextFile>(&file).ok_or(Errno::EINVAL)
}

/// A key or value of `fsconfig`: at most 255 bytes of UTF-8 (`EINVAL`).
fn param(ctx: &ThreadContext, addr: u64) -> SysResult<String> {
    let b = read_string(ctx, addr, Errno::EINVAL)?;
    if b.len() > PARAM_MAX {
        return Err(Errno::EINVAL);
    }
    String::from_utf8(b).map_err(|_| Errno::EINVAL)
}

/// `fsconfig(fd, cmd, key, value, aux)`.
pub fn sys_fsconfig(ctx: &mut ThreadContext) -> SysResult<u64> {
    let fd_num = ctx.arg_i32(0);
    let cmd = ctx.arg_u32(1);
    let (key, value) = (ctx.arg(2), ctx.arg(3));
    let aux = ctx.arg_i32(4);
    if fd_num < 0 {
        return Err(Errno::EINVAL);
    }
    let shaped = match cmd {
        FSCONFIG_SET_FLAG => key != 0 && value == 0 && aux == 0,
        FSCONFIG_SET_STRING => key != 0 && value != 0 && aux == 0,
        FSCONFIG_SET_BINARY => key != 0 && value != 0 && (1..=1 << 20).contains(&aux),
        FSCONFIG_SET_PATH | FSCONFIG_SET_PATH_EMPTY => {
            key != 0 && value != 0 && (aux == super::types::AT_FDCWD || aux >= 0)
        }
        FSCONFIG_SET_FD => key != 0 && value == 0 && aux >= 0,
        FSCONFIG_CMD_CREATE | FSCONFIG_CMD_RECONFIGURE | FSCONFIG_CMD_CREATE_EXCL => {
            key == 0 && value == 0 && aux == 0
        }
        _ => return Err(Errno::EOPNOTSUPP),
    };
    if !shaped {
        return Err(Errno::EINVAL);
    }
    let c = context_of(ctx, fd_num)?;
    match cmd {
        FSCONFIG_CMD_CREATE | FSCONFIG_CMD_CREATE_EXCL => create(ctx, &c),
        FSCONFIG_CMD_RECONFIGURE => reconfigure(ctx, &c),
        _ => {
            let key = param(ctx, key)?;
            let value = match cmd {
                FSCONFIG_SET_STRING => Some(param(ctx, value)?),
                FSCONFIG_SET_FLAG => None,
                // A binary value, a path or a descriptor fits no parameter.
                _ => return Err(Errno::EINVAL),
            };
            set_param(ctx, &c, &key, value)
        }
    }
    .map(|()| 0)
}

/// Takes one parameter.
fn set_param(
    ctx: &ThreadContext,
    c: &FsContextFile,
    key: &str,
    value: Option<String>,
) -> SysResult<()> {
    let mut s = c.state.lock();
    if !matches!(s.phase, Phase::Params | Phase::Mounted) {
        return Err(Errno::EBUSY);
    }
    match (key, value.as_deref()) {
        ("source", Some(v)) => {
            if s.source.is_some() {
                return Err(Errno::EINVAL);
            }
            s.source = Some(v.to_owned());
            return Ok(());
        }
        ("source", None) => return Err(Errno::EINVAL),
        ("ro", None) => {
            s.ro = Some(true);
            return Ok(());
        }
        ("rw", None) => {
            s.ro = Some(false);
            return Ok(());
        }
        ("silent" | "nolazytime" | "nomand", None) => return Ok(()),
        ("ro" | "rw" | "silent" | "nolazytime" | "nomand", Some(_))
        | ("sync" | "dirsync" | "lazytime" | "mand", _) => return Err(Errno::EINVAL),
        _ => {}
    }
    let fits = match c.ty {
        FsType::Tmpfs => match value {
            None => matches!(
                key,
                "inode32" | "inode64" | "noswap" | "quota" | "usrquota" | "grpquota"
            ),
            Some(_) => {
                mount::TMPFS_KEYS.contains(&key)
                    && !matches!(
                        key,
                        "inode32" | "inode64" | "noswap" | "quota" | "usrquota" | "grpquota"
                    )
                    || matches!(key, "uid" | "gid")
            }
        },
        FsType::Ramfs => value.is_some(),
        FsType::Proc => {
            key == "hidepid"
                && value
                    .as_deref()
                    .is_some_and(|v| v == "off" || v.parse::<u64>().is_ok_and(|n| n == 0))
        }
        FsType::Devpts => match value {
            None => key == "newinstance",
            Some(_) => matches!(key, "uid" | "gid" | "mode" | "ptmxmode" | "max"),
        },
        FsType::Sysfs | FsType::Mqueue => false,
    };
    if !fits {
        return Err(Errno::EINVAL);
    }
    if c.ty == FsType::Tmpfs && matches!(key, "uid" | "gid") {
        option_id(value.as_deref())?;
    }
    if c.ty == FsType::Tmpfs
        && key == "noswap"
        && !ctx.creds().has(crate::task::cred::CAP_SYS_ADMIN)
    {
        return Err(Errno::EINVAL);
    }
    let entry = match value {
        Some(v) => format!("{key}={v}"),
        None => key.to_owned(),
    };
    let used: usize = s.options.iter().map(|o| o.len() + 1).sum();
    if used + entry.len() + 1 > OPTIONS_MAX {
        return Err(Errno::EINVAL);
    }
    s.options.push(entry);
    Ok(())
}

/// `FSCONFIG_CMD_CREATE`: the parameter phase only; the capability over the context's user
/// namespace; a `tmpfs` or a `ramfs` is made now, and a failure fails the context for good.
fn create(ctx: &ThreadContext, c: &FsContextFile) -> SysResult<()> {
    let mut s = c.state.lock();
    if s.phase != Phase::Params {
        return Err(Errno::EBUSY);
    }
    if !admin_over(ctx, c.userns) {
        return Err(Errno::EPERM);
    }
    let data = s.options.join(",");
    let ro = s.ro == Some(true);
    let made = match c.ty {
        FsType::Tmpfs => mount::tmpfs(
            ctx,
            MNT_RELATIME | if ro { MNT_RDONLY } else { 0 },
            data.as_bytes(),
        )
        .map(|m| Made {
            fs: m.made.clone(),
            root: m.root().cloned(),
            devpts: None,
        }),
        FsType::Ramfs => make_ramfs(ctx, data.as_bytes()),
        FsType::Proc => mount::tree_options(data.as_bytes(), true).map(|()| Made {
            fs: None,
            root: None,
            devpts: None,
        }),
        FsType::Devpts => {
            crate::pseudo::devpts::new_mount(ctx, data.as_bytes()).map(|(tree, devpts)| Made {
                fs: None,
                root: None,
                devpts: match tree {
                    Tree::Devpts(n) => Some((n, devpts)),
                    _ => None,
                },
            })
        }
        FsType::Sysfs | FsType::Mqueue => Ok(Made {
            fs: None,
            root: None,
            devpts: None,
        }),
    };
    match made {
        Ok(m) => {
            s.made = Some(m);
            s.phase = Phase::Created;
            Ok(())
        }
        Err(e) => {
            s.phase = Phase::Failed;
            Err(e)
        }
    }
}

/// A `ramfs` context's directory, made at its create; its guest copy comes at `fsmount`.
fn make_ramfs(ctx: &ThreadContext, data: &[u8]) -> SysResult<Made> {
    let (mode, owner) = mount::ramfs_options(data)?;
    let owner = mount::owner_in(ctx, owner)?;
    let creds = ctx.creds();
    let owner = owner
        .map(|(u, g)| (u.unwrap_or(creds.fsuid), g.unwrap_or(creds.fsgid)))
        .filter(|&(u, g)| (u, g) != (creds.fsuid, creds.fsgid));
    let host = Arc::clone(ctx.kernel.host());
    let dir = host.mount_ramfs(mode, owner)?;
    let fs = Arc::new(MadeFs {
        kind: MadeKind::Ramfs,
        scratch: Guest::new(dir.token, Arc::clone(&host)),
        userns: path_owner(ctx),
        sb_rdonly: AtomicBool::new(false),
        opts: String::new(),
    });
    Ok(Made {
        fs: Some(fs),
        root: Some(HostFd::new(dir.root, host)),
        devpts: None,
    })
}

/// `FSCONFIG_CMD_RECONFIGURE`: after the mount only; the capability again (its refusal fails
/// the context for good); a real tmpfs takes the options, with `ro` or `rw` where named, and every
/// mount of it takes or loses the superblock mark.
fn reconfigure(ctx: &ThreadContext, c: &FsContextFile) -> SysResult<()> {
    let mut s = c.state.lock();
    if s.phase != Phase::Mounted {
        return Err(Errno::EBUSY);
    }
    if !admin_over(ctx, c.userns) {
        s.phase = Phase::Failed;
        return Err(Errno::EPERM);
    }
    let Some(fs) = s.made.as_ref().and_then(|m| m.fs.clone()) else {
        return Ok(());
    };
    if fs.kind != MadeKind::Tmpfs {
        return Ok(());
    }
    let mut opts = s.options.clone();
    if let Some(ro) = s.ro {
        opts.push(if ro { "ro" } else { "rw" }.to_owned());
    }
    match ctx
        .kernel
        .host()
        .tmpfs_reconfigure(fs.scratch.token(), opts.join(",").as_bytes())
    {
        Ok(()) => {}
        Err(e) if e == Errno::ENODEV => {}
        Err(e) => return Err(e),
    }
    if let Some(ro) = s.ro {
        fs.sb_rdonly.store(ro, Ordering::Release);
    }
    s.options.clear();
    s.ro = None;
    Ok(())
}

/// The `O_PATH` file that holds a detached tree whose root is `root` at `place`: a tree of one
/// file holds that file (an `O_PATH` open of it), any other its root directory.
fn tree_file(ctx: &ThreadContext, view: &Arc<View>, root: &Mount, place: &[u8]) -> FileRef {
    let pin = Pin::tree(view, place);
    let host = ctx.kernel.host();
    let one_file = match &root.source {
        super::view::Source::Real {
            root: dir,
            file: Some(name),
        } => host
            .open_at(dir.raw(), name, O_PATH | O_NOFOLLOW | O_CLOEXEC, 0, 0)
            .ok()
            .map(|(fd, id)| {
                (
                    FileKind::of_type(id.kind),
                    HostFd::new(fd, Arc::clone(host)),
                    id,
                )
            }),
        _ => None,
    };
    let (kind, real, id, status) = match one_file {
        Some((kind, fd, id)) => (kind, Some(fd), id, O_PATH),
        None if root.tree().is_some() => (
            FileKind::PseudoDir,
            None,
            FileId::default(),
            O_PATH | O_DIRECTORY,
        ),
        None => (
            FileKind::Directory,
            root.root().cloned(),
            FileId::default(),
            O_PATH | O_DIRECTORY,
        ),
    };
    let file = OpenFile::new(OpenFileInit {
        kind,
        status,
        real,
        path: Some(place.into()),
        mount: root.id,
        id,
        object: None,
    });
    let _ = file.detached.set((place.into(), pin));
    file
}

/// Puts a detached tree in `view` and answers the file that holds it, installed.
fn hold_tree(
    ctx: &mut ThreadContext,
    view: &Arc<View>,
    mounts: Vec<Mount>,
    cloexec: bool,
) -> SysResult<u64> {
    let root = mounts.first().cloned().ok_or(Errno::EINVAL)?;
    let place: Vec<u8> = root.path.to_vec();
    view.change(|all| all.extend(mounts.into_iter().map(Arc::new)));
    let file = tree_file(ctx, view, &root, &place);
    drop(root);
    fd::install(ctx, file, 0, cloexec).map(|n| n as u64)
}

/// `fsmount(fd, flags, attr_flags)`.
pub fn sys_fsmount(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (fd_num, flags, attrs) = (ctx.arg_i32(0), ctx.arg_u32(1), ctx.arg_u32(2));
    let view = Arc::clone(&path::state(ctx).view);
    if !admin_over(ctx, view.owner()) {
        return Err(Errno::EPERM);
    }
    let known = MOUNT_ATTR_RDONLY
        | MOUNT_ATTR_NOSUID
        | MOUNT_ATTR_NODEV
        | MOUNT_ATTR_NOEXEC
        | MOUNT_ATTR_ATIME
        | MOUNT_ATTR_NODIRATIME;
    if flags & !FSMOUNT_CLOEXEC != 0 || attrs & !known != 0 {
        return Err(Errno::EINVAL);
    }
    let time = match attrs & MOUNT_ATTR_ATIME {
        0 => MNT_RELATIME,
        MOUNT_ATTR_NOATIME => MNT_NOATIME,
        MOUNT_ATTR_STRICTATIME => 0,
        _ => return Err(Errno::EINVAL),
    };
    let mut mnt_flags =
        time | if attrs & MOUNT_ATTR_RDONLY != 0 {
            MNT_RDONLY
        } else {
            0
        } | if attrs & MOUNT_ATTR_NOSUID != 0 {
            MNT_NOSUID
        } else {
            0
        } | if attrs & MOUNT_ATTR_NODEV != 0 {
            MNT_NODEV
        } else {
            0
        } | if attrs & MOUNT_ATTR_NOEXEC != 0 {
            MNT_NOEXEC
        } else {
            0
        } | if attrs & MOUNT_ATTR_NODIRATIME != 0 {
            MNT_NODIRATIME
        } else {
            0
        };
    let c = context_of(ctx, fd_num)?;
    let mut s = c.state.lock();
    match s.phase {
        Phase::Params | Phase::Failed => return Err(Errno::EINVAL),
        Phase::Mounted => return Err(Errno::EBUSY),
        Phase::Created => {}
    }
    check_bound(ctx, &view, 1, true)?;
    let host = Arc::clone(ctx.kernel.host());
    let made = s.made.as_ref().ok_or(Errno::EINVAL)?;
    let ro_ctx = s.ro == Some(true);
    let mut m = match c.ty {
        FsType::Tmpfs => {
            let root = made.root.clone().ok_or(Errno::EINVAL)?;
            if mount::guest_time_mode(ctx, &root)? != time_mode(mnt_flags) {
                return Err(Errno::EPERM);
            }
            let want = mnt_flags & (MNT_RDONLY | MNT_NOEXEC);
            if want != 0 {
                match host.mount_change(root.raw(), want, 0) {
                    Ok(()) => {}
                    Err(e) if e == Errno::ENODEV => {}
                    Err(e) => return Err(e),
                }
            }
            if ro_ctx {
                mnt_flags |= MNT_RDONLY;
            }
            let mut m = Mount::plain(
                b"/",
                Source::Real { root, file: None },
                mnt_flags,
                b"tmpfs",
                b"tmpfs",
            );
            m.made = made.fs.clone();
            m
        }
        FsType::Ramfs => {
            if time_mode(mnt_flags) != MNT_RELATIME {
                return Err(Errno::EPERM);
            }
            let dir = made.root.clone().ok_or(Errno::EINVAL)?;
            let ro = mnt_flags & MNT_RDONLY != 0 || ro_ctx;
            let (root, own) = match host.mount_copy(dir.raw(), ro, mnt_flags & MNT_NOEXEC != 0) {
                Ok(copy) => (
                    HostFd::new(copy.root, Arc::clone(&host)),
                    Some(Guest::new(copy.token, Arc::clone(&host))),
                ),
                Err(e) if e == Errno::ENODEV => (dir, None),
                Err(e) => return Err(e),
            };
            let sb = if ro_ctx { MNT_SB_RDONLY } else { 0 };
            let mut m = Mount::plain(
                b"/",
                Source::Real { root, file: None },
                mnt_flags | sb,
                b"tmpfs",
                b"ramfs",
            );
            m.own = own;
            m.made = made.fs.clone();
            m
        }
        FsType::Proc | FsType::Sysfs => {
            let tree = if c.ty == FsType::Proc {
                Tree::Proc
            } else {
                Tree::Sys
            };
            let mut m = tree_mount(tree, mnt_flags);
            m.locked |= mount::reveal_rule(&view, tree, mnt_flags)?;
            m
        }
        FsType::Mqueue => tree_mount(Tree::Mqueue, mnt_flags),
        FsType::Devpts => {
            let (n, devpts) = made.devpts.clone().ok_or(Errno::EINVAL)?;
            let mut m = tree_mount(Tree::Devpts(n), mnt_flags);
            m.devpts = Some(devpts);
            m
        }
    };
    if let Some(src) = &s.source {
        m.src = src.as_bytes().into();
    }
    m.id = new_mount_id();
    m.path = detached_place(m.id).into();
    m.parent = 0;
    s.phase = Phase::Mounted;
    drop(s);
    hold_tree(ctx, &view, vec![m], flags & FSMOUNT_CLOEXEC != 0)
}

/// The place `(dirfd, path)` names for the descriptor mount API: an empty path (with its flag)
/// names the descriptor's file, or the detached tree the descriptor holds. Answers the place and
/// the tree's pin when the place is a tree a descriptor holds.
fn place_at(
    ctx: &mut ThreadContext,
    dirfd: i32,
    path_addr: u64,
    empty_ok: bool,
    follow: bool,
) -> SysResult<(Place, Option<Arc<Pin>>)> {
    if path_addr == 0 {
        return Err(Errno::EFAULT);
    }
    let p = path::read_path(ctx, path_addr)?;
    if p.is_empty() {
        if !empty_ok {
            return Err(Errno::ENOENT);
        }
        let file = fd::file(ctx, dirfd)?;
        let pin = file
            .detached
            .get()
            .map(|(_, pin)| Arc::clone(pin))
            .filter(|p| p.is_tree());
        let at = file.view_path().ok_or(Errno::EINVAL)?;
        drop(file);
        // A tree attached since moves as the mount it is now.
        let view = Arc::clone(&path::state(ctx).view);
        let followed = path::followed(&view, Arc::clone(&at));
        let pin = pin.filter(|_| Arc::ptr_eq(&followed, &at));
        let at = followed;
        // A mount a detaching unmount took out is in no tree: `EINVAL`.
        let place = match walk_at(ctx, super::types::AT_FDCWD, &at, false, true) {
            Err(e) if e == Errno::ENOENT && is_detached(&at) => return Err(Errno::EINVAL),
            r => r?,
        };
        return Ok((place, pin));
    }
    let place = walk_at(ctx, dirfd, &p, follow, true)?;
    Ok((place, None))
}

/// `open_tree(dirfd, path, flags)`.
pub fn sys_open_tree(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (dirfd, path_addr, flags) = (ctx.arg_i32(0), ctx.arg(1), ctx.arg_u32(2));
    let known = AT_EMPTY_PATH
        | AT_NO_AUTOMOUNT
        | AT_RECURSIVE
        | AT_SYMLINK_NOFOLLOW
        | OPEN_TREE_CLONE
        | O_CLOEXEC;
    if flags & !known != 0 || (flags & AT_RECURSIVE != 0 && flags & OPEN_TREE_CLONE == 0) {
        return Err(Errno::EINVAL);
    }
    let cloexec = flags & O_CLOEXEC != 0;
    if flags & OPEN_TREE_CLONE == 0 {
        if path_addr == 0 {
            return Err(Errno::EFAULT);
        }
        let p = path::read_path(ctx, path_addr)?;
        let nofollow = if flags & AT_SYMLINK_NOFOLLOW != 0 {
            O_NOFOLLOW
        } else {
            0
        };
        let open = O_PATH | nofollow | if cloexec { O_CLOEXEC } else { 0 };
        if p.is_empty() {
            if flags & AT_EMPTY_PATH == 0 {
                return Err(Errno::ENOENT);
            }
            let file = fd::file(ctx, dirfd)?;
            return fd::install(ctx, file, 0, cloexec).map(|n| n as u64);
        }
        return super::open::open_path(ctx, dirfd, &p, open, 0, 0).map(|n| n as u64);
    }
    let view = Arc::clone(&path::state(ctx).view);
    if !admin_over(ctx, view.owner()) {
        return Err(Errno::EPERM);
    }
    // A clone of a namespace's file is a tree of one namespace mount, taken at any age.
    if path_addr != 0 && dirfd == super::types::AT_FDCWD {
        let p = path::read_path(ctx, path_addr)?;
        if !p.is_empty()
            && flags & AT_SYMLINK_NOFOLLOW == 0
            && let Some((text, file)) = mount::namespace_source(ctx, &p)?
        {
            let id = new_mount_id();
            let mut m = mount::namespace_mount(&detached_place(id), &text, file);
            m.id = id;
            m.parent = 0;
            check_bound(ctx, &view, 1, true)?;
            return hold_tree(ctx, &view, vec![m], cloexec);
        }
    }
    let (src, pin) = place_at(
        ctx,
        dirfd,
        path_addr,
        flags & AT_EMPTY_PATH != 0,
        flags & AT_SYMLINK_NOFOLLOW == 0,
    )?;
    // A pinned place, or a tree the caller's view does not hold.
    if is_detached(src.path()) && pin.is_none() {
        return Err(Errno::EINVAL);
    }
    if pin
        .as_ref()
        .is_some_and(|p| p.view().is_none_or(|v| !Arc::ptr_eq(&v, &view)))
    {
        return Err(Errno::EINVAL);
    }
    let sm = Arc::clone(src.mount());
    let rec = flags & AT_RECURSIVE != 0;
    if sm.has(MNT_UNBINDABLE) || (!rec && mount::locked_below(&view, &sm, src.path())) {
        return Err(Errno::EINVAL);
    }
    let id = new_mount_id();
    let place = detached_place(id);
    let is_dir = src.stat.is_dir();
    let mut root =
        super::mounts::bind_of(ctx, &src.target, &place, is_dir, sm.flags & !MNT_UNBINDABLE)?;
    root.id = id;
    root.parent = 0;
    root.locked = sm.locked & LOCKABLE;
    let mut all = vec![root];
    if rec && is_dir {
        all.extend(copies_below(ctx, &view, &sm, id, src.path(), &place)?);
    }
    check_bound(ctx, &view, all.len(), true)?;
    hold_tree(ctx, &view, all, cloexec)
}

/// `move_mount(from_dirfd, from_path, to_dirfd, to_path, flags)`.
pub fn sys_move_mount(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (from_fd, from_addr, to_fd, to_addr, flags) = (
        ctx.arg_i32(0),
        ctx.arg(1),
        ctx.arg_i32(2),
        ctx.arg(3),
        ctx.arg_u32(4),
    );
    let view = Arc::clone(&path::state(ctx).view);
    if !admin_over(ctx, view.owner()) {
        return Err(Errno::EPERM);
    }
    let known = MOVE_MOUNT_F_SYMLINKS
        | MOVE_MOUNT_F_AUTOMOUNTS
        | MOVE_MOUNT_F_EMPTY_PATH
        | MOVE_MOUNT_T_SYMLINKS
        | MOVE_MOUNT_T_AUTOMOUNTS
        | MOVE_MOUNT_T_EMPTY_PATH;
    if flags & !known != 0 || flags & (MOVE_MOUNT_SET_GROUP | MOVE_MOUNT_BENEATH) != 0 {
        return Err(Errno::EINVAL);
    }
    let (src, pin) = place_at(
        ctx,
        from_fd,
        from_addr,
        flags & MOVE_MOUNT_F_EMPTY_PATH != 0,
        flags & MOVE_MOUNT_F_SYMLINKS != 0,
    )?;
    let (dst, dst_pin) = place_at(
        ctx,
        to_fd,
        to_addr,
        flags & MOVE_MOUNT_T_EMPTY_PATH != 0,
        flags & MOVE_MOUNT_T_SYMLINKS != 0,
    )?;
    // A pinned source or target; a detached tree moves onto a place of another detached tree
    // of the view (an attached mount does not).
    if (is_detached(src.path()) && pin.is_none())
        || dst_pin.is_some()
        || (is_detached(dst.path()) && pin.is_none())
    {
        return Err(Errno::EINVAL);
    }
    let sm = Arc::clone(src.mount());
    let answer = if let Some(pin) = pin {
        attach(ctx, &view, &pin, &src, &dst)
    } else {
        if !src.is_root() || sm.parent == 0 {
            return Err(Errno::EINVAL);
        }
        if src.stat.is_dir() != dst.stat.is_dir() {
            return Err(Errno::EINVAL);
        }
        if below(src.path(), dst.path()).is_some() {
            return Err(Errno::ELOOP);
        }
        if sm.locked & super::view::LOCKED_MOUNT != 0 {
            return Err(Errno::EINVAL);
        }
        move_tree(&view, &sm, src.path(), dst.path(), dst.mount().id);
        Ok(())
    };
    answer?;
    ctx.kernel.fs.moved(ctx.thread.id());
    Ok(0)
}

/// Attaches the detached tree a descriptor holds at `dst`: the root of its tree, in the caller's
/// view; a directory tree onto a directory and a file tree onto a file; the bound applies.
fn attach(
    ctx: &ThreadContext,
    view: &Arc<View>,
    pin: &Pin,
    src: &Place,
    dst: &Place,
) -> SysResult<()> {
    if pin.view().is_none_or(|v| !Arc::ptr_eq(&v, view)) || place_of(src.path()) != Some(src.path())
    {
        return Err(Errno::EINVAL);
    }
    let root = Arc::clone(src.mount());
    if *root.path != *src.path() {
        return Err(Errno::EINVAL);
    }
    if src.stat.is_dir() != dst.stat.is_dir() {
        return Err(Errno::EINVAL);
    }
    if below(src.path(), dst.path()).is_some() {
        return Err(Errno::ELOOP);
    }
    let subtree = view.subtree(root.id);
    // A tree that holds a mount of the caller's own mount namespace, or an older one.
    if subtree.iter().any(|m| {
        m.holds
            .as_ref()
            .is_some_and(|f| mount::holds_own_view(f, view))
    }) {
        return Err(Errno::ELOOP);
    }
    let count = subtree.len();
    check_bound(ctx, view, count, false)?;
    move_tree(view, &root, src.path(), dst.path(), dst.mount().id);
    Ok(())
}

#[cfg(test)]
#[path = "fsapi.test.rs"]
mod tests;
