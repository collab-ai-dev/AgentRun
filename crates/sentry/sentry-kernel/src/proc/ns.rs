//! Namespaces of a thread beside its PID namespace: `unshare`, `setns`, the namespace files a
//! `setns` takes, UTS namespaces and their calls (`uname`, `sethostname`, `setdomainname`), and
//! the namespaces a clone makes.
//!
//! A thread holds its network, IPC and UTS namespaces (each "none" for the first), its PID
//! namespace for children, and its mount namespace as the view of its filesystem context. Every
//! namespace a call makes is made before any change, so a refusal leaves the caller as it was.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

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
use crate::task::nsnum::NsNumber;
use crate::task::userns::NsRef as UserNsRef;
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

/// A UTS namespace a process made: its host and domain names, and its place among the live ones.
#[derive(Debug)]
pub struct UtsNamespace {
    number: NsNumber,
    names: Lock<(Vec<u8>, Vec<u8>)>,
    live: Arc<AtomicUsize>,
    /// The user namespace that owns it.
    owner: UserNsRef,
}

impl UtsNamespace {
    /// A copy of `names`: `ENOSPC` while [`MAX_LIVE`] made namespaces live.
    pub fn made(names: (Vec<u8>, Vec<u8>), live: &Arc<AtomicUsize>) -> SysResult<Arc<Self>> {
        UtsNamespace::owned(names, live, None)
    }

    /// A copy of `names` owned by user namespace `owner`.
    pub fn owned(
        names: (Vec<u8>, Vec<u8>),
        live: &Arc<AtomicUsize>,
        owner: UserNsRef,
    ) -> SysResult<Arc<Self>> {
        if live
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| {
                (n < MAX_LIVE).then_some(n + 1)
            })
            .is_err()
        {
            return Err(Errno::ENOSPC);
        }
        Ok(Arc::new(UtsNamespace {
            number: NsNumber::default(),
            names: Lock::with_class(names, "proc::ns uts names"),
            live: Arc::clone(live),
            owner,
        }))
    }

    /// The number `/proc/<pid>/ns/uts` shows.
    pub fn number(&self) -> u32 {
        self.number.get()
    }

    pub fn owner(&self) -> &UserNsRef {
        &self.owner
    }
}

/// A cgroup namespace a process made: it roots at the sentry's one cgroup, so it changes no
/// path; it holds its place among the live ones and its owner.
#[derive(Debug)]
pub struct CgroupNamespace {
    number: NsNumber,
    live: Arc<AtomicUsize>,
    owner: UserNsRef,
}

impl CgroupNamespace {
    /// `ENOSPC` while [`MAX_LIVE`] made namespaces live.
    pub fn made(live: &Arc<AtomicUsize>, owner: UserNsRef) -> SysResult<Arc<Self>> {
        if live
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| {
                (n < MAX_LIVE).then_some(n + 1)
            })
            .is_err()
        {
            return Err(Errno::ENOSPC);
        }
        Ok(Arc::new(CgroupNamespace {
            number: NsNumber::default(),
            live: Arc::clone(live),
            owner,
        }))
    }

    /// The number `/proc/<pid>/ns/cgroup` shows.
    pub fn number(&self) -> u32 {
        self.number.get()
    }

    pub fn owner(&self) -> &UserNsRef {
        &self.owner
    }
}

impl Drop for CgroupNamespace {
    fn drop(&mut self) {
        self.live.fetch_sub(1, Ordering::AcqRel);
    }
}

