//! Namespaces of a thread beside its PID namespace: `unshare`, `setns`, the namespace files a
//! `setns` takes, UTS namespaces and their calls (`uname`, `sethostname`, `setdomainname`), and
//! the namespaces a clone makes.
//!
//! A thread holds its network, IPC and UTS namespaces (each "none" for the first), its PID
//! namespace for children, and its mount namespace as the view of its filesystem context. Every
//! namespace a call makes is made before any change, so a refusal leaves the caller as it was.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use super::clone::{
    CLONE_FILES, CLONE_FS, CLONE_NEWCGROUP, CLONE_NEWIPC, CLONE_NEWNET, CLONE_NEWNS, CLONE_NEWPID,
    CLONE_NEWUSER, CLONE_NEWUTS, CLONE_SIGHAND, CLONE_SYSVSEM, CLONE_THREAD, CLONE_VM,
};
use crate::context::ThreadContext;
use crate::fs::types::Stat;
use crate::fs::{FileKind, FsContext, OpenFile, View};
use crate::io::file::{FileRef, SentryFile, SentryKind, lookup, object_as};
use crate::ipc::IpcNamespace;
use crate::kernel::Kernel;
use crate::lock::Lock;
use crate::net::NetNamespace;
use crate::platform::{Errno, SysResult};
use crate::signals::PidfdTarget;
use crate::sys::{CallTable, nr};
use crate::task::cred::{CAP_SYS_ADMIN, CAP_SYS_CHROOT};
use crate::task::{PidNamespace, Process, Thread};
use crate::{fs, ipc, net};

/// The seven kinds a pidfd's `setns` mask names.
pub const NS_KINDS: u64 = CLONE_NEWNS
    | CLONE_NEWCGROUP
    | CLONE_NEWUTS
    | CLONE_NEWIPC
    | CLONE_NEWUSER
    | CLONE_NEWPID
    | CLONE_NEWNET;

/// The flags `unshare` takes.
pub const UNSHARE_KNOWN: u64 =
    NS_KINDS | CLONE_FS | CLONE_FILES | CLONE_SYSVSEM | CLONE_THREAD | CLONE_SIGHAND | CLONE_VM;

/// UTS, PID and the other counted kinds: made namespaces alive at once, at most.
pub const MAX_LIVE: usize = 1024;
/// The longest host or domain name.
pub const NAME_MAX: usize = 64;
/// One field of `struct utsname`.
pub const UTS_FIELD: usize = 65;
/// `PER_LINUX32` and `UNAME26` of the personality word.
pub const PER_LINUX32: u32 = 0x0008;
pub const UNAME26: u32 = 0x0020000;

pub(super) fn register(table: &mut CallTable) {
    table.handle(nr::UNSHARE, unshare);
    table.handle(nr::SETNS, setns);
    table.handle(nr::UNAME, uname);
    table.handle(nr::SETHOSTNAME, sethostname);
    table.handle(nr::SETDOMAINNAME, setdomainname);
}

static NEXT_UTS: AtomicU64 = AtomicU64::new(1);

/// A UTS namespace a process made: its host and domain names, and its place among the live ones.
#[derive(Debug)]
pub struct UtsNamespace {
    id: u64,
    names: Lock<(Vec<u8>, Vec<u8>)>,
    live: Arc<AtomicUsize>,
}

impl UtsNamespace {
    /// A copy of `names`: `ENOSPC` while [`MAX_LIVE`] made namespaces live.
    pub fn made(names: (Vec<u8>, Vec<u8>), live: &Arc<AtomicUsize>) -> SysResult<Arc<Self>> {
        if live
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| {
                (n < MAX_LIVE).then_some(n + 1)
            })
            .is_err()
        {
            return Err(Errno::ENOSPC);
        }
        Ok(Arc::new(UtsNamespace {
            id: NEXT_UTS.fetch_add(1, Ordering::Relaxed),
            names: Lock::with_class(names, "proc::ns uts names"),
            live: Arc::clone(live),
        }))
    }

    pub fn id(&self) -> u64 {
        self.id
    }
}

impl Drop for UtsNamespace {
    fn drop(&mut self) {
        self.live.fetch_sub(1, Ordering::AcqRel);
    }
}

