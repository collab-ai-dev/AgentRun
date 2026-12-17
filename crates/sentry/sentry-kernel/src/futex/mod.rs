//! Futexes: the queues sharded by word, `FUTEX_WAKE_OP` through the switcher's atomic operation,
//! robust lists and PI hand-off, and the waiter count of the answered wake.
//!
//! **Owner: step S6 (signals, time, futexes, ptrace).** It plugs in at [`register`] (`futex`,
//! `set_robust_list`, `get_robust_list`), [`SpaceFutex`] (its part of the space: the waiter
//! table, the atomic operation on a word) and its parts of the state objects (`kernel.futex`: the
//! sharded queues; `thread.futex`: the robust list and the child-TID address). The end of a
//! thread calls [`thread_exit`] (the robust walk and the child-TID release).

pub mod histogram;
mod pi;
mod robust;
mod table;

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

pub use robust::thread_exit;
pub use table::{Key, SHARDS, Table, Waiter};

use crate::context::{ThreadContext, published};
use crate::mm::AddressMap;
use crate::mm::record::Backing;
use crate::platform::{Answer, Errno, Host, Space, SysResult, monotonic_ns};
use crate::signals::{ns_of, read_timespec, set_restart};
use crate::sys::{CallTable, nr};
use crate::wait::{Deadline, WaitEnd, Watch};

pub const FUTEX_WAIT: u32 = 0;
pub const FUTEX_WAKE: u32 = 1;
pub const FUTEX_FD: u32 = 2;
pub const FUTEX_REQUEUE: u32 = 3;
pub const FUTEX_CMP_REQUEUE: u32 = 4;
pub const FUTEX_WAKE_OP: u32 = 5;
pub const FUTEX_LOCK_PI: u32 = 6;
pub const FUTEX_UNLOCK_PI: u32 = 7;
pub const FUTEX_TRYLOCK_PI: u32 = 8;
pub const FUTEX_WAIT_BITSET: u32 = 9;
pub const FUTEX_WAKE_BITSET: u32 = 10;
pub const FUTEX_WAIT_REQUEUE_PI: u32 = 11;
pub const FUTEX_CMP_REQUEUE_PI: u32 = 12;
pub const FUTEX_LOCK_PI2: u32 = 13;
pub const FUTEX_PRIVATE_FLAG: u32 = 128;
pub const FUTEX_CLOCK_REALTIME: u32 = 256;
pub const FUTEX_CMD_MASK: u32 = !(FUTEX_PRIVATE_FLAG | FUTEX_CLOCK_REALTIME);
pub const FUTEX_BITSET_MATCH_ANY: u32 = u32::MAX;

pub const FUTEX_WAITERS: u32 = 0x8000_0000;
pub const FUTEX_OWNER_DIED: u32 = 0x4000_0000;
pub const FUTEX_TID_MASK: u32 = 0x3fff_ffff;

/// An atomic operation on a 32-bit word of the application; each answers the word before.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AtomicOp {
    CompareExchange {
        expected: u32,
        new: u32,
    },
    Set(u32),
    /// Wrapping.
    Add(u32),
    Or(u32),
    /// Clears the bits.
    AndNot(u32),
    Xor(u32),
}

impl AtomicOp {
    /// The word after the operation on `old`.
    pub const fn apply(self, old: u32) -> u32 {
        match self {
            AtomicOp::CompareExchange { expected, new } => {
                if old == expected {
                    new
                } else {
                    old
                }
            }
            AtomicOp::Set(v) => v,
            AtomicOp::Add(v) => old.wrapping_add(v),
            AtomicOp::Or(v) => old | v,
            AtomicOp::AndNot(v) => old & !v,
            AtomicOp::Xor(v) => old ^ v,
        }
    }
}

/// The futexes' part of the space: the waiter table and its counts, and the atomic operation.
pub trait SpaceFutex {
    /// Makes the space's waiter table where it has none; false: every wake exits.
    fn futex_table(&self) -> bool {
        false
    }

    /// Adds `delta` to the count of the slot of the private word at `addr`, from any thread.
    fn futex_waiters(&self, _addr: u64, _delta: i32) {}

