//! The broker: the sentry's own maker, a process outside the sentry's confinement that makes
//! what the sentry may not: network namespaces and their helpers, each tenant tmpfs (its mount,
//! its unmount and its reconfigure by name), each copy of a mount of a tenant's view, and each
//! change of a mount's read-only and noexec attributes, with the floor it never clears. It stays
//! in the guest's first user namespace.
//!
//! A **helper** is a fork of the broker that joins the sentry's user namespace (when there is
//! one), unshares a network namespace, brings `lo` up, drops every capability, installs its own
//! filter and answers ready; then it makes sockets of its namespace on request, allocating
//! nothing (its filter holds no memory call).

use std::collections::BTreeMap;
use std::ffi::CString;
use std::io::{IoSlice, IoSliceMut};
use std::mem::MaybeUninit;
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, OwnedFd};

use agentrun_sentry_kernel::platform::{Errno, SysResult};
use rustix::net::{
    RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, SendAncillaryBuffer,
    SendAncillaryMessage, SendFlags,
};

use super::host::{capset, setgroups};
use super::sys::{self, args, call, cpath, plain};
use crate::maker::{
    ALWAYS_SET, MAKE, MAX_HELPERS, MAX_MESSAGE, MAX_SENT_FDS, MountRequest, RECEIVE_FDS, TmpfsOp,
    TmpfsRequest, helper_makes, read_socket_request, status, tmpfs_options,
};
use crate::plan::{BROKER_CAPS, SENTRY_ID};

const STATX_MNT_ID_UNIQUE: u32 = 0x4000;
const STATX_ATTR_MOUNT_ROOT: u64 = 0x2000;
/// `fsopen`, `fsmount` and `fspick` flags; `fsconfig` commands; `move_mount` and `umount2`
/// flags; the ID-map attribute of `mount_setattr`.
const FSOPEN_CLOEXEC: u64 = 1;
const FSMOUNT_CLOEXEC: u64 = 1;
const FSPICK_FLAGS: u64 = 0x1 | 0x2 | 0x4;
const FSCONFIG_SET_FLAG: u64 = 0;
const FSCONFIG_SET_STRING: u64 = 1;
const FSCONFIG_CMD_CREATE: u64 = 6;
const FSCONFIG_CMD_RECONFIGURE: u64 = 7;
const MOVE_MOUNT_F_EMPTY_PATH: u64 = 0x4;
const UMOUNT_DETACH_NOFOLLOW: u64 = 0x2 | 0x8;
const MOUNT_ATTR_IDMAP: u64 = 0x10_0000;
/// The network namespace helpers' `SIOCGIFFLAGS`, `SIOCSIFFLAGS` and `IFF_UP`.
const SIOCGIFFLAGS: u64 = 0x8913;
const SIOCSIFFLAGS: u64 = 0x8914;
const IFF_UP: u16 = 0x1;

