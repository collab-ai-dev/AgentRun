//! The dispatch fuzzer's draws driven through the sentry's core in this process, over an
//! in-memory host whose enters hand the core each drawn call: the same seeds, the same children
//! of four threads, the same oracle (no crash, and every child reaped within 20 s of its kill).
//!
//! The test runs briefly by default; `SENTRY_FUZZ_SECONDS`, `SENTRY_FUZZ_SEED` and
//! `SENTRY_FUZZ_CHILD_MS` make a longer run with a seed:
//! `SENTRY_FUZZ_SECONDS=600 cargo test -p agentrun-sentry-fuzz --test in_kernel -- --nocapture`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, HashMap};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicI32, AtomicU32, Ordering};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use agentrun_sentry_fuzz::mix::{
    Bases, CallMix, ChildRng, DRAWS, Draw, ITIMER_PROF, PAGE, PATH_PAGES, POOL_BYTES, POOL_WORDS,
    TIMER_SIGNALS, ThreadPlan,
};
use agentrun_sentry_fuzz::{ParentRng, Tally, cli};
use agentrun_sentry_kernel::exec::ExecFile;
use agentrun_sentry_kernel::fs::{HostFs, SpaceFs};
use agentrun_sentry_kernel::futex::{AtomicOp, SpaceFutex};
use agentrun_sentry_kernel::io::{HostIo, SpaceIo};
use agentrun_sentry_kernel::log::Silent;
use agentrun_sentry_kernel::mm::{HostMm, SpaceMap, SpaceMm};
use agentrun_sentry_kernel::net::{FileStat, HostNet, InMsg, OutMsg};
use agentrun_sentry_kernel::platform::{
    Errno, Exit, FileIdentity, HostCore, POLLIN, POLLOUT, PollEntry, Regs, Space, SpaceCore,
    SysResult, Usage,
};
use agentrun_sentry_kernel::signals::{HostEvents, HostSignals, SI_USER, SigInfo, send_process};
use agentrun_sentry_kernel::{Kernel, KernelConfig, KernelEvent, Listener, SpawnRequest};
use parking_lot::{Condvar, Mutex};

const POOL_AT: u64 = 0x10_0000_0000;
const STACK_AT: u64 = 0x20_0000_0000;
const ENTRY: u64 = 0x40_0080;

/// What every space and the host share: the panics seen, the descriptors, the wakes.
#[derive(Debug, Default)]
struct World {
    panics: Mutex<Vec<String>>,
    next_fd: AtomicI32,
    events: Mutex<HashMap<i32, u64>>,
    wake: Condvar,
    wake_lock: Mutex<()>,
    next_root: Mutex<Option<u64>>,
    tally: Tally,
    started: Instant0,
}

#[derive(Debug)]
struct Instant0(Instant);

impl Default for Instant0 {
    fn default() -> Self {
        Instant0(Instant::now())
    }
}

impl World {
    fn fd(&self) -> i32 {
        1000 + self.next_fd.fetch_add(1, Ordering::Relaxed)
    }

    fn notify(&self) {
        let _g = self.wake_lock.lock();
        self.wake.notify_all();
    }

    fn nap(&self, timeout_ns: Option<u64>) {
        let ms = timeout_ns.map_or(2, |ns| (ns / 1_000_000).clamp(0, 2));
        let mut g = self.wake_lock.lock();
        let _ = self.wake.wait_for(&mut g, Duration::from_millis(ms.max(1)));
    }
}

/// The memory of one address space: mapped ranges and the pages written.
#[derive(Clone, Debug, Default)]
struct Memory {
    ranges: BTreeMap<u64, u64>,
    pages: HashMap<u64, Box<[u8; 4096]>>,
}

impl Memory {
    fn mapped(&self, addr: u64, len: u64) -> bool {
        let end = match addr.checked_add(len) {
            Some(e) => e,
            None => return false,
        };
        let mut at = addr;
        while at < end {
            match self.ranges.range(..=at).next_back() {
                Some((&s, &e)) if s <= at && at < e => at = e,
                _ => return false,
            }
        }
        true
    }

    fn map(&mut self, addr: u64, len: u64) {
        self.unmap(addr, len);
        self.ranges.insert(addr, addr.saturating_add(len));
    }

    fn unmap(&mut self, addr: u64, len: u64) {
        let end = addr.saturating_add(len);
        let hit: Vec<(u64, u64)> = self
            .ranges
            .iter()
            .filter(|&(&s, &e)| s < end && addr < e)
            .map(|(&s, &e)| (s, e))
            .collect();
        for (s, e) in hit {
            self.ranges.remove(&s);
            if s < addr {
                self.ranges.insert(s, addr);
            }
            if end < e {
                self.ranges.insert(end, e);
            }
        }
        self.pages.retain(|&p, _| p + 4096 <= addr || p >= end);
    }

    fn read(&self, addr: u64, buf: &mut [u8]) -> SysResult<()> {
        if !self.mapped(addr, buf.len() as u64) {
            return Err(Errno::EFAULT);
        }
        for (i, b) in buf.iter_mut().enumerate() {
            let a = addr + i as u64;
            *b = self
                .pages
                .get(&(a & !4095))
                .map_or(0, |p| p[(a & 4095) as usize]);
        }
        Ok(())
    }

