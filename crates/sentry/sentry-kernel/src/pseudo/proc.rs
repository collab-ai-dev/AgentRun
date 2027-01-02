//! The renderings of `/proc`: the root files, a process's and a thread's files, and the sysctls.
//! A file of a process's directory holds its process, not its number: once the process ended and
//! was reaped, a render answers `ESRCH`.

use std::fmt::Write as _;
use std::io::Write as _;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use crate::context::ThreadContext;
use crate::fs::OpenFile;
use crate::io::file::sentry_of;
use crate::mm::record::{Backing, Named, PROT_WRITE};
use crate::platform::{Errno, SysResult};
use crate::task::rlimit::{RLIM_INFINITY, RLIMITS};
use crate::task::{Process, Thread};

/// The kernel version the sentry shows.
pub const OSRELEASE: &str = "6.18.0-sentry";
/// `/proc/version`.
pub const VERSION: &str = "Linux version 6.18.0-sentry (sentry) #1 SMP\n";
/// `/proc/cmdline`.
pub const CMDLINE: &str = "BOOT_IMAGE=/vmlinuz-6.18.0-sentry quiet\n";
/// The ticks of a second in `stat`.
pub const HZ: u64 = 100;
/// The unset login and session ID.
pub const UNSET_ID: u32 = u32::MAX;

/// The root files whose content is the guest's, read from the sentry's own procfs.
pub const GUEST_FILES: [&str; 13] = [
    "cpuinfo",
    "cgroups",
    "meminfo",
    "stat",
    "uptime",
    "swaps",
    "diskstats",
    "partitions",
    "vmstat",
    "zoneinfo",
    "buddyinfo",
    "interrupts",
    "softirqs",
];

/// The root files of the sentry's own.
pub const OWN_FILES: [&str; 6] = [
    "modules",
    "loadavg",
    "filesystems",
    "devices",
    "version",
    "cmdline",
];

/// The root files the kernel serves with its sequence helpers: they give a splice.
pub const ROOT_SPLICE: [&str; 17] = [
    "cpuinfo",
    "stat",
    "meminfo",
    "uptime",
    "loadavg",
    "version",
    "cmdline",
    "filesystems",
    "devices",
    "cgroups",
    "diskstats",
    "partitions",
    "vmstat",
    "zoneinfo",
    "buddyinfo",
    "interrupts",
    "softirqs",
];

/// The files of a process's directory (also of a thread's under `task/`).
pub const PID_FILES: [&str; 26] = [
    "cmdline",
    "comm",
    "environ",
    "maps",
    "smaps",
    "smaps_rollup",
    "stat",
    "statm",
    "status",
    "limits",
    "mounts",
    "mountinfo",
    "cgroup",
    "oom_score_adj",
    "uid_map",
    "gid_map",
    "setgroups",
    "auxv",
    "io",
    "oom_score",
    "coredump_filter",
    "personality",
    "loginuid",
    "sessionid",
    "timerslack_ns",
    "cpuset",
];

/// The directories of a process's directory.
pub const PID_DIRS: [&str; 4] = ["fd", "fdinfo", "net", "ns"];

/// The namespace links of `ns/`.
pub const NS_NAMES: [&str; 8] = [
    "cgroup",
    "ipc",
    "mnt",
    "net",
    "pid",
    "pid_for_children",
    "user",
    "uts",
];

/// The entries of a process's directory that need the read right with filesystem IDs, checked
/// at the lookup.
pub const READ_RIGHT: [&str; 14] = [
    "environ",
    "maps",
    "smaps",
    "smaps_rollup",
    "fd",
    "fdinfo",
    "cwd",
    "root",
    "exe",
    "mem",
    "auxv",
    "ns",
    "io",
    "personality",
];

/// The read right with filesystem IDs over `p`: the reader's own process; else `CAP_SYS_PTRACE`,
/// or the reader's filesystem uid equal to the three uids of the process's first thread and its
/// filesystem gid to the three gids; an undumpable process needs the capability; finally the
/// process's permitted set within the reader's effective set, or the capability.
pub fn may_read(ctx: &ThreadContext, p: &Arc<Process>) -> bool {
    if Arc::ptr_eq(&ctx.process, p) {
        return true;
    }
    use crate::task::cred::CAP_SYS_PTRACE;
    let mine = ctx.creds();
    let theirs = p.credentials();
    // The capability over the target's user namespace, which that namespace's creator holds.
    let cap = mine.capable_over(&theirs.userns, CAP_SYS_PTRACE);
    let ids = theirs.ruid == mine.fsuid
        && theirs.euid == mine.fsuid
        && theirs.suid == mine.fsuid
        && theirs.rgid == mine.fsgid
        && theirs.egid == mine.fsgid
        && theirs.sgid == mine.fsgid;
    if !cap && !ids {
        return false;
    }
    if !cap {
        let state = p.state.lock();
        if !state.dumpable && !mine.capable_over(&state.mm_userns, CAP_SYS_PTRACE) {
            return false;
        }
    }
    cap || (crate::task::userns::same(&mine.userns, &theirs.userns)
        && theirs.caps.permitted & !mine.caps.effective == 0)
}

/// The links of a process's directory.
pub const PID_LINKS: [&str; 3] = ["exe", "cwd", "root"];

/// The writable files of a process's directory.
pub const PID_WRITABLE: [&str; 6] = [
    "oom_score_adj",
    "comm",
    "uid_map",
    "gid_map",
    "setgroups",
    "coredump_filter",
];

/// The names of the 16 limits as `limits` shows them, and their units.
const LIMITS: [(&str, &str); RLIMITS] = [
    ("Max cpu time", "seconds"),
    ("Max file size", "bytes"),
    ("Max data size", "bytes"),
    ("Max stack size", "bytes"),
    ("Max core file size", "bytes"),
    ("Max resident set", "bytes"),
    ("Max processes", "processes"),
    ("Max open files", "files"),
    ("Max locked memory", "bytes"),
    ("Max address space", "bytes"),
    ("Max file locks", "locks"),
    ("Max pending signals", "signals"),
    ("Max msgqueue size", "bytes"),
    ("Max nice priority", ""),
    ("Max realtime priority", ""),
    ("Max realtime timeout", "us"),
];

/// A root file of the sentry's own.
pub fn root_file(ctx: &ThreadContext, name: &str) -> SysResult<Vec<u8>> {
    Ok(match name {
        "modules" => Vec::new(),
        "version" => VERSION.as_bytes().to_vec(),
        "cmdline" => CMDLINE.as_bytes().to_vec(),
        "filesystems" => b"nodev\tproc\nnodev\ttmpfs\n\text4\n\terofs\n\toverlay\n".to_vec(),
        "devices" => {
            b"Character devices:\n  1 mem\n  5 /dev/tty\n  5 /dev/ptmx\n136 pts\n\nBlock devices:\n"
                .to_vec()
        }
        "loadavg" => loadavg(ctx).into_bytes(),
        _ => return Err(Errno::ENOENT),
    })
}