/// Starts the broker: a `SOCK_SEQPACKET` pair, a fork that re-executes the sentry's own binary as
/// `agentrun-sentry --netns-broker 3` (with `--userns-fd 4`), every higher descriptor closed. It
/// makes at most `network_namespaces` at once. Answers the sentry's end of the channel.
#[allow(unsafe_code)]
pub fn start_broker(userns: Option<i32>, network_namespaces: u32) -> SysResult<i32> {
    let mut pair = [-1i32; 2];
    // SAFETY: the call writes two descriptors into `pair`, borrowed mutably for the call.
    unsafe {
        call(
            libc::SYS_socketpair,
            args(&[
                libc::AF_UNIX as u64,
                (libc::SOCK_SEQPACKET | libc::SOCK_CLOEXEC) as u64,
                0,
                pair.as_mut_ptr() as u64,
            ]),
        )
    }?;
    let exe = c"/proc/self/exe";
    let mut words: Vec<CString> = vec![
        c"agentrun-sentry".to_owned(),
        c"--netns-broker".to_owned(),
        c"3".to_owned(),
        c"--network-namespaces-max".to_owned(),
        CString::new(network_namespaces.to_string()).map_err(|_| Errno::EINVAL)?,
    ];
    if userns.is_some() {
        words.push(c"--userns-fd".to_owned());
        words.push(c"4".to_owned());
    }
    let mut argv: Vec<*const libc::c_char> = words.iter().map(|w| w.as_ptr()).collect();
    argv.push(std::ptr::null());
    let envp: [*const libc::c_char; 1] = [std::ptr::null()];
    // SAFETY: the start has one thread, so the child's copy holds no lock another thread held; the
    // child makes only calls that allocate nothing before its exec.
    let pid = unsafe { libc::fork() };
    if pid < 0 {
        return Err(sys::errno());
    }
    if pid == 0 {
        let ch = sys::fcntl(pair[1], libc::F_DUPFD, 10).unwrap_or(u64::MAX) as i32;
        let ns = userns.map(|u| sys::fcntl(u, libc::F_DUPFD, 10).unwrap_or(u64::MAX) as i32);
        let _ = plain(libc::SYS_dup2, args(&[ch as u64, 3]));
        let mut first_closed = 4u64;
        if let Some(n) = ns {
            let _ = plain(libc::SYS_dup2, args(&[n as u64, 4]));
            first_closed = 5;
        }
        let _ = plain(436, args(&[first_closed, u64::from(u32::MAX), 0]));
        // SAFETY: the path, the argument list and the empty environment are NUL-terminated and
        // live until the exec, which replaces the process or answers.
        unsafe {
            libc::execve(exe.as_ptr(), argv.as_ptr(), envp.as_ptr());
        }
        super::waiter::exit(127);
    }
    let _ = sys::close(pair[1]);
    Ok(pair[0])
}

/// The broker's identity: as root, `CAP_SYS_ADMIN`, `CAP_NET_ADMIN` and `CAP_SYS_CHROOT` in the
/// bounding, effective and permitted sets, no group, user and group 65533; not root, nothing.
fn confine(userns: bool, makes_namespaces: bool) -> SysResult<()> {
    let root = plain(libc::SYS_geteuid, [0; 6])? == 0;
    if root {
        for cap in 0..64u64 {
            if BROKER_CAPS & (1 << cap) == 0 {
                match sys::prctl(libc::PR_CAPBSET_DROP, cap, 0) {
                    Ok(_) => {}
                    Err(e) if e == Errno::EINVAL => {}
                    Err(e) => return Err(e),
                }
            }
        }
        setgroups(&[])?;
        sys::prctl(libc::PR_SET_KEEPCAPS, 1, 0)?;
        let id = u64::from(SENTRY_ID);
        plain(libc::SYS_setresgid, args(&[id, id, id]))?;
        plain(libc::SYS_setresuid, args(&[id, id, id]))?;
        capset(BROKER_CAPS, BROKER_CAPS, 0)?;
    }
    sys::prctl(libc::PR_SET_DUMPABLE, 0, 0)?;
    sys::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL as u64, 0)?;
    statx(-100, b"/", libc::AT_SYMLINK_NOFOLLOW as u32, 0x7ff)?;
    let program =
        crate::filter::plain::broker(userns, makes_namespaces).map_err(|_| Errno::E2BIG)?;
    super::seccomp::install(&program, super::seccomp::TSYNC)
}

