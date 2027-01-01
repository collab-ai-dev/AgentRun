//! System V IPC (semaphores, messages, shared memory as memfds) and POSIX message queues, per IPC
//! namespace.
//!
//! **Owner: step S7 (sockets, network namespaces and IPC, with `net`).** It plugs in at
//! [`register`] (the IPC calls) and its parts of the state objects (`kernel.ipc`: the first IPC
//! namespace and the sentry-wide bounds; `process.ipc`, `state.ipc`: the undo record;
//! `thread.ipc`: the IPC namespace; `ctx.ipc`).
//!
//! **Hooks for the process calls** (`clone`, `unshare`, `setns`, the end of a process):
//! [`new_namespace`] makes a namespace before any change, [`namespace_of`] and [`set_namespace`]
//! read and switch a thread's, [`clone_state`] gives a child its undo record (shared with
//! `CLONE_SYSVSEM`), and [`let_go_undo`] lets a process's record go (its end; `unshare` of
//! `CLONE_NEWIPC` or `CLONE_SYSVSEM` and `setns` of an IPC namespace by a process of one thread).
//!
//! **The address map**: `shmat` maps a segment's memfd through the address map's records, and a
//! segment counts its attachments by the references to the mappings' file records, so a fork, a
//! split and an unmap count with no hook.

pub mod mq;
pub mod msg;
pub mod ns;
pub mod sem;
pub mod shm;

use std::sync::{Arc, OnceLock};

pub use ns::{IpcNamespace, Shared};
pub use sem::UndoRecord;

use crate::context::ThreadContext;
use crate::lock::Lock;
use crate::platform::{CLOCK_REALTIME, Errno, Host, SysResult};
use crate::sys::{CallTable, nr};
use crate::task::{Process, Thread};

/// Registers the IPC calls.
pub(crate) fn register(table: &mut CallTable) {
    table.handle(nr::MSGGET, msg::msgget);
    table.handle(nr::MSGSND, msg::msgsnd);
    table.handle(nr::MSGRCV, msg::msgrcv);
    table.handle(nr::MSGCTL, msg::msgctl);
    table.handle(nr::SEMGET, sem::semget);
    table.handle(nr::SEMOP, sem::semop);
    table.handle(nr::SEMTIMEDOP, sem::semtimedop);
    table.handle(nr::SEMCTL, sem::semctl);
    table.handle(nr::SHMGET, shm::shmget);
    table.handle(nr::SHMAT, shm::shmat);
    table.handle(nr::SHMDT, shm::shmdt);
    table.handle(nr::SHMCTL, shm::shmctl);
    table.handle(nr::MQ_OPEN, mq::mq_open);
    table.handle(nr::MQ_UNLINK, mq::mq_unlink);
    table.handle(nr::MQ_TIMEDSEND, mq::mq_timedsend);
    table.handle(nr::MQ_TIMEDRECEIVE, mq::mq_timedreceive);
    table.handle(nr::MQ_NOTIFY, mq::mq_notify);
    table.handle(nr::MQ_GETSETATTR, mq::mq_getsetattr);
}

/// The sentry-wide part, `kernel.ipc`.
#[derive(Debug, Default)]
pub struct KernelPart {
    shared: Arc<Shared>,
    /// The first namespace, made at the first IPC call.
    first: OnceLock<Arc<IpcNamespace>>,
}

impl KernelPart {
    pub fn new(_host: &Arc<dyn Host>) -> SysResult<KernelPart> {
        Ok(KernelPart::default())
    }

    /// The first IPC namespace.
    pub fn first(&self) -> &Arc<IpcNamespace> {
        self.first
            .get_or_init(|| IpcNamespace::first(Arc::clone(&self.shared)))
    }

    /// The bounds every namespace shares.
    pub fn shared(&self) -> &Arc<Shared> {
        &self.shared
    }
}

/// The process's part, `process.ipc`.
#[derive(Debug, Default)]
pub struct ProcessPart {}

/// The part under the process's state lock, `state.ipc`.
#[derive(Debug, Default)]
pub struct StatePart {
    /// The undo record, made at the first `SEM_UNDO`.
    pub undo: Option<Arc<UndoRecord>>,
}

/// The thread's part, `thread.ipc`.
#[derive(Debug, Default)]
pub struct ThreadPart {
    /// The thread's IPC namespace; none is the first.
    ns: Lock<Option<Arc<IpcNamespace>>>,
}

/// The context's part, `ctx.ipc`.
#[derive(Debug, Default)]
pub struct ContextPart {}

/// A thread's IPC namespace.
pub fn namespace_of(kernel: &crate::kernel::Kernel, thread: &Thread) -> Arc<IpcNamespace> {
    let ns = thread.ipc.ns.lock().clone();
    ns.unwrap_or_else(|| Arc::clone(kernel.ipc.first()))
}

/// Switches a thread's IPC namespace (`clone`, `unshare`, `setns`); answers the old reference,
/// to drop with no lock held.
pub fn set_namespace(thread: &Thread, ns: Arc<IpcNamespace>) -> Option<Arc<IpcNamespace>> {
    thread.ipc.ns.swap(Some(ns))
}