/// `loadavg`: the guest's three loads, `running/total` sentry threads (the reader counts as
/// running) and the last ID the reader's namespace gave.
fn loadavg(ctx: &ThreadContext) -> String {
    let guest = ctx.kernel.host().guest_proc(b"loadavg").unwrap_or_default();
    let loads: Vec<&str> = std::str::from_utf8(&guest)
        .unwrap_or("")
        .split_whitespace()
        .take(3)
        .collect();
    let loads = if loads.len() == 3 {
        loads.join(" ")
    } else {
        "0.00 0.00 0.00".to_owned()
    };
    let table = ctx.kernel.table.lock();
    let total = table.thread_count();
    let running = table
        .threads()
        .filter(|t| !t.waiting() || Arc::ptr_eq(t, &ctx.thread))
        .count()
        .max(1);
    let last = table.last_id();
    drop(table);
    let last = ctx.process.pidns().local_id(last).unwrap_or(last);
    format!("{loads} {running}/{total} {last}\n")
}

/// A process's ID as the reader's namespace sees it; 0 when invisible.
pub fn local(ctx: &ThreadContext, global: i32) -> i32 {
    ctx.process.pidns().local_id(global).unwrap_or(0)
}

/// Whether the process ended (a zombie or reaped).
fn ended(p: &Process) -> bool {
    let s = p.state.lock();
    s.zombie.is_some() || s.reaped
}

/// A process's state letter and its word.
fn state_of(p: &Process, t: Option<&Arc<Thread>>) -> (char, &'static str) {
    let s = p.state.lock();
    // A process whose first thread ended while others run shows that thread's state: a zombie.
    if s.zombie.is_some() || (t.is_none() && s.leader_ended) {
        return ('Z', "zombie");
    }
    if s.signals.stopped() {
        return ('T', "stopped");
    }
    drop(s);
    let thread = t.cloned().or_else(|| p.threads().first().cloned());
    match thread {
        Some(t) if t.waiting() => ('S', "sleeping"),
        _ => ('R', "running"),
    }
}

/// The first thread of a process, or `t`.
fn first_thread(p: &Process) -> Option<Arc<Thread>> {
    p.threads().into_iter().next()
}

/// `status`.
pub fn status(
    ctx: &ThreadContext,
    p: &Arc<Process>,
    t: Option<&Arc<Thread>>,
) -> SysResult<Vec<u8>> {
    let thread = t.cloned().or_else(|| first_thread(p));
    let (state, word) = state_of(p, t);
    let (comm, pgid, sid, nthreads) = {
        let s = p.state.lock();
        (
            String::from_utf8_lossy(s.comm()).into_owned(),
            s.pgid,
            s.sid,
            // A zombie's leader still counts.
            s.threads.len().max(usize::from(s.zombie.is_some())),
        )
    };
    let creds = match &thread {
        Some(t) => t.creds.get(),
        None => p.credentials(),
    };
    let umask = thread
        .as_ref()
        .map_or(0o022, |t| t.fs.context.get().umask());
    let fd_size = thread.as_ref().map_or(64, |t| t.fs.files.get().fd_size());
    let tid = thread.as_ref().map_or(p.id(), |t| t.id());
    let mut o = String::new();
    let _ = writeln!(o, "Name:\t{comm}");
    let _ = writeln!(o, "Umask:\t{umask:04o}");
    let _ = writeln!(o, "State:\t{state} ({word})");
    let _ = writeln!(o, "Tgid:\t{}", local(ctx, p.id()));
    let _ = writeln!(o, "Ngid:\t0");
    let _ = writeln!(o, "Pid:\t{}", local(ctx, tid));
    let _ = writeln!(o, "PPid:\t{}", parent_of(ctx, p));
    let _ = writeln!(o, "TracerPid:\t0");
    // The IDs as the reader's user namespace reads them.
    let (u, g) = (
        |id: u32| crate::proc::userns::uid_out(ctx, id),
        |id: u32| crate::proc::userns::gid_out(ctx, id),
    );
    let _ = writeln!(
        o,
        "Uid:\t{}\t{}\t{}\t{}",
        u(creds.ruid),
        u(creds.euid),
        u(creds.suid),
        u(creds.fsuid)
    );
    let _ = writeln!(
        o,
        "Gid:\t{}\t{}\t{}\t{}",
        g(creds.rgid),
        g(creds.egid),
        g(creds.sgid),
        g(creds.fsgid)
    );
    let _ = writeln!(o, "FDSize:\t{fd_size}");
    let groups: String = creds.groups.iter().map(|&x| format!("{} ", g(x))).collect();
    let _ = writeln!(o, "Groups:\t{groups}");
    let _ = writeln!(o, "NStgid:\t{}", local(ctx, p.id()));
    let _ = writeln!(o, "NSpid:\t{}", local(ctx, tid));
    let _ = writeln!(o, "NSpgid:\t{}", local(ctx, pgid));
    let _ = writeln!(o, "NSsid:\t{}", local(ctx, sid));
    let _ = writeln!(o, "Kthread:\t0");
    if !ended(p) {
        for (name, kb) in vm_lines(ctx, p) {
            let _ = writeln!(o, "{name}:\t{kb:>8} kB");
        }
        let _ = writeln!(o, "HugetlbPages:\t{:>8} kB", 0);
    }
    let _ = writeln!(o, "CoreDumping:\t0");
    let _ = writeln!(o, "THP_enabled:\t1");
    let _ = writeln!(o, "untag_mask:\t0xffffffffffffffff");
    let _ = writeln!(o, "Threads:\t{nthreads}");
    let queued = thread.as_ref().map_or(0, |t| t.signals.pending.len()) + p.signals.pending.len();
    let limit = p
        .state
        .lock()
        .rlimits
        .get(crate::task::rlimit::RLIMIT_SIGPENDING)
        .soft;
    let _ = writeln!(o, "SigQ:\t{queued}/{}", limit_text(limit));
    let pending = thread.as_ref().map_or(0, |t| t.signals.pending.set());
    let blocked = thread
        .as_ref()
        .map_or(0, |t| t.signals.blocked.load(Ordering::Relaxed));
    let _ = writeln!(o, "SigPnd:\t{pending:016x}");
    let _ = writeln!(o, "ShdPnd:\t{:016x}", p.signals.pending.set());
    let _ = writeln!(o, "SigBlk:\t{blocked:016x}");
    let (ignored, caught) = handled_signals(p);
    let _ = writeln!(o, "SigIgn:\t{ignored:016x}");
    let _ = writeln!(o, "SigCgt:\t{caught:016x}");
    let c = creds.caps;
    let _ = writeln!(o, "CapInh:\t{:016x}", c.inheritable);
    let _ = writeln!(o, "CapPrm:\t{:016x}", c.permitted);
    let _ = writeln!(o, "CapEff:\t{:016x}", c.effective);
    let _ = writeln!(o, "CapBnd:\t{:016x}", c.bounding);
    let _ = writeln!(o, "CapAmb:\t{:016x}", c.ambient);
    let _ = writeln!(o, "NoNewPrivs:\t{}", u8::from(creds.no_new_privs));
    let mode = thread
        .as_ref()
        .map_or(0, |t| t.work() & crate::task::thread::WORK_SECCOMP_MASK);
    let _ = writeln!(o, "Seccomp:\t{mode}");
    let filters = thread
        .as_ref()
        .and_then(|t| t.proc.filter.lock().as_ref().map(|f| f.count()))
        .unwrap_or(0);
    let _ = writeln!(o, "Seccomp_filters:\t{filters}");
    let host_tid = if ended(p) {
        0
    } else {
        thread.as_ref().map_or(0, |t| t.host_tid())
    };
    let mut o = o.into_bytes();
    if let Some((text, base)) = ctx.kernel.host().sentry_thread_status(host_tid) {
        o.extend_from_slice(&sentry_lines(&text, base));
    }
    Ok(o)
}