    /// One atomic operation on the 32-bit word at `addr` with the application's protection;
    /// answers the word before.
    fn futex_atomic(&self, addr: u64, op: AtomicOp) -> SysResult<u32>;
}

/// How long a queued waiter looks for its wake before it sleeps, with more than one CPU.
///
/// The look's length decides a regime, not the last few wakes: a sleep takes the thread off its
/// CPU, which starts the next hand-off out of phase and earns another sleep. Two threads handing
/// one word back and forth settle at about a tenth of their waits sleeping with a 3 µs look and at
/// a few in ten thousand with 5 µs, and a sleep costs more than the longer look.
pub const WAIT_SPIN_NS: u64 = 5_000;

/// The look's length: [`WAIT_SPIN_NS`], or in a measurement build the length its environment
/// names.
fn looked_for() -> u64 {
    #[cfg(feature = "futex-histogram")]
    if let Some(v) = std::env::var_os("AGENTRUN_SENTRY_FUTEX_LOOK_NS")
        && let Some(ns) = v.to_str().and_then(|s| s.trim().parse::<u64>().ok())
    {
        return ns;
    }
    WAIT_SPIN_NS
}

/// The sentry-wide part, `kernel.futex`: the table, made at the first use, and the look's length.
#[derive(Debug, Default)]
pub struct KernelPart {
    table: OnceLock<Table>,
    /// The look's length, read at the first wait.
    spin: OnceLock<u64>,
}

impl KernelPart {
    pub fn new(_host: &Arc<dyn Host>) -> SysResult<KernelPart> {
        Ok(KernelPart::default())
    }

    /// The table.
    pub fn table(&self) -> &Table {
        self.table.get_or_init(Table::new)
    }

    /// How long a queued waiter looks for its wake: the look's length where the first waiting
    /// sentry thread may run on more than one CPU, else 0 (a look would hold the CPU its waker
    /// needs). A failed read of the affinity counts no CPU. Kept for the sentry's life.
    pub fn wait_spin_ns(&self, host: &dyn Host) -> u64 {
        *self.spin.get_or_init(|| {
            let mut mask = vec![0u8; host.cpu_mask_size().clamp(8, 1024)];
            let n = host
                .sched_getaffinity(host.gettid(), &mut mask)
                .unwrap_or(0);
            let cpus: u32 = mask[..n.min(mask.len())]
                .iter()
                .map(|b| b.count_ones())
                .sum();
            let ns = if cpus > 1 { looked_for() } else { 0 };
            #[cfg(feature = "futex-histogram")]
            histogram::set_look(ns);
            ns
        })
    }
}

/// The process's part, `process.futex`.
#[derive(Debug, Default)]
pub struct ProcessPart {}

/// The part under the process's state lock, `state.futex`.
#[derive(Debug, Default)]
pub struct StatePart {}

/// The thread's part, `thread.futex`.
#[derive(Debug, Default)]
pub struct ThreadPart {
    /// The robust list's head, 0 for none.
    pub robust_list: AtomicU64,
    /// The child-TID address (`CLONE_CHILD_CLEARTID`, `set_tid_address`), 0 for none.
    pub clear_child_tid: AtomicU64,
}

/// The context's part, `ctx.futex`.
#[derive(Debug, Default)]
pub struct ContextPart {}

/// Registers the futex calls.
pub(crate) fn register(table: &mut CallTable) {
    table.handle(nr::FUTEX, futex);
    table.handle(nr::SET_ROBUST_LIST, robust::set_robust_list);
    table.handle(nr::GET_ROBUST_LIST, robust::get_robust_list);
}

/// The key of the word at `addr` with no address map to look in: a shared operation keys on the
/// space and the address, apart from private ones.
pub fn key_of(space: &dyn Space, addr: u64, private: bool) -> SysResult<Key> {
    key_in(None, space, addr, private)
}