/// The live made UTS namespaces, in `kernel.proc`.
pub fn uts_live(kernel: &Kernel) -> &Arc<AtomicUsize> {
    &kernel.proc.uts_live
}

/// A thread's UTS namespace; none is the first.
pub fn uts_of(thread: &Thread) -> Option<Arc<UtsNamespace>> {
    thread.proc.uts.lock().clone()
}

/// The host and domain names a thread sees.
pub fn uts_names(kernel: &Kernel, thread: &Thread) -> (Vec<u8>, Vec<u8>) {
    match uts_of(thread) {
        Some(ns) => ns.names.lock().clone(),
        None => kernel.pseudo.names.lock().clone(),
    }
}

/// Sets the host name (`host`) or the domain name of a thread's UTS namespace.
pub fn set_uts_name(kernel: &Kernel, thread: &Thread, host: bool, value: Vec<u8>) {
    let ns = uts_of(thread);
    let set = |names: &mut (Vec<u8>, Vec<u8>)| {
        if host {
            names.0 = value;
        } else {
            names.1 = value;
        }
    };
    match ns {
        Some(ns) => set(&mut ns.names.lock()),
        None => set(&mut kernel.pseudo.names.lock()),
    }
}

/// A thread's PID namespace for its children: the one `unshare(CLONE_NEWPID)` or a `setns` set,
/// else its process's own.
pub fn pidns_for_children(process: &Process, thread: &Thread) -> Arc<PidNamespace> {
    thread
        .proc
        .pidns_children
        .lock()
        .clone()
        .unwrap_or_else(|| Arc::clone(process.pidns()))
}

/// What one namespace file names.
#[derive(Clone, Debug)]
pub enum NsRef {
    Mnt(Arc<View>),
    /// None is the first.
    Uts(Option<Arc<UtsNamespace>>),
    Ipc(Arc<IpcNamespace>),
    Pid(Arc<PidNamespace>),
    Net(Arc<NetNamespace>),
    /// The first cgroup namespace: the only one.
    Cgroup,
    /// The first user namespace: the only one.
    User,
}

impl NsRef {
    /// The kind's `CLONE_NEW*` flag.
    pub fn flag(&self) -> u64 {
        match self {
            NsRef::Mnt(_) => CLONE_NEWNS,
            NsRef::Uts(_) => CLONE_NEWUTS,
            NsRef::Ipc(_) => CLONE_NEWIPC,
            NsRef::Pid(_) => CLONE_NEWPID,
            NsRef::Net(_) => CLONE_NEWNET,
            NsRef::Cgroup => CLONE_NEWCGROUP,
            NsRef::User => CLONE_NEWUSER,
        }
    }

    /// The link text `/proc/<pid>/ns/<name>` shows: `<type>:[<id>]`, the first namespaces' IDs as
    /// the kernel numbers its initial ones, a made one's above them.
    pub fn link(&self, kernel: &Kernel) -> Vec<u8> {
        const BASE: u64 = 4_026_531_835;
        const MADE: u64 = 4_026_532_000;
        let (kind, id) = match self {
            NsRef::Cgroup => ("cgroup", BASE),
            NsRef::Pid(ns) if ns.is_first() => ("pid", BASE + 1),
            NsRef::Pid(ns) => ("pid", MADE + 0x10_0000 + u64::from(ns.level()) * 0x1000),
            NsRef::User => ("user", BASE + 2),
            NsRef::Uts(None) => ("uts", BASE + 3),
            NsRef::Uts(Some(ns)) => ("uts", MADE + 0x20_0000 + ns.id()),
            NsRef::Ipc(ns) if ns.is_first() => ("ipc", BASE + 4),
            NsRef::Ipc(ns) => ("ipc", MADE + 0x30_0000 + ns.id()),
            NsRef::Net(ns) if Arc::ptr_eq(ns, &kernel.net.first) => ("net", BASE + 5),
            NsRef::Net(ns) => ("net", MADE + 0x40_0000 + u64::from(ns.id() & 0xffff)),
            NsRef::Mnt(v) if v.id() == kernel.fs.first_view.id() => ("mnt", BASE + 6),
            NsRef::Mnt(v) => ("mnt", MADE + 0x50_0000 + (v.id() & 0xf_ffff)),
        };
        format!("{kind}:[{id}]").into_bytes()
    }
}