/// The broker's loop, until its channel ends; answers its status. At most `network_namespaces`
/// helpers live at once: a sentry that was taken over gets no more of it than its start said.
pub fn run(channel: i32, userns: Option<i32>, network_namespaces: usize) -> i32 {
    let most = network_namespaces.min(MAX_HELPERS);
    let confined = confine(userns.is_some(), most > 0);
    #[allow(unsafe_code)]
    // SAFETY: descriptor 3 is the channel the sentry gave the broker alone.
    let channel = unsafe { OwnedFd::from_raw_fd(channel) };
    // The sentry waits for this word before it runs a program.
    let word = status(confined.err().map_or(0, |e| e.0));
    if send(channel.as_fd(), &word, &[]).is_err() || confined.is_err() {
        return 1;
    }
    let mut floors: BTreeMap<u64, Floor> = BTreeMap::new();
    let mut helpers = 0usize;
    let mut buf = vec![0u8; MAX_MESSAGE];
    loop {
        // 1. A request.
        let received = receive(channel.as_fd(), &mut buf);
        // 2. The helpers that ended before it came.
        helpers = helpers.saturating_sub(reap());
        let (n, fds) = match received {
            Ok((0, _)) => return 0,
            Ok(r) => r,
            // The broker's table had no number for a descriptor of the request.
            Err(e) if e == Errno::EMFILE => {
                if send(channel.as_fd(), &status(e.0), &[]).is_err() {
                    return 0;
                }
                continue;
            }
            Err(_) => return 0,
        };
        let msg = &buf[..n];
        let answer = if msg == MAKE {
            // 3. A helper, while fewer than the most live.
            drop(fds);
            if helpers >= most {
                Err(Errno::ENOSPC)
            } else {
                let made = start_helper(channel.as_raw_fd(), userns);
                if made.is_ok() {
                    helpers += 1;
                }
                made.map(Some)
            }
        } else if let Some(r) = MountRequest::decode(msg) {
            serve_mount(&r, fds, &mut floors)
        } else if let Some(r) = TmpfsRequest::decode(msg) {
            serve_tmpfs(&r, fds, &mut floors, userns)
        } else {
            Err(Errno::EINVAL)
        };
        let (errno, answer) = match answer {
            Ok(fd) => (0, fd),
            Err(e) => (e.0, None),
        };
        let beside: Vec<BorrowedFd<'_>> = answer.iter().map(AsFd::as_fd).collect();
        if send(channel.as_fd(), &status(errno), &beside).is_err() {
            return 0;
        }
    }
}

/// Reaps every ended child without waiting; answers how many.
fn reap() -> usize {
    let mut n = 0;
    loop {
        // `wait4(-1, NULL, WNOHANG, NULL)`: no pointer is passed.
        match plain(
            libc::SYS_wait4,
            args(&[u64::MAX, 0, libc::WNOHANG as u64, 0]),
        ) {
            Ok(pid) if pid > 0 => n += 1,
            _ => return n,
        }
    }
}

/// Starts a helper: a `SOCK_SEQPACKET` pair and a fork. The child closes the broker's channel
/// and the sentry's end, sets the parent-death signal, joins the sentry's user namespace (with
/// one), unshares a network namespace, brings `lo` up, drops every capability, installs its
/// filter and answers ready (or the errno of the step that failed, and ends). Answers the
/// sentry's end.
#[allow(unsafe_code)]
fn start_helper(broker_channel: i32, userns: Option<i32>) -> SysResult<OwnedFd> {
    let program = crate::filter::plain::helper().map_err(|_| Errno::E2BIG)?;
    let mut pair = [-1i32; 2];
    // SAFETY: the call writes two descriptors into `pair`, borrowed mutably for the call.
    unsafe {
        call(
            libc::SYS_socketpair,
            args(&[
                libc::AF_UNIX as u64,
                (libc::SOCK_SEQPACKET | libc::SOCK_CLOEXEC) as u64,
                0,
                pair.as_mut_ptr() as u64,
            ]),
        )
    }?;
    // SAFETY: the call answered two new descriptors that nothing else owns.
    let (sentry_end, helper_end) =
        unsafe { (OwnedFd::from_raw_fd(pair[0]), OwnedFd::from_raw_fd(pair[1])) };
    // SAFETY: the broker has one thread, so the child's copy holds no lock another thread held.
    let pid = unsafe { libc::fork() };
    if pid < 0 {
        return Err(sys::errno());
    }
    if pid == 0 {
        let _ = sys::close(broker_channel);
        drop(sentry_end);
        let ready = helper_setup(userns, &program);
        let answer = status(ready.err().map_or(0, |e| e.0));
        if send(helper_end.as_fd(), &answer, &[]).is_err() || ready.is_err() {
            super::waiter::exit(1);
        }
        helper_loop(helper_end.as_fd());
    }
    drop(helper_end);
    Ok(sentry_end)
}