/// The key of the word at `addr`. A shared operation looks the word's mapping up in `map`: a
/// shared file mapping keys on the file's device, inode and offset, shared anonymous memory on
/// its object and offset, so two processes that map one object share the word's waiters; private
/// memory, or an address no mapping holds, keys on the space and the address.
pub fn key_in(
    map: Option<&AddressMap>,
    space: &dyn Space,
    addr: u64,
    private: bool,
) -> SysResult<Key> {
    if addr & 3 != 0 {
        return Err(Errno::EINVAL);
    }
    let id = space.id();
    if private {
        return Ok(Key::Private { space: id, addr });
    }
    let found = map.and_then(|m| m.find(addr)).and_then(|m| {
        let offset = m.offset.wrapping_add(addr - m.start);
        match &m.backing {
            Backing::File(f) if m.shared => Some(Key::File {
                dev: f.dev,
                ino: f.ino,
                offset,
            }),
            Backing::Shared { object } => Some(Key::Anon {
                object: *object,
                offset,
            }),
            _ => None,
        }
    });
    Ok(found.unwrap_or(Key::PrivateShared { space: id, addr }))
}

/// The key of a word of the calling thread: a shared operation looks in its process's map.
pub fn key_for(ctx: &ThreadContext, addr: u64, private: bool) -> SysResult<Key> {
    if private {
        return key_in(None, &*ctx.space, addr, true);
    }
    let map = ctx.process.mm.map.get();
    let m = map.lock();
    key_in(Some(&m), &*ctx.space, addr, false)
}

/// Reads the word at `addr`.
pub(crate) fn read_word(space: &dyn Space, addr: u64) -> SysResult<u32> {
    let mut b = [0u8; 4];
    space.read(addr, &mut b).map_err(|_| Errno::EFAULT)?;
    Ok(u32::from_ne_bytes(b))
}

/// Publishes the switcher's answer of an uncontended private wake, once the space's waiter table
/// exists.
fn publish_answer(ctx: &mut ThreadContext) {
    if ctx.answers.published & published::FUTEX != 0 {
        return;
    }
    if ctx.space.futex_table() && ctx.space.publish(u64::from(nr::FUTEX), Some(Answer::Futex)) {
        ctx.answers.published |= published::FUTEX;
    }
}

/// A timeout's deadline on the monotonic clock: relative, or absolute on the monotonic clock or
/// the real-time clock (converted once).
fn deadline_of(
    ctx: &ThreadContext,
    t: (i64, i64),
    absolute: bool,
    realtime: bool,
    slack: bool,
) -> SysResult<Deadline> {
    let now = ctx.kernel.now_ns();
    let value = ns_of(t);
    let at_ns = if !absolute {
        now.saturating_add(value)
    } else if realtime {
        let (s, ns) = ctx.host().clock_gettime(crate::platform::CLOCK_REALTIME)?;
        let wall = ns_of((s.max(0), ns.max(0)));
        now.saturating_add(value.saturating_sub(wall))
    } else {
        value
    };
    Ok(Deadline { at_ns, slack })
}

/// `futex(uaddr, op, val, timeout, uaddr2, val3)`.
fn futex(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (uaddr, op, val, timeout, uaddr2, val3) = (
        ctx.arg(0),
        ctx.arg_u32(1),
        ctx.arg_u32(2),
        ctx.arg(3),
        ctx.arg(4),
        ctx.arg_u32(5),
    );
    let cmd = op & FUTEX_CMD_MASK;
    let private = op & FUTEX_PRIVATE_FLAG != 0;
    let realtime = op & FUTEX_CLOCK_REALTIME != 0;
    if realtime && cmd != FUTEX_WAIT_BITSET && cmd != FUTEX_LOCK_PI2 {
        if (cmd == FUTEX_WAIT || cmd == FUTEX_LOCK_PI) && timeout != 0 {
            read_timespec(ctx, timeout)?;
        }
        return Err(Errno::ENOSYS);
    }
    publish_answer(ctx);
    match cmd {
        FUTEX_WAIT | FUTEX_WAIT_BITSET => {
            let bitset = if cmd == FUTEX_WAIT {
                FUTEX_BITSET_MATCH_ANY
            } else {
                val3
            };
            if bitset == 0 {
                return Err(Errno::EINVAL);
            }
            let deadline = if timeout != 0 {
                let t = read_timespec(ctx, timeout)?;
                Some(deadline_of(
                    ctx,
                    t,
                    cmd == FUTEX_WAIT_BITSET,
                    realtime,
                    true,
                )?)
            } else {
                None
            };
            wait(ctx, uaddr, val, bitset, deadline, private)
        }
        FUTEX_WAKE | FUTEX_WAKE_BITSET => {
            let bitset = if cmd == FUTEX_WAKE {
                FUTEX_BITSET_MATCH_ANY
            } else {
                val3
            };
            if bitset == 0 {
                return Err(Errno::EINVAL);
            }
            wake(ctx, uaddr, val as i32, bitset, private)
        }
        FUTEX_REQUEUE | FUTEX_CMP_REQUEUE => {
            let cmp = (cmd == FUTEX_CMP_REQUEUE).then_some(val3);
            requeue(
                ctx,
                uaddr,
                uaddr2,
                val as i32,
                timeout as u32 as i32,
                cmp,
                private,
            )
        }
        FUTEX_WAKE_OP => wake_op(
            ctx,
            uaddr,
            uaddr2,
            val as i32,
            timeout as u32 as i32,
            val3,
            private,
        ),
        FUTEX_LOCK_PI | FUTEX_LOCK_PI2 => {
            let deadline = if timeout != 0 {
                let t = read_timespec(ctx, timeout)?;
                let rt = cmd == FUTEX_LOCK_PI || realtime;
                Some(deadline_of(ctx, t, true, rt, false)?)
            } else {
                None
            };
            pi::lock(ctx, uaddr, deadline, false, private)
        }
        FUTEX_TRYLOCK_PI => pi::lock(ctx, uaddr, None, true, private),
        FUTEX_UNLOCK_PI => pi::unlock(ctx, uaddr, private),
        _ => Err(Errno::ENOSYS),
    }
}