/// The namespace of `kind` (a name of `/proc/<pid>/ns`) of a process's thread.
pub fn namespace_of(
    kernel: &Kernel,
    process: &Process,
    thread: Option<&Arc<Thread>>,
    kind: &str,
) -> Option<NsRef> {
    let first;
    let thread = match thread {
        Some(t) => t,
        None => {
            first = process.threads().into_iter().next()?;
            &first
        }
    };
    Some(match kind {
        "mnt" => NsRef::Mnt(Arc::clone(&thread.fs.context.get().state().view)),
        "uts" => NsRef::Uts(uts_of(thread)),
        "ipc" => NsRef::Ipc(ipc::namespace_of(kernel, thread)),
        "pid" => NsRef::Pid(Arc::clone(process.pidns())),
        "pid_for_children" => NsRef::Pid(pidns_for_children(process, thread)),
        "net" => NsRef::Net(net::namespace_of(kernel, thread)),
        "cgroup" | "cgroup_for_children" => NsRef::Cgroup,
        "user" => NsRef::User,
        _ => return None,
    })
}

/// `NS_GET_NSTYPE`.
pub const NS_GET_NSTYPE: u32 = 0xb703;

/// A namespace file's object.
#[derive(Debug)]
pub struct NsFile {
    pub ns: NsRef,
    link: Vec<u8>,
}

impl NsFile {
    pub fn new(kernel: &Kernel, ns: NsRef) -> NsFile {
        let link = ns.link(kernel);
        NsFile { ns, link }
    }
}

impl SentryFile for NsFile {
    fn kind(&self) -> SentryKind {
        SentryKind::Other
    }

    fn ioctl(
        &self,
        _ctx: &mut ThreadContext,
        _file: &FileRef,
        request: u32,
        _arg: u64,
    ) -> SysResult<u64> {
        match request {
            NS_GET_NSTYPE => Ok(self.ns.flag()),
            _ => Err(Errno::ENOTTY),
        }
    }

    fn link(&self, _fd: i32) -> Vec<u8> {
        self.link.clone()
    }

    fn stat(&self) -> SysResult<Stat> {
        Ok(Stat {
            dev: crate::fs::types::make_dev(0, 4),
            ino: self.link.iter().fold(0u64, |h, &b| {
                h.wrapping_mul(0x0000_0100_0000_01b3) ^ u64::from(b)
            }),
            mode: crate::fs::types::S_IFREG | 0o444,
            nlink: 1,
            blksize: 4096,
            ..Stat::default()
        })
    }
}

/// A new namespace file of `ns`, read-only.
pub fn ns_file(kernel: &Kernel, ns: NsRef, status: u32) -> Arc<OpenFile> {
    crate::io::file::sentry_file(
        FileKind::Namespace,
        status,
        Arc::new(NsFile::new(kernel, ns)),
        None,
    )
}

/// The namespaces a clone or an `unshare` makes, made before any change.
#[derive(Debug, Default)]
pub struct Made {
    pub net: Option<Arc<NetNamespace>>,
    pub ipc: Option<Arc<IpcNamespace>>,
    pub uts: Option<Arc<UtsNamespace>>,
    pub context: Option<Arc<FsContext>>,
}

/// Makes the namespaces of `flags` other than PID and user for a thread of `ctx`'s: a network
/// namespace through the maker, an IPC namespace, a copy of the caller's UTS names, and for
/// `CLONE_NEWNS` a filesystem context over a copy of the caller's view.
pub fn make_namespaces(ctx: &mut ThreadContext, flags: u64) -> SysResult<Made> {
    let mut made = Made::default();
    if flags & CLONE_NEWNET != 0 {
        made.net = Some(net::new_namespace(&ctx.kernel)?);
    }
    if flags & CLONE_NEWIPC != 0 {
        let uid = ctx.thread.creds.get().fsuid;
        made.ipc = Some(ipc::new_namespace(&ctx.kernel, uid)?);
    }
    if flags & CLONE_NEWUTS != 0 {
        let names = uts_names(&ctx.kernel, &ctx.thread);
        made.uts = Some(UtsNamespace::made(names, uts_live(&ctx.kernel))?);
    }
    if flags & CLONE_NEWNS != 0 {
        let context = fs::context(ctx).clone();
        made.context = Some(fs::copy_for_new_view(&ctx.kernel, &context)?);
    }
    Ok(made)
}