    fn write(&mut self, addr: u64, buf: &[u8]) -> SysResult<()> {
        if !self.mapped(addr, buf.len() as u64) {
            return Err(Errno::EFAULT);
        }
        for (i, b) in buf.iter().enumerate() {
            let a = addr + i as u64;
            let page = self
                .pages
                .entry(a & !4095)
                .or_insert_with(|| Box::new([0u8; 4096]));
            page[(a & 4095) as usize] = *b;
        }
        Ok(())
    }
}

/// One address space's state that its threads' handles share.
#[derive(Debug, Default)]
struct Shared {
    memory: Mutex<Memory>,
    /// Seeds of threads a clone of the script made, for their handles.
    seeds: Mutex<Vec<u64>>,
    done: AtomicU32,
    threads: AtomicU32,
    bases: Mutex<Bases>,
}

/// What a handle's thread does next.
#[derive(Debug)]
enum Phase {
    /// The first thread of a child: the steps that make its targets and start its threads.
    Setup {
        step: usize,
        seed: u64,
    },
    /// A started thread's own ID first.
    Tid {
        seed: u64,
    },
    Draws {
        mix: CallMix,
        left: u32,
    },
    /// A space the script did not make (an exec's): it ends its process.
    Leave,
}

#[derive(Debug)]
struct FuzzSpace {
    world: Arc<World>,
    shared: Arc<Shared>,
    phase: Mutex<Phase>,
    /// The call the last enter handed out, whose answer the next enter reads.
    last: Mutex<Option<u32>>,
    plan: Mutex<SetupPlan>,
}

/// A child's draws before its threads draw: its signals and threads, in the draws' order.
#[derive(Debug, Default)]
struct SetupPlan {
    child: Option<ChildRng>,
    ignore: bool,
    prof: Option<(u64, Vec<u8>)>,
    threads: Vec<ThreadPlan>,
    first_seed: u64,
    targets: Vec<i64>,
    pid: i32,
    tid: i32,
}

impl FuzzSpace {
    fn new(world: &Arc<World>, shared: Arc<Shared>, phase: Phase) -> FuzzSpace {
        FuzzSpace {
            world: Arc::clone(world),
            shared,
            phase: Mutex::new(phase),
            last: Mutex::new(None),
            plan: Mutex::new(SetupPlan::default()),
        }
    }

    /// The child's pool: drawn words, the path strings, and two strings of the setup's own.
    fn root(world: &Arc<World>, seed: u64) -> FuzzSpace {
        let shared = Arc::new(Shared::default());
        let mut child = ChildRng::new(seed);
        let mut words = vec![0u64; POOL_WORDS];
        child.pool(&mut words);
        {
            let mut m = shared.memory.lock();
            m.map(POOL_AT, POOL_BYTES);
            let mut bytes = Vec::with_capacity(POOL_BYTES as usize);
            for w in &words {
                bytes.extend_from_slice(&w.to_le_bytes());
            }
            m.write(POOL_AT, &bytes).unwrap();
            for (i, p) in PATH_PAGES.iter().enumerate() {
                let mut s = p.to_vec();
                s.push(0);
                m.write(POOL_AT + i as u64 * PAGE, &s).unwrap();
            }
            for (i, p) in [&b"/proc/self/status"[..], b"/dev/null", b"/tmp"]
                .iter()
                .enumerate()
            {
                let mut s = p.to_vec();
                s.push(0);
                m.write(POOL_AT + 12 * PAGE + i as u64 * 64, &s).unwrap();
            }
        }
        *shared.bases.lock() = Bases {
            pool: POOL_AT,
            ..Bases::default()
        };
        let space = FuzzSpace::new(world, shared, Phase::Setup { step: 0, seed });
        space.plan.lock().child = Some(child);
        space
    }

    /// The setup's calls in order; `None` when the setup is over.
    fn setup_call(&self, step: usize, regs: &mut Regs) -> Option<(u32, [u64; 6])> {
        let mut p = self.plan.lock();
        let path = |i: u64| POOL_AT + 12 * PAGE + i * 64;
        let pair_at = POOL_AT + 13 * PAGE;
        let _ = regs;
        let call = match step {
            0 => (39, [0; 6]),
            1 => (186, [0; 6]),
            2 => (434, [p.pid as u64, 0, 0, 0, 0, 0]),
            3 => (257, [(-100i64) as u64, path(0), 0, 0, 0, 0]),
            4 => (257, [(-100i64) as u64, path(1), 2, 0, 0, 0]),
            5 => (257, [(-100i64) as u64, path(2), 0o200_000, 0, 0, 0]),
            6 => (293, [pair_at, 0, 0, 0, 0, 0]),
            7 => (53, [1, 1, 0, pair_at + 8, 0, 0]),
            8 => (290, [0, 0, 0, 0, 0, 0]),
            9 => (41, [2, 2, 0, 0, 0, 0]),
            10 => (291, [0, 0, 0, 0, 0, 0]),
            11..=14 => {
                if !p.ignore {
                    return Some((39, [0; 6]));
                }
                let sig = u64::from(TIMER_SIGNALS[step - 11]);
                let act = POOL_AT + 14 * PAGE;
                (13, [sig, act, 0, 8, 0, 0])
            }
            15 => match &p.prof {
                Some((slot, _)) => (38, [ITIMER_PROF, *slot, 0, 0, 0, 0]),
                None => (39, [0; 6]),
            },
            16..=18 => {
                let t = p.threads.get(step - 16).copied()?;
                if t.clone3 {
                    // A thread by `clone3` gets the same flags through `clone`: the arguments of
                    // `clone3` live in memory the draws do not name.
                }
                self.shared.seeds.lock().push(t.seed);
                (
                    56,
                    [
                        t.flags,
                        STACK_AT + (step as u64) * 0x1_0000,
                        t.parent_tid,
                        t.child_tid,
                        t.tls,
                        0,
                    ],
                )
            }
            _ => {
                p.targets.clear();
                return None;
            }
        };
        Some(call)
    }