/// The six lines of the guest's `status` of a sentry thread that a tenant's `status` ends with:
/// the CPUs and memory nodes allowed, then the switches past `base` (0 with no base: the
/// sentry process's lines). A line the guest lacks is absent.
pub fn sentry_lines(text: &[u8], base: Option<[u64; 2]>) -> Vec<u8> {
    let text = String::from_utf8_lossy(text);
    let value = |name: &str| {
        text.lines()
            .find_map(|l| l.strip_prefix(name).and_then(|r| r.strip_prefix(":\t")))
    };
    let mut out = String::new();
    for name in [
        "Cpus_allowed",
        "Cpus_allowed_list",
        "Mems_allowed",
        "Mems_allowed_list",
    ] {
        if let Some(v) = value(name) {
            let _ = writeln!(out, "{name}:\t{v}");
        }
    }
    for (i, name) in ["voluntary_ctxt_switches", "nonvoluntary_ctxt_switches"]
        .into_iter()
        .enumerate()
    {
        if let Some(v) = value(name) {
            let n = match base {
                Some(b) => v.trim().parse::<u64>().unwrap_or(0).saturating_sub(b[i]),
                None => 0,
            };
            let _ = writeln!(out, "{name}:\t{n}");
        }
    }
    out.into_bytes()
}

fn limit_text(v: u64) -> String {
    if v == RLIM_INFINITY {
        "unlimited".to_owned()
    } else {
        v.to_string()
    }
}

/// The parent's ID as the reader sees it, as `getppid` answers: 0 for the sentry's process 1,
/// which no process shows.
fn parent_of(ctx: &ThreadContext, p: &Process) -> i32 {
    let parent = p.parent_id();
    if parent <= 1 { 0 } else { local(ctx, parent) }
}

/// The signals a process ignores (`SIG_IGN`) and catches (a handler), as `status` shows them.
fn handled_signals(p: &Process) -> (u64, u64) {
    use crate::signals::{SIG_DFL, SIG_IGN, action_of};
    let (mut ignored, mut caught) = (0u64, 0u64);
    for signo in 1..=64u32 {
        match action_of(p, signo).handler {
            SIG_DFL => {}
            SIG_IGN => ignored |= 1 << (signo - 1),
            _ => caught |= 1 << (signo - 1),
        }
    }
    (ignored, caught)
}

/// `stat`: the kernel's 52 fields.
pub fn stat(ctx: &ThreadContext, p: &Arc<Process>, t: Option<&Arc<Thread>>) -> SysResult<Vec<u8>> {
    let thread = t.cloned().or_else(|| first_thread(p));
    let (state, _) = state_of(p, t);
    let (comm, pgid, sid, nthreads, tty, exit) = {
        let s = p.state.lock();
        let exit = s.zombie.map_or(0, |z| z.wait_status());
        (
            String::from_utf8_lossy(s.comm()).into_owned(),
            s.pgid,
            s.sid,
            s.threads.len(),
            s.pseudo.tty.clone(),
            exit,
        )
    };
    let (tty_nr, tpgid) = match &tty {
        Some(t) => (
            ((crate::pseudo::pty::PTS_MAJOR + (t.index() >> 8)) << 8 | (t.index() & 0xff)) as i64,
            i64::from(local(ctx, t.foreground())),
        ),
        None => (0, -1),
    };
    let flags = if ended(p) { 4 } else { 0 };
    // A process's file sums its threads (the ended ones too); a thread's file reads that thread.
    // Both show the process's waited children.
    let (utime, stime) = match t {
        Some(t) => t.cpu_times(&**ctx.kernel.host()).unwrap_or((0, 0)),
        None => crate::time::process_times(&ctx.kernel, p),
    };
    let (cutime, cstime) = {
        let s = p.state.lock();
        (s.time.children_user_ns, s.time.children_sys_ns)
    };
    let ticks = |ns: u64| ns / (1_000_000_000 / HZ);
    let start = thread.as_ref().map_or(0, |t| ticks(t.start_ns()));
    let tid = thread.as_ref().map_or(p.id(), |t| t.id());
    let sched = thread
        .as_ref()
        .map(|t| crate::proc::sched::Sched::of(t))
        .unwrap_or_default();
    let nice = i64::from(sched.nice);
    let mut f: Vec<String> = Vec::with_capacity(52);
    f.push(local(ctx, tid).to_string());
    f.push(format!("({comm})"));
    f.push(state.to_string());
    f.push(parent_of(ctx, p).to_string());
    f.push(local(ctx, pgid).to_string());
    f.push(local(ctx, sid).to_string());
    f.push(tty_nr.to_string());
    f.push(tpgid.to_string());
    f.push(flags.to_string());
    f.extend(["0", "0", "0", "0"].map(String::from));
    f.push(ticks(utime).to_string());
    f.push(ticks(stime).to_string());
    f.push(ticks(cutime).to_string());
    f.push(ticks(cstime).to_string());
    f.push(sched.stat_priority().to_string());
    f.push(nice.to_string());
    f.push(nthreads.to_string());
    f.push("0".to_owned());
    f.push(start.to_string());
    // The virtual bytes and the resident pages of a live process.
    if ended(p) {
        f.push("0".to_owned());
        f.push("0".to_owned());
    } else {
        f.push(p.mm.map.get().lock().mapped().to_string());
        f.push(counts_of(ctx, p).resident.to_string());
    }
    f.push(u64::MAX.to_string());
    // startcode, endcode, startstack: the memory places of the address map's records.
    f.extend(["1", "1", "0"].map(String::from));
    f.extend(std::iter::repeat_n("0".to_owned(), 9));
    f.push("17".to_owned());
    f.extend(std::iter::repeat_n("0".to_owned(), 6));
    f.extend(std::iter::repeat_n("0".to_owned(), 7));
    f.push(exit.to_string());
    // rt_priority and policy: fields 40 and 41.
    f[39] = sched.priority.to_string();
    f[40] = sched.policy.to_string();
    let mut o = f.join(" ");
    o.push('\n');
    Ok(o.into_bytes())
}