/// A helper's steps before it answers ready.
fn helper_setup(userns: Option<i32>, program: &[crate::filter::bpf::Insn]) -> SysResult<()> {
    sys::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL as u64, 0)?;
    if let Some(ns) = userns {
        plain(
            libc::SYS_setns,
            args(&[ns as u64, libc::CLONE_NEWUSER as u64]),
        )?;
        let _ = sys::close(ns);
    }
    plain(libc::SYS_unshare, args(&[libc::CLONE_NEWNET as u64]))?;
    lo_up()?;
    capset(0, 0, 0)?;
    super::seccomp::install(program, 0)
}

/// Brings the namespace's `lo` up: its flags read and written with `IFF_UP` through an IPv4
/// datagram socket.
#[allow(unsafe_code)]
fn lo_up() -> SysResult<()> {
    let s = plain(
        libc::SYS_socket,
        args(&[
            libc::AF_INET as u64,
            (libc::SOCK_DGRAM | libc::SOCK_CLOEXEC) as u64,
            0,
        ]),
    )? as i32;
    // `struct ifreq`: the name, then the flags at 16.
    let mut req = [0u8; 40];
    req[..2].copy_from_slice(b"lo");
    // SAFETY: the request is a 40-byte `ifreq` on this stack, borrowed mutably for each call.
    let r = unsafe {
        call(
            libc::SYS_ioctl,
            args(&[s as u64, SIOCGIFFLAGS, req.as_mut_ptr() as u64]),
        )
    }
    .and_then(|_| {
        let flags = u16::from_ne_bytes([req[16], req[17]]) | IFF_UP;
        req[16..18].copy_from_slice(&flags.to_ne_bytes());
        // SAFETY: as above.
        unsafe {
            call(
                libc::SYS_ioctl,
                args(&[s as u64, SIOCSIFFLAGS, req.as_mut_ptr() as u64]),
            )
        }
    });
    let _ = sys::close(s);
    r.map(drop)
}

/// A helper's loop: each socket request is answered with a socket of the namespace,
/// close-on-exec and non-blocking, or a status; another kind `EAFNOSUPPORT`, another message
/// `EINVAL`. The channel's end ends the helper. Nothing here allocates.
fn helper_loop(channel: BorrowedFd<'_>) -> ! {
    let mut buf = [0u8; 64];
    loop {
        let n = match receive_plain(channel, &mut buf) {
            Ok(0) | Err(_) => super::waiter::exit(0),
            Ok(n) => n,
        };
        let made = match read_socket_request(&buf[..n]) {
            Some((f, t, p)) if helper_makes(f, t, p) => {
                let ty = (t as u32 & !crate::filter::blocks::SOCK_FLAGS) as u64;
                plain(
                    libc::SYS_socket,
                    args(&[
                        f as u64,
                        ty | (libc::SOCK_NONBLOCK | libc::SOCK_CLOEXEC) as u64,
                        p as u64,
                    ]),
                )
                .map(|fd| fd as i32)
            }
            Some(_) => Err(Errno::EAFNOSUPPORT),
            None => Err(Errno::EINVAL),
        };
        let sent = match made {
            Ok(fd) => {
                #[allow(unsafe_code)]
                // SAFETY: the call answered a new descriptor that nothing else owns.
                let owned = unsafe { OwnedFd::from_raw_fd(fd) };
                send(channel, &status(0), &[owned.as_fd()])
            }
            Err(e) => send(channel, &status(e.0), &[]),
        };
        if sent.is_err() {
            super::waiter::exit(0);
        }
    }
}

/// How the broker knows a mount: it met it in a request, or it made it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Known {
    Met,
    Copy,
    Tmpfs,
}

/// How the broker knows a mount, and the attributes it never clears.
#[derive(Clone, Copy, Debug)]
struct Floor {
    floor: u32,
    known: Known,
}