/// Takes a thread that ended out of its IPC namespace; answers the reference it held, to drop with
/// no lock held.
pub fn leave_namespace(thread: &Thread) -> Option<Arc<IpcNamespace>> {
    thread.ipc.ns.swap(None)
}

/// A new namespace made by a process whose filesystem uid is `creator_uid`: `ENOSPC` while
/// 1,024 made namespaces live.
pub fn new_namespace(
    kernel: &crate::kernel::Kernel,
    creator_uid: u32,
) -> SysResult<Arc<IpcNamespace>> {
    IpcNamespace::made(kernel.ipc.shared(), creator_uid)
}

/// The child's undo part: the parent's record shared with `CLONE_SYSVSEM`, else none.
pub fn clone_state(parent: &StatePart, sysvsem: bool) -> StatePart {
    StatePart {
        undo: if sysvsem {
            parent.undo.as_ref().map(UndoRecord::hold)
        } else {
            None
        },
    }
}

/// The process lets its undo record go; the last holder applies it.
pub fn let_go_undo(kernel: &crate::kernel::Kernel, process: &Process) {
    let record = process.state.lock().ipc.undo.take();
    if let Some(r) = record {
        r.let_go(&**kernel.host(), process.id());
    }
}

/// The calling thread's namespace.
pub(crate) fn namespace(ctx: &ThreadContext) -> Arc<IpcNamespace> {
    namespace_of(&ctx.kernel, &ctx.thread)
}

/// The IPC limits `/proc/sys/kernel` shows, read-only: `shmmax`, `shmall`, `shmmni`, `sem` (four
/// numbers with tabs), `msgmax`, `msgmnb` and `msgmni`.
pub fn sysctl(name: &[u8]) -> Option<String> {
    Some(match name {
        b"kernel/shmmax" => shm::SHMMAX.to_string(),
        b"kernel/shmall" => shm::SHMALL.to_string(),
        b"kernel/shmmni" => shm::SHMMNI.to_string(),
        b"kernel/sem" => format!(
            "{}\t{}\t{}\t{}",
            sem::SEMMSL,
            sem::SEMMNS,
            sem::SEMOPM,
            sem::SEMMNI
        ),
        b"kernel/msgmax" => msg::MSGMAX.to_string(),
        b"kernel/msgmnb" => msg::MSGMNB.to_string(),
        b"kernel/msgmni" => msg::MSGMNI.to_string(),
        _ => return None,
    })
}

/// The names of [`sysctl`] below `/proc/sys/kernel`.
pub const SYSCTL_NAMES: [&str; 7] = [
    "shmmax", "shmall", "shmmni", "sem", "msgmax", "msgmnb", "msgmni",
];

/// The real-time clock's seconds.
pub(crate) fn now_secs(ctx: &ThreadContext) -> i64 {
    ctx.host()
        .clock_gettime(CLOCK_REALTIME)
        .map_or(0, |(s, _)| s)
}

/// A table ID as the calling thread's PID namespace sees it, 0 outside it.
pub(crate) fn reader_pid(ctx: &ThreadContext, global: i32) -> i32 {
    if global == 0 {
        return 0;
    }
    ctx.process.pidns().local_id(global).unwrap_or(0)
}

/// The top of the user half: a range past it faults.
pub(crate) const USER_TOP: u64 = 0x7fff_ffff_f000;

/// Reads `len` bytes of the application.
pub(crate) fn read_mem(ctx: &ThreadContext, addr: u64, len: usize) -> SysResult<Vec<u8>> {
    if addr
        .checked_add(len as u64)
        .is_none_or(|end| end > USER_TOP)
    {
        return Err(Errno::EFAULT);
    }
    let mut buf = vec![0u8; len];
    if len > 0 {
        ctx.space.read(addr, &mut buf)?;
    }
    Ok(buf)
}

/// Writes bytes of the application.
pub(crate) fn write_mem(ctx: &ThreadContext, addr: u64, bytes: &[u8]) -> SysResult<()> {
    if addr
        .checked_add(bytes.len() as u64)
        .is_none_or(|end| end > USER_TOP)
    {
        return Err(Errno::EFAULT);
    }
    if bytes.is_empty() {
        return Ok(());
    }
    ctx.space.write(addr, bytes)
}

/// The threads blocked on an object, each once.
#[derive(Debug, Default)]
pub(crate) struct Waiters(Vec<Arc<Thread>>);

impl Waiters {
    pub(crate) fn add(&mut self, thread: &Arc<Thread>) {
        if !self.0.iter().any(|t| Arc::ptr_eq(t, thread)) {
            self.0.push(Arc::clone(thread));
        }
    }

    pub(crate) fn remove(&mut self, thread: &Arc<Thread>) {
        self.0.retain(|t| !Arc::ptr_eq(t, thread));
    }

    /// Every waiter, to wake once the object's lock is free.
    pub(crate) fn take(&mut self) -> Vec<Arc<Thread>> {
        std::mem::take(&mut self.0)
    }
}

/// Wakes threads; the caller holds no lock.
pub(crate) fn wake(host: &dyn Host, threads: Vec<Arc<Thread>>) {
    for t in threads {
        t.wake(host);
    }
}

#[cfg(test)]
#[path = "mod.test.rs"]
mod tests;