/// `limits`: the kernel's table.
pub fn limits(p: &Process) -> Vec<u8> {
    let rl = p.state.lock().rlimits;
    let mut o = format!(
        "{:<25} {:<20} {:<20} {:<10}\n",
        "Limit", "Soft Limit", "Hard Limit", "Units"
    );
    for (i, (name, unit)) in LIMITS.iter().enumerate() {
        let l = rl.get(i as u32);
        let _ = write!(
            o,
            "{:<25} {:<20} {:<20} ",
            name,
            limit_text(l.soft),
            limit_text(l.hard)
        );
        if unit.is_empty() {
            o.push('\n');
        } else {
            let _ = writeln!(o, "{unit:<10}");
        }
    }
    o.into_bytes()
}

/// `io`: the process's sum of ended threads and each live thread's counts, or one thread's.
pub fn io(ctx: &ThreadContext, p: &Process, t: Option<&Arc<Thread>>) -> Vec<u8> {
    let host = ctx.kernel.host();
    let counts = |t: &Thread| {
        let own = t.io_counts.read();
        let page = host.answered_io(t.io_counts.page_owner.load(Ordering::Relaxed));
        [
            own[0] + page[0],
            own[1] + page[1],
            own[2] + page[2],
            own[3] + page[3],
        ]
    };
    let c = match t {
        Some(t) => counts(t),
        None => {
            let mut sum = p.state.lock().ended_io;
            for t in p.threads() {
                let c = counts(&t);
                for i in 0..4 {
                    sum[i] += c[i];
                }
            }
            sum
        }
    };
    format!(
        "rchar: {}\nwchar: {}\nsyscr: {}\nsyscw: {}\nread_bytes: 0\nwrite_bytes: 0\ncancelled_write_bytes: 0\n",
        c[1], c[3], c[0], c[2]
    )
    .into_bytes()
}

/// The descriptor table of a process: its first thread's.
pub fn table_of(p: &Process) -> Option<Arc<crate::fs::FdTable>> {
    first_thread(p).map(|t| t.fs.files.get())
}

/// The target `fd/N` shows.
pub fn fd_link(ctx: &ThreadContext, file: &OpenFile, fd: i32) -> Vec<u8> {
    use crate::fs::FileKind;
    // A file of a tree opened through a view mount shows its place below that mount.
    if file.mount != 0
        && let Some(path) = file.path.as_deref()
        && let Some(m) = ctx.thread.fs.context.get().state().view.mount(file.mount)
        && let Some(place) = super::trees::place_below(&m, path)
    {
        return place;
    }
    // A file of a tree shows its path in the tree.
    if matches!(file.kind, FileKind::Pseudo | FileKind::PseudoDir)
        && let Some(p) = &file.path
    {
        return p.to_vec();
    }
    if let Some(o) = sentry_of(file) {
        return o.link(fd);
    }
    let ino = || -> u64 {
        if file.id.ino != 0 {
            return file.id.ino;
        }
        file.raw()
            .and_then(|r| crate::fs::HostFs::fstat(&**ctx.kernel.host(), r).ok())
            .map_or(0, |s| s.ino)
    };
    match file.kind {
        FileKind::Pipe => format!("pipe:[{}]", ino()).into_bytes(),
        FileKind::Socket => format!("socket:[{}]", ino()).into_bytes(),
        FileKind::EventFd => b"anon_inode:[eventfd]".to_vec(),
        FileKind::TimerFd => b"anon_inode:[timerfd]".to_vec(),
        FileKind::Inotify => b"anon_inode:inotify".to_vec(),
        FileKind::FsContext => b"anon_inode:[fscontext]".to_vec(),
        // A memfd's name is the guest's: `/memfd:<name> (deleted)`.
        FileKind::MemFd => file
            .raw()
            .and_then(|r| {
                let mut buf = [0u8; 512];
                let link = format!("/proc/self/fd/{r}");
                crate::fs::HostFs::readlink_at(
                    &**ctx.kernel.host(),
                    -100,
                    link.as_bytes(),
                    0,
                    &mut buf,
                )
                .ok()
                .map(|n| buf[..n].to_vec())
            })
            .filter(|t| t.starts_with(b"/memfd:"))
            .unwrap_or_else(|| b"/memfd: (deleted)".to_vec()),
        _ => match file.view_path() {
            Some(p) => p.to_vec(),
            None => format!("anon_inode:[{fd}]").into_bytes(),
        },
    }
}

/// The switcher's counts of the process's address space; zeros where no space is reached.
fn counts_of(ctx: &ThreadContext, p: &Process) -> crate::platform::SpaceCounts {
    space_of(ctx, p)
        .and_then(|s| s.counts().ok())
        .unwrap_or_default()
}