/// A wait: count up before the compare (private words of a counted space), compare and queue
/// under the shard's lock, look for the wake, park; on a timeout or an interrupt leave the queue.
/// A word that changed answers with no waiter made.
pub fn wait(
    ctx: &mut ThreadContext,
    addr: u64,
    val: u32,
    bitset: u32,
    deadline: Option<Deadline>,
    private: bool,
) -> SysResult<u64> {
    let key = key_for(ctx, addr, private)?;
    let counted = private && ctx.space.futex_table();
    let slot = key.private_addr().filter(|_| counted);
    if let Some(a) = slot {
        ctx.space.futex_waiters(a, 1);
    }
    let uncount = |ctx: &ThreadContext| {
        if let Some(a) = slot {
            ctx.space.futex_waiters(a, -1);
        }
    };
    let table = ctx.kernel.futex.table();
    let waiter = {
        let mut queues = table.shard(&key).queues.lock();
        let word = match read_word(&*ctx.space, addr) {
            Ok(w) => w,
            Err(e) => {
                drop(queues);
                uncount(ctx);
                return Err(e);
            }
        };
        if word != val {
            drop(queues);
            uncount(ctx);
            return Err(Errno::EAGAIN);
        }
        let waiter = Waiter::new(
            Arc::clone(&ctx.thread),
            key,
            bitset,
            counted.then(|| Arc::clone(&ctx.space)),
            0,
        );
        queues
            .entry(key)
            .or_default()
            .push_back(Arc::clone(&waiter));
        waiter
    };
    let spin = ctx.kernel.futex.wait_spin_ns(&**ctx.kernel.host());
    if spin != 0 && look_for_wake(ctx, &waiter, spin) {
        // The wake took the waiter off its queue and uncounted it.
        return Ok(0);
    }
    waiter.park();
    let ended = ctx
        .thread
        .block_until(ctx.kernel.host(), deadline, Watch::Park, |_| {
            waiter.woken.load(Ordering::SeqCst).then_some(())
        });
    let end = match ended {
        Ok(()) => return Ok(0),
        Err(end) => end,
    };
    if !table::dequeue(table, &waiter, false) {
        return Ok(0);
    }
    match end {
        WaitEnd::Timeout => Err(Errno::ETIMEDOUT),
        WaitEnd::Error(e) => Err(e),
        WaitEnd::Interrupted => match deadline {
            None => Err(Errno::ERESTARTSYS),
            Some(d) => {
                let flags = u64::from(private) | u64::from(d.slack) << 1;
                set_restart(
                    ctx,
                    resume_wait,
                    [addr, u64::from(val), u64::from(bitset), flags, d.at_ns, 0],
                );
                Err(Errno::ERESTART_RESTARTBLOCK)
            }
        },
    }
}

