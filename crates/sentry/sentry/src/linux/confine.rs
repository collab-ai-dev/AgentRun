//! The confinement's steps on Linux: the ping range and the map count, the copies of the
//! launcher's mounts, the namespaces and the waiter's fork, the empty root, the sentry's own
//! descriptors, the scratch tmpfs and the seal, the identity, and Landlock. Each failure stops
//! the start.

use std::ffi::CString;
use std::os::fd::{FromRawFd, OwnedFd};

use agentrun_sentry_kernel::platform::{Errno, SysResult};

use super::host::{capget, capset, setgroups};
use super::sys::{self, args, call, cpath, plain};
use crate::error::{Error, start, sys as sys_error};
use crate::plan::{self, Beneath, CopyKind, IdentityPlan, attr};

const OPEN_TREE_CLONE: u64 = 1;
const AT_RECURSIVE: u64 = 0x8000;
const MOVE_MOUNT_F_EMPTY_PATH: u64 = 0x4;
const MOUNT_ATTR_SIZE_VER0: u64 = 32;
const MS_PRIVATE: u64 = 1 << 18;
const MS_SLAVE: u64 = 1 << 19;

fn fail(what: &str) -> impl FnOnce(Errno) -> Error + '_ {
    move |e| sys_error(what, e.0)
}

/// Writes a small file of the guest's `/proc/sys`.
fn write_file(path: &[u8], text: &[u8]) -> SysResult<()> {
    let fd = sys::openat2(-100, path, (libc::O_WRONLY | libc::O_CLOEXEC) as u64, 0, 0)?;
    let r = sys::write(fd, text);
    let _ = sys::close(fd);
    r.map(drop)
}

/// Step 1: the ping range holds the sentry's group.
pub fn ping(gid: u32) -> Result<(), Error> {
    let path = b"/proc/sys/net/ipv4/ping_group_range";
    let text = sys::read_file(-100, path, 256).map_err(fail("ping_group_range"))?;
    let current = String::from_utf8_lossy(&text);
    if let Some((lo, hi)) = plan::ping_range(&current, gid).map_err(start)? {
        write_file(path, format!("{lo} {hi}").as_bytes()).map_err(fail("ping_group_range"))?;
    }
    Ok(())
}

/// Step 2: the map count holds every tenant mapping.
pub fn map_count() -> Result<(), Error> {
    let path = b"/proc/sys/vm/max_map_count";
    let text = sys::read_file(-100, path, 64).map_err(fail("max_map_count"))?;
    if String::from_utf8_lossy(&text).trim() != "2147483647" {
        write_file(path, b"2147483647").map_err(fail("max_map_count"))?;
    }
    Ok(())
}

/// `struct mount_attr`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct MountAttr {
    set: u64,
    clr: u64,
    propagation: u64,
    userns_fd: u64,
}

#[allow(unsafe_code)]
fn mount_setattr(fd: i32, path: &[u8], flags: u64, a: MountAttr) -> SysResult<()> {
    let c = cpath(path)?;
    // SAFETY: the path is a NUL-terminated string and the attributes a live `mount_attr` of the
    // size passed, both borrowed for the call.
    unsafe {
        call(
            442,
            args(&[
                fd as i64 as u64,
                c.as_ptr() as u64,
                flags | libc::AT_EMPTY_PATH as u64,
                &a as *const MountAttr as u64,
                MOUNT_ATTR_SIZE_VER0,
            ]),
        )
    }
    .map(drop)
}

#[allow(unsafe_code)]
fn open_tree(dir: i32, name: &[u8], flags: u64) -> SysResult<OwnedFd> {
    let c = cpath(name)?;
    // SAFETY: the name is a NUL-terminated string borrowed for the call.
    let fd = unsafe {
        call(
            428,
            args(&[
                dir as i64 as u64,
                c.as_ptr() as u64,
                OPEN_TREE_CLONE | libc::O_CLOEXEC as u64 | flags,
            ]),
        )
    }?;
    // SAFETY: the call answered a new descriptor that nothing else owns.
    Ok(unsafe { OwnedFd::from_raw_fd(fd as i32) })
}