fn statx(dir: i32, path: &[u8], flags: u32, mask: u32) -> SysResult<[u8; 256]> {
    let c = cpath(path)?;
    let mut out = [0u8; 256];
    #[allow(unsafe_code)]
    // SAFETY: the path is a NUL-terminated string and the call writes 256 bytes at `out`, both
    // borrowed for the call.
    unsafe {
        call(
            libc::SYS_statx,
            args(&[
                dir as i64 as u64,
                c.as_ptr() as u64,
                u64::from(flags),
                u64::from(mask),
                out.as_mut_ptr() as u64,
            ]),
        )
    }?;
    Ok(out)
}

fn word(b: &[u8; 256], at: usize) -> u64 {
    u64::from_ne_bytes([
        b[at],
        b[at + 1],
        b[at + 2],
        b[at + 3],
        b[at + 4],
        b[at + 5],
        b[at + 6],
        b[at + 7],
    ])
}

/// The unique mount ID of the mount a path below `dir` lies on, and whether the path is the root
/// of a mount (`None` from a kernel that does not say); `EOPNOTSUPP` from a kernel that answers
/// no unique ID.
fn mount_of(dir: i32, path: &[u8], flags: u32) -> SysResult<(u64, Option<bool>)> {
    let b = statx(dir, path, flags, STATX_MNT_ID_UNIQUE)?;
    let mask = u32::from_ne_bytes([b[0], b[1], b[2], b[3]]);
    if mask & STATX_MNT_ID_UNIQUE == 0 {
        return Err(Errno::EOPNOTSUPP);
    }
    let attrs = word(&b, 8);
    let attrs_mask = word(&b, 56);
    let root =
        (attrs_mask & STATX_ATTR_MOUNT_ROOT != 0).then_some(attrs & STATX_ATTR_MOUNT_ROOT != 0);
    Ok((word(&b, 144), root))
}

/// [`mount_of`] a descriptor.
fn unique_id(fd: i32) -> SysResult<(u64, Option<bool>)> {
    mount_of(fd, b"", libc::AT_EMPTY_PATH as u32)
}

/// The floor of a mount the broker met first: the read-only and noexec flags it holds now.
fn met_floor(fd: i32) -> SysResult<u32> {
    let s = sys::fstatfs(fd)?;
    let f = s.f_flags as u64;
    Ok((if f & 1 != 0 { 0x1 } else { 0 }) | (if f & 8 != 0 { 0x8 } else { 0 }))
}

fn serve_mount(
    r: &MountRequest,
    fds: Vec<OwnedFd>,
    floors: &mut BTreeMap<u64, Floor>,
) -> SysResult<Option<OwnedFd>> {
    if fds.len() != r.descriptors() {
        return Err(Errno::EINVAL);
    }
    let mut fds = fds.into_iter();
    let ns = fds.next().ok_or(Errno::EINVAL)?;
    plain(
        libc::SYS_setns,
        args(&[ns.as_raw_fd() as u64, libc::CLONE_NEWNS as u64]),
    )?;
    drop(ns);
    let first = fds.next().ok_or(Errno::EINVAL)?;
    let (id, _) = unique_id(first.as_raw_fd())?;
    let floor = match floors.get(&id) {
        Some(f) => f.floor,
        None => {
            let f = met_floor(first.as_raw_fd())?;
            floors.insert(
                id,
                Floor {
                    floor: f,
                    known: Known::Met,
                },
            );
            f
        }
    };
    if r.clear & floor != 0 {
        return Err(Errno::EPERM);
    }
    let set = u64::from(r.set | ALWAYS_SET);
    let clear = u64::from(r.clear);
    if !r.copy {
        setattr(first.as_raw_fd(), set, clear, 0)?;
        return Ok(None);
    }
    let point = fds.next().ok_or(Errno::EINVAL)?;
    let (point_mount, point_root) = unique_id(point.as_raw_fd())?;
    let scratch = {
        let b = statx(
            -100,
            b"/scratch",
            libc::AT_SYMLINK_NOFOLLOW as u32,
            STATX_MNT_ID_UNIQUE,
        )?;
        word(&b, 144)
    };
    let point_root = point_root.ok_or(Errno::EOPNOTSUPP)?;
    if point_mount != scratch || point_root {
        return Err(Errno::EPERM);
    }
    let empty = c"";
    #[allow(unsafe_code)]
    // SAFETY: the empty path is a NUL-terminated string borrowed for the call.
    let copy = unsafe {
        call(
            428,
            args(&[
                first.as_raw_fd() as u64,
                empty.as_ptr() as u64,
                1 | libc::O_CLOEXEC as u64 | libc::AT_EMPTY_PATH as u64,
            ]),
        )
    }?;
    #[allow(unsafe_code)]
    // SAFETY: the call answered a new descriptor that nothing else owns.
    let copy = unsafe { OwnedFd::from_raw_fd(copy as i32) };
    setattr(copy.as_raw_fd(), set, clear, 1 << 18)?;
    let (copy_id, _) = unique_id(copy.as_raw_fd())?;
    #[allow(unsafe_code)]
    // SAFETY: both paths are the same empty NUL-terminated string, borrowed for the call.
    unsafe {
        call(
            429,
            args(&[
                copy.as_raw_fd() as u64,
                empty.as_ptr() as u64,
                point.as_raw_fd() as u64,
                empty.as_ptr() as u64,
                0x44,
            ]),
        )
    }?;
    floors.insert(
        copy_id,
        Floor {
            floor,
            known: Known::Copy,
        },
    );
    Ok(Some(copy))
}