/// A new thread's namespaces: the made ones, else its creator's.
pub fn give_thread(kernel: &Kernel, creator: &Thread, thread: &Thread, made: &Made) {
    let net = made
        .net
        .clone()
        .unwrap_or_else(|| net::namespace_of(kernel, creator));
    if !Arc::ptr_eq(&net, &kernel.net.first) {
        drop(net::set_namespace(thread, net));
    }
    let ipc_ns = made
        .ipc
        .clone()
        .unwrap_or_else(|| ipc::namespace_of(kernel, creator));
    if !ipc_ns.is_first() {
        drop(ipc::set_namespace(thread, ipc_ns));
    }
    let uts = made.uts.clone().or_else(|| uts_of(creator));
    *thread.proc.uts.lock() = uts;
}

/// Whether the calling thread holds `CAP_SYS_ADMIN`.
fn admin(ctx: &ThreadContext) -> bool {
    ctx.thread.creds.get().has(CAP_SYS_ADMIN)
}

/// `unshare(flags)`.
pub fn unshare(ctx: &mut ThreadContext) -> SysResult<u64> {
    let mut flags = ctx.arg(0) & 0xffff_ffff;
    if flags & !UNSHARE_KNOWN != 0 {
        return Err(Errno::EINVAL);
    }
    // A new mount namespace takes a context of its own; a new user namespace would too.
    if flags & CLONE_NEWNS != 0 {
        flags |= CLONE_FS;
    }
    // `CLONE_THREAD`, `CLONE_SIGHAND` and `CLONE_VM`: a no-op where the caller shares none.
    if flags & (CLONE_THREAD | CLONE_SIGHAND | CLONE_VM) != 0 {
        let threads = ctx.process.state.lock().threads.len();
        if threads > 1 {
            return Err(Errno::EINVAL);
        }
        if flags & (CLONE_SIGHAND | CLONE_VM) != 0 && actions_shared(ctx) {
            return Err(Errno::EINVAL);
        }
        if flags & CLONE_VM != 0 && map_shared(ctx) {
            return Err(Errno::EINVAL);
        }
    }
    if flags & (CLONE_NEWALL_UNSHARED) != 0 && !admin(ctx) {
        return Err(Errno::EPERM);
    }
    // No user or cgroup namespace of a process's own is served.
    if flags & (CLONE_NEWUSER | CLONE_NEWCGROUP) != 0 {
        return Err(Errno::EINVAL);
    }
    if flags & CLONE_NEWPID != 0 && ctx.thread.proc.pidns_children.lock().is_some() {
        return Err(Errno::EINVAL);
    }
    // Every new namespace before any change.
    let pidns = if flags & CLONE_NEWPID != 0 {
        Some(PidNamespace::child(
            ctx.process.pidns(),
            ctx.kernel.pidns_live(),
        )?)
    } else {
        None
    };
    let made = make_namespaces(ctx, flags)?;
    // Then, in order: PID for children, network, the undo record, IPC, UTS, the table, the
    // context.
    if let Some(ns) = pidns {
        *ctx.thread.proc.pidns_children.lock() = Some(ns);
    }
    if let Some(ns) = made.net {
        drop(net::set_namespace(&ctx.thread, ns));
    }
    if flags & (CLONE_NEWIPC | CLONE_SYSVSEM) != 0 && ctx.process.state.lock().threads.len() == 1 {
        ipc::let_go_undo(&ctx.kernel, &ctx.process);
    }
    if let Some(ns) = made.ipc {
        drop(ipc::set_namespace(&ctx.thread, ns));
    }
    if let Some(ns) = made.uts {
        let old = ctx.thread.proc.uts.lock().replace(ns);
        drop(old);
    }
    if flags & CLONE_FILES != 0 && fs::fd::table_shared(ctx) {
        let copy = Arc::new(fs::fd::table(ctx).copy());
        drop(fs::fd::replace_table(ctx, copy));
    }
    if let Some(context) = made.context {
        drop(fs::replace_context(ctx, context));
    } else if flags & CLONE_FS != 0 && context_shared(ctx) {
        let copy = Arc::new(fs::context(ctx).copy());
        drop(fs::replace_context(ctx, copy));
    }
    Ok(0)
}