    /// Takes the answer of the call the last enter handed out.
    fn answer(&self, step: usize, rax: u64) {
        let mut p = self.plan.lock();
        let v = rax as i64;
        match step {
            0 => p.pid = v as i32,
            1 => p.tid = v as i32,
            2 => {
                // The pidfd; the draws of the signals and threads follow the pool's.
                let bases = {
                    let mut b = self.shared.bases.lock();
                    b.pid = p.pid;
                    b.pidfd = v as i32;
                    *b
                };
                if let Some(mut child) = p.child.take() {
                    let plan = child.signals(&bases);
                    p.ignore = plan.ignore;
                    if let Some(s) = plan.prof_timer {
                        let _ = self.shared.memory.lock().write(s.addr, s.data());
                        p.prof = Some((s.addr, s.data().to_vec()));
                    }
                    p.threads = child.threads(&bases).to_vec();
                    p.first_seed = child.first_seed();
                }
                if p.ignore {
                    let _ = self
                        .shared
                        .memory
                        .lock()
                        .write(POOL_AT + 14 * PAGE, &1u64.to_le_bytes());
                }
            }
            3..=5 | 8..=10 => p.targets.push(v),
            6 | 7 => {
                let at = POOL_AT + 13 * PAGE + if step == 7 { 8 } else { 0 };
                let mut b = [0u8; 8];
                if v >= 0 && self.shared.memory.lock().read(at, &mut b).is_ok() {
                    p.targets
                        .push(i64::from(i32::from_le_bytes([b[0], b[1], b[2], b[3]])));
                    p.targets
                        .push(i64::from(i32::from_le_bytes([b[4], b[5], b[6], b[7]])));
                } else {
                    p.targets.push(v);
                    p.targets.push(v);
                }
            }
            16..=18 if v >= 0 => {
                self.shared.threads.fetch_add(1, Ordering::SeqCst);
            }
            _ => {}
        }
        if step == 10 {
            // Bucket 7's order: status, null, tmp, pipe, pipe, pair, pair, eventfd, udp, epoll.
            let t = &p.targets;
            if t.len() == 10 {
                let order = [t[0], t[1], t[2], t[3], t[4], t[5], t[6], t[7], t[8], t[9]];
                self.shared.bases.lock().targets = order;
            }
        }
    }

    /// The next call of the thread; the exit of the thread or the process when the draws end.
    fn next_call(&self, regs: &mut Regs) -> (u32, [u64; 6]) {
        let rax = regs.rax;
        let mut phase = self.phase.lock();
        if let Some(nr) = self.last.lock().take() {
            self.world.tally.record(nr, rax as i64);
        }
        loop {
            match &mut *phase {
                Phase::Setup { step, seed } => {
                    if *step > 0 {
                        self.answer(*step - 1, rax);
                    }
                    match self.setup_call(*step, regs) {
                        Some(c) => {
                            *step += 1;
                            return c;
                        }
                        None => {
                            let first = self.plan.lock().first_seed;
                            let _ = seed;
                            let tid = self.plan.lock().tid;
                            let bases = *self.shared.bases.lock();
                            self.shared.threads.fetch_add(1, Ordering::SeqCst);
                            *phase = Phase::Draws {
                                mix: CallMix::new(first, bases, tid),
                                left: DRAWS,
                            };
                        }
                    }
                }
                Phase::Tid { seed } => {
                    let seed = *seed;
                    *phase = Phase::Draws {
                        mix: CallMix::new(seed, *self.shared.bases.lock(), 0),
                        left: DRAWS + 1,
                    };
                    return (186, [0; 6]);
                }
                Phase::Draws { mix, left } => {
                    if *left == 0 {
                        let done = self.shared.done.fetch_add(1, Ordering::SeqCst) + 1;
                        let all = self.shared.threads.load(Ordering::SeqCst).max(1);
                        *phase = Phase::Leave;
                        return if done >= all {
                            (231, [0; 6])
                        } else {
                            (60, [0; 6])
                        };
                    }
                    *left -= 1;
                    if let Draw::Call(c) = mix.next_draw() {
                        if let Some(s) = c.slot {
                            let _ = self.shared.memory.lock().write(s.addr, s.data());
                        }
                        return (c.nr, c.args);
                    }
                }
                Phase::Leave => return (231, [0; 6]),
            }
        }
    }
}