/// The memory lines of `status`, in kB, from the process's address map: the peak and the size
/// of the mapped bytes, the locked pages, the peak resident size, the data, the stack, the
/// program's text and the libraries' text; the resident, page-table and swap sizes from the
/// switcher's counts of the space. The peaks are the highest a read saw.
fn vm_lines(ctx: &ThreadContext, p: &Process) -> [(&'static str, u64); 15] {
    let c = counts_of(ctx, p);
    let map = p.mm.map.get();
    let mut m = map.lock();
    m.peak_resident = m.peak_resident.max(c.resident);
    m.peak = m.peak.max(m.mapped());
    let kb = |bytes: u64| bytes / 1024;
    let stack: u64 = m
        .iter()
        .filter(|x| x.is_stack())
        .map(|x| x.end - x.start)
        .sum();
    // As the kernel's task_mem: the executable mappings that are neither writable nor a stack,
    // whatever backs them; the program's text is its code's whole pages, at most that.
    let exec_vm: u64 = m
        .iter()
        .filter(|x| x.prot & 4 != 0 && x.prot & 2 == 0 && !x.is_stack())
        .map(|x| x.end - x.start)
        .sum();
    let exe = page_round_up(m.code.1)
        .saturating_sub(m.code.0 & !0xfff)
        .min(exec_vm);
    let lib = exec_vm - exe;
    [
        ("VmPeak", kb(m.peak.max(m.mapped()))),
        ("VmSize", kb(m.mapped())),
        ("VmLck", m.locked_pages() * 4),
        ("VmPin", 0),
        ("VmHWM", m.peak_resident * 4),
        ("VmRSS", c.resident * 4),
        ("RssAnon", c.anon * 4),
        ("RssFile", c.file * 4),
        ("RssShmem", c.shmem * 4),
        ("VmData", m.data_pages() * 4),
        ("VmStk", kb(stack)),
        ("VmExe", kb(exe)),
        ("VmLib", kb(lib)),
        ("VmPTE", c.page_table_bytes / 1024),
        ("VmSwap", c.swapped * 4),
    ]
}

/// `addr` rounded up to a whole page.
const fn page_round_up(addr: u64) -> u64 {
    addr.saturating_add(0xfff) & !0xfff
}

/// `statm`: the mapped pages, the resident pages and the resident pages of files and shared
/// memory, then four zeros.
fn statm(ctx: &ThreadContext, p: &Process) -> Vec<u8> {
    let c = counts_of(ctx, p);
    let pages = p.mm.map.get().lock().mapped() / 4096;
    format!("{pages} {} {} 0 0 0 0\n", c.resident, c.file + c.shmem).into_bytes()
}

/// The space a process's memory is read through: the reader's own, else the first live
/// thread's.
fn space_of(ctx: &ThreadContext, p: &Process) -> Option<Arc<dyn crate::platform::Space>> {
    if std::ptr::eq(p, Arc::as_ptr(&ctx.process)) {
        return Some(Arc::clone(&ctx.space));
    }
    p.threads().into_iter().find_map(|t| t.space())
}

/// The longest `cmdline` or `environ` read.
const ARGS_MAX: u64 = 4 << 20;

/// `cmdline` and `environ`: the address space's argument or environment range; an ended process
/// shows nothing.
fn args_of(ctx: &ThreadContext, p: &Process, env: bool) -> Vec<u8> {
    if ended(p) {
        return Vec::new();
    }
    let (start, end) = {
        let map = p.mm.map.get();
        let m = map.lock();
        if env { m.env } else { m.args }
    };
    let len = end.saturating_sub(start).min(ARGS_MAX) as usize;
    if len == 0 {
        return Vec::new();
    }
    let Some(space) = space_of(ctx, p) else {
        return Vec::new();
    };
    let mut buf = vec![0u8; len];
    match space.read(start, &mut buf) {
        Ok(()) => buf,
        Err(_) => Vec::new(),
    }
}

/// `auxv`: the auxiliary vector's pairs, to its null entry.
fn auxv(p: &Process) -> Vec<u8> {
    let map = p.mm.map.get();
    let m = map.lock();
    let mut out = Vec::with_capacity((m.auxv.len() + 1) * 16);
    for &(k, v) in &m.auxv {
        out.extend_from_slice(&k.to_ne_bytes());
        out.extend_from_slice(&v.to_ne_bytes());
        if k == 0 {
            return out;
        }
    }
    out.extend_from_slice(&[0u8; 16]);
    out
}

/// The major and minor numbers of a device word.
fn major_minor(dev: u64) -> (u64, u64) {
    let major = ((dev >> 8) & 0xfff) | ((dev >> 32) & !0xfff);
    let minor = (dev & 0xff) | ((dev >> 12) & !0xff);
    (major, minor)
}

/// A path as `seq_file_path` prints it: its own bytes, a newline escaped as `\012`.
fn seq_path_bytes(path: &[u8], out: &mut Vec<u8>) {
    for &b in path {
        if b == b'\n' {
            out.extend_from_slice(b"\\012");
        } else {
            out.push(b);
        }
    }
}

/// `maps`: one line a mapping, as the kernel prints it: the range, the rights and the sharing,
/// the offset (0 for no file), the device and inode, then the name past column 73. A file's
/// path shows as the reader sees it, in its own bytes: below a root of its own, from that root.
/// Records that agree show as one mapping, as the kernel's merged areas.
fn maps(ctx: &ThreadContext, p: &Process) -> Vec<u8> {
    if ended(p) {
        return Vec::new();
    }
    let map = p.mm.map.get();
    let joined = map.lock().joined();
    let mut o = Vec::new();
    for x in &joined {
        let (dev, ino, name): (u64, u64, Option<Vec<u8>>) = match &x.backing {
            Backing::File(f) => {
                let name = match f.sysv {
                    Some(key) => format!("/SYSV{key:08x} (deleted)").into_bytes(),
                    None => {
                        let mut n = Vec::new();
                        seq_path_bytes(
                            &super::trees::below_reader_root(ctx, f.path.to_vec()),
                            &mut n,
                        );
                        n
                    }
                };
                (f.dev, f.ino, Some(name))
            }
            Backing::Shared { object } => (
                0,
                *object,
                Some(match &x.name {
                    Some(n) => [b"[anon_shmem:".as_slice(), n, b"]"].concat(),
                    None => b"/dev/zero (deleted)".to_vec(),
                }),
            ),
            Backing::Named(n) => (0, 0, Some(n.name().to_vec())),
            Backing::Anon => (
                0,
                0,
                x.name
                    .as_ref()
                    .map(|n| [b"[anon:".as_slice(), n, b"]"].concat()),
            ),
        };
        let offset = match &x.backing {
            Backing::File(_) | Backing::Shared { .. } => x.offset,
            _ => 0,
        };
        let (major, minor) = major_minor(dev);
        // The head ends in a space; a name starts at column 73.
        let line = format!(
            "{:08x}-{:08x} {}{}{}{} {:08x} {:02x}:{:02x} {} ",
            x.start,
            x.end,
            if x.prot & 1 != 0 { 'r' } else { '-' },
            if x.prot & 2 != 0 { 'w' } else { '-' },
            if x.prot & 4 != 0 { 'x' } else { '-' },
            if x.shared { 's' } else { 'p' },
            offset,
            major,
            minor,
            ino
        );
        o.extend_from_slice(line.as_bytes());
        if let Some(n) = name {
            o.resize(o.len() + 73usize.saturating_sub(line.len()), b' ');
            o.extend_from_slice(&n);
        }
        o.push(b'\n');
    }
    o
}

/// The proportional sizes of the rollup, by what backs them: anonymous, file and shared memory.
#[derive(Default, Clone, Copy)]
struct PssSplit {
    anon: u64,
    file: u64,
    shmem: u64,
}

/// `smaps` and `smaps_rollup`: each mapping's `maps` line and its counts, every mapped page
/// counted resident and private (the switcher answers counts of a whole space only), dirty for
/// a writable mapping and clean for another, anonymous for a private mapping of no file or of
/// the heap or the stack; `VmFlags` from the mapping's rights and marks. The rollup sums the
/// counts under one line that spans the mappings and splits the proportional size by backing,
/// as the kernel's rollup does.
fn smaps(ctx: &ThreadContext, p: &Process, rollup: bool) -> Vec<u8> {
    if ended(p) {
        return Vec::new();
    }
    let lines = maps(ctx, p);
    let map = p.mm.map.get();
    let joined = map.lock().joined();
    let mut o = Vec::new();
    let field = |o: &mut Vec<u8>, name: &str, kb: u64| {
        let _ = writeln!(o, "{:<16}{kb:>8} kB", format!("{name}:"));
    };
    let counts = |o: &mut Vec<u8>,
                  size: u64,
                  dirty: u64,
                  anon: u64,
                  locked: u64,
                  split: Option<PssSplit>| {
        field(o, "Rss", size);
        field(o, "Pss", size);
        field(o, "Pss_Dirty", dirty);
        if let Some(s) = split {
            field(o, "Pss_Anon", s.anon);
            field(o, "Pss_File", s.file);
            field(o, "Pss_Shmem", s.shmem);
        }
        field(o, "Shared_Clean", 0);
        field(o, "Shared_Dirty", 0);
        field(o, "Private_Clean", size - dirty);
        field(o, "Private_Dirty", dirty);
        field(o, "Referenced", size);
        field(o, "Anonymous", anon);
        field(o, "KSM", 0);
        field(o, "LazyFree", 0);
        field(o, "AnonHugePages", 0);
        field(o, "ShmemPmdMapped", 0);
        field(o, "FilePmdMapped", 0);
        field(o, "Shared_Hugetlb", 0);
        field(o, "Private_Hugetlb", 0);
        field(o, "Swap", 0);
        field(o, "SwapPss", 0);
        field(o, "Locked", locked);
    };
    let (mut first, mut last) = (None, 0);
    let (mut total, mut dirty_total, mut anon_total, mut locked_total) = (0, 0, 0, 0);
    let mut split = PssSplit::default();
    for (x, line) in joined.iter().zip(lines.split(|&b| b == b'\n')) {
        let size = (x.end - x.start) / 1024;
        let dirty = if x.prot & PROT_WRITE != 0 { size } else { 0 };
        let anon_backed = matches!(
            x.backing,
            Backing::Anon | Backing::Named(Named::Heap | Named::Stack)
        );
        let anon = if !x.shared && anon_backed { size } else { 0 };
        let locked = if x.locked { size } else { 0 };
        first.get_or_insert(x.start);
        last = x.end;
        total += size;
        dirty_total += dirty;
        anon_total += anon;
        locked_total += locked;
        match &x.backing {
            Backing::File(_) => split.file += size,
            _ if x.shared => split.shmem += size,
            _ => split.anon += size,
        }
        if rollup {
            continue;
        }
        o.extend_from_slice(line);
        o.push(b'\n');
        field(&mut o, "Size", size);
        field(&mut o, "KernelPageSize", 4);
        field(&mut o, "MMUPageSize", 4);
        counts(&mut o, size, dirty, anon, locked, None);
        let _ = writeln!(o, "THPeligible:    0");
        let mut flags = String::new();
        for (on, name) in [
            (x.prot & 1 != 0, "rd"),
            (x.prot & 2 != 0, "wr"),
            (x.prot & 4 != 0, "ex"),
            (x.shared && x.may_write, "sh"),
            (true, "mr"),
            (x.may_write, "mw"),
            (x.may_exec, "me"),
            (x.shared, "ms"),
            (x.is_stack(), "gd"),
            (x.locked, "lo"),
            (x.dont_fork, "dc"),
            (!x.shared && x.prot & 2 != 0, "ac"),
            (x.dont_dump, "dd"),
        ] {
            if on {
                flags.push_str(name);
                flags.push(' ');
            }
        }
        let _ = writeln!(o, "VmFlags: {flags}");
    }
    if rollup && let Some(start) = first {
        let head = format!("{start:08x}-{last:08x} ---p 00000000 00:00 0 ");
        let _ = writeln!(o, "{head:<73}[rollup]");
        counts(
            &mut o,
            total,
            dirty_total,
            anon_total,
            locked_total,
            Some(split),
        );
    }
    o
}

/// The device minor a sentry tree's mounts show.
fn tree_minor(tree: crate::fs::trees::Tree) -> u64 {
    use crate::fs::trees::Tree;
    match tree {
        Tree::Proc => 0xFFF00,
        Tree::Sys => 0xFFF01,
        Tree::Dev | Tree::Empty => 0xFFF03,
        Tree::Mqueue => 0xFFF04,
        Tree::Devpts(n) => 0xFFF10 + u64::from(n % 0xE0),
        Tree::Namespace => 4,
    }
}

/// The mount options a line shows.
fn mount_options(flags: u32) -> String {
    use crate::fs::types::{
        MNT_NOATIME, MNT_NODEV, MNT_NODIRATIME, MNT_NOEXEC, MNT_NOSUID, MNT_RDONLY, MNT_RELATIME,
    };
    let mut o = String::from(if flags & MNT_RDONLY != 0 { "ro" } else { "rw" });
    for (bit, name) in [
        (MNT_NOSUID, "nosuid"),
        (MNT_NODEV, "nodev"),
        (MNT_NOEXEC, "noexec"),
        (MNT_NOATIME, "noatime"),
        (MNT_NODIRATIME, "nodiratime"),
        (MNT_RELATIME, "relatime"),
    ] {
        if flags & bit != 0 {
            o.push(',');
            o.push_str(name);
        }
    }
    o
}

/// `mounts` and `mountinfo`: the first thread's view, in mount order. A reader with a root of its
/// own sees the mounts at and below it, shown from it.
fn mounts(ctx: &ThreadContext, p: &Process, t: Option<&Arc<Thread>>, info: bool) -> Vec<u8> {
    use crate::fs::types::{MNT_SB_RDONLY, MNT_UNBINDABLE};
    use crate::fs::view::{Source, below};
    let Some(thread) = t.cloned().or_else(|| first_thread(p)) else {
        return Vec::new();
    };
    let state = thread.fs.context.get().state();
    let reader_root = ctx.thread.fs.context.get().state().root.clone();
    let host = ctx.kernel.host();
    let in_cgroup = host.guest_sys(crate::io::SysTree::Cgroup, b"").is_ok();
    let mut o = String::new();
    for m in state.view.attached() {
        let point = match &reader_root {
            None => m.path.to_vec(),
            Some(root) => match below(root, &m.path) {
                Some(rest) => {
                    let mut v = b"/".to_vec();
                    v.extend_from_slice(rest);
                    v
                }
                None => continue,
            },
        };
        let point = String::from_utf8_lossy(&point).into_owned();
        let fs_type = String::from_utf8_lossy(&m.fs_type).into_owned();
        let src = if m.src.is_empty() {
            fs_type.clone()
        } else {
            String::from_utf8_lossy(&m.src).into_owned()
        };
        let options = mount_options(m.flags);
        let cgroup = cgroup_point(&m, &point).filter(|_| in_cgroup);
        let fs_opts = made_options(ctx, &m);
        if !info {
            let _ = writeln!(o, "{src} {point} {fs_type} {options}{fs_opts} 0 0");
            if let Some(at) = &cgroup {
                let _ = writeln!(o, "cgroup2 {at} cgroup2 {} 0 0", with_noexec(&options));
            }
            continue;
        }
        let (dev, root) = match &m.source {
            Source::Real { root, .. } => {
                let dev = crate::fs::HostFs::fstat(&**host, root.raw()).map_or(0, |st| st.dev);
                let (ma, mi) = major_minor(dev);
                (
                    format!("{ma}:{mi}"),
                    String::from_utf8_lossy(&m.root_path).into_owned(),
                )
            }
            Source::Tree { tree, inner } => (
                format!("0:{}", tree_minor(*tree)),
                String::from_utf8_lossy(inner).into_owned(),
            ),
        };
        let root = if root.is_empty() {
            "/".to_owned()
        } else {
            root
        };
        // The root of a namespace shows a parent no mount has (1: mount IDs are even and the
        // cgroup2 lines odd above 1), as a namespace root over a hidden mount does; only the
        // first root filesystem of a kernel is its own parent.
        let parent = if m.parent == 0 { 1 } else { m.parent };
        let optional = if m.flags & MNT_UNBINDABLE != 0 {
            " unbindable"
        } else {
            ""
        };
        let sup = if m.flags & MNT_SB_RDONLY != 0 || m.read_only() {
            format!("ro{fs_opts}")
        } else {
            format!("rw{fs_opts}")
        };
        let _ = writeln!(
            o,
            "{} {} {dev} {root} {point} {options}{optional} - {fs_type} {src} {sup}",
            m.id, parent
        );
        if let Some(at) = &cgroup {
            let opts = with_noexec(&options);
            let sup = if opts.starts_with("ro") { "ro" } else { "rw" };
            let _ = writeln!(
                o,
                "{} {} 0:{} / {at} {opts} - cgroup2 cgroup2 {sup}",
                m.id + 1,
                m.id,
                0xFFF02
            );
        }
    }
    o.into_bytes()
}

/// The options a tenant's `tmpfs` was mounted with, as a list that follows the mount's own: its
/// owner shown only where it is not root, in the reader's user namespace.
fn made_options(ctx: &ThreadContext, m: &crate::fs::view::Mount) -> String {
    let Some(made) = m.made.as_ref().filter(|f| !f.opts.is_empty()) else {
        return String::new();
    };
    let mut out = String::new();
    for opt in made.opts.split(',') {
        let shown = match opt.split_once('=') {
            Some(("uid", v)) => v
                .parse()
                .ok()
                .map(|u| crate::proc::userns::uid_out(ctx, u))
                .filter(|&u| u != 0)
                .map(|u| format!("uid={u}")),
            Some(("gid", v)) => v
                .parse()
                .ok()
                .map(|g| crate::proc::userns::gid_out(ctx, g))
                .filter(|&g| g != 0)
                .map(|g| format!("gid={g}")),
            _ => Some(opt.to_owned()),
        };
        if let Some(s) = shown {
            out.push(',');
            out.push_str(&s);
        }
    }
    out
}

/// Where the guest's cgroup2 line of a `sysfs` mount goes: a tree mount of `/sys` with no source
/// (the first view's, or a bind or copy of it) whose root in sysfs is `/` or `/fs`, at its point
/// plus `/fs/cgroup` or `/cgroup`.
pub(crate) fn cgroup_point(m: &crate::fs::view::Mount, point: &str) -> Option<String> {
    use crate::fs::trees::Tree;
    use crate::fs::view::Source;
    if !m.src.is_empty() {
        return None;
    }
    let Source::Tree {
        tree: Tree::Sys,
        inner,
    } = &m.source
    else {
        return None;
    };
    let below = match &**inner {
        b"/" | b"" => "/fs/cgroup",
        b"/fs" => "/cgroup",
        _ => return None,
    };
    Some(format!("{}{below}", point.trim_end_matches('/')))
}

/// Mount options with `noexec` where they lack it.
fn with_noexec(options: &str) -> String {
    if options.split(',').any(|o| o == "noexec") {
        options.to_owned()
    } else {
        format!("{options},noexec")
    }
}

/// `fdinfo/N`.
pub fn fdinfo(file: &OpenFile, cloexec: bool) -> Vec<u8> {
    let flags = file.getfl()
        | if cloexec {
            crate::io::file::O_CLOEXEC
        } else {
            0
        };
    let ino = if file.real.is_some() { file.id.ino } else { 0 };
    format!(
        "pos:\t0\nflags:\t0{:o}\nmnt_id:\t{}\nino:\t{}\n",
        flags,
        if file.mount == 0 { 1 } else { file.mount },
        ino
    )
    .into_bytes()
}

/// The simple files of a process's directory.
pub fn small(
    ctx: &ThreadContext,
    p: &Process,
    t: Option<&Arc<Thread>>,
    name: &str,
) -> SysResult<Vec<u8>> {
    let s = p.state.lock();
    Ok(match name {
        "comm" => {
            // Below `task/<tid>`, the thread's own name, else the process's.
            let own = t.map(|t| *t.proc.name.lock()).filter(|n| *n != [0; 16]);
            let name = own.as_ref().map_or(s.comm(), |n| {
                &n[..n.iter().position(|&b| b == 0).unwrap_or(n.len())]
            });
            let mut c = name.to_vec();
            c.push(b'\n');
            c
        }
        "cgroup" => b"0::/\n".to_vec(),
        "cpuset" => b"/\n".to_vec(),
        "oom_score" => b"0\n".to_vec(),
        "oom_score_adj" => format!("{}\n", s.oom_score_adj).into_bytes(),
        "coredump_filter" => format!("{:08x}\n", s.coredump_filter).into_bytes(),
        "personality" => b"00000000\n".to_vec(),
        "loginuid" | "sessionid" => UNSET_ID.to_string().into_bytes(),
        "timerslack_ns" => {
            drop(s);
            let slack = t
                .cloned()
                .or_else(|| first_thread(p))
                .map_or(0, |t| t.timer_slack());
            format!("{slack}\n").into_bytes()
        }
        "uid_map" | "gid_map" | "setgroups" => {
            drop(s);
            crate::proc::userns::read_file(ctx, p, t, name)
        }
        "statm" => {
            drop(s);
            statm(ctx, p)
        }
        "cmdline" | "environ" => {
            drop(s);
            args_of(ctx, p, name == "environ")
        }
        "auxv" => {
            drop(s);
            auxv(p)
        }
        "maps" => {
            drop(s);
            maps(ctx, p)
        }
        "mounts" | "mountinfo" => {
            drop(s);
            mounts(ctx, p, t, name == "mountinfo")
        }
        "smaps" | "smaps_rollup" => {
            drop(s);
            smaps(ctx, p, name == "smaps_rollup")
        }
        _ => return Err(Errno::ENOENT),
    })
}

/// A write of a process's file: `comm` (a thread of the same process only), `oom_score_adj`,
/// `coredump_filter`; any other `EIO`.
pub fn write_pid_file(
    ctx: &ThreadContext,
    p: &Process,
    name: &str,
    data: &[u8],
) -> SysResult<usize> {
    match name {
        "comm" => {
            if p.id() != ctx.process.id() {
                return Err(Errno::EINVAL);
            }
            let end = data.iter().position(|&b| b == 0).unwrap_or(data.len());
            let text = String::from_utf8_lossy(&data[..end]);
            let mut name: Vec<u8> = text.as_bytes().to_vec();
            if name.last() == Some(&b'\n') {
                name.pop();
            }
            p.state.lock().set_comm(&name);
            // The process's name is its leader thread's.
            let leader = p.threads().into_iter().find(|t| t.id() == p.id());
            if let Some(leader) = leader {
                leader.proc.set_name(&name);
            }
            Ok(data.len())
        }
        "oom_score_adj" => {
            let end = data
                .iter()
                .position(|&b| b == 0)
                .unwrap_or(data.len())
                .min(12);
            let text = std::str::from_utf8(&data[..end]).map_err(|_| Errno::EINVAL)?;
            let v = parse_signed(text.trim())?;
            if !(-1000..=1000).contains(&v) {
                return Err(Errno::EINVAL);
            }
            let admin = ctx
                .thread
                .creds
                .get()
                .has(crate::task::cred::CAP_SYS_RESOURCE);
            let mut s = p.state.lock();
            if (v as i16) < s.oom_floor && !admin {
                return Err(Errno::EACCES);
            }
            s.oom_score_adj = v as i16;
            if admin {
                s.oom_floor = v as i16;
            }
            Ok(data.len())
        }
        "coredump_filter" => {
            let end = data
                .iter()
                .position(|&b| b == 0)
                .unwrap_or(data.len())
                .min(34);
            let text = std::str::from_utf8(&data[..end]).map_err(|_| Errno::EINVAL)?;
            let text = text.strip_suffix('\n').unwrap_or(text);
            let v = parse_unsigned(text)?;
            if ended(p) {
                return Err(Errno::ESRCH);
            }
            p.state.lock().coredump_filter = (v & 0x1ff) as u32;
            Ok(data.len())
        }
        _ => Err(Errno::EIO),
    }
}

/// The magnitude of a base-0 number with no sign: `0x` and hex, `0` and octal, or decimal; only
/// digits of the base (`EINVAL`), past 64 bits `ERANGE`.
fn base0_magnitude(t: &str) -> SysResult<u64> {
    let (digits, radix) = if let Some(h) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        (h, 16)
    } else if t.len() > 1 && t.starts_with('0') {
        (&t[1..], 8)
    } else {
        (t, 10)
    };
    if digits.is_empty() {
        return Err(Errno::EINVAL);
    }
    let mut v: u64 = 0;
    for c in digits.chars() {
        let d = c.to_digit(radix).ok_or(Errno::EINVAL)?;
        v = v
            .checked_mul(u64::from(radix))
            .and_then(|v| v.checked_add(u64::from(d)))
            .ok_or(Errno::ERANGE)?;
    }
    Ok(v)
}

