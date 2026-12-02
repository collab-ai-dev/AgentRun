//! System V semaphores and the undo record of a process.

use std::fmt;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Weak};

use super::ns::{
    GetRules, IPC_INFO, IPC_NOWAIT, IPC_RMID, IPC_SET, IPC_STAT, IpcNamespace, Obj, PERM_SIZE,
    Perm, READ, WRITE, get, put_i32, put_i64, put_u64,
};
use super::{namespace, now_secs, read_mem, reader_pid, write_mem};
use crate::context::ThreadContext;
use crate::lock::Lock;
use crate::map::{FastMap, fast_map};
use crate::platform::{Errno, Host, SysResult, monotonic_ns};
use crate::task::{Credentials, Thread};
use crate::wait::{Deadline, WaitEnd, Watch};

/// Semaphores of one set.
pub const SEMMSL: i32 = 32_000;
/// Sets of one namespace.
pub const SEMMNI: usize = 32_000;
/// Semaphores of one namespace, and of all namespaces together.
pub const SEMMNS: u64 = 1_024_000_000;
/// Operations of one call.
pub const SEMOPM: u32 = 500;
/// The largest value.
pub const SEMVMX: i32 = 32_767;
/// The bound of an undo adjustment.
pub const SEMAEM: i32 = SEMVMX;

pub const SEM_UNDO: i16 = 0x1000;

pub const GETPID: i32 = 11;
pub const GETVAL: i32 = 12;
pub const GETALL: i32 = 13;
pub const GETNCNT: i32 = 14;
pub const GETZCNT: i32 = 15;
pub const SETVAL: i32 = 16;
pub const SETALL: i32 = 17;
pub const SEM_STAT: i32 = 18;
pub const SEM_INFO: i32 = 19;
pub const SEM_STAT_ANY: i32 = 20;

/// The size of the set's record.
pub const DS_SIZE: usize = 104;
/// The size of `struct seminfo`.
pub const INFO_SIZE: usize = 40;

/// One semaphore.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sem {
    pub value: i32,
    /// The table ID of the last process that changed it.
    pub pid: i32,
}

/// A thread blocked in `semop`: the operation it waits on.
#[derive(Debug)]
struct Blocked {
    thread: Arc<Thread>,
    num: u16,
    zero: bool,
}

/// A set.
#[derive(Debug)]
pub struct SemSet {
    sems: Vec<Sem>,
    otime: i64,
    ctime: i64,
    /// The adjustments of each undo record that changed the set, by the record's ID.
    adjust: FastMap<u64, Vec<i32>>,
    blocked: Vec<Blocked>,
}

impl SemSet {
    fn new(n: usize, now: i64) -> SemSet {
        SemSet {
            sems: vec![Sem::default(); n],
            otime: 0,
            ctime: now,
            adjust: fast_map(),
            blocked: Vec::new(),
        }
    }

    pub fn len(&self) -> usize {
        self.sems.len()
    }

    pub fn is_empty(&self) -> bool {
        self.sems.is_empty()
    }

    pub fn values(&self) -> Vec<i32> {
        self.sems.iter().map(|s| s.value).collect()
    }

    fn take_blocked(&mut self) -> Vec<Arc<Thread>> {
        self.blocked.drain(..).map(|b| b.thread).collect()
    }

    fn unblock(&mut self, thread: &Arc<Thread>) {
        self.blocked.retain(|b| !Arc::ptr_eq(&b.thread, thread));
    }
}

/// One operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SemOp {
    pub num: u16,
    pub op: i16,
    pub flags: i16,
}

impl SemOp {
    pub fn parse(b: &[u8]) -> SemOp {
        SemOp {
            num: u16::from_le_bytes([b[0], b[1]]),
            op: i16::from_le_bytes([b[2], b[3]]),
            flags: i16::from_le_bytes([b[4], b[5]]),
        }
    }
}

/// What a try of the operations found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Done,
    /// Operation `i` would block.
    Blocks(usize),
    Failed(Errno),
}