impl SpaceCore for FuzzSpace {
    fn enter(&self, regs: &mut Regs) -> SysResult<Exit> {
        let (nr, args) = self.next_call(regs);
        *self.last.lock() = Some(nr);
        regs.rax = u64::from(nr);
        regs.set_args(args);
        Ok(Exit::Syscall { nr: u64::from(nr) })
    }

    fn kick(&self, _tid: i32) -> SysResult<()> {
        Ok(())
    }

    fn read(&self, addr: u64, buf: &mut [u8]) -> SysResult<()> {
        self.shared.memory.lock().read(addr, buf)
    }

    fn write(&self, addr: u64, buf: &[u8]) -> SysResult<()> {
        self.shared.memory.lock().write(addr, buf)
    }

    fn stat(&self) -> SysResult<(u64, u64)> {
        Ok((self.shared.memory.lock().pages.len() as u64, 0))
    }

    fn id(&self) -> usize {
        Arc::as_ptr(&self.shared) as usize
    }
}

impl SpaceMm for FuzzSpace {
    fn map(&self, req: &SpaceMap) -> SysResult<()> {
        if req.len == 0 || req.addr.checked_add(req.len).is_none() {
            return Err(Errno::EINVAL);
        }
        self.shared.memory.lock().map(req.addr, req.len);
        Ok(())
    }

    fn unmap(&self, addr: u64, len: u64) -> SysResult<()> {
        self.shared.memory.lock().unmap(addr, len);
        Ok(())
    }

    fn protect(&self, _addr: u64, _len: u64, _prot: u32) -> SysResult<()> {
        Ok(())
    }

    fn advise(&self, _addr: u64, _len: u64, _advice: i32) -> SysResult<()> {
        Ok(())
    }

    fn remap(&self, old: u64, old_len: u64, new_addr: Option<u64>, new_len: u64) -> SysResult<()> {
        let mut m = self.shared.memory.lock();
        let to = new_addr.unwrap_or(old);
        let keep = old_len.min(new_len).min(1 << 24) as usize;
        let mut bytes = vec![0u8; keep];
        let _ = m.read(old, &mut bytes);
        m.unmap(old, old_len);
        m.map(to, new_len);
        let _ = m.write(to, &bytes);
        Ok(())
    }

    fn set_exe(&self, _fd: i32) -> SysResult<()> {
        Ok(())
    }

    fn fork(&self) -> SysResult<Arc<dyn Space>> {
        let shared = Arc::new(Shared::default());
        *shared.memory.lock() = self.shared.memory.lock().clone();
        *shared.bases.lock() = *self.shared.bases.lock();
        Ok(Arc::new(FuzzSpace::new(&self.world, shared, Phase::Leave)))
    }

    fn handle(&self) -> SysResult<Arc<dyn Space>> {
        let seed = self.shared.seeds.lock().pop();
        let phase = seed.map_or(Phase::Leave, |seed| Phase::Tid { seed });
        Ok(Arc::new(FuzzSpace::new(
            &self.world,
            Arc::clone(&self.shared),
            phase,
        )))
    }
}

impl SpaceFs for FuzzSpace {}

impl SpaceIo for FuzzSpace {
    fn io(&self, op: u32, _fd: i32, ranges: &[(u64, u64)], _offset: u64) -> SysResult<u64> {
        if op == 2 || op == 4 {
            Ok(ranges.iter().map(|r| r.1).sum())
        } else {
            Err(Errno::EAGAIN)
        }
    }
}

impl SpaceFutex for FuzzSpace {
    fn futex_atomic(&self, addr: u64, op: AtomicOp) -> SysResult<u32> {
        let mut m = self.shared.memory.lock();
        let mut b = [0u8; 4];
        m.read(addr, &mut b)?;
        let old = u32::from_le_bytes(b);
        m.write(addr, &op.apply(old).to_le_bytes())?;
        Ok(old)
    }
}

/// The host: real threads, descriptors from a counter, eventfds with their counts, waits that
/// look again within 2 ms.
#[derive(Debug)]
struct FuzzHost {
    world: Arc<World>,
    elf: Vec<u8>,
}

fn guard(world: &Arc<World>, f: impl FnOnce()) {
    if let Err(p) = catch_unwind(AssertUnwindSafe(f)) {
        let msg = p
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| p.downcast_ref::<&str>().map(|s| (*s).to_owned()))
            .unwrap_or_else(|| "a panic".to_owned());
        world.panics.lock().push(msg);
    }
}

impl HostCore for FuzzHost {
    fn create_space(&self) -> SysResult<Arc<dyn Space>> {
        let seed = self.world.next_root.lock().take();
        Ok(match seed {
            Some(s) => Arc::new(FuzzSpace::root(&self.world, s)),
            None => Arc::new(FuzzSpace::new(
                &self.world,
                Arc::new(Shared::default()),
                Phase::Leave,
            )),
        })
    }

