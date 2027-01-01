//! The spawn executor on Linux: `clone3` into the cgroup leaf with a child that shares the
//! control process's memory and descriptor table until it takes its own, and replays a
//! [`SpawnPlan`] with raw system calls before `execve`.
//!
//! The child runs on a stack of its own in the parent's memory while the parent waits
//! (`CLONE_VFORK`), so it allocates nothing, takes no lock and calls no library function that
//! touches shared state: every step is one system call. A step that fails records its number and
//! `errno` in the parent's memory and ends the child; the parent reaps it and answers the step.

use std::ffi::{CString, c_char, c_int, c_long, c_void};
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::sync::atomic::{AtomicI32, AtomicU32, Ordering};

use super::{SpawnPlan, Spawned};
use crate::jail::ruleset::RulesetPlan;

const CLONE_VM: u64 = 0x0000_0100;
const CLONE_FILES: u64 = 0x0000_0400;
const CLONE_VFORK: u64 = 0x0000_4000;
const CLONE_PIDFD: u64 = 0x0000_1000;
const CLONE_CLEAR_SIGHAND: u64 = 0x1_0000_0000;
const CLONE_INTO_CGROUP: u64 = 0x2_0000_0000;
const CLOSE_RANGE_UNSHARE: c_long = 1 << 1;
const LANDLOCK_RULE_PATH_BENEATH: c_long = 1;
const LANDLOCK_RULE_NET_PORT: c_long = 2;
const LANDLOCK_CREATE_RULESET_VERSION: c_long = 1;
/// The child's stack: its frames are a few system calls deep.
const CHILD_STACK_BYTES: usize = 64 << 10;

/// The steps of the child, numbered for the parent's error.
const STEP_MASK: u32 = 1;
const STEP_NETNS: u32 = 2;
const STEP_ACCOUNT: u32 = 3;
const STEP_VMM_DIR: u32 = 4;
const STEP_LOG: u32 = 5;
const STEP_NO_NEW_PRIVS: u32 = 6;
const STEP_LANDLOCK: u32 = 7;
const STEP_UNSHARE: u32 = 8;
const STEP_STDIO: u32 = 9;
const STEP_GIVE: u32 = 10;
const STEP_LIMITS: u32 = 11;
const STEP_CHDIR: u32 = 12;
const STEP_GROUPS: u32 = 13;
const STEP_GID: u32 = 14;
const STEP_UID: u32 = 15;
const STEP_CAPS: u32 = 16;
const STEP_EXEC: u32 = 17;

/// The name of a child step.
pub fn step_name(step: u32) -> &'static str {
    match step {
        STEP_MASK => "unblock signals",
        STEP_NETNS => "enter the network namespace",
        STEP_ACCOUNT => "compute the account",
        STEP_VMM_DIR => "give vmm/ to the account",
        STEP_LOG => "make the log",
        STEP_NO_NEW_PRIVS => "set no_new_privs",
        STEP_LANDLOCK => "restrict to the ruleset",
        STEP_UNSHARE => "take a descriptor table of its own",
        STEP_STDIO => "set the standard descriptors",
        STEP_GIVE => "give the descriptors their numbers",
        STEP_LIMITS => "set the limits",
        STEP_CHDIR => "enter the run directory",
        STEP_GROUPS => "set the groups",
        STEP_GID => "take the account's group",
        STEP_UID => "take the account",
        STEP_CAPS => "drop every capability",
        STEP_EXEC => "execute the VMM",
        _ => "an unknown step",
    }
}

/// `struct clone_args` up to `cgroup` (`CLONE_ARGS_SIZE_VER2`).
#[repr(C)]
struct CloneArgs {
    flags: u64,
    pidfd: u64,
    child_tid: u64,
    parent_tid: u64,
    exit_signal: u64,
    stack: u64,
    stack_size: u64,
    tls: u64,
    set_tid: u64,
    set_tid_size: u64,
    cgroup: u64,
}

