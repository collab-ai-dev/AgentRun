//! The few calls no safe wrapper of the workspace offers: a signal of any number, the signal mask
//! and `sigwait`, `fork` and `_exit` for the runtime's one-thread children, and `mount_setattr`
//! with a mapping of IDs. Each is a thin wrapper with its safety argument.

use std::io;

/// Sends `signal` (1 to 64) to `pid`.
#[allow(unsafe_code)]
pub fn kill(pid: i32, signal: i32) -> io::Result<()> {
    // SAFETY: `kill` takes two integers and touches no memory of the caller.
    let rc = unsafe { libc::kill(pid, signal) };
    if rc == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// A set of signals.
fn set_of(signals: &[i32]) -> io::Result<libc::sigset_t> {
    let mut set = std::mem::MaybeUninit::<libc::sigset_t>::uninit();
    #[allow(unsafe_code)]
    // SAFETY: `sigemptyset` initializes the set it is given, which lives on this stack frame.
    let rc = unsafe { libc::sigemptyset(set.as_mut_ptr()) };
    if rc != 0 {
        return Err(io::Error::last_os_error());
    }
    #[allow(unsafe_code)]
    // SAFETY: `sigemptyset` returned 0, so the set is initialized.
    let mut set = unsafe { set.assume_init() };
    for s in signals {
        // A signal the C library keeps for itself is refused and left out.
        #[allow(unsafe_code)]
        // SAFETY: `set` is an initialized set owned by this frame.
        let _ = unsafe { libc::sigaddset(&mut set, *s) };
    }
    Ok(set)
}

/// Every signal a process can block: 1 to 64 but `SIGKILL` and `SIGSTOP` (and, on other
/// systems, those past the last).
pub fn all_blockable() -> Vec<i32> {
    #[cfg(any(target_os = "linux", target_os = "android"))]
    let last = 64;
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    let last = 31;
    (1..=last)
        .filter(|s| *s != libc::SIGKILL && *s != libc::SIGSTOP)
        .collect()
}

/// Blocks `signals` in the calling thread; threads it starts later inherit the mask.
#[allow(unsafe_code)]
pub fn block(signals: &[i32]) -> io::Result<()> {
    let set = set_of(signals)?;
    // SAFETY: `set` is initialized; the old mask is not asked.
    let rc = unsafe { libc::pthread_sigmask(libc::SIG_BLOCK, &set, std::ptr::null_mut()) };
    if rc == 0 {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(rc))
    }
}

/// Waits for one of `signals`, which the caller blocked, and answers it.
#[allow(unsafe_code)]
pub fn wait(signals: &[i32]) -> io::Result<i32> {
    let set = set_of(signals)?;
    let mut got: libc::c_int = 0;
    // SAFETY: `set` is initialized and `got` is a valid place for the answer.
    let rc = unsafe { libc::sigwait(&set, &mut got) };
    if rc == 0 {
        Ok(got)
    } else {
        Err(io::Error::from_raw_os_error(rc))
    }
}

/// Ends the calling process at once, running no destructor and no exit handler: the end of a
/// child after a `fork`.
#[cfg(any(target_os = "linux", target_os = "android"))]
#[allow(unsafe_code)]
pub fn exit_now(code: i32) -> ! {
    // SAFETY: `_exit` never returns and is safe in a child after a fork.
    unsafe { libc::_exit(code) }
}

/// What a `fork` answers in each process.
#[cfg(any(target_os = "linux", target_os = "android"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Forked {
    Parent { child: i32 },
    Child,
}

/// Forks the process. The runtime forks only while it runs one thread (`create` has one thread),
/// and a child runs only raw calls before it ends with [`exit_now`].
#[cfg(any(target_os = "linux", target_os = "android"))]
#[allow(unsafe_code)]
pub fn fork() -> io::Result<Forked> {
    // SAFETY: the caller is single-threaded where it forks, and the child calls only
    // async-signal-safe functions until `_exit`.
    let pid = unsafe { libc::fork() };
    match pid {
        -1 => Err(io::Error::last_os_error()),
        0 => Ok(Forked::Child),
        child => Ok(Forked::Parent { child }),
    }
}

/// `MOUNT_ATTR_IDMAP`.
#[cfg(any(target_os = "linux", target_os = "android"))]
pub const MOUNT_ATTR_IDMAP: u64 = 0x0010_0000;

/// `mount_setattr(fd, "", AT_EMPTY_PATH [| AT_RECURSIVE], {attr_set: MOUNT_ATTR_IDMAP, userns_fd})`
/// on a detached copy of a tree.
#[cfg(any(target_os = "linux", target_os = "android"))]
#[allow(unsafe_code)]
pub fn mount_setattr_idmap(
    tree: std::os::fd::BorrowedFd<'_>,
    userns: std::os::fd::BorrowedFd<'_>,
    recursive: bool,
) -> io::Result<()> {
    use std::os::fd::AsRawFd;

    /// `struct mount_attr`.
    #[repr(C)]
    struct MountAttr {
        attr_set: u64,
        attr_clr: u64,
        propagation: u64,
        userns_fd: u64,
    }
    let attr = MountAttr {
        attr_set: MOUNT_ATTR_IDMAP,
        attr_clr: 0,
        propagation: 0,
        userns_fd: userns.as_raw_fd() as u64,
    };
    let mut flags = libc::AT_EMPTY_PATH as libc::c_uint;
    if recursive {
        flags |= libc::AT_RECURSIVE as libc::c_uint;
    }
    // SAFETY: the path is a NUL-terminated empty string, `attr` is a valid `mount_attr` of the
    // size passed, and both descriptors are open for the call.
    let rc = unsafe {
        libc::syscall(
            libc::SYS_mount_setattr,
            tree.as_raw_fd(),
            c"".as_ptr(),
            flags,
            &attr as *const MountAttr,
            std::mem::size_of::<MountAttr>(),
        )
    };
    if rc == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Makes a command join a user namespace between its fork and its exec.
#[cfg(any(target_os = "linux", target_os = "android"))]
#[allow(unsafe_code)]
pub fn join_userns_before_exec(command: &mut std::process::Command, userns: std::os::fd::RawFd) {
    use std::os::unix::process::CommandExt;
    // SAFETY: the closure makes one raw `setns` call, which is async-signal-safe, and touches no
    // lock or allocation.
    unsafe {
        command.pre_exec(move || {
            let fd = std::os::fd::BorrowedFd::borrow_raw(userns);
            rustix::thread::move_into_link_name_space(
                fd,
                Some(rustix::thread::LinkNameSpaceType::User),
            )
            .map_err(io::Error::from)
        });
    }
}

/// `unshare` of namespaces. The runtime never unshares its descriptor table, so no thread can
/// observe a descriptor of another table.
#[cfg(any(target_os = "linux", target_os = "android"))]
#[allow(unsafe_code)]
pub fn unshare(flags: rustix::thread::UnshareFlags) -> io::Result<()> {
    debug_assert!(!flags.contains(rustix::thread::UnshareFlags::FILES));
    // SAFETY: the flags never hold `CLONE_FILES`, the one case the call is unsafe for.
    unsafe { rustix::thread::unshare_unsafe(flags) }.map_err(io::Error::from)
}