    fn spawn(&self, f: Box<dyn FnOnce() + Send>) -> SysResult<()> {
        let w = Arc::clone(&self.world);
        std::thread::Builder::new()
            .stack_size(512 * 1024)
            .spawn(move || guard(&w, f))
            .map(drop)
            .map_err(|_| Errno::EAGAIN)
    }

    fn spawn_tenant(&self, f: Box<dyn FnOnce(bool) + Send>) -> SysResult<()> {
        self.spawn(Box::new(move || f(true)))
    }

    fn gettid(&self) -> i32 {
        thread_local!(static TID: i32 = {
            static NEXT: AtomicI32 = AtomicI32::new(10_000);
            NEXT.fetch_add(1, Ordering::Relaxed)
        });
        TID.with(|t| *t)
    }

    fn park(&self, word: &AtomicU32, expected: u32, timeout_ns: Option<u64>) {
        if word.load(Ordering::SeqCst) == expected {
            self.world.nap(timeout_ns);
        }
    }

    fn unpark(&self, _word: &AtomicU32) {
        self.world.notify();
    }

    fn poll(&self, fds: &mut [PollEntry], timeout_ns: Option<u64>) -> SysResult<usize> {
        let ready = |fds: &mut [PollEntry]| {
            let ev = self.world.events.lock();
            let mut n = 0;
            for f in fds.iter_mut() {
                f.revents = 0;
                if ev.get(&f.fd).is_some_and(|&c| c > 0) {
                    f.revents |= POLLIN & f.events;
                }
                if !ev.contains_key(&f.fd) && f.fd >= 0 {
                    f.revents |= POLLOUT & f.events;
                }
                if f.revents != 0 {
                    n += 1;
                }
            }
            n
        };
        let n = ready(fds);
        if n > 0 || timeout_ns == Some(0) {
            return Ok(n);
        }
        self.world.nap(timeout_ns);
        Ok(ready(fds))
    }

    fn eventfd(&self, initial: u32, _semaphore: bool) -> SysResult<i32> {
        let fd = self.world.fd();
        self.world.events.lock().insert(fd, u64::from(initial));
        Ok(fd)
    }

    fn pipe2(&self, _packet: bool) -> SysResult<(i32, i32)> {
        Ok((self.world.fd(), self.world.fd()))
    }

    fn read(&self, fd: i32, buf: &mut [u8]) -> SysResult<usize> {
        let mut ev = self.world.events.lock();
        match ev.get_mut(&fd) {
            Some(c) if *c > 0 && buf.len() >= 8 => {
                buf[..8].copy_from_slice(&c.to_ne_bytes());
                *c = 0;
                Ok(8)
            }
            _ => Err(Errno::EAGAIN),
        }
    }

    fn write(&self, fd: i32, buf: &[u8]) -> SysResult<usize> {
        if let Some(c) = self.world.events.lock().get_mut(&fd) {
            let mut b = [0u8; 8];
            let n = buf.len().min(8);
            b[..n].copy_from_slice(&buf[..n]);
            *c = c.saturating_add(u64::from_ne_bytes(b));
        }
        self.world.notify();
        Ok(buf.len())
    }

    fn close(&self, fd: i32) {
        self.world.events.lock().remove(&fd);
    }

    fn timerfd_create(&self, _clock: u32) -> SysResult<i32> {
        Ok(self.world.fd())
    }

    fn timerfd_settime(&self, _fd: i32, _flags: u32, _new: [i64; 4]) -> SysResult<[i64; 4]> {
        Ok([0; 4])
    }

    fn clock_gettime(&self, clock: u32) -> SysResult<(i64, i64)> {
        let d = if clock == 0 {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
        } else {
            self.world.started.0.elapsed() + Duration::from_secs(1000)
        };
        Ok((d.as_secs() as i64, i64::from(d.subsec_nanos())))
    }

    fn set_timer_slack(&self, ns: u64) -> SysResult<()> {
        if ns == 0 { Err(Errno::EINVAL) } else { Ok(()) }
    }

    fn wear(&self, _id: Option<&FileIdentity>) -> SysResult<()> {
        Ok(())
    }

    fn fpu_size(&self) -> SysResult<usize> {
        Ok(832)
    }

    fn fpu_get(&self, buf: &mut [u8]) -> SysResult<()> {
        buf.fill(0);
        Ok(())
    }

    fn fpu_set(&self, _buf: Option<&[u8]>) -> SysResult<()> {
        Ok(())
    }

    fn xfeatures(&self) -> u64 {
        3
    }

    fn thread_cpu(&self, _tid: i32) -> SysResult<(u64, u64)> {
        Ok((0, 0))
    }

    fn own_usage(&self) -> SysResult<Usage> {
        Ok(Usage::default())
    }

    fn launcher_rlimits(&self) -> [(u64, u64); 16] {
        let inf = u64::MAX;
        let mut l = [(inf, inf); 16];
        l[3] = (8 << 20, inf);
        l[4] = (0, inf);
        l[6] = (4096, 4096);
        l[7] = (1024, 4096);
        l[8] = (8 << 20, 8 << 20);
        l[11] = (4096, 4096);
        l[12] = (819_200, 819_200);
        l[13] = (0, 0);
        l[14] = (0, 0);
        l
    }