/// The look of a queued waiter for its wake, for up to `ns`, the clock read every 8 looks; an
/// interrupt ends it. Answers whether the wake came. The deadline is not looked at: a wait whose
/// end has passed still looks, then sleeps its slack once.
fn look_for_wake(ctx: &ThreadContext, waiter: &Waiter, ns: u64) -> bool {
    let host = &**ctx.kernel.host();
    let start = monotonic_ns(host);
    let mut looks = 0u32;
    while !ctx.thread.interrupted() {
        if waiter.woken.load(Ordering::SeqCst) {
            #[cfg(feature = "futex-histogram")]
            histogram::caught(monotonic_ns(host).saturating_sub(start));
            return true;
        }
        std::hint::spin_loop();
        looks = looks.wrapping_add(1);
        if looks.is_multiple_of(8) && monotonic_ns(host).saturating_sub(start) >= ns {
            #[cfg(feature = "futex-histogram")]
            histogram::missed();
            break;
        }
    }
    false
}

/// The list of threads a wake of up to `n` waiters takes: room for a few, so the first push
/// under the shard's lock does not allocate.
fn wake_room(n: i64) -> Vec<Arc<crate::task::Thread>> {
    Vec::with_capacity(n.clamp(1, 8) as usize)
}

/// The restart of a timed wait: the block's word, value, bitset, private flag and deadline.
fn resume_wait(ctx: &mut ThreadContext, args: [u64; 6]) -> SysResult<u64> {
    let deadline = Deadline {
        at_ns: args[4],
        slack: args[3] & 2 != 0,
    };
    wait(
        ctx,
        args[0],
        args[1] as u32,
        args[2] as u32,
        Some(deadline),
        args[3] & 1 != 0,
    )
}

fn wake_all(host: &dyn Host, threads: Vec<Arc<crate::task::Thread>>) {
    for t in threads {
        t.wake(host);
    }
}

/// A wake: up to `n` waiters whose bitsets meet `bitset`; 0 or less wakes one. When the ordinary
/// waiters do not fill the count and a PI waiter waits for the word: `EINVAL`, after the
/// ordinary ones were woken.
pub fn wake(ctx: &ThreadContext, addr: u64, n: i32, bitset: u32, private: bool) -> SysResult<u64> {
    let key = key_for(ctx, addr, private)?;
    let table = ctx.kernel.futex.table();
    let mut threads = wake_room(i64::from(n));
    let woken = {
        let mut queues = table.shard(&key).queues.lock();
        table::take_waiters(&mut queues, &key, i64::from(n), bitset, true, &mut threads)
    };
    wake_all(&**ctx.kernel.host(), threads);
    if (woken as i64) < i64::from(n.max(1)) && table.pi_waits(&key) {
        return Err(Errno::EINVAL);
    }
    Ok(woken as u64)
}

/// Wakes one waiter of a key from outside a call (the release of a child-TID word, a robust
/// entry).
pub fn wake_key(kernel: &crate::kernel::Kernel, key: &Key, n: i64) -> usize {
    let table = kernel.futex.table();
    let mut threads = wake_room(n);
    let woken = {
        let mut queues = table.shard(key).queues.lock();
        table::take_waiters(
            &mut queues,
            key,
            n,
            FUTEX_BITSET_MATCH_ANY,
            true,
            &mut threads,
        )
    };
    wake_all(&**kernel.host(), threads);
    woken
}