/// Tries the operations all or nothing, in order, on a copy; commits them when all go.
pub fn try_ops(set: &mut SemSet, ops: &[SemOp], undo: Option<u64>, pid: i32) -> Outcome {
    let mut values: Vec<i32> = set.sems.iter().map(|s| s.value).collect();
    let mut adjust = undo.map(|u| {
        set.adjust
            .get(&u)
            .cloned()
            .unwrap_or_else(|| vec![0; values.len()])
    });
    for (i, o) in ops.iter().enumerate() {
        let n = o.num as usize;
        let v = values[n];
        if o.op == 0 && v != 0 {
            return Outcome::Blocks(i);
        }
        let r = v + i32::from(o.op);
        if r < 0 {
            return Outcome::Blocks(i);
        }
        if r > SEMVMX {
            return Outcome::Failed(Errno::ERANGE);
        }
        if o.flags & SEM_UNDO != 0
            && let Some(a) = adjust.as_mut()
        {
            let u = a[n] - i32::from(o.op);
            if !(-SEMAEM - 1..=SEMAEM).contains(&u) {
                return Outcome::Failed(Errno::ERANGE);
            }
            a[n] = u;
        }
        values[n] = r;
    }
    for o in ops {
        let s = &mut set.sems[o.num as usize];
        s.value = values[o.num as usize];
        s.pid = pid;
    }
    if let (Some(u), Some(a)) = (undo, adjust)
        && ops.iter().any(|o| o.flags & SEM_UNDO != 0)
    {
        set.adjust.insert(u, a);
    }
    Outcome::Done
}

static NEXT_UNDO: AtomicU64 = AtomicU64::new(1);

/// A process's undo record: the sets it changed with `SEM_UNDO`, each holding the record's
/// adjustments. `CLONE_SYSVSEM` shares it; it is applied when its last holder lets it go.
pub struct UndoRecord {
    id: u64,
    holders: AtomicUsize,
    sets: Lock<Vec<Weak<Obj<SemSet>>>>,
}

impl UndoRecord {
    pub fn new() -> Arc<UndoRecord> {
        Arc::new(UndoRecord {
            id: NEXT_UNDO.fetch_add(1, Ordering::Relaxed),
            holders: AtomicUsize::new(1),
            sets: Lock::new(Vec::new()),
        })
    }

    pub fn id(&self) -> u64 {
        self.id
    }

    /// One more holder (a `clone` with `CLONE_SYSVSEM`).
    pub fn hold(self: &Arc<Self>) -> Arc<UndoRecord> {
        self.holders.fetch_add(1, Ordering::AcqRel);
        Arc::clone(self)
    }

    fn note(&self, set: &Arc<Obj<SemSet>>) {
        let mut sets = self.sets.lock();
        sets.retain(|w| w.strong_count() > 0);
        if !sets.iter().any(|w| w.as_ptr() == Arc::as_ptr(set)) {
            sets.push(Arc::downgrade(set));
        }
    }

    /// A holder lets the record go; the last applies it as process `pid` (a table ID).
    pub fn let_go(&self, host: &dyn Host, pid: i32) {
        if self.holders.fetch_sub(1, Ordering::AcqRel) != 1 {
            return;
        }
        let sets = std::mem::take(&mut *self.sets.lock());
        for set in sets.iter().filter_map(Weak::upgrade) {
            let woken = {
                let mut s = set.state.lock();
                if s.removed {
                    continue;
                }
                let Some(adj) = s.inner.adjust.remove(&self.id) else {
                    continue;
                };
                for (sem, a) in s.inner.sems.iter_mut().zip(adj) {
                    if a != 0 {
                        sem.value = (sem.value + a).clamp(0, SEMVMX);
                        sem.pid = pid;
                    }
                }
                s.inner.take_blocked()
            };
            super::wake(host, woken);
        }
    }
}

impl fmt::Debug for UndoRecord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("UndoRecord")
            .field("id", &self.id)
            .field("holders", &self.holders.load(Ordering::Relaxed))
            .finish()
    }
}