/// Step 3: a copy of one mount of the launcher, never changing the launcher's mounts.
pub fn copy(dir: i32, name: Option<&[u8]>, kind: CopyKind) -> Result<OwnedFd, Error> {
    let (name, flags) = match name {
        Some(n) => (n, libc::AT_SYMLINK_NOFOLLOW as u64),
        None => (
            &b""[..],
            libc::AT_EMPTY_PATH as u64
                | if kind == CopyKind::BindPoint {
                    AT_RECURSIVE
                } else {
                    0
                },
        ),
    };
    let fd = open_tree(dir, name, flags).map_err(fail("open_tree"))?;
    let raw = std::os::fd::AsRawFd::as_raw_fd(&fd);
    if kind == CopyKind::BindPoint {
        mount_setattr(
            raw,
            b"",
            AT_RECURSIVE,
            MountAttr {
                propagation: MS_SLAVE,
                ..MountAttr::default()
            },
        )
        .map_err(fail("mount_setattr"))?;
        mount_setattr(
            raw,
            b"",
            0,
            MountAttr {
                set: kind.attributes(),
                ..MountAttr::default()
            },
        )
        .map_err(fail("mount_setattr"))?;
    } else {
        mount_setattr(
            raw,
            b"",
            0,
            MountAttr {
                set: kind.attributes(),
                propagation: MS_PRIVATE,
                ..MountAttr::default()
            },
        )
        .map_err(fail("mount_setattr"))?;
    }
    Ok(fd)
}

/// Step 4: one thread, a close-on-exec pipe, new mount, PID, IPC and UTS namespaces, and a fork.
/// The parent becomes the waiter and never returns; the child goes on as the sentry, process 1
/// of its PID namespace, with the pipe's read end.
#[allow(unsafe_code)]
pub fn namespaces_and_fork(waiter: impl FnOnce(i32, i32)) -> Result<i32, Error> {
    if super::start::threads() != 1 {
        return Err(start("the sentry must have one thread to confine itself"));
    }
    let mut pipe = [-1i32; 2];
    // SAFETY: the call writes two descriptors into `pipe`, borrowed mutably for the call.
    unsafe {
        call(
            libc::SYS_pipe2,
            args(&[pipe.as_mut_ptr() as u64, libc::O_CLOEXEC as u64]),
        )
    }
    .map_err(fail("pipe2"))?;
    let flags = libc::CLONE_NEWNS | libc::CLONE_NEWPID | libc::CLONE_NEWIPC | libc::CLONE_NEWUTS;
    plain(libc::SYS_unshare, args(&[flags as u64])).map_err(fail("unshare"))?;
    // SAFETY: the process has one thread, so the child's copy holds no lock another thread held.
    let pid = unsafe { libc::fork() };
    if pid < 0 {
        return Err(sys_error("fork", sys::errno().0));
    }
    if pid > 0 {
        let _ = sys::close(pipe[0]);
        waiter(pid, pipe[1]);
        super::waiter::exit(1);
    }
    let _ = sys::close(pipe[1]);
    parent_death(pipe[0])?;
    Ok(pipe[0])
}

/// The parent-death signal, then one look at the pipe: a hangup means the waiter ended before
/// the signal was set.
pub fn parent_death(read_end: i32) -> Result<(), Error> {
    sys::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL as u64, 0)
        .map_err(fail("PR_SET_PDEATHSIG"))?;
    let mut set = [agentrun_sentry_kernel::platform::PollEntry {
        fd: read_end,
        events: agentrun_sentry_kernel::platform::POLLIN,
        revents: 0,
    }];
    #[allow(unsafe_code)]
    // SAFETY: the entry is laid out as `struct pollfd` and borrowed mutably; a zero timeout.
    let n = unsafe { call(libc::SYS_poll, args(&[set.as_mut_ptr() as u64, 1, 0])) }
        .map_err(fail("poll"))?;
    if n > 0 && set[0].revents & agentrun_sentry_kernel::platform::POLLHUP != 0 {
        return Err(start("the waiter ended before the sentry"));
    }
    Ok(())
}

#[allow(unsafe_code)]
fn mount(source: &[u8], target: &[u8], fstype: &[u8], flags: u64, data: &[u8]) -> SysResult<()> {
    let (s, t, f, d) = (cpath(source)?, cpath(target)?, cpath(fstype)?, cpath(data)?);
    // SAFETY: the four strings are NUL-terminated and borrowed for the call.
    unsafe {
        call(
            libc::SYS_mount,
            args(&[
                s.as_ptr() as u64,
                t.as_ptr() as u64,
                f.as_ptr() as u64,
                flags,
                d.as_ptr() as u64,
            ]),
        )
    }
    .map(drop)
}