    fn reserved_ranges(&self) -> Vec<(u64, u64)> {
        vec![(0x7f00_0000_0000, 0x7f00_0010_0000)]
    }
}

impl HostMm for FuzzHost {
    fn exec_random(&self, buf: &mut [u8]) -> SysResult<()> {
        for (i, b) in buf.iter_mut().enumerate() {
            *b = (i * 31 + 7) as u8;
        }
        Ok(())
    }

    fn exec_open(&self, _path: &[u8]) -> SysResult<ExecFile> {
        Ok(ExecFile {
            fd: self.world.fd(),
            mode: 0o100_755,
            uid: 0,
            gid: 0,
            dev: 1,
            ino: 2,
            size: self.elf.len() as u64,
            noexec: false,
            nosuid: false,
            unreadable: false,
        })
    }

    fn exec_read(&self, _fd: i32, offset: u64, buf: &mut [u8]) -> SysResult<usize> {
        let at = (offset as usize).min(self.elf.len());
        let n = buf.len().min(self.elf.len() - at);
        buf[..n].copy_from_slice(&self.elf[at..at + n]);
        Ok(n)
    }

    fn sync_data(&self, _fd: i32) -> SysResult<()> {
        Ok(())
    }

    fn membarrier_global(&self) -> SysResult<()> {
        Ok(())
    }
}

impl HostFs for FuzzHost {
    fn dup_min(&self, _fd: i32, _min: i32) -> SysResult<i32> {
        Ok(self.world.fd())
    }
}

impl HostSignals for FuzzHost {
    fn async_prepare(&self) -> SysResult<()> {
        Ok(())
    }

    fn async_poll(&self, timeout_ns: Option<u64>) -> SysResult<bool> {
        self.world.nap(timeout_ns);
        Ok(false)
    }

    fn async_take(&self, _out: &mut HostEvents) -> SysResult<()> {
        Ok(())
    }

    fn timer_create(&self, _clock: i32, _key: u64) -> SysResult<i32> {
        Ok(self.world.fd())
    }

    fn timer_settime(&self, _id: i32, _flags: u32, _new: [i64; 4]) -> SysResult<[i64; 4]> {
        Ok([0; 4])
    }

    fn timer_gettime(&self, _id: i32) -> SysResult<[i64; 4]> {
        Ok([0; 4])
    }

    fn timer_delete(&self, _id: i32) {}

    fn clock_getres(&self, _clock: i32) -> SysResult<(i64, i64)> {
        Ok((0, 1))
    }

    fn adjtimex(&self, _record: &mut [u8; 208]) -> SysResult<i32> {
        Ok(0)
    }

    fn timerfd_gettime(&self, _fd: i32) -> SysResult<[i64; 4]> {
        Ok([0; 4])
    }
}

impl HostIo for FuzzHost {
    fn io_pipe(&self, _packet: bool) -> SysResult<(i32, i32)> {
        Ok((self.world.fd(), self.world.fd()))
    }
    fn io_eventfd(&self, initial: u32, semaphore: bool) -> SysResult<i32> {
        self.eventfd(initial, semaphore)
    }
    fn io_memfd(&self, _name: &[u8], _sealing: bool) -> SysResult<i32> {
        Ok(self.world.fd())
    }
    fn io_read(&self, _fd: i32, _buf: &mut [u8], _offset: Option<u64>) -> SysResult<usize> {
        Err(Errno::EAGAIN)
    }
    fn io_write(&self, _fd: i32, buf: &[u8], _offset: Option<u64>) -> SysResult<usize> {
        Ok(buf.len())
    }
    fn io_lseek(&self, _fd: i32, offset: i64, _whence: u32) -> SysResult<u64> {
        u64::try_from(offset).map_err(|_| Errno::EINVAL)
    }
    fn io_size(&self, _fd: i32) -> SysResult<u64> {
        Ok(0)
    }
    fn io_fionread(&self, _fd: i32) -> SysResult<i32> {
        Ok(0)
    }
    fn io_dup(&self, _fd: i32) -> SysResult<i32> {
        Ok(self.world.fd())
    }
    fn io_fsync(&self, _fd: i32, _data_only: bool) -> SysResult<()> {
        Ok(())
    }
    fn epoll_create(&self) -> SysResult<i32> {
        Ok(self.world.fd())
    }
    fn epoll_ctl(&self, _e: i32, _op: u32, _fd: i32, _ev: u32, _data: u64) -> SysResult<()> {
        Ok(())
    }
    fn epoll_take(&self, _e: i32, out: &mut Vec<(u32, u64)>, _max: usize) -> SysResult<usize> {
        out.clear();
        Ok(0)
    }
    fn io_splice(
        &self,
        _fd_in: i32,
        _off_in: Option<&mut u64>,
        _fd_out: i32,
        _off_out: Option<&mut u64>,
        _len: usize,
        _flags: u32,
    ) -> SysResult<usize> {
        Err(Errno::EAGAIN)
    }
    fn io_tee(&self, _i: i32, _o: i32, _len: usize, _flags: u32) -> SysResult<usize> {
        Err(Errno::EAGAIN)
    }
    fn io_sendfile(
        &self,
        _out_fd: i32,
        _in_fd: i32,
        _offset: Option<&mut u64>,
        _count: usize,
    ) -> SysResult<usize> {
        Ok(0)
    }
    fn io_copy_file_range(
        &self,
        _fd_in: i32,
        _off_in: Option<&mut u64>,
        _fd_out: i32,
        _off_out: Option<&mut u64>,
        _len: usize,
    ) -> SysResult<usize> {
        Ok(0)
    }
    fn inotify_init(&self) -> SysResult<i32> {
        Ok(self.world.fd())
    }
    fn inotify_add_watch(&self, _ifd: i32, _target: i32, _mask: u32) -> SysResult<i32> {
        Ok(1)
    }
    fn inotify_rm_watch(&self, _ifd: i32, _wd: i32) -> SysResult<()> {
        Ok(())
    }
    fn io_random(&self, buf: &mut [u8]) -> SysResult<usize> {
        buf.fill(0x5a);
        Ok(buf.len())
    }
    fn io_fcntl(&self, _fd: i32, _cmd: u32, _arg: u64) -> SysResult<i64> {
        Ok(0)
    }
    fn io_flock(&self, _fd: i32, _op: u32) -> SysResult<()> {
        Ok(())
    }
    fn io_ftruncate(&self, _fd: i32, _len: i64) -> SysResult<()> {
        Ok(())
    }
    fn io_fallocate(&self, _fd: i32, _mode: u32, _offset: i64, _len: i64) -> SysResult<()> {
        Ok(())
    }
    fn io_fadvise(&self, _fd: i32, _offset: i64, _len: i64, _advice: u32) -> SysResult<()> {
        Ok(())
    }
    fn io_sync_file_range(&self, _fd: i32, _o: i64, _n: i64, _flags: u32) -> SysResult<()> {
        Ok(())
    }
    fn guest_proc(&self, _name: &[u8]) -> SysResult<Vec<u8>> {
        Err(Errno::ENOENT)
    }
}