/// `semget`.
pub fn semget(ctx: &mut ThreadContext) -> SysResult<u64> {
    let key = ctx.arg_i32(0);
    let nsems = ctx.arg_i32(1);
    let flags = ctx.arg_i32(2);
    if !(0..=SEMMSL).contains(&nsems) {
        return Err(Errno::EINVAL);
    }
    let ns = namespace(ctx);
    let creds = ctx.thread.creds.get();
    let now = now_secs(ctx);
    let id = get(
        &ns.sem,
        &creds,
        GetRules {
            owner: &ns.owner(),
            key,
            flags,
            check: &|s: &SemSet| {
                if nsems as usize > s.len() {
                    Err(Errno::EINVAL)
                } else {
                    Ok(())
                }
            },
        },
        |reg| {
            if nsems == 0 {
                return Err(Errno::EINVAL);
            }
            let n = nsems as u64;
            take_count(&ns.semaphores, n)?;
            if let Err(e) = take_count(&ns.shared.semaphores, n) {
                ns.semaphores.fetch_sub(n, Ordering::AcqRel);
                return Err(e);
            }
            match reg.insert(
                Perm::new(key, flags, &creds),
                SemSet::new(nsems as usize, now),
            ) {
                Ok(obj) => Ok(obj.id),
                Err(e) => {
                    ns.semaphores.fetch_sub(n, Ordering::AcqRel);
                    ns.shared.semaphores.fetch_sub(n, Ordering::AcqRel);
                    Err(e)
                }
            }
        },
    )?;
    Ok(id as u64)
}

fn take_count(count: &AtomicU64, n: u64) -> SysResult<()> {
    count
        .fetch_update(Ordering::AcqRel, Ordering::Acquire, |c| {
            c.checked_add(n).filter(|&t| t <= SEMMNS)
        })
        .map(|_| ())
        .map_err(|_| Errno::ENOSPC)
}

/// `semop`.
pub fn semop(ctx: &mut ThreadContext) -> SysResult<u64> {
    semtimed(ctx, None)
}

/// `semtimedop`.
pub fn semtimedop(ctx: &mut ThreadContext) -> SysResult<u64> {
    let addr = ctx.arg(3);
    let timeout = if addr == 0 {
        None
    } else {
        let b = read_mem(ctx, addr, 16)?;
        Some((super::ns::get_i64(&b, 0), super::ns::get_i64(&b, 8)))
    };
    semtimed(ctx, timeout)
}

fn semtimed(ctx: &mut ThreadContext, timeout: Option<(i64, i64)>) -> SysResult<u64> {
    let id = ctx.arg_i32(0);
    let addr = ctx.arg(1);
    let nsops = ctx.arg_u32(2);
    if nsops < 1 || id < 0 {
        return Err(Errno::EINVAL);
    }
    if nsops > SEMOPM {
        return Err(Errno::E2BIG);
    }
    let raw = read_mem(ctx, addr, nsops as usize * 6)?;
    let ops: Vec<SemOp> = raw.chunks_exact(6).map(SemOp::parse).collect();
    if let Some((sec, nsec)) = timeout
        && (sec < 0 || !(0..1_000_000_000).contains(&nsec))
    {
        return Err(Errno::EINVAL);
    }
    let deadline = timeout.map(|(sec, nsec)| Deadline {
        at_ns: monotonic_ns(&**ctx.host())
            .saturating_add((sec as u64).saturating_mul(1_000_000_000))
            .saturating_add(nsec as u64),
        slack: true,
    });
    let undos = ops.iter().any(|o| o.flags & SEM_UNDO != 0);
    let alters = ops.iter().any(|o| o.op != 0);
    let max = ops.iter().map(|o| o.num).max().unwrap_or(0) as usize;
    let ns = namespace(ctx);
    let obj = ns.sem.lock().by_id(id)?;
    let creds = ctx.thread.creds.get();
    {
        let s = obj.state.lock();
        if max >= s.inner.len() {
            return Err(Errno::EFBIG);
        }
        if !s
            .perm
            .allows(&creds, &ns.owner(), if alters { WRITE } else { READ })
        {
            return Err(Errno::EACCES);
        }
        if s.removed {
            return Err(Errno::EIDRM);
        }
    }
    let undo = if undos {
        let record = undo_record(ctx);
        record.note(&obj);
        Some(record.id())
    } else {
        None
    };
    let pid = ctx.process.id();
    let host = Arc::clone(ctx.host());
    let mut woken = Vec::new();
    let got = ctx.thread.block_until(&host, deadline, Watch::Park, |_| {
        let mut s = obj.state.lock();
        if s.removed {
            return Some(Err(Errno::EIDRM));
        }
        match try_ops(&mut s.inner, &ops, undo, pid) {
            Outcome::Done => {
                let now = host
                    .clock_gettime(crate::platform::CLOCK_REALTIME)
                    .map_or(0, |(sec, _)| sec);
                s.inner.otime = now;
                if alters {
                    woken = s.inner.take_blocked();
                }
                Some(Ok(0))
            }
            Outcome::Failed(e) => Some(Err(e)),
            Outcome::Blocks(i) => {
                let o = ops[i];
                if o.flags & IPC_NOWAIT as i16 != 0 {
                    return Some(Err(Errno::EAGAIN));
                }
                s.inner.unblock(&ctx.thread);
                s.inner.blocked.push(Blocked {
                    thread: Arc::clone(&ctx.thread),
                    num: o.num,
                    zero: o.op == 0,
                });
                None
            }
        }
    });
    obj.state.lock().inner.unblock(&ctx.thread);
    super::wake(&*host, woken);
    match got {
        Ok(r) => r,
        Err(WaitEnd::Interrupted) => Err(Errno::EINTR),
        Err(WaitEnd::Timeout) => Err(Errno::EAGAIN),
        Err(WaitEnd::Error(e)) => Err(e),
    }
}