/// A tmpfs request: one descriptor, the sentry's mount namespace, which the broker joins; then
/// the mount at `/scratch/<name>`, its unmount or its reconfigure.
fn serve_tmpfs(
    r: &TmpfsRequest,
    fds: Vec<OwnedFd>,
    floors: &mut BTreeMap<u64, Floor>,
    userns: Option<i32>,
) -> SysResult<Option<OwnedFd>> {
    if fds.len() != 1 {
        return Err(Errno::EINVAL);
    }
    for ns in fds {
        plain(
            libc::SYS_setns,
            args(&[ns.as_raw_fd() as u64, libc::CLONE_NEWNS as u64]),
        )?;
    }
    let mut path = b"/scratch/".to_vec();
    path.extend_from_slice(r.name.as_bytes());
    match r.op {
        TmpfsOp::Mount => mount_tmpfs(r, &path, floors, userns).map(Some),
        TmpfsOp::Unmount => {
            let id = made_root(&path, floors, &[Known::Tmpfs, Known::Copy])?;
            let c = cpath(&path)?;
            #[allow(unsafe_code)]
            // SAFETY: the path is a NUL-terminated string borrowed for the call.
            unsafe {
                call(
                    libc::SYS_umount2,
                    args(&[c.as_ptr() as u64, UMOUNT_DETACH_NOFOLLOW]),
                )
            }?;
            floors.remove(&id);
            Ok(None)
        }
        TmpfsOp::Reconfigure => {
            made_root(&path, floors, &[Known::Tmpfs])?;
            let c = cpath(&path)?;
            #[allow(unsafe_code)]
            // SAFETY: the path is a NUL-terminated string borrowed for the call.
            let fs = unsafe {
                call(
                    433,
                    args(&[
                        libc::AT_FDCWD as i64 as u64,
                        c.as_ptr() as u64,
                        FSPICK_FLAGS,
                    ]),
                )
            }?;
            #[allow(unsafe_code)]
            // SAFETY: the call answered a new descriptor that nothing else owns.
            let fs = unsafe { OwnedFd::from_raw_fd(fs as i32) };
            configure(fs.as_raw_fd(), &r.options)?;
            fsconfig(fs.as_raw_fd(), FSCONFIG_CMD_RECONFIGURE, None, None).map(|_| None)
        }
    }
}