#[allow(unsafe_code)]
fn move_mount(from: i32, to_dir: i32, to: &[u8]) -> SysResult<()> {
    let empty = c"";
    let t = cpath(to)?;
    // SAFETY: both strings are NUL-terminated and borrowed for the call.
    unsafe {
        call(
            429,
            args(&[
                from as u64,
                empty.as_ptr() as u64,
                to_dir as i64 as u64,
                t.as_ptr() as u64,
                MOVE_MOUNT_F_EMPTY_PATH,
            ]),
        )
    }
    .map(drop)
}

#[allow(unsafe_code)]
fn path_call(nr: i64, path: &[u8], a1: u64) -> SysResult<()> {
    let c = cpath(path)?;
    // SAFETY: the path is a NUL-terminated string borrowed for the call.
    unsafe { call(nr, args(&[c.as_ptr() as u64, a1])) }.map(drop)
}

/// One copy and where it hangs in the empty root.
#[derive(Debug)]
pub struct Copy {
    pub fd: OwnedFd,
    pub kind: CopyKind,
    /// For a bind of one file: its name.
    pub file: Option<Vec<u8>>,
}

/// The places of the copies in the empty root: `/view/<i>` and `/file/<i>/<name>`.
pub fn place_of(i: usize, c: &Copy) -> Vec<u8> {
    match &c.file {
        Some(name) => format!("/file/{i}/{}", String::from_utf8_lossy(name)).into_bytes(),
        None => format!("/view/{i}").into_bytes(),
    }
}

/// Step 5: the empty root at `dir`, with the copies moved in, as `/`.
pub fn empty_root(dir: &[u8], copies: &[Copy]) -> Result<(), Error> {
    let nodev_nosuid_noexec = libc::MS_NODEV | libc::MS_NOSUID | libc::MS_NOEXEC;
    mount(b"none", b"/", b"", libc::MS_REC | libc::MS_PRIVATE, b"")
        .map_err(fail("make / private"))?;
    // A directory that does not exist yet is made; one that does, or a path where none can be
    // made, is left for the mount to answer.
    let _ = path_call(libc::SYS_mkdir, dir, 0o700);
    mount(
        b"tmpfs",
        dir,
        b"tmpfs",
        nodev_nosuid_noexec,
        b"size=64k,mode=0555",
    )
    .map_err(fail("mount the empty root"))?;
    let at = |name: &str| {
        let mut p = dir.to_vec();
        p.push(b'/');
        p.extend_from_slice(name.as_bytes());
        p
    };
    for d in ["proc", "view", "file"] {
        path_call(libc::SYS_mkdir, &at(d), 0o555).map_err(fail("mkdir"))?;
    }
    mount(b"proc", &at("proc"), b"proc", nodev_nosuid_noexec, b"").map_err(fail("mount proc"))?;
    for (i, c) in copies.iter().enumerate() {
        let raw = std::os::fd::AsRawFd::as_raw_fd(&c.fd);
        match &c.file {
            None => {
                let place = at(&format!("view/{i}"));
                path_call(libc::SYS_mkdir, &place, 0o555).map_err(fail("mkdir"))?;
                move_mount(raw, -100, &place).map_err(fail("move_mount"))?;
            }
            Some(name) => {
                let d = at(&format!("file/{i}"));
                path_call(libc::SYS_mkdir, &d, 0o555).map_err(fail("mkdir"))?;
                let mut f = d.clone();
                f.push(b'/');
                f.extend_from_slice(name);
                let fd = sys::openat2(
                    -100,
                    &f,
                    (libc::O_CREAT | libc::O_EXCL | libc::O_WRONLY | libc::O_CLOEXEC) as u64,
                    0o444,
                    0,
                )
                .map_err(fail("make a one-file place"))?;
                let _ = sys::close(fd);
                move_mount(raw, -100, &f).map_err(fail("move_mount"))?;
            }
        }
    }
    path_call(libc::SYS_chdir, dir, 0).map_err(fail("chdir"))?;
    pivot_root().map_err(fail("pivot_root"))?;
    path_call(libc::SYS_umount2, b".", libc::MNT_DETACH as u64)
        .map_err(fail("detach the old root"))?;
    path_call(libc::SYS_chdir, b"/", 0).map_err(fail("chdir"))?;
    Ok(())
}

#[allow(unsafe_code)]
fn pivot_root() -> SysResult<()> {
    let dot = c".";
    // SAFETY: both paths are the same NUL-terminated string, borrowed for the call.
    unsafe {
        call(
            libc::SYS_pivot_root,
            args(&[dot.as_ptr() as u64, dot.as_ptr() as u64]),
        )
    }
    .map(drop)
}