/// The calling process's undo record, made at its first use.
fn undo_record(ctx: &ThreadContext) -> Arc<UndoRecord> {
    let mut s = ctx.process.state.lock();
    Arc::clone(s.ipc.undo.get_or_insert_with(UndoRecord::new))
}

/// `semctl`.
pub fn semctl(ctx: &mut ThreadContext) -> SysResult<u64> {
    let id = ctx.arg_i32(0);
    let num = ctx.arg_i32(1);
    let cmd = ctx.arg_i32(2);
    let arg = ctx.arg(3);
    if id < 0 {
        return Err(Errno::EINVAL);
    }
    let ns = namespace(ctx);
    let creds = ctx.thread.creds.get();
    match cmd {
        IPC_INFO | SEM_INFO => {
            let (max, in_use) = {
                let reg = ns.sem.lock();
                (reg.max_index(), reg.in_use())
            };
            let mut info = [0u8; INFO_SIZE];
            put_i32(&mut info, 0, SEMMNS as i32);
            put_i32(&mut info, 4, SEMMNI as i32);
            put_i32(&mut info, 8, SEMMNS as i32);
            put_i32(&mut info, 12, SEMMNS as i32);
            put_i32(&mut info, 16, SEMMSL);
            put_i32(&mut info, 20, SEMOPM as i32);
            put_i32(&mut info, 24, SEMOPM as i32);
            if cmd == SEM_INFO {
                put_i32(&mut info, 28, in_use as i32);
                put_i32(&mut info, 36, ns.semaphores.load(Ordering::Acquire) as i32);
            } else {
                put_i32(&mut info, 28, 20);
                put_i32(&mut info, 36, SEMAEM);
            }
            put_i32(&mut info, 32, SEMVMX);
            write_mem(ctx, arg, &info)?;
            Ok(max as u64)
        }
        IPC_STAT | SEM_STAT | SEM_STAT_ANY => {
            let obj = if cmd == IPC_STAT {
                ns.sem.lock().by_id(id)?
            } else {
                ns.sem.lock().by_index(id)?
            };
            let record = {
                let s = obj.state.lock();
                if cmd != SEM_STAT_ANY && !s.perm.allows(&creds, &ns.owner(), READ) {
                    return Err(Errno::EACCES);
                }
                let mut out = [0u8; DS_SIZE];
                s.perm
                    .encode(&mut out[..PERM_SIZE], &ctx.thread.creds.get().userns);
                put_i64(&mut out, 48, s.inner.otime);
                put_i64(&mut out, 64, s.inner.ctime);
                put_u64(&mut out, 80, s.inner.len() as u64);
                out
            };
            write_mem(ctx, arg, &record)?;
            Ok(if cmd == IPC_STAT { 0 } else { obj.id as u64 })
        }
        IPC_SET => {
            let record = read_mem(ctx, arg, DS_SIZE)?;
            let obj = ns.sem.lock().by_id(id)?;
            let mut s = obj.state.lock();
            if !s.perm.may_change(&creds, &ns.owner()) {
                return Err(Errno::EPERM);
            }
            s.perm.set_from(&record, &creds.userns)?;
            s.inner.ctime = now_secs(ctx);
            Ok(0)
        }
        IPC_RMID => {
            let obj = ns.sem.lock().by_id(id)?;
            let woken = remove(&ns, &obj, &creds)?;
            super::wake(&**ctx.host(), woken);
            Ok(0)
        }
        SETVAL => {
            let value = arg as i32;
            if !(0..=SEMVMX).contains(&value) {
                return Err(Errno::ERANGE);
            }
            let obj = ns.sem.lock().by_id(id)?;
            let woken = {
                let mut s = obj.state.lock();
                if num < 0 || num as usize >= s.inner.len() {
                    return Err(Errno::EINVAL);
                }
                if !s.perm.allows(&creds, &ns.owner(), WRITE) {
                    return Err(Errno::EACCES);
                }
                if s.removed {
                    return Err(Errno::EIDRM);
                }
                let n = num as usize;
                s.inner.sems[n] = Sem {
                    value,
                    pid: ctx.process.id(),
                };
                for adj in s.inner.adjust.values_mut() {
                    adj[n] = 0;
                }
                s.inner.ctime = now_secs(ctx);
                s.inner.take_blocked()
            };
            super::wake(&**ctx.host(), woken);
            Ok(0)
        }
        GETALL | GETVAL | GETPID | GETNCNT | GETZCNT | SETALL => {
            let obj = ns.sem.lock().by_id(id)?;
            let len = {
                let s = obj.state.lock();
                let right = if cmd == SETALL { WRITE } else { READ };
                if !s.perm.allows(&creds, &ns.owner(), right) {
                    return Err(Errno::EACCES);
                }
                s.inner.len()
            };
            match cmd {
                GETALL => {
                    let values = {
                        let s = obj.state.lock();
                        if s.removed {
                            return Err(Errno::EIDRM);
                        }
                        s.inner.values()
                    };
                    let bytes: Vec<u8> = values
                        .iter()
                        .flat_map(|&v| (v as u16).to_le_bytes())
                        .collect();
                    write_mem(ctx, arg, &bytes)?;
                    Ok(0)
                }
                SETALL => {
                    let bytes = read_mem(ctx, arg, len * 2)?;
                    let values: Vec<i32> = bytes
                        .chunks_exact(2)
                        .map(|c| i32::from(u16::from_le_bytes([c[0], c[1]])))
                        .collect();
                    if values.iter().any(|&v| v > SEMVMX) {
                        return Err(Errno::ERANGE);
                    }
                    let woken = {
                        let mut s = obj.state.lock();
                        if s.removed {
                            return Err(Errno::EIDRM);
                        }
                        let pid = ctx.process.id();
                        for (sem, v) in s.inner.sems.iter_mut().zip(values) {
                            *sem = Sem { value: v, pid };
                        }
                        for adj in s.inner.adjust.values_mut() {
                            adj.fill(0);
                        }
                        s.inner.ctime = now_secs(ctx);
                        s.inner.take_blocked()
                    };
                    super::wake(&**ctx.host(), woken);
                    Ok(0)
                }
                _ => {
                    if num < 0 || num as usize >= len {
                        return Err(Errno::EINVAL);
                    }
                    let n = num as usize;
                    let s = obj.state.lock();
                    let v = match cmd {
                        GETVAL => s.inner.sems[n].value,
                        GETPID => reader_pid(ctx, s.inner.sems[n].pid),
                        GETNCNT => count_blocked(&s.inner, n, false),
                        _ => count_blocked(&s.inner, n, true),
                    };
                    Ok(v as u64)
                }
            }
        }
        _ => Err(Errno::EINVAL),
    }
}

fn count_blocked(set: &SemSet, n: usize, zero: bool) -> i32 {
    set.blocked
        .iter()
        .filter(|b| b.num as usize == n && b.zero == zero)
        .count() as i32
}

fn remove(
    ns: &IpcNamespace,
    obj: &Arc<Obj<SemSet>>,
    creds: &Credentials,
) -> SysResult<Vec<Arc<Thread>>> {
    let mut reg = ns.sem.lock();
    let mut s = obj.state.lock();
    if !s.perm.may_change(creds, &ns.owner()) {
        return Err(Errno::EPERM);
    }
    s.removed = true;
    let n = s.inner.len() as u64;
    ns.semaphores.fetch_sub(n, Ordering::AcqRel);
    ns.shared.semaphores.fetch_sub(n, Ordering::AcqRel);
    s.inner.adjust.clear();
    let woken = s.inner.take_blocked();
    drop(s);
    reg.remove(obj);
    Ok(woken)
}

#[cfg(test)]
#[path = "sem.test.rs"]
mod tests;