impl HostNet for FuzzHost {
    fn ipc_memfd(&self, _name: &[u8], _size: u64) -> SysResult<i32> {
        Ok(self.world.fd())
    }
    fn net_socket(&self, _family: i32, _ty: i32, _protocol: i32) -> SysResult<i32> {
        Ok(self.world.fd())
    }
    fn net_socketpair(&self, _f: i32, _t: i32, _p: i32) -> SysResult<(i32, i32)> {
        Ok((self.world.fd(), self.world.fd()))
    }
    fn net_bind(&self, _fd: i32, _addr: &[u8]) -> SysResult<()> {
        Ok(())
    }
    fn net_listen(&self, _fd: i32, _backlog: i32) -> SysResult<()> {
        Ok(())
    }
    fn net_accept(&self, _fd: i32) -> SysResult<(i32, Vec<u8>)> {
        Err(Errno::EAGAIN)
    }
    fn net_connect(&self, _fd: i32, _addr: &[u8]) -> SysResult<()> {
        Err(Errno::ECONNREFUSED)
    }
    fn net_sendmsg(&self, _fd: i32, msg: &OutMsg<'_>) -> SysResult<usize> {
        Ok(msg.data.len())
    }
    fn net_recvmsg(&self, _fd: i32, _l: usize, _c: usize, _f: i32) -> SysResult<(usize, InMsg)> {
        Err(Errno::EAGAIN)
    }
    fn net_shutdown(&self, _fd: i32, _how: i32) -> SysResult<()> {
        Ok(())
    }
    fn net_getsockopt(&self, _fd: i32, _l: i32, _n: i32, value: &mut [u8]) -> SysResult<usize> {
        value.fill(0);
        Ok(value.len().min(4))
    }
    fn net_setsockopt(&self, _fd: i32, _l: i32, _n: i32, _v: &[u8]) -> SysResult<()> {
        Ok(())
    }
    fn net_getsockname(&self, _fd: i32) -> SysResult<Vec<u8>> {
        Ok(vec![2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0])
    }
    fn net_getpeername(&self, _fd: i32) -> SysResult<Vec<u8>> {
        Err(Errno::ENOTCONN)
    }
    fn net_set_mode(&self, _fd: i32, _mode: u32) -> SysResult<()> {
        Ok(())
    }
    fn net_unix_key(&self, _path: &[u8]) -> SysResult<(u64, u64)> {
        Err(Errno::ENOENT)
    }
    fn net_file_stat(&self, _fd: i32) -> SysResult<FileStat> {
        Ok(FileStat {
            mode: 0o140_777,
            dev: 9,
            ino: 9,
        })
    }
    fn net_set_nonblock(&self, _fd: i32) -> SysResult<()> {
        Ok(())
    }
    fn net_token(&self) -> SysResult<i32> {
        Ok(self.world.fd())
    }
    fn net_netns_make(&self) -> SysResult<i32> {
        Err(Errno::EOPNOTSUPP)
    }
    fn net_netns_socket(&self, _c: i32, _f: i32, _t: i32, _p: i32) -> SysResult<i32> {
        Err(Errno::ENETDOWN)
    }
}