/// A thread's cgroup namespace; none is the first.
pub fn cgroup_of(thread: &Thread) -> Option<Arc<CgroupNamespace>> {
    thread.proc.cgroup.lock().clone()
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
    if host {
        kernel.pseudo.host_name.changed();
    } else {
        kernel.pseudo.domain_name.changed();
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

/// Takes a thread that ended out of the namespaces it held, with no lock held. Each kind has a
/// bound for the whole sandbox, and whoever hears of the end may make the next one.
pub fn leave(thread: &Thread) {
    drop(net::leave_namespace(thread));
    drop(ipc::leave_namespace(thread));
    drop(thread.proc.uts.swap(None));
    drop(thread.proc.cgroup.swap(None));
    drop(thread.proc.pidns_children.swap(None));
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
    /// None is the first.
    Cgroup(Option<Arc<CgroupNamespace>>),
    /// None is the first.
    User(UserNsRef),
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
            NsRef::Cgroup(_) => CLONE_NEWCGROUP,
            NsRef::User(_) => CLONE_NEWUSER,
        }
    }

    /// The kind's name and the namespace's number: the first namespaces' as the kernel numbers its
    /// initial ones, a made one's above them.
    fn shown(&self, kernel: &Kernel) -> (&'static str, u32) {
        const BASE: u32 = 0xEFFF_FFFB;
        match self {
            NsRef::Cgroup(None) => ("cgroup", BASE),
            NsRef::Cgroup(Some(ns)) => ("cgroup", ns.number()),
            NsRef::Pid(ns) if ns.is_first() => ("pid", BASE + 1),
            NsRef::Pid(ns) => ("pid", ns.number()),
            NsRef::User(None) => ("user", BASE + 2),
            NsRef::User(Some(ns)) => ("user", ns.number()),
            NsRef::Uts(None) => ("uts", BASE + 3),
            NsRef::Uts(Some(ns)) => ("uts", ns.number()),
            NsRef::Ipc(ns) if ns.is_first() => ("ipc", BASE + 4),
            NsRef::Ipc(ns) => ("ipc", ns.number()),
            NsRef::Net(ns) if Arc::ptr_eq(ns, &kernel.net.first) => ("net", BASE + 5),
            NsRef::Net(ns) => ("net", ns.number()),
            NsRef::Mnt(v) if v.id() == kernel.fs.first_view.id() => ("mnt", BASE + 6),
            NsRef::Mnt(v) => ("mnt", v.number()),
        }
    }

    /// The link text `/proc/<pid>/ns/<name>` shows: `<type>:[<number>]`.
    pub fn link(&self, kernel: &Kernel) -> Vec<u8> {
        let (kind, number) = self.shown(kernel);
        format!("{kind}:[{number}]").into_bytes()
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
        "cgroup" | "cgroup_for_children" => NsRef::Cgroup(cgroup_of(thread)),
        "user" => NsRef::User(thread.creds.get().userns.clone()),
        _ => return None,
    })
}

/// The namespace file requests.
pub const NS_GET_USERNS: u32 = 0xb701;
pub const NS_GET_PARENT: u32 = 0xb702;
pub const NS_GET_NSTYPE: u32 = 0xb703;
pub const NS_GET_OWNER_UID: u32 = 0xb704;

/// A namespace file's object.
#[derive(Debug)]
pub struct NsFile {
    pub ns: NsRef,
    number: u32,
    link: Vec<u8>,
}

impl NsFile {
    pub fn new(kernel: &Kernel, ns: NsRef) -> NsFile {
        let (link, (_, number)) = (ns.link(kernel), ns.shown(kernel));
        NsFile { ns, number, link }
    }
}

impl SentryFile for NsFile {
    fn kind(&self) -> SentryKind {
        SentryKind::Other
    }

    fn ioctl(
        &self,
        ctx: &mut ThreadContext,
        _file: &FileRef,
        request: u32,
        arg: u64,
    ) -> SysResult<u64> {
        match request {
            NS_GET_NSTYPE => Ok(self.ns.flag()),
            NS_GET_USERNS => {
                let owner = self.ns.owner().ok_or(Errno::EPERM)?;
                visible_user(ctx, &owner)?;
                install_ns(ctx, NsRef::User(owner))
            }
            NS_GET_PARENT => match &self.ns {
                NsRef::User(Some(ns)) => {
                    let parent = ns.parent().clone();
                    visible_user(ctx, &parent)?;
                    install_ns(ctx, NsRef::User(parent))
                }
                NsRef::User(None) => Err(Errno::EPERM),
                NsRef::Pid(ns) => {
                    let parent = ns.parent().cloned().ok_or(Errno::EPERM)?;
                    if !parent.is_or_below(ctx.process.pidns()) {
                        return Err(Errno::EPERM);
                    }
                    install_ns(ctx, NsRef::Pid(parent))
                }
                _ => Err(Errno::EINVAL),
            },
            NS_GET_OWNER_UID => {
                let NsRef::User(ns) = &self.ns else {
                    return Err(Errno::EINVAL);
                };
                let owner = ns.as_ref().map_or(0, |n| n.owner().0);
                let uid = super::userns::uid_out(ctx, owner);
                ctx.space
                    .write(arg, &uid.to_le_bytes())
                    .map_err(|_| Errno::EFAULT)?;
                Ok(0)
            }
            _ => Err(Errno::ENOTTY),
        }
    }