/// Step 7: the scratch tmpfs; the mount namespace's descriptor for the maker; `/proc` and then
/// `/` read-only.
pub fn scratch_and_seal() -> Result<OwnedFd, Error> {
    path_call(libc::SYS_mkdir, b"/scratch", 0o700).map_err(fail("mkdir /scratch"))?;
    mount(
        b"tmpfs",
        b"/scratch",
        b"tmpfs",
        libc::MS_NODEV | libc::MS_NOSUID,
        b"mode=1777",
    )
    .map_err(fail("mount /scratch"))?;
    let ns = sys::openat2(
        -100,
        b"/proc/self/ns/mnt",
        (libc::O_RDONLY | libc::O_CLOEXEC) as u64,
        0,
        0,
    )
    .map_err(fail("open the mount namespace"))?;
    #[allow(unsafe_code)]
    // SAFETY: the call answered a new descriptor that nothing else owns.
    let ns = unsafe { OwnedFd::from_raw_fd(ns) };
    let ro = MountAttr {
        set: attr::RDONLY,
        ..MountAttr::default()
    };
    mount_setattr(-100, b"/proc", 0, ro).map_err(fail("seal /proc"))?;
    mount_setattr(-100, b"/", 0, ro).map_err(fail("seal /"))?;
    Ok(ns)
}

/// Step 8: the identity, by one column of the plan.
pub fn identity(p: &IdentityPlan, userns: Option<i32>) -> Result<(), Error> {
    if super::start::threads() != 1 {
        return Err(start("the identity changes with one thread"));
    }
    set_rlimit(sys::RLIMIT_NICE, plan::NICE_LIMIT, plan::NICE_LIMIT)
        .map_err(fail("RLIMIT_NICE"))?;
    if let Some(fd) = userns {
        plain(
            libc::SYS_setns,
            args(&[fd as u64, libc::CLONE_NEWUSER as u64]),
        )
        .map_err(fail("setns"))?;
    }
    for &cap in &p.drop_bounding {
        match sys::prctl(libc::PR_CAPBSET_DROP, u64::from(cap), 0) {
            Ok(_) => {}
            Err(e) if e == Errno::EINVAL => {}
            Err(e) => return Err(sys_error("PR_CAPBSET_DROP", e.0)),
        }
    }
    setgroups(&p.groups).map_err(fail("setgroups"))?;
    if p.keep_caps {
        sys::prctl(libc::PR_SET_KEEPCAPS, 1, 0).map_err(fail("PR_SET_KEEPCAPS"))?;
    }
    let (g, u) = (u64::from(p.gid), u64::from(p.uid));
    plain(libc::SYS_setresgid, args(&[g, g, g])).map_err(fail("setresgid"))?;
    plain(libc::SYS_setresuid, args(&[u, u, u])).map_err(fail("setresuid"))?;
    capset(p.effective, p.permitted, 0).map_err(fail("capset"))?;
    if p.check_empty && capget().map_err(fail("capget"))? != (0, 0, 0) {
        return Err(start("a capability is left after the change of identity"));
    }
    if p.dumpable {
        set_rlimit(sys::RLIMIT_CORE, 0, 0).map_err(fail("RLIMIT_CORE"))?;
        sys::prctl(libc::PR_SET_DUMPABLE, 1, 0).map_err(fail("PR_SET_DUMPABLE"))?;
    }
    sys::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0).map_err(fail("PR_SET_NO_NEW_PRIVS"))?;
    Ok(())
}

/// `prlimit64` of the sentry itself.
#[allow(unsafe_code)]
pub fn set_rlimit(resource: u32, soft: u64, hard: u64) -> SysResult<()> {
    let new = [soft, hard];
    // SAFETY: the new limit is two words on this stack, borrowed for the call.
    unsafe {
        call(
            libc::SYS_prlimit64,
            args(&[0, u64::from(resource), new.as_ptr() as u64, 0]),
        )
    }
    .map(drop)
}

/// `prlimit64` read of the sentry itself.
#[allow(unsafe_code)]
pub fn get_rlimit(resource: u32) -> SysResult<(u64, u64)> {
    let mut old = [0u64; 2];
    // SAFETY: the old limit is written into two words on this stack, borrowed mutably.
    unsafe {
        call(
            libc::SYS_prlimit64,
            args(&[0, u64::from(resource), 0, old.as_mut_ptr() as u64]),
        )
    }?;
    Ok((old[0], old[1]))
}