/// A static program of one loadable segment, as the core's loader takes it.
fn program() -> Vec<u8> {
    let mut b = vec![0xccu8; 0x1000];
    b[..64].fill(0);
    b[..4].copy_from_slice(b"\x7fELF");
    b[4] = 2;
    b[5] = 1;
    b[6] = 1;
    b[16..18].copy_from_slice(&2u16.to_le_bytes());
    b[18..20].copy_from_slice(&62u16.to_le_bytes());
    b[20..24].copy_from_slice(&1u32.to_le_bytes());
    b[24..32].copy_from_slice(&ENTRY.to_le_bytes());
    b[32..40].copy_from_slice(&64u64.to_le_bytes());
    b[52..54].copy_from_slice(&64u16.to_le_bytes());
    b[54..56].copy_from_slice(&56u16.to_le_bytes());
    b[56..58].copy_from_slice(&1u16.to_le_bytes());
    let h = &mut b[64..120];
    h.fill(0);
    h[0..4].copy_from_slice(&1u32.to_le_bytes());
    h[4..8].copy_from_slice(&5u32.to_le_bytes());
    h[16..24].copy_from_slice(&0x40_0000u64.to_le_bytes());
    h[24..32].copy_from_slice(&0x40_0000u64.to_le_bytes());
    h[32..40].copy_from_slice(&0x1000u64.to_le_bytes());
    h[40..48].copy_from_slice(&0x1000u64.to_le_bytes());
    h[48..56].copy_from_slice(&0x1000u64.to_le_bytes());
    b
}

/// The ends the core reports.
#[derive(Debug, Default)]
struct Ends {
    exited: Mutex<Vec<i32>>,
}

impl Listener for Ends {
    fn event(&self, event: &KernelEvent) {
        if let KernelEvent::Exited { pid, .. } = event {
            self.exited.lock().push(*pid);
        }
    }
}

fn env(name: &str, default: u64) -> u64 {
    std::env::var(name)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

/// One run: children one at a time until the time runs out, each killed at its time and reaped
/// within 20 s of the kill.
fn fuzz(seconds: u64, seed: u64, child_time: Duration) -> (u64, u64) {
    let world = Arc::new(World::default());
    let host = Arc::new(FuzzHost {
        world: Arc::clone(&world),
        elf: program(),
    });
    let kernel = Kernel::new(
        host,
        KernelConfig {
            log: Arc::new(Silent),
            guest_record_locks: true,
            features: Default::default(),
        },
    )
    .unwrap();
    let ends = Arc::new(Ends::default());
    kernel.add_listener(ends.clone());
    let mut seeds = ParentRng::new(seed);
    let deadline = Instant::now() + Duration::from_secs(seconds);
    let (mut finished, mut timed_out) = (0u64, 0u64);
    let weak: Weak<Kernel> = Arc::downgrade(&kernel);
    while Instant::now() < deadline {
        *world.next_root.lock() = Some(seeds.child_seed());
        let req = SpawnRequest {
            argv: vec![b"/fuzz".to_vec()],
            cwd: b"/".to_vec(),
            new_session: true,
            ..SpawnRequest::default()
        };
        let pid = match kernel.spawn(req) {
            Ok(p) => p,
            Err(e) => panic!("seed {seed:#x}: the child did not start: {e}"),
        };
        let gone = |pid| ends.exited.lock().contains(&pid);
        let until = Instant::now() + child_time;
        while Instant::now() < until && !gone(pid) {
            std::thread::sleep(Duration::from_millis(2));
        }
        if gone(pid) {
            finished += 1;
        } else {
            timed_out += 1;
            let process = kernel.table.lock().process(pid).cloned();
            if let Some(p) = process {
                let info = SigInfo {
                    signo: 9,
                    code: SI_USER,
                    ..SigInfo::default()
                };
                let _ = send_process(&kernel, &p, info, false);
            }
            let reap = Instant::now() + Duration::from_secs(20);
            while Instant::now() < reap && !gone(pid) {
                std::thread::sleep(Duration::from_millis(2));
            }
            assert!(
                gone(pid),
                "seed {seed:#x}: the child outlived its kill; panics: {:?}",
                world.panics.lock()
            );
        }
        let panics = world.panics.lock().clone();
        assert!(
            panics.is_empty(),
            "seed {seed:#x}: the core panicked: {panics:?}"
        );
    }
    drop(weak);
    println!(
        "fuzz: in-process finished={finished} timed_out={timed_out} calls={} ok={}",
        world.tally.calls.load(Ordering::Relaxed),
        world.tally.ok.load(Ordering::Relaxed)
    );
    (finished, timed_out)
}

#[test]
fn a_short_run_of_the_draws_through_the_core_finds_no_crash_and_no_hang() {
    let seconds = env("SENTRY_FUZZ_SECONDS", 2);
    let seed = env("SENTRY_FUZZ_SEED", cli::DEFAULT_SEED);
    let child_ms = env("SENTRY_FUZZ_CHILD_MS", 300);
    let (finished, timed_out) = fuzz(seconds, seed, Duration::from_millis(child_ms));
    assert!(finished + timed_out > 0, "no child ran");
}