/// What the child reads: raw pointers into the parent's frame, which outlives the child's run
/// because the parent waits for its `execve` or its end.
#[repr(C)]
struct ChildArgs {
    netns_fd: c_int,
    run_dir_fd: c_int,
    ruleset_fd: c_int,
    vmm_dir: *const c_char,
    log: *const c_char,
    account_base: u32,
    groups: [u32; 2],
    umask: u32,
    nofile: u64,
    core_limit: u64,
    has_core_limit: bool,
    bound: c_int,
    stdio_from: c_int,
    moves: *const [c_int; 2],
    moves_len: usize,
    cwd: *const c_char,
    binary: *const c_char,
    argv: *const *const c_char,
    envp: *const *const c_char,
    failed_step: AtomicU32,
    failed_errno: AtomicI32,
}

#[repr(C)]
struct Rlimit {
    current: u64,
    max: u64,
}

#[repr(C)]
struct CapHeader {
    version: u32,
    pid: c_int,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CapData {
    effective: u32,
    permitted: u32,
    inheritable: u32,
}

fn cstring(text: impl AsRef<[u8]>) -> io::Result<CString> {
    CString::new(text.as_ref().to_vec())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "a NUL in a spawn argument"))
}

fn open(path: &Path, flags: c_int) -> io::Result<OwnedFd> {
    let path = cstring(path.as_os_str().as_bytes())?;
    #[allow(unsafe_code)]
    // SAFETY: `path` is a NUL-terminated string that lives across the call; `open` reads it and
    // returns a new descriptor this function owns, or -1.
    let fd = unsafe { libc::open(path.as_ptr(), flags | libc::O_CLOEXEC) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    #[allow(unsafe_code)]
    // SAFETY: `fd` was just returned by `open`, is valid and owned by nobody else.
    Ok(unsafe { OwnedFd::from_raw_fd(fd) })
}

#[repr(C)]
struct RulesetAttr {
    handled_access_fs: u64,
    handled_access_net: u64,
    scoped: u64,
}

#[repr(C, packed)]
struct PathBeneath {
    allowed_access: u64,
    parent_fd: i32,
}

#[repr(C)]
struct NetPort {
    allowed_access: u64,
    port: u64,
}

/// The size of the ruleset attribute an ABI knows: the network field from ABI 4, the scopes
/// from ABI 6.
fn attr_size(abi: u32) -> usize {
    match abi {
        0..=3 => 8,
        4 | 5 => 16,
        _ => 24,
    }
}

/// The kernel's Landlock ABI.
pub fn landlock_abi() -> io::Result<u32> {
    #[allow(unsafe_code)]
    // SAFETY: the version query passes no attribute and asks for the ABI number only.
    let abi = unsafe {
        libc::syscall(
            libc::SYS_landlock_create_ruleset,
            0 as c_long,
            0 as c_long,
            LANDLOCK_CREATE_RULESET_VERSION,
        )
    };
    if abi < 0 {
        return Err(io::Error::last_os_error());
    }
    u32::try_from(abi).map_err(|_| io::Error::from(io::ErrorKind::InvalidData))
}

/// A Landlock ruleset of a plan, created and filled in the parent; the child only restricts
/// itself to it.
fn landlock_ruleset(plan: &RulesetPlan) -> io::Result<OwnedFd> {
    let abi = landlock_abi()?;
    if abi < plan.abi {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            format!(
                "the kernel's Landlock ABI {abi} is below the plan's {}",
                plan.abi
            ),
        ));
    }
    let attr = RulesetAttr {
        handled_access_fs: plan.handled_fs,
        handled_access_net: plan.handled_net,
        scoped: plan.scoped,
    };
    let size = attr_size(plan.abi);
    #[allow(unsafe_code)]
    // SAFETY: `attr` is a live `struct landlock_ruleset_attr` at least `size` bytes long; the
    // kernel reads `size` bytes of it and returns a new descriptor or -1.
    let fd = unsafe {
        libc::syscall(
            libc::SYS_landlock_create_ruleset,
            &attr as *const RulesetAttr as c_long,
            size as c_long,
            0 as c_long,
        )
    };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    let fd = c_int::try_from(fd).map_err(|_| io::Error::from(io::ErrorKind::InvalidData))?;
    #[allow(unsafe_code)]
    // SAFETY: `fd` was just returned by the kernel and is owned by nobody else.
    let ruleset = unsafe { OwnedFd::from_raw_fd(fd) };
    for rule in &plan.rules {
        if rule.access == 0 {
            continue;
        }
        let parent = match open(&rule.path, libc::O_PATH) {
            Ok(parent) => parent,
            // A path that does not exist grants nothing: what no rule grants is denied.
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        };
        let beneath = PathBeneath {
            allowed_access: rule.access,
            parent_fd: parent.as_raw_fd(),
        };
        #[allow(unsafe_code)]
        // SAFETY: `beneath` is a live packed `struct landlock_path_beneath_attr`; both
        // descriptors are open for the call.
        let added = unsafe {
            libc::syscall(
                libc::SYS_landlock_add_rule,
                c_long::from(ruleset.as_raw_fd()),
                LANDLOCK_RULE_PATH_BENEATH,
                &beneath as *const PathBeneath as c_long,
                0 as c_long,
            )
        };
        if added < 0 {
            return Err(io::Error::last_os_error());
        }
    }
    for rule in &plan.ports {
        let port = NetPort {
            allowed_access: rule.access,
            port: u64::from(rule.port),
        };
        #[allow(unsafe_code)]
        // SAFETY: `port` is a live `struct landlock_net_port_attr`, which the kernel only reads,
        // and the ruleset's descriptor is open for the call.
        let added = unsafe {
            libc::syscall(
                libc::SYS_landlock_add_rule,
                c_long::from(ruleset.as_raw_fd()),
                LANDLOCK_RULE_NET_PORT,
                &port as *const NetPort as c_long,
                0 as c_long,
            )
        };
        if added < 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(ruleset)
}