/// A tenant tmpfs: `fsopen`, each option, create, `fsmount` with `nosuid`, `nodev` and the asked
/// attributes, the user namespace's ID mapping, then the move onto its path; recorded with an
/// empty floor before the move, so no failure leaves a mount the broker does not know. Answers
/// the mount's root.
#[allow(unsafe_code)]
fn mount_tmpfs(
    r: &TmpfsRequest,
    path: &[u8],
    floors: &mut BTreeMap<u64, Floor>,
    userns: Option<i32>,
) -> SysResult<OwnedFd> {
    let name = c"tmpfs";
    // SAFETY: the name is a NUL-terminated string borrowed for the call.
    let fs = unsafe { call(430, args(&[name.as_ptr() as u64, FSOPEN_CLOEXEC])) }?;
    // SAFETY: the call answered a new descriptor that nothing else owns.
    let fs = unsafe { OwnedFd::from_raw_fd(fs as i32) };
    configure(fs.as_raw_fd(), &r.options)?;
    fsconfig(fs.as_raw_fd(), FSCONFIG_CMD_CREATE, None, None)?;
    let attrs = u64::from(r.attrs | ALWAYS_SET);
    let mnt = plain(432, args(&[fs.as_raw_fd() as u64, FSMOUNT_CLOEXEC, attrs]))?;
    // SAFETY: the call answered a new descriptor that nothing else owns.
    let mnt = unsafe { OwnedFd::from_raw_fd(mnt as i32) };
    drop(fs);
    if let Some(ns) = userns {
        setattr_with(mnt.as_raw_fd(), MOUNT_ATTR_IDMAP, 0, 0, ns as u64)?;
    }
    let (id, _) = unique_id(mnt.as_raw_fd())?;
    let to = cpath(path)?;
    let empty = c"";
    // SAFETY: both paths are NUL-terminated strings borrowed for the call.
    unsafe {
        call(
            429,
            args(&[
                mnt.as_raw_fd() as u64,
                empty.as_ptr() as u64,
                libc::AT_FDCWD as i64 as u64,
                to.as_ptr() as u64,
                MOVE_MOUNT_F_EMPTY_PATH,
            ]),
        )
    }?;
    floors.insert(
        id,
        Floor {
            floor: 0,
            known: Known::Tmpfs,
        },
    );
    Ok(mnt)
}

/// The record of the mount whose root `path` is, when the broker made it as one of `kinds`; else
/// `EPERM`, also where the kernel does not say whether a path is a mount's root.
fn made_root(path: &[u8], floors: &BTreeMap<u64, Floor>, kinds: &[Known]) -> SysResult<u64> {
    let (id, root) = mount_of(-100, path, libc::AT_SYMLINK_NOFOLLOW as u32)?;
    let ours = floors.get(&id).is_some_and(|f| kinds.contains(&f.known));
    if root != Some(true) || !ours {
        return Err(Errno::EPERM);
    }
    Ok(id)
}

/// Each option of a request on a filesystem context: a value as a string, a key alone as a flag.
fn configure(fs: i32, options: &str) -> SysResult<()> {
    for (key, value) in tmpfs_options(options) {
        let cmd = if value.is_some() {
            FSCONFIG_SET_STRING
        } else {
            FSCONFIG_SET_FLAG
        };
        fsconfig(fs, cmd, Some(key), value)?;
    }
    Ok(())
}

/// `fsconfig(fs, cmd, key, value, 0)`.
fn fsconfig(fs: i32, cmd: u64, key: Option<&str>, value: Option<&str>) -> SysResult<u64> {
    let key = key.map(|k| cpath(k.as_bytes())).transpose()?;
    let value = value.map(|v| cpath(v.as_bytes())).transpose()?;
    let kp = key.as_ref().map_or(0, |k| k.as_ptr() as u64);
    let vp = value.as_ref().map_or(0, |v| v.as_ptr() as u64);
    #[allow(unsafe_code)]
    // SAFETY: the key and the value, when given, are NUL-terminated strings borrowed for the call.
    unsafe {
        call(431, args(&[fs as u64, cmd, kp, vp, 0]))
    }
}