/// The kernel's base-0 unsigned parser: one optional `+`, then the magnitude; past 32 bits
/// `ERANGE`, other text `EINVAL`.
pub fn parse_unsigned(text: &str) -> SysResult<u64> {
    let v = base0_magnitude(text.strip_prefix('+').unwrap_or(text))?;
    if v > u64::from(u32::MAX) {
        return Err(Errno::ERANGE);
    }
    Ok(v)
}

/// A signed base-0 number: one `-`, or else one `+`, then the magnitude (`ERANGE` past an
/// `int`).
pub fn parse_signed(text: &str) -> SysResult<i64> {
    let (neg, rest) = match text.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, text.strip_prefix('+').unwrap_or(text)),
    };
    let v = i64::try_from(base0_magnitude(rest)?).map_err(|_| Errno::ERANGE)?;
    let v = if neg { -v } else { v };
    if v < i64::from(i32::MIN) || v > i64::from(i32::MAX) {
        return Err(Errno::ERANGE);
    }
    Ok(v)
}

/// The sysctls of `/proc/sys` the sentry answers itself, read-only.
pub fn sysctl(name: &[u8]) -> Option<Vec<u8>> {
    let v: &str = match name {
        b"kernel/osrelease" => OSRELEASE,
        b"kernel/ostype" => "Linux",
        b"kernel/pid_max" => "4194304",
        b"kernel/ngroups_max" => "65536",
        b"kernel/overflowuid" | b"kernel/overflowgid" => "65534",
        b"kernel/randomize_va_space" => "2",
        b"kernel/cap_last_cap" => "40",
        b"kernel/shmmax" => return Some(format!("{}\n", crate::ipc::shm::SHMMAX).into_bytes()),
        b"kernel/shmall" => return Some(format!("{}\n", crate::ipc::shm::SHMALL).into_bytes()),
        b"kernel/shmmni" => return Some(format!("{}\n", crate::ipc::shm::SHMMNI).into_bytes()),
        b"kernel/sem" => {
            return Some(
                format!(
                    "{}\t{}\t{}\t{}\n",
                    crate::ipc::sem::SEMMSL,
                    crate::ipc::sem::SEMMNS,
                    crate::ipc::sem::SEMOPM,
                    crate::ipc::sem::SEMMNI
                )
                .into_bytes(),
            );
        }
        b"kernel/msgmax" => return Some(format!("{}\n", crate::ipc::msg::MSGMAX).into_bytes()),
        b"kernel/msgmnb" => return Some(format!("{}\n", crate::ipc::msg::MSGMNB).into_bytes()),
        b"kernel/msgmni" => return Some(format!("{}\n", crate::ipc::msg::MSGMNI).into_bytes()),
        b"vm/overcommit_memory" => "0",
        b"vm/mmap_min_addr" => "65536",
        b"fs/suid_dumpable" => "0",
        b"fs/aio-max-nr" => "65536",
        b"fs/mqueue/msg_default" | b"fs/mqueue/msg_max" => "10",
        b"fs/mqueue/msgsize_default" | b"fs/mqueue/msgsize_max" => "8192",
        b"fs/mqueue/queues_max" => "256",
        b"crypto/fips_enabled" => "0",
        _ => {
            let mut out = crate::ipc::sysctl(name)?.into_bytes();
            out.push(b'\n');
            return Some(out);
        }
    };
    let mut out = v.as_bytes().to_vec();
    out.push(b'\n');
    Some(out)
}