/// Every namespace flag that a process makes with `CAP_SYS_ADMIN` alone.
const CLONE_NEWALL_UNSHARED: u64 = NS_KINDS & !CLONE_NEWUSER;

/// Whether another process shares the caller's signal actions.
fn actions_shared(ctx: &ThreadContext) -> bool {
    Arc::strong_count(&ctx.process.signals.actions.get()) > 2
}

/// Whether another live process shares the caller's address map.
fn map_shared(ctx: &ThreadContext) -> bool {
    Arc::strong_count(&ctx.process.mm.map.get()) > 2
}

/// Whether another thread or process shares the caller's filesystem context.
fn context_shared(ctx: &mut ThreadContext) -> bool {
    let slot = ctx.thread.fs.context.get();
    let mine = fs::context(ctx);
    let own = 2 + usize::from(Arc::ptr_eq(mine, &slot));
    Arc::strong_count(&slot) > own
}

/// `setns(fd, nstype)`.
pub fn setns(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (fd, nstype) = (ctx.arg_i32(0), u64::from(ctx.arg_u32(1)));
    let file = lookup(ctx, fd)?;
    if file.is_path() {
        return Err(Errno::EBADF);
    }
    if let Some(ns) = object_as::<NsFile>(&file).map(|f| f.ns.clone()) {
        if nstype != 0 && nstype != ns.flag() {
            return Err(Errno::EINVAL);
        }
        check_join(ctx, &ns)?;
        join(ctx, ns);
        return Ok(0);
    }
    let Some(target) = super::pidfd::target_of(&file) else {
        return Err(Errno::EINVAL);
    };
    if nstype == 0 || nstype & !NS_KINDS != 0 {
        return Err(Errno::EINVAL);
    }
    let (process, thread) = match target {
        PidfdTarget::Process(p) => {
            let t = p.threads().into_iter().next();
            (p, t)
        }
        PidfdTarget::Thread(t, _) => (t.process().ok_or(Errno::ESRCH)?, Some(t)),
    };
    let thread = match thread {
        Some(t) if process.state.lock().zombie.is_none() => t,
        _ => return Err(Errno::ESRCH),
    };
    let mine = ctx.thread.creds.get();
    if !crate::ptrace::may_access(&mine, &ctx.process, &thread.creds.get(), &process) {
        return Err(Errno::EPERM);
    }
    // Every task is in the first user namespace: joining it is joining the caller's own.
    if nstype & CLONE_NEWUSER != 0 {
        return Err(Errno::EINVAL);
    }
    let order = [
        ("mnt", CLONE_NEWNS),
        ("uts", CLONE_NEWUTS),
        ("ipc", CLONE_NEWIPC),
        ("pid", CLONE_NEWPID),
        ("cgroup", CLONE_NEWCGROUP),
        ("net", CLONE_NEWNET),
    ];
    let mut joins = Vec::new();
    for (name, flag) in order {
        if nstype & flag == 0 {
            continue;
        }
        let ns = namespace_of(&ctx.kernel, &process, Some(&thread), name).ok_or(Errno::ESRCH)?;
        check_join(ctx, &ns)?;
        joins.push(ns);
    }
    for ns in joins {
        join(ctx, ns);
    }
    Ok(0)
}

/// The checks of a join: `CAP_SYS_ADMIN` (`EPERM`); a PID namespace that is the caller's own or
/// below it (`EINVAL`); a mount namespace also needs `CAP_SYS_CHROOT` (`EPERM`) and a context
/// no other task shares (`EINVAL`).
fn check_join(ctx: &mut ThreadContext, ns: &NsRef) -> SysResult<()> {
    match ns {
        NsRef::User => return Err(Errno::EINVAL),
        NsRef::Mnt(_) => {
            let c = ctx.thread.creds.get();
            if !c.has(CAP_SYS_ADMIN) || !c.has(CAP_SYS_CHROOT) {
                return Err(Errno::EPERM);
            }
            if context_shared(ctx) {
                return Err(Errno::EINVAL);
            }
        }
        NsRef::Pid(target) => {
            if !admin(ctx) {
                return Err(Errno::EPERM);
            }
            if !target.is_or_below(ctx.process.pidns()) {
                return Err(Errno::EINVAL);
            }
        }
        _ => {
            if !admin(ctx) {
                return Err(Errno::EPERM);
            }
        }
    }
    Ok(())
}