fn setattr(fd: i32, set: u64, clear: u64, propagation: u64) -> SysResult<()> {
    setattr_with(fd, set, clear, propagation, 0)
}

/// `mount_setattr(fd, "", AT_EMPTY_PATH)` with a whole `mount_attr`: the user namespace's
/// descriptor goes with `MOUNT_ATTR_IDMAP`.
fn setattr_with(fd: i32, set: u64, clear: u64, propagation: u64, userns: u64) -> SysResult<()> {
    let attr = [set, clear, propagation, userns];
    let empty = c"";
    #[allow(unsafe_code)]
    // SAFETY: the empty path is a NUL-terminated string and the attributes a `mount_attr` of 32
    // bytes on this stack, both borrowed for the call.
    unsafe {
        call(
            442,
            args(&[
                fd as u64,
                empty.as_ptr() as u64,
                libc::AT_EMPTY_PATH as u64,
                attr.as_ptr() as u64,
                32,
            ]),
        )
    }
    .map(drop)
}

/// One message with up to 16 descriptors; extras are closed with their message. `EMFILE` for a
/// message whose descriptors did not all find a number: it is taken, and those that did are closed.
pub fn receive(fd: BorrowedFd<'_>, buf: &mut [u8]) -> SysResult<(usize, Vec<OwnedFd>)> {
    let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(RECEIVE_FDS))];
    loop {
        let mut control = RecvAncillaryBuffer::new(&mut space);
        let mut iov = [IoSliceMut::new(buf)];
        match rustix::net::recvmsg(fd, &mut iov, &mut control, RecvFlags::CMSG_CLOEXEC) {
            Ok(msg) => {
                if msg.flags.contains(rustix::net::ReturnFlags::TRUNC) {
                    return Err(Errno::EMSGSIZE);
                }
                let mut fds = Vec::new();
                for m in control.drain() {
                    if let RecvAncillaryMessage::ScmRights(rights) = m {
                        fds.extend(rights);
                    }
                }
                if msg.flags.contains(rustix::net::ReturnFlags::CTRUNC) {
                    return Err(Errno::EMFILE);
                }
                return Ok((msg.bytes, fds));
            }
            Err(rustix::io::Errno::INTR) => {}
            Err(e) => return Err(Errno(e.raw_os_error())),
        }
    }
}

/// One message with no room for descriptors (any that come close with it), allocating nothing.
fn receive_plain(fd: BorrowedFd<'_>, buf: &mut [u8]) -> SysResult<usize> {
    loop {
        let mut control = RecvAncillaryBuffer::new(&mut []);
        let mut iov = [IoSliceMut::new(buf)];
        match rustix::net::recvmsg(fd, &mut iov, &mut control, RecvFlags::CMSG_CLOEXEC) {
            Ok(msg) if msg.flags.contains(rustix::net::ReturnFlags::TRUNC) => {
                return Err(Errno::EMSGSIZE);
            }
            Ok(msg) => return Ok(msg.bytes),
            Err(rustix::io::Errno::INTR) => {}
            Err(e) => return Err(Errno(e.raw_os_error())),
        }
    }
}

/// Sends one message, with at most three descriptors beside it.
pub fn send(fd: BorrowedFd<'_>, msg: &[u8], with: &[BorrowedFd<'_>]) -> SysResult<()> {
    if with.len() > MAX_SENT_FDS {
        return Err(Errno::EINVAL);
    }
    let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(MAX_SENT_FDS))];
    let mut control = SendAncillaryBuffer::new(&mut space);
    if !with.is_empty() {
        control.push(SendAncillaryMessage::ScmRights(with));
    }
    let iov = [IoSlice::new(msg)];
    loop {
        match rustix::net::sendmsg(fd, &iov, &mut control, SendFlags::NOSIGNAL) {
            Ok(_) => return Ok(()),
            Err(rustix::io::Errno::INTR) => {}
            Err(e) => return Err(Errno(e.raw_os_error())),
        }
    }
}

#[cfg(test)]
#[path = "broker.test.rs"]
mod tests;