/// Holds the calling thread, and every thread and process it makes from now on, to `plan`, for
/// good: call it while the process has one thread. It gives up new privileges first, without
/// which the kernel takes a ruleset from a privileged process alone.
pub fn restrict_self(plan: &RulesetPlan) -> io::Result<()> {
    let ruleset = landlock_ruleset(plan)?;
    #[allow(unsafe_code)]
    // SAFETY: neither call passes memory: the first sets a flag of this thread, the second takes
    // the descriptor of a ruleset that is open for the call.
    let held = unsafe {
        libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) == 0
            && libc::syscall(
                libc::SYS_landlock_restrict_self,
                c_long::from(ruleset.as_raw_fd()),
                0 as c_long,
            ) == 0
    };
    if held {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// One raw system call; answers its result (negative with `errno` set on failure).
macro_rules! sys {
    ($nr:expr $(, $arg:expr)* $(,)?) => {{
        #[allow(unsafe_code)]
        // SAFETY: a raw system call whose pointer arguments, where any, point into the parent's
        // frame, which is live and unchanged while the child runs (the parent waits); the call
        // has no effect on this process's Rust state.
        let answer = unsafe { libc::syscall($nr $(, $arg as c_long)*) };
        answer
    }};
}

fn errno() -> i32 {
    io::Error::last_os_error().raw_os_error().unwrap_or(0)
}

/// The child: replays the plan's steps, then executes the VMM. It never returns.
extern "C" fn child_main(arg: *mut c_void) -> ! {
    #[allow(unsafe_code)]
    // SAFETY: `arg` is the `ChildArgs` the parent built and keeps alive until the child executes
    // or ends; the child only reads it, and writes its two atomics.
    let args = unsafe { &*(arg as *const ChildArgs) };
    let fail = |step: u32, error: i32| -> ! {
        args.failed_errno.store(error, Ordering::Relaxed);
        args.failed_step.store(step, Ordering::Release);
        loop {
            sys!(libc::SYS_exit_group, 127);
        }
    };
    let empty: u64 = 0;
    if sys!(
        libc::SYS_rt_sigprocmask,
        libc::SIG_SETMASK,
        &empty as *const u64,
        0usize,
        8usize
    ) < 0
    {
        fail(STEP_MASK, errno());
    }
    if sys!(libc::SYS_setns, args.netns_fd, libc::CLONE_NEWNET) < 0 {
        fail(STEP_NETNS, errno());
    }
    let pid = sys!(libc::SYS_getpid);
    let id = match u32::try_from(pid)
        .ok()
        .and_then(|pid| args.account_base.checked_add(pid))
    {
        Some(id) if id != u32::MAX => id,
        _ => fail(STEP_ACCOUNT, libc::EOVERFLOW),
    };
    if sys!(libc::SYS_fchownat, args.run_dir_fd, args.vmm_dir, id, id, 0) < 0 {
        fail(STEP_VMM_DIR, errno());
    }
    let log = sys!(
        libc::SYS_openat,
        args.run_dir_fd,
        args.log,
        libc::O_WRONLY | libc::O_CREAT | libc::O_CLOEXEC | libc::O_NOFOLLOW,
        0o600
    );
    if log < 0 || sys!(libc::SYS_fchown, log, id, id) < 0 {
        fail(STEP_LOG, errno());
    }
    sys!(libc::SYS_close, log);
    if sys!(libc::SYS_prctl, libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) < 0 {
        fail(STEP_NO_NEW_PRIVS, errno());
    }
    if sys!(libc::SYS_landlock_restrict_self, args.ruleset_fd, 0) < 0 {
        fail(STEP_LANDLOCK, errno());
    }
    if sys!(
        libc::SYS_close_range,
        args.bound,
        u32::MAX,
        CLOSE_RANGE_UNSHARE
    ) < 0
    {
        fail(STEP_UNSHARE, errno());
    }
    for target in 0..3 {
        if sys!(libc::SYS_dup3, args.stdio_from, target, 0) < 0 {
            fail(STEP_STDIO, errno());
        }
    }
    #[allow(unsafe_code)]
    // SAFETY: `moves` points at `moves_len` pairs in the parent's frame, live while the child
    // runs.
    let moves = unsafe { std::slice::from_raw_parts(args.moves, args.moves_len) };
    for [slot, number] in moves {
        // `dup3` with no flag clears close-on-exec on the number given.
        if sys!(libc::SYS_dup3, *slot, *number, 0) < 0 {
            fail(STEP_GIVE, errno());
        }
    }
    for number in 3..args.bound {
        if !moves.iter().any(|[_, given]| *given == number) {
            sys!(libc::SYS_close, number);
        }
    }
    let nofile = Rlimit {
        current: args.nofile,
        max: args.nofile,
    };
    if sys!(
        libc::SYS_prlimit64,
        0,
        libc::RLIMIT_NOFILE,
        &nofile as *const Rlimit,
        0usize
    ) < 0
    {
        fail(STEP_LIMITS, errno());
    }
    if args.has_core_limit {
        let core = Rlimit {
            current: args.core_limit,
            max: args.core_limit,
        };
        if sys!(
            libc::SYS_prlimit64,
            0,
            libc::RLIMIT_CORE,
            &core as *const Rlimit,
            0usize
        ) < 0
        {
            fail(STEP_LIMITS, errno());
        }
    }
    sys!(libc::SYS_umask, args.umask);
    if sys!(libc::SYS_chdir, args.cwd) < 0 {
        fail(STEP_CHDIR, errno());
    }
    if sys!(libc::SYS_setgroups, 2usize, args.groups.as_ptr()) < 0 {
        fail(STEP_GROUPS, errno());
    }
    if sys!(libc::SYS_setresgid, id, id, id) < 0 {
        fail(STEP_GID, errno());
    }
    if sys!(libc::SYS_setresuid, id, id, id) < 0 {
        fail(STEP_UID, errno());
    }
    let mut header = CapHeader {
        version: 0x2008_0522,
        pid: 0,
    };
    let mut caps = [CapData::default(); 2];
    if sys!(
        libc::SYS_capget,
        &mut header as *mut CapHeader,
        caps.as_mut_ptr()
    ) < 0
    {
        fail(STEP_CAPS, errno());
    }
    if caps
        .iter()
        .any(|c| c.effective != 0 || c.permitted != 0 || c.inheritable != 0)
    {
        fail(STEP_CAPS, libc::EPERM);
    }
    sys!(libc::SYS_execve, args.binary, args.argv, args.envp);
    fail(STEP_EXEC, errno())
}

/// `clone3` with a child that runs `entry(arg)` on its own stack.
///
/// # Safety
///
/// `args` must describe a stack that stays mapped and unused by anyone else until the child
/// executes or ends, and `entry` must never return. With `CLONE_VM | CLONE_VFORK` the caller is
/// suspended until then.
#[allow(unsafe_code)]
unsafe fn clone3(
    args: &mut CloneArgs,
    entry: extern "C" fn(*mut c_void) -> !,
    arg: *mut c_void,
) -> c_long {
    let size = std::mem::size_of::<CloneArgs>();
    let ret: c_long;
    #[cfg(target_arch = "x86_64")]
    // SAFETY: the parent path is one `syscall`, which clobbers only `rax`, `rcx` and `r11`; the
    // child path (`rax == 0`) runs on the stack `args` names, never returns into this frame, and
    // calls `entry` with a 16-byte aligned stack.
    unsafe {
        std::arch::asm!(
            "syscall",
            "test rax, rax",
            "jnz 2f",
            "xor ebp, ebp",
            "mov rdi, r12",
            "call r13",
            "ud2",
            "2:",
            inlateout("rax") libc::SYS_clone3 => ret,
            in("rdi") args as *mut CloneArgs,
            in("rsi") size,
            in("r12") arg,
            in("r13") entry,
            lateout("rcx") _,
            lateout("r11") _,
            options(nostack),
        );
    }
    #[cfg(target_arch = "aarch64")]
    // SAFETY: the parent path is one `svc`, which answers in `x0`; the child path (`x0 == 0`)
    // runs on the stack `args` names, never returns into this frame, and branches to `entry`.
    unsafe {
        std::arch::asm!(
            "svc 0",
            "cbnz x0, 2f",
            "mov x0, x20",
            "blr x21",
            "brk #1",
            "2:",
            inlateout("x0") args as *mut CloneArgs => ret,
            in("x1") size,
            in("x8") libc::SYS_clone3,
            in("x20") arg,
            in("x21") entry,
            options(nostack),
        );
    }
    #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
    {
        let _ = (args, entry, arg, size);
        ret = -c_long::from(libc::ENOSYS);
    }
    ret
}

/// The child of [`prove_leaf`]: it ends at once.
extern "C" fn end_at_once(_: *mut c_void) -> ! {
    loop {
        sys!(libc::SYS_exit, 0);
    }
}

/// Proves that this kernel makes a process in the cgroup leaf `leaf`, as every VMM is made: a child
/// that ends at once, whose group the kernel still tells before it is reaped.
pub fn prove_leaf(leaf: &Path) -> io::Result<()> {
    let group = open(leaf, libc::O_RDONLY | libc::O_DIRECTORY)?;
    let mut stack = vec![0u8; CHILD_STACK_BYTES];
    let low = stack.as_mut_ptr() as usize;
    let top = (low + stack.len()) & !15;
    let mut pidfd: c_int = -1;
    let mut clone_args = CloneArgs {
        flags: CLONE_VM | CLONE_VFORK | CLONE_CLEAR_SIGHAND | CLONE_PIDFD | CLONE_INTO_CGROUP,
        pidfd: &mut pidfd as *mut c_int as u64,
        child_tid: 0,
        parent_tid: 0,
        exit_signal: libc::SIGCHLD as u64,
        stack: low as u64,
        stack_size: (top - low) as u64,
        tls: 0,
        set_tid: 0,
        set_tid_size: 0,
        cgroup: group.as_raw_fd() as u64,
    };
    let blocked = block_signals()?;
    #[allow(unsafe_code)]
    // SAFETY: the stack is `stack`, owned here and untouched until this call returns, which with
    // `CLONE_VFORK` is after the child ended; `end_at_once` never returns and reads no argument.
    let pid = unsafe { clone3(&mut clone_args, end_at_once, std::ptr::null_mut()) };
    restore_signals(&blocked);
    drop(stack);
    if pid < 0 {
        return Err(io::Error::from_raw_os_error(
            i32::try_from(-pid).unwrap_or(libc::EINVAL),
        ));
    }
    #[allow(unsafe_code)]
    // SAFETY: with `CLONE_PIDFD` the kernel stored a new pidfd this process owns.
    let pidfd = unsafe { OwnedFd::from_raw_fd(pidfd) };
    let told = std::fs::read_to_string(format!("/proc/{pid}/cgroup"));
    rustix::process::waitid(
        rustix::process::WaitId::PidFd(std::os::fd::AsFd::as_fd(&pidfd)),
        rustix::process::WaitIdOptions::EXITED,
    )?;
    let told = told?;
    let born_in = told.lines().find_map(|line| line.strip_prefix("0::/"));
    match born_in {
        Some(group) if !group.is_empty() && leaf.ends_with(group) => Ok(()),
        _ => Err(io::Error::other(format!(
            "a process made for {} was born in {:?}",
            leaf.display(),
            born_in.unwrap_or_default()
        ))),
    }
}

/// Runs a spawn plan: answers the child's pid and pidfd once it executed the VMM.
pub fn execute(plan: &SpawnPlan) -> io::Result<Spawned> {
    let binary = cstring(plan.binary.as_os_str().as_bytes())?;
    let argv: Vec<CString> = plan.argv.iter().map(cstring).collect::<io::Result<_>>()?;
    let mut argv_ptrs: Vec<*const c_char> = argv.iter().map(|arg| arg.as_ptr()).collect();
    argv_ptrs.push(std::ptr::null());
    let envp: [*const c_char; 1] = [std::ptr::null()];
    let cwd = cstring(plan.cwd.as_os_str().as_bytes())?;
    let vmm_dir = cstring(&plan.vmm_dir)?;
    let log = cstring(&plan.log)?;
    let leaf = open(&plan.cgroup, libc::O_RDONLY | libc::O_DIRECTORY)?;
    let netns = open(&plan.netns, libc::O_RDONLY)?;
    let run_dir = open(&plan.cwd, libc::O_RDONLY | libc::O_DIRECTORY)?;
    let ruleset = landlock_ruleset(&plan.ruleset)?;
    let moves: Vec<[c_int; 2]> = plan
        .descriptors
        .moves
        .iter()
        .map(|(slot, number)| [*slot, *number])
        .collect();
    let args = ChildArgs {
        netns_fd: netns.as_raw_fd(),
        run_dir_fd: run_dir.as_raw_fd(),
        ruleset_fd: ruleset.as_raw_fd(),
        vmm_dir: vmm_dir.as_ptr(),
        log: log.as_ptr(),
        account_base: plan.account.base,
        groups: [plan.account.group_gid, plan.account.kvm_gid],
        umask: plan.umask,
        nofile: plan.descriptors.nofile,
        core_limit: plan.core_limit.unwrap_or(0),
        has_core_limit: plan.core_limit.is_some(),
        bound: plan.descriptors.bound,
        stdio_from: plan.stdio_from,
        moves: moves.as_ptr(),
        moves_len: moves.len(),
        cwd: cwd.as_ptr(),
        binary: binary.as_ptr(),
        argv: argv_ptrs.as_ptr(),
        envp: envp.as_ptr(),
        failed_step: AtomicU32::new(0),
        failed_errno: AtomicI32::new(0),
    };
    let mut stack = vec![0u8; CHILD_STACK_BYTES];
    let low = stack.as_mut_ptr() as usize;
    let top = (low + stack.len()) & !15;
    let mut pidfd: c_int = -1;
    let mut clone_args = CloneArgs {
        flags: CLONE_VM
            | CLONE_VFORK
            | CLONE_FILES
            | CLONE_CLEAR_SIGHAND
            | CLONE_PIDFD
            | CLONE_INTO_CGROUP,
        pidfd: &mut pidfd as *mut c_int as u64,
        child_tid: 0,
        parent_tid: 0,
        exit_signal: libc::SIGCHLD as u64,
        stack: low as u64,
        stack_size: (top - low) as u64,
        tls: 0,
        set_tid: 0,
        set_tid_size: 0,
        cgroup: leaf.as_raw_fd() as u64,
    };
    let blocked = block_signals()?;
    #[allow(unsafe_code)]
    // SAFETY: the stack is `stack`, owned here and untouched until this call returns, which with
    // `CLONE_VFORK` is after the child executed or ended; `child_main` never returns; `args` and
    // every string it points at outlive the call.
    let pid = unsafe {
        clone3(
            &mut clone_args,
            child_main,
            &args as *const ChildArgs as *mut c_void,
        )
    };
    restore_signals(&blocked);
    drop(stack);
    if pid < 0 {
        return Err(io::Error::from_raw_os_error(
            i32::try_from(-pid).unwrap_or(libc::EINVAL),
        ));
    }
    #[allow(unsafe_code)]
    // SAFETY: with `CLONE_PIDFD` the kernel stored a new pidfd this process owns.
    let pidfd = unsafe { OwnedFd::from_raw_fd(pidfd) };
    let pid = u32::try_from(pid).map_err(|_| io::Error::from(io::ErrorKind::InvalidData))?;
    let step = args.failed_step.load(Ordering::Acquire);
    if step != 0 {
        let error = args.failed_errno.load(Ordering::Relaxed);
        let _ = rustix::process::waitid(
            rustix::process::WaitId::PidFd(std::os::fd::AsFd::as_fd(&pidfd)),
            rustix::process::WaitIdOptions::EXITED,
        );
        return Err(io::Error::new(
            io::Error::from_raw_os_error(error).kind(),
            format!(
                "the VMM's child failed to {}: {}",
                step_name(step),
                io::Error::from_raw_os_error(error)
            ),
        ));
    }
    Ok(Spawned { pid, pidfd })
}

fn block_signals() -> io::Result<libc::sigset_t> {
    #[allow(unsafe_code)]
    // SAFETY: both sets are plain values on this frame; `sigfillset` fills one and
    // `pthread_sigmask` swaps this thread's mask for it, storing the old one.
    unsafe {
        let mut all: libc::sigset_t = std::mem::zeroed();
        let mut old: libc::sigset_t = std::mem::zeroed();
        libc::sigfillset(&mut all);
        let answer = libc::pthread_sigmask(libc::SIG_SETMASK, &all, &mut old);
        if answer != 0 {
            return Err(io::Error::from_raw_os_error(answer));
        }
        Ok(old)
    }
}

fn restore_signals(old: &libc::sigset_t) {
    #[allow(unsafe_code)]
    // SAFETY: `old` is the mask `block_signals` saved for this thread.
    unsafe {
        libc::pthread_sigmask(libc::SIG_SETMASK, old, std::ptr::null_mut());
    }
}

#[cfg(test)]
#[path = "linux.test.rs"]
mod tests;