/// Joins a namespace the checks passed.
fn join(ctx: &mut ThreadContext, ns: NsRef) {
    match ns {
        NsRef::Mnt(view) => {
            let current = Arc::clone(fs::context(ctx));
            let context = fs::context_in_view(&ctx.kernel, &current, view);
            drop(fs::replace_context(ctx, context));
        }
        NsRef::Uts(uts) => {
            let old = std::mem::replace(&mut *ctx.thread.proc.uts.lock(), uts);
            drop(old);
        }
        NsRef::Ipc(ns) => {
            if ctx.process.state.lock().threads.len() == 1 {
                ipc::let_go_undo(&ctx.kernel, &ctx.process);
            }
            drop(ipc::set_namespace(&ctx.thread, ns));
        }
        NsRef::Pid(ns) => {
            let own = Arc::ptr_eq(&ns, ctx.process.pidns());
            let old = std::mem::replace(
                &mut *ctx.thread.proc.pidns_children.lock(),
                (!own).then_some(ns),
            );
            drop(old);
        }
        NsRef::Net(ns) => drop(net::set_namespace(&ctx.thread, ns)),
        NsRef::Cgroup | NsRef::User => {}
    }
}

/// Writes one field of `struct utsname`: the bytes up to 64, then NULs.
fn field(out: &mut [u8], i: usize, value: &[u8]) {
    let n = value.len().min(UTS_FIELD - 1);
    out[i * UTS_FIELD..i * UTS_FIELD + n].copy_from_slice(&value[..n]);
}

/// `uname(buf)`: the names of the caller's UTS namespace; release `6.18.0-sentry` (`2.6.78-sentry`
/// under `UNAME26`), machine `x86_64` (`i686` under `PER_LINUX32`).
pub fn uname(ctx: &mut ThreadContext) -> SysResult<u64> {
    let addr = ctx.arg(0);
    let personality = ctx.process.state.lock().proc.personality;
    let (host, domain) = uts_names(&ctx.kernel, &ctx.thread);
    let mut b = [0u8; UTS_FIELD * 6];
    field(&mut b, 0, b"Linux");
    field(&mut b, 1, &host);
    field(
        &mut b,
        2,
        if personality & UNAME26 != 0 {
            b"2.6.78-sentry"
        } else {
            b"6.18.0-sentry"
        },
    );
    field(&mut b, 3, b"#1 SMP");
    field(
        &mut b,
        4,
        if personality & 0xff == PER_LINUX32 {
            b"i686"
        } else {
            b"x86_64"
        },
    );
    field(&mut b, 5, &domain);
    ctx.space.write(addr, &b).map_err(|_| Errno::EFAULT)?;
    Ok(0)
}

fn set_name(ctx: &mut ThreadContext, host: bool) -> SysResult<u64> {
    if !admin(ctx) {
        return Err(Errno::EPERM);
    }
    let len = ctx.arg_i32(1);
    if !(0..=NAME_MAX as i32).contains(&len) {
        return Err(Errno::EINVAL);
    }
    let mut value = vec![0u8; len as usize];
    if len > 0 {
        ctx.space
            .read(ctx.arg(0), &mut value)
            .map_err(|_| Errno::EFAULT)?;
    }
    set_uts_name(&ctx.kernel, &ctx.thread, host, value);
    Ok(0)
}

/// `sethostname(name, len)`.
pub fn sethostname(ctx: &mut ThreadContext) -> SysResult<u64> {
    set_name(ctx, true)
}

/// `setdomainname(name, len)`.
pub fn setdomainname(ctx: &mut ThreadContext) -> SysResult<u64> {
    set_name(ctx, false)
}

#[cfg(test)]
#[path = "ns.test.rs"]
mod tests;