/// The directories of `/proc/sys` and what each lists.
pub fn sysctl_dir(name: &[u8]) -> Option<&'static [&'static str]> {
    Some(match name {
        b"" => &["kernel", "vm", "crypto", "fs", "net", "user"],
        b"kernel" => &[
            "osrelease",
            "ostype",
            "pid_max",
            "ngroups_max",
            "overflowuid",
            "overflowgid",
            "randomize_va_space",
            "cap_last_cap",
            "shmmax",
            "shmall",
            "shmmni",
            "sem",
            "msgmax",
            "msgmnb",
            "msgmni",
            "threads-max",
            "hostname",
            "domainname",
            "keys",
            "random",
        ],
        b"kernel/keys" => &[
            "gc_delay",
            "maxbytes",
            "maxkeys",
            "persistent_keyring_expiry",
            "root_maxbytes",
            "root_maxkeys",
        ],
        b"kernel/random" => &["boot_id", "entropy_avail", "poolsize", "uuid"],
        b"vm" => &[
            "overcommit_memory",
            "overcommit_ratio",
            "swappiness",
            "mmap_min_addr",
            "max_map_count",
        ],
        b"fs" => &[
            "suid_dumpable",
            "aio-max-nr",
            "aio-nr",
            "file-nr",
            "file-max",
            "nr_open",
            "mount-max",
            "protected_fifos",
            "protected_hardlinks",
            "protected_regular",
            "protected_symlinks",
            "pipe-max-size",
            "pipe-user-pages-hard",
            "pipe-user-pages-soft",
            "inotify",
            "mqueue",
        ],
        b"fs/inotify" => &[
            "max_queued_events",
            "max_user_instances",
            "max_user_watches",
        ],
        b"fs/mqueue" => &[
            "msg_default",
            "msg_max",
            "msgsize_default",
            "msgsize_max",
            "queues_max",
        ],
        b"net" => &["core", "ipv4", "ipv6", "unix"],
        b"net/ipv4" => &["ping_group_range"],
        b"net/core" | b"net/ipv6" | b"net/unix" => &[],
        b"user" => &["max_user_namespaces"],
        b"crypto" => &["fips_enabled"],
        _ => return None,
    })
}

#[cfg(test)]
#[path = "proc.test.rs"]
mod tests;