    fn link(&self, _fd: i32) -> Vec<u8> {
        self.link.clone()
    }

    fn stat(&self) -> SysResult<Stat> {
        Ok(Stat {
            dev: crate::fs::types::make_dev(0, 4),
            ino: u64::from(self.number),
            mode: crate::fs::types::S_IFREG | 0o444,
            nlink: 1,
            blksize: 4096,
            ..Stat::default()
        })
    }
}

/// Whether a user namespace lies at or below the caller's: else `EPERM`, as a namespace outside
/// the caller's line is not shown to it.
fn visible_user(ctx: &ThreadContext, ns: &UserNsRef) -> SysResult<()> {
    let mine = ctx.creds().userns.clone();
    let shown = match &mine {
        None => true,
        Some(m) => m.holds(ns),
    };
    if shown { Ok(()) } else { Err(Errno::EPERM) }
}

/// A new read-only, close-on-exec namespace file of `ns` in the caller's table.
fn install_ns(ctx: &mut ThreadContext, ns: NsRef) -> SysResult<u64> {
    let file = ns_file(&ctx.kernel, ns, crate::io::file::O_RDONLY);
    let n = crate::fs::fd::install(ctx, file, 0, true)?;
    Ok(n as u64)
}

impl NsRef {
    /// The user namespace that owns this namespace (a user namespace's own parent); `None` for
    /// the first user namespace, which nothing owns.
    pub fn owner(&self) -> Option<UserNsRef> {
        match self {
            NsRef::User(None) => None,
            NsRef::User(Some(ns)) => Some(ns.parent().clone()),
            NsRef::Uts(Some(ns)) => Some(ns.owner().clone()),
            NsRef::Cgroup(Some(ns)) => Some(ns.owner().clone()),
            NsRef::Mnt(view) => Some(super::userns::by_id(view.owner())),
            NsRef::Ipc(ns) => Some(ns.owner()),
            NsRef::Net(ns) => Some(ns.owner()),
            NsRef::Pid(ns) => Some(ns.owner()),
            NsRef::Uts(None) | NsRef::Cgroup(None) => Some(None),
        }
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
    pub cgroup: Option<Arc<CgroupNamespace>>,
    pub context: Option<Arc<FsContext>>,
    /// The credentials of the user namespace made: every capability in it.
    pub creds: Option<crate::task::Credentials>,
}

/// Makes the namespaces of `flags` other than PID for a thread of `ctx`'s: first a user namespace
/// (the others are then its own), a network namespace through the maker, an IPC namespace, a
/// copy of the caller's UTS names, a cgroup namespace, and for `CLONE_NEWNS` a filesystem context
/// over a copy of the caller's view.
pub fn make_namespaces(ctx: &mut ThreadContext, flags: u64) -> SysResult<Made> {
    let userns = if flags & CLONE_NEWUSER != 0 {
        Some(super::userns::make(ctx)?)
    } else {
        None
    };
    make_namespaces_in(ctx, flags, userns)
}

/// [`make_namespaces`] with the user namespace made already, where `flags` names one.
pub fn make_namespaces_in(
    ctx: &mut ThreadContext,
    flags: u64,
    userns: Option<Arc<crate::task::userns::UserNs>>,
) -> SysResult<Made> {
    let mut made = Made::default();
    if let Some(ns) = userns {
        made.creds = Some(ctx.creds().entering(ns));
    }
    let owner: UserNsRef = made
        .creds
        .as_ref()
        .map_or_else(|| ctx.creds().userns.clone(), |c| c.userns.clone());
    let owner_id = crate::task::userns::id_of(&owner);
    if flags & CLONE_NEWCGROUP != 0 {
        made.cgroup = Some(CgroupNamespace::made(
            &ctx.kernel.proc.cgroup_live,
            owner.clone(),
        )?);
    }
    if flags & CLONE_NEWNET != 0 {
        let creds = ctx.creds();
        let all = creds.capable_over(&None, CAP_SYS_ADMIN);
        let user = (!all).then_some(creds.euid);
        let ns = net::new_namespace(&ctx.kernel, user)?;
        ns.set_owner(owner.clone());
        made.net = Some(ns);
    }
    if flags & CLONE_NEWIPC != 0 {
        let uid = ctx.creds().fsuid;
        let ns = ipc::new_namespace(&ctx.kernel, uid)?;
        ns.set_owner(owner.clone());
        made.ipc = Some(ns);
    }
    if flags & CLONE_NEWUTS != 0 {
        let names = uts_names(&ctx.kernel, &ctx.thread);
        made.uts = Some(UtsNamespace::owned(names, uts_live(&ctx.kernel), owner)?);
    }
    if flags & CLONE_NEWNS != 0 {
        let context = fs::context(ctx).clone();
        made.context = Some(fs::copy_for_new_view(&ctx.kernel, &context, owner_id)?);
    }
    Ok(made)
}

/// The user namespace that owns the namespaces `made` holds: the new user namespace, else the
/// caller's.
pub fn made_owner(ctx: &ThreadContext, made: &Made) -> UserNsRef {
    made.creds
        .as_ref()
        .map_or_else(|| ctx.creds().userns.clone(), |c| c.userns.clone())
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
    let cgroup = made.cgroup.clone().or_else(|| cgroup_of(creator));
    *thread.proc.cgroup.lock() = cgroup;
}

/// Whether the calling thread holds `CAP_SYS_ADMIN` over its own user namespace.
fn admin(ctx: &ThreadContext) -> bool {
    ctx.creds().has_own(CAP_SYS_ADMIN)
}

/// `unshare(flags)`.
pub fn unshare(ctx: &mut ThreadContext) -> SysResult<u64> {
    let mut flags = ctx.arg(0) & 0xffff_ffff;
    if flags & !UNSHARE_KNOWN != 0 {
        return Err(Errno::EINVAL);
    }
    // A new user namespace is the whole process's and takes a context of its own; a new mount
    // namespace takes a context of its own.
    if flags & CLONE_NEWUSER != 0 {
        flags |= CLONE_THREAD | CLONE_FS;
    }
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
    // The capability over the namespace the caller will have: a new user namespace gives every
    // one.
    if flags & CLONE_NEWALL_UNSHARED != 0 && flags & CLONE_NEWUSER == 0 && !admin(ctx) {
        return Err(Errno::EPERM);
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
    if let Some(p) = &pidns {
        p.set_owner(made_owner(ctx, &made));
    }
    // Then, in order: the credentials, PID for children, network, the undo record, IPC, cgroup,
    // UTS, the table, the context.
    if let Some(creds) = made.creds.clone() {
        super::creds::commit_creds(ctx, creds, false);
    }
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
    if let Some(ns) = made.cgroup {
        let old = ctx.thread.proc.cgroup.lock().replace(ns);
        drop(old);
    }
    if let Some(ns) = made.uts {
        let old = ctx.thread.proc.uts.lock().replace(ns);
        drop(old);
    }
    if flags & CLONE_FILES != 0 && fs::fd::table_shared(ctx) {
        // The old table's slots go. A process with another thread leaves both tables naming
        // nothing until an exec: its threads would use two tables in one space.
        let old = fs::fd::table(ctx);
        let others = ctx.process.threads().len() > 1;
        old.clear_slots(others);
        let copy = Arc::new(if others { old.copy_off() } else { old.copy() });
        drop(old);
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
        let creds = ctx.creds().to_arc();
        let entered = check_join(ctx, &creds, &ns)?;
        join(ctx, ns, entered);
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
    let mine = ctx.creds();
    if !crate::ptrace::may_access(&mine, &ctx.process, &thread.creds.get(), &process) {
        return Err(Errno::EPERM);
    }
    // The user namespace first; each later check sees the credentials joining it gives.
    let order = [
        ("user", CLONE_NEWUSER),
        ("mnt", CLONE_NEWNS),
        ("uts", CLONE_NEWUTS),
        ("ipc", CLONE_NEWIPC),
        ("pid", CLONE_NEWPID),
        ("cgroup", CLONE_NEWCGROUP),
        ("net", CLONE_NEWNET),
    ];
    let mut creds = ctx.creds().to_arc();
    let mut entered = None;
    let mut joins = Vec::new();
    for (name, flag) in order {
        if nstype & flag == 0 {
            continue;
        }
        let ns = namespace_of(&ctx.kernel, &process, Some(&thread), name).ok_or(Errno::ESRCH)?;
        if let Some(c) = check_join(ctx, &creds, &ns)? {
            creds = Arc::new(c.clone());
            entered = Some(c);
        }
        joins.push(ns);
    }
    for ns in joins {
        let c = match &ns {
            NsRef::User(_) => entered.take(),
            _ => None,
        };
        join(ctx, ns, c);
    }
    Ok(0)
}

/// Whether `creds` hold `CAP_SYS_ADMIN` over a namespace's owner and over their own namespace.
fn admin_over(creds: &crate::task::Credentials, ns: &NsRef) -> bool {
    let owner = ns.owner().unwrap_or(None);
    creds.capable_over(&owner, CAP_SYS_ADMIN) && creds.has_own(CAP_SYS_ADMIN)
}

/// The checks of a join with `creds`: `CAP_SYS_ADMIN` over the namespace's owner and over their
/// own (`EPERM`); a PID namespace that is the caller's own or below it (`EINVAL`); a mount
/// namespace also needs `CAP_SYS_CHROOT` (`EPERM`) and a context no other task shares (`EINVAL`).
/// A user namespace refuses the caller's own, a process of other threads or a shared context
/// (`EINVAL`) and needs `CAP_SYS_ADMIN` over it (`EPERM`); it answers the credentials of the
/// join.
fn check_join(
    ctx: &mut ThreadContext,
    creds: &crate::task::Credentials,
    ns: &NsRef,
) -> SysResult<Option<crate::task::Credentials>> {
    match ns {
        NsRef::User(target) => {
            if crate::task::userns::same(target, &creds.userns) {
                return Err(Errno::EINVAL);
            }
            if ctx.process.state.lock().threads.len() > 1 || context_shared(ctx) {
                return Err(Errno::EINVAL);
            }
            let Some(target) = target else {
                // The first namespace is an ancestor of every made one: no capability reaches
                // it from below.
                return Err(Errno::EPERM);
            };
            if !creds.capable_over(&Some(Arc::clone(target)), CAP_SYS_ADMIN) {
                return Err(Errno::EPERM);
            }
            return Ok(Some(creds.entering(Arc::clone(target))));
        }
        NsRef::Mnt(_) => {
            if !admin_over(creds, ns) || !creds.has_own(CAP_SYS_CHROOT) {
                return Err(Errno::EPERM);
            }
            if context_shared(ctx) {
                return Err(Errno::EINVAL);
            }
        }
        NsRef::Pid(target) => {
            if !admin_over(creds, ns) {
                return Err(Errno::EPERM);
            }
            if !target.is_or_below(ctx.process.pidns()) {
                return Err(Errno::EINVAL);
            }
        }
        _ => {
            if !admin_over(creds, ns) {
                return Err(Errno::EPERM);
            }
        }
    }
    Ok(None)
}

/// Joins a namespace the checks passed; a user namespace with the credentials its check made.
fn join(ctx: &mut ThreadContext, ns: NsRef, creds: Option<crate::task::Credentials>) {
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
        NsRef::Cgroup(ns) => {
            let old = std::mem::replace(&mut *ctx.thread.proc.cgroup.lock(), ns);
            drop(old);
        }
        NsRef::User(_) => {
            if let Some(c) = creds {
                super::creds::commit_creds(ctx, c, false);
            }
        }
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
    crate::io::user::land(ctx, addr, &b)?;
    Ok(0)
}

fn set_name(ctx: &mut ThreadContext, host: bool) -> SysResult<u64> {
    let owner = uts_of(&ctx.thread).and_then(|u| u.owner().clone());
    if !ctx.creds().capable_over(&owner, CAP_SYS_ADMIN) {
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