/// Step 9: the UID a launcher's connections carry.
pub fn launcher_uid(userns: bool, own: u32) -> Result<u32, Error> {
    let map = sys::read_file(-100, b"/proc/self/uid_map", 4096).unwrap_or_default();
    let overflow = sys::read_file(-100, b"/proc/sys/kernel/overflowuid", 64)
        .ok()
        .and_then(|t| String::from_utf8_lossy(&t).trim().parse().ok())
        .unwrap_or(65_534);
    plan::launcher_uid(userns, &String::from_utf8_lossy(&map), overflow, own).map_err(start)
}

/// `struct landlock_ruleset_attr` of ABI 6.
#[repr(C)]
struct RulesetAttr {
    handled_access_fs: u64,
    handled_access_net: u64,
    scoped: u64,
}

/// `struct landlock_path_beneath_attr`, packed.
#[repr(C, packed)]
struct PathBeneath {
    allowed_access: u64,
    parent_fd: i32,
}

/// One rule: a descriptor and what is beneath it.
#[derive(Debug)]
pub struct Rule {
    pub fd: i32,
    pub beneath: Beneath,
}

/// Step 10: Landlock. ABI 6 or later is required; the domain scopes abstract sockets and
/// signals, handles no network right and the device rights; the file rules add every rule.
#[allow(unsafe_code)]
pub fn landlock(file_rules: bool, rules: &[Rule]) -> Result<(), Error> {
    // SAFETY: a version query passes no structure.
    let abi = unsafe { call(444, args(&[0, 0, 1])) }.map_err(fail("landlock ABI"))?;
    if (abi as i32) < plan::landlock::ABI {
        return Err(start(format!("Landlock ABI {abi} is below 6")));
    }
    let attr = RulesetAttr {
        handled_access_fs: plan::handled_fs(file_rules),
        handled_access_net: 0,
        scoped: plan::landlock::SCOPES,
    };
    // SAFETY: the attribute is a live structure of the size passed, borrowed for the call.
    let ruleset = unsafe {
        call(
            444,
            args(&[
                &attr as *const RulesetAttr as u64,
                std::mem::size_of::<RulesetAttr>() as u64,
                0,
            ]),
        )
    }
    .map_err(fail("landlock_create_ruleset"))? as i32;
    if file_rules {
        for r in rules {
            let pb = PathBeneath {
                allowed_access: r.beneath.rights(),
                parent_fd: r.fd,
            };
            // SAFETY: the rule is a live packed structure borrowed for the call.
            unsafe {
                call(
                    445,
                    args(&[ruleset as u64, 1, &pb as *const PathBeneath as u64, 0]),
                )
            }
            .map_err(fail("landlock_add_rule"))?;
        }
    }
    let r = plain(446, args(&[ruleset as u64, 0])).map_err(fail("landlock_restrict_self"));
    let _ = sys::close(ruleset);
    r.map(drop)
}

/// Opens a path of the confined root `O_PATH | O_NOFOLLOW` for a rule, kept for the sentry's
/// life (a Landlock rule holds an inode). `ENOENT` gets no rule.
pub fn rule_fd(path: &[u8]) -> Result<Option<(i32, bool)>, Error> {
    rule_fd_with(path, libc::O_NOFOLLOW)
}

/// [`rule_fd`] of a link's target: `/proc/self` names the sentry's own process directory, and a
/// rule of directory rights on the link itself is refused (`EINVAL`).
pub fn rule_fd_followed(path: &[u8]) -> Result<Option<(i32, bool)>, Error> {
    rule_fd_with(path, 0)
}

fn rule_fd_with(path: &[u8], nofollow: i32) -> Result<Option<(i32, bool)>, Error> {
    match sys::openat2(
        -100,
        path,
        (libc::O_PATH | nofollow | libc::O_CLOEXEC) as u64,
        0,
        0,
    ) {
        Ok(fd) => {
            let dir = sys::fstat(fd).is_ok_and(|s| s.st_mode & libc::S_IFMT == libc::S_IFDIR);
            Ok(Some((fd, dir)))
        }
        Err(e) if e == Errno::ENOENT => Ok(None),
        Err(e) => Err(sys_error("open a rule's path", e.0)),
    }
}

/// A `CString` of bytes for the C library's own calls.
pub fn c(bytes: &[u8]) -> Result<CString, Error> {
    CString::new(bytes).map_err(|_| start("a path holds a NUL"))
}