/// `FUTEX_REQUEUE` and `FUTEX_CMP_REQUEUE`: under both shards' locks, the lower first, the
/// compare; wake the first `n_wake` whatever their bitsets, then move up to `n_requeue`.
fn requeue(
    ctx: &ThreadContext,
    addr: u64,
    addr2: u64,
    n_wake: i32,
    n_requeue: i32,
    cmp: Option<u32>,
    private: bool,
) -> SysResult<u64> {
    if n_wake < 0 || n_requeue < 0 {
        return Err(Errno::EINVAL);
    }
    let from = key_for(ctx, addr, private)?;
    let to = key_for(ctx, addr2, private)?;
    let table = ctx.kernel.futex.table();
    let mut threads = wake_room(i64::from(n_wake));
    let (woken, moved) = {
        let (mut ga, mut gb) = table.lock_two(&from, &to);
        if let Some(expected) = cmp {
            let word = read_word(&*ctx.space, addr)?;
            if word != expected {
                return Err(Errno::EAGAIN);
            }
        }
        let woken = table::take_waiters(
            &mut ga,
            &from,
            i64::from(n_wake),
            FUTEX_BITSET_MATCH_ANY,
            false,
            &mut threads,
        );
        let mut moved = 0;
        if from != to {
            let mut take = Vec::new();
            if let Some(q) = ga.get_mut(&from) {
                while moved < n_requeue as usize {
                    let Some(w) = q.pop_front() else {
                        break;
                    };
                    take.push(w);
                    moved += 1;
                }
                if q.is_empty() {
                    ga.remove(&from);
                }
            }
            let target = match gb.as_mut() {
                Some(g) => &mut **g,
                None => &mut *ga,
            };
            for w in take {
                w.count(&to);
                *w.key.lock() = to;
                target.entry(to).or_default().push_back(Arc::clone(&w));
                w.uncount(&from);
            }
        } else if let Some(q) = ga.get(&from) {
            moved = q.len().min(n_requeue as usize);
        }
        (woken, moved)
    };
    wake_all(&**ctx.kernel.host(), threads);
    let total = woken + moved;
    if (total as i64) < i64::from(n_wake) + i64::from(n_requeue) && table.pi_waits(&from) {
        return Err(Errno::EINVAL);
    }
    Ok(total as u64)
}

/// A 12-bit field, sign-extended.
const fn sign12(v: u32) -> i32 {
    ((v << 20) as i32) >> 20
}

/// `FUTEX_WAKE_OP`: the operation on the second word through the space's atomic operation, then
/// wakes on the first word, and on the second when the comparison of its old value holds.
fn wake_op(
    ctx: &ThreadContext,
    addr: u64,
    addr2: u64,
    n_wake: i32,
    n_wake2: i32,
    encoded: u32,
    private: bool,
) -> SysResult<u64> {
    let key1 = key_for(ctx, addr, private)?;
    let key2 = key_for(ctx, addr2, private)?;
    let op = (encoded >> 28) & 7;
    let cmp = (encoded >> 24) & 15;
    let mut oparg = sign12((encoded >> 12) & 0xfff);
    let cmparg = sign12(encoded & 0xfff);
    if encoded & (1 << 31) != 0 {
        oparg = 1 << (oparg & 31);
    }
    let arg = oparg as u32;
    let atomic = match op {
        0 => AtomicOp::Set(arg),
        1 => AtomicOp::Add(arg),
        2 => AtomicOp::Or(arg),
        3 => AtomicOp::AndNot(arg),
        4 => AtomicOp::Xor(arg),
        _ => return Err(Errno::ENOSYS),
    };
    let table = ctx.kernel.futex.table();
    let mut threads = wake_room(i64::from(n_wake) + i64::from(n_wake2));
    let woken = {
        let (mut ga, mut gb) = table.lock_two(&key1, &key2);
        let old = ctx
            .space
            .futex_atomic(addr2, atomic)
            .map_err(|_| Errno::EFAULT)? as i32;
        let holds = match cmp {
            0 => old == cmparg,
            1 => old != cmparg,
            2 => old < cmparg,
            3 => old <= cmparg,
            4 => old > cmparg,
            5 => old >= cmparg,
            _ => return Err(Errno::ENOSYS),
        };
        let mut woken = table::take_waiters(
            &mut ga,
            &key1,
            i64::from(n_wake),
            FUTEX_BITSET_MATCH_ANY,
            true,
            &mut threads,
        );
        if holds {
            let second = match gb.as_mut() {
                Some(g) => &mut **g,
                None => &mut *ga,
            };
            woken += table::take_waiters(
                second,
                &key2,
                i64::from(n_wake2),
                FUTEX_BITSET_MATCH_ANY,
                true,
                &mut threads,
            );
        }
        woken
    };
    wake_all(&**ctx.kernel.host(), threads);
    Ok(woken as u64)
}

#[cfg(test)]
#[path = "mod.test.rs"]
mod tests;
