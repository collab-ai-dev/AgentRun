use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use super::timers::{CpuTimer, alarm_seconds};
use super::*;
use crate::context::ThreadContext;
use crate::platform::{Errno, HostCore};
use crate::serve::serve;
use crate::signals::{
    MARK_TIMER, SIGALRM, SIGKILL, SIGPROF, SIGUSR1, SIGXCPU, SigInfo, send_process,
};
use crate::spawn::SpawnRequest;
use crate::sys::nr;
use crate::task::pending::bit;
use crate::testhost::{SpawnMode, World};

const BUF: u64 = 0x10_0000;

fn sys(ctx: &mut ThreadContext, nr: u32, args: &[u64]) -> i64 {
    let mut a = [0u64; 6];
    a[..args.len()].copy_from_slice(args);
    ctx.regs.set_args(a);
    serve(ctx, u64::from(nr));
    ctx.regs.rax as i64
}

fn err(e: Errno) -> i64 {
    -i64::from(e.0)
}

fn peek(ctx: &ThreadContext, addr: u64, len: usize) -> Vec<u8> {
    let mut b = vec![0u8; len];
    ctx.space.read(addr, &mut b).unwrap();
    b
}

fn spec(interval_ns: u64, value_ns: u64) -> Vec<u8> {
    let mut b = Vec::new();
    for v in [interval_ns, value_ns] {
        b.extend_from_slice(&((v / 1_000_000_000) as i64).to_ne_bytes());
        b.extend_from_slice(&((v % 1_000_000_000) as i64).to_ne_bytes());
    }
    b
}

fn sigevent(value: u64, signo: i32, notify: i32, tid: i32) -> [u8; 64] {
    let mut b = [0u8; 64];
    b[0..8].copy_from_slice(&value.to_ne_bytes());
    b[8..12].copy_from_slice(&signo.to_ne_bytes());
    b[12..16].copy_from_slice(&notify.to_ne_bytes());
    b[16..20].copy_from_slice(&tid.to_ne_bytes());
    b
}

/// A world whose watcher "starts" without a thread: the test takes its rounds.
fn watched_world() -> World {
    let world = World::new();
    world.host.set_spawn(SpawnMode::Answer(0));
    world
}

#[test]
fn a_sleep_of_zero_makes_one_sleep_of_the_host_and_a_zero_timeout_none() {
    let world = World::new();
    let mut ctx = world.context();
    // A slack no load outlasts between the deadline and the look: the sleep itself is 1 ns.
    ctx.thread.set_timer_slack(3_600_000_000_000);
    world.space_of(&ctx).poke(BUF, &[0u8; 16]);
    let parks = world.host.parks.load(Ordering::SeqCst);
    assert_eq!(sys(&mut ctx, nr::NANOSLEEP, &[BUF, 0]), 0);
    assert_eq!(world.host.parks.load(Ordering::SeqCst), parks + 1);
    // An absolute clock_nanosleep to now sleeps the slack once too.
    let (s, n) = world.host.clock_gettime(1).unwrap();
    let mut t = Vec::new();
    t.extend_from_slice(&s.to_ne_bytes());
    t.extend_from_slice(&n.to_ne_bytes());
    world.space_of(&ctx).poke(BUF + 16, &t);
    assert_eq!(
        sys(
            &mut ctx,
            nr::CLOCK_NANOSLEEP,
            &[1, u64::from(TIMER_ABSTIME), BUF + 16, 0]
        ),
        0
    );
    assert_eq!(world.host.parks.load(Ordering::SeqCst), parks + 2);
}

#[test]
fn clock_nanosleep_checks_its_clock_before_the_time() {
    let world = World::new();
    let mut ctx = world.context();
    world.space_of(&ctx).fault_at(8);
    // The time's address faults: a refused clock answers before it is read.
    for (clock, e) in [
        (3u64, Errno::EOPNOTSUPP),
        (4, Errno::EOPNOTSUPP),
        (10, Errno::EINVAL),
        (12, Errno::EINVAL),
        ((-(3i64 << 3) | 3) as u64, Errno::EOPNOTSUPP),
    ] {
        assert_eq!(
            sys(&mut ctx, nr::CLOCK_NANOSLEEP, &[clock, 0, 8, 0]),
            err(e),
            "clock {clock}"
        );
    }
    assert_eq!(
        sys(&mut ctx, nr::CLOCK_NANOSLEEP, &[1, 0, 8, 0]),
        err(Errno::EFAULT)
    );
    let mut bad = spec(0, 0);
    bad[8..16].copy_from_slice(&1_000_000_000i64.to_ne_bytes());
    world.space_of(&ctx).poke(BUF, &bad);
    assert_eq!(
        sys(&mut ctx, nr::CLOCK_NANOSLEEP, &[1, 0, BUF, 0]),
        err(Errno::EINVAL)
    );
    // An alarm clock with no resolution, then its flags and its capability.
    world.space_of(&ctx).poke(BUF, &spec(0, 0)[..16]);
    assert_eq!(
        sys(&mut ctx, nr::CLOCK_NANOSLEEP, &[8, 0, BUF, 0]),
        err(Errno::EOPNOTSUPP)
    );
    world.host.signals.set_alarm_clocks(true);
    assert_eq!(
        sys(&mut ctx, nr::CLOCK_NANOSLEEP, &[8, 2, BUF, 0]),
        err(Errno::EINVAL)
    );
    assert_eq!(
        sys(&mut ctx, nr::CLOCK_NANOSLEEP, &[8, 0, BUF, 0]),
        err(Errno::EPERM)
    );
}

#[test]
fn an_interrupted_relative_sleep_writes_the_time_left_and_restarts_through_its_block() {
    let world = World::new();
    let mut ctx = world.context();
    let space = world.space_of(&ctx);
    space.poke(BUF, &spec(0, 5_000_000_000)[16..]);
    ctx.thread.interrupted.store(true, Ordering::SeqCst);
    assert_eq!(
        sys(&mut ctx, nr::NANOSLEEP, &[BUF, BUF + 16]),
        err(Errno::ERESTART_RESTARTBLOCK)
    );
    let left = peek(&ctx, BUF + 16, 16);
    let secs = i64::from_ne_bytes(left[0..8].try_into().unwrap());
    assert!((4..=5).contains(&secs));
    assert!(ctx.signals.restart.is_some());
    // The restart sleeps the rest; interrupted again, it answers the same code.
    ctx.thread.interrupted.store(true, Ordering::SeqCst);
    assert_eq!(
        sys(&mut ctx, nr::RESTART_SYSCALL, &[]),
        err(Errno::ERESTART_RESTARTBLOCK)
    );
    // An interrupted absolute sleep answers ERESTARTNOHAND.
    ctx.thread.interrupted.store(true, Ordering::SeqCst);
    assert_eq!(
        sys(&mut ctx, nr::CLOCK_NANOSLEEP, &[1, 1, BUF, 0]),
        err(Errno::ERESTARTNOHAND)
    );
    ctx.signals.restart = None;
    assert_eq!(sys(&mut ctx, nr::RESTART_SYSCALL, &[]), err(Errno::EINTR));
}

#[test]
fn clocks_and_the_refused_settings() {
    let world = World::new();
    let mut ctx = world.context();
    world.host.set_cpu(4242, 3_000_000_000, 1_000_000_000);
    assert_eq!(sys(&mut ctx, nr::CLOCK_GETTIME, &[1, BUF]), 0);
    assert_eq!(sys(&mut ctx, nr::CLOCK_GETTIME, &[2, BUF]), 0);
    let b = peek(&ctx, BUF, 16);
    assert_eq!(i64::from_ne_bytes(b[0..8].try_into().unwrap()), 4);
    // The virtual clock of the caller's process: user time only.
    let virt = ((!0i64) << 3) | 1;
    assert_eq!(sys(&mut ctx, nr::CLOCK_GETTIME, &[virt as u64, BUF]), 0);
    let b = peek(&ctx, BUF, 16);
    assert_eq!(i64::from_ne_bytes(b[0..8].try_into().unwrap()), 3);
    assert_eq!(
        sys(&mut ctx, nr::CLOCK_GETTIME, &[10, BUF]),
        err(Errno::EINVAL)
    );
    // A clock by descriptor reads as no clock.
    let fd = ((!3i64) << 3) | 3;
    assert_eq!(
        sys(&mut ctx, nr::CLOCK_GETTIME, &[fd as u64, BUF]),
        err(Errno::EINVAL)
    );
    assert_eq!(sys(&mut ctx, nr::CLOCK_GETRES, &[2, BUF]), 0);
    assert_eq!(peek(&ctx, BUF, 16)[8], 1);
    assert_eq!(
        sys(&mut ctx, nr::CLOCK_SETTIME, &[99, 0]),
        err(Errno::EPERM)
    );
    assert_eq!(sys(&mut ctx, nr::SETTIMEOFDAY, &[0, 0]), err(Errno::EPERM));
    // adjtimex reads the state and refuses a change.
    world.space_of(&ctx).poke(BUF, &[0u8; 208]);
    assert_eq!(sys(&mut ctx, nr::ADJTIMEX, &[BUF]), 0);
    world.space_of(&ctx).poke(BUF, &1u32.to_ne_bytes());
    assert_eq!(sys(&mut ctx, nr::ADJTIMEX, &[BUF]), err(Errno::EPERM));
    world.space_of(&ctx).poke(BUF, &0x8001u32.to_ne_bytes());
    assert_eq!(sys(&mut ctx, nr::ADJTIMEX, &[BUF]), err(Errno::EPERM));
    world.space_of(&ctx).poke(BUF, &0x8000u32.to_ne_bytes());
    assert_eq!(sys(&mut ctx, nr::ADJTIMEX, &[BUF]), err(Errno::EINVAL));
    assert_eq!(
        sys(&mut ctx, nr::CLOCK_ADJTIME, &[1, BUF]),
        err(Errno::EOPNOTSUPP)
    );
    // times: the process's ticks.
    assert!(sys(&mut ctx, nr::TIMES, &[BUF]) > 0);
    let b = peek(&ctx, BUF, 32);
    assert_eq!(u64::from_ne_bytes(b[0..8].try_into().unwrap()), 300);
    assert_eq!(u64::from_ne_bytes(b[8..16].try_into().unwrap()), 100);
}

#[test]
fn a_thread_cpu_time_never_goes_back() {
    let world = World::new();
    let ctx = world.context();
    world.host.set_cpu(4242, 100, 50);
    assert_eq!(process_times(&world.kernel, &ctx.process), (100, 50));
    // The system time fell by a tick and the user time rose: no read goes back.
    world.host.set_cpu(4242, 120, 40);
    let (u, s) = process_times(&world.kernel, &ctx.process);
    assert!(u >= 100 && s >= 50 && u + s == 160);
}

#[test]
fn timer_create_reads_the_whole_sigevent_and_checks_it() {
    let world = watched_world();
    let mut ctx = world.context();
    let space = world.space_of(&ctx);
    space.fault_at(BUF + 63);
    assert_eq!(
        sys(&mut ctx, nr::TIMER_CREATE, &[1, BUF, BUF + 0x100]),
        err(Errno::EFAULT)
    );
    let ctx2 = world.context();
    let mut ctx = ctx2;
    let space = world.space_of(&ctx);
    space.poke(BUF, &sigevent(0, SIGUSR1 as i32, 0, 0));
    assert_eq!(
        sys(&mut ctx, nr::TIMER_CREATE, &[4, BUF, BUF + 0x100]),
        err(Errno::EOPNOTSUPP)
    );
    assert_eq!(
        sys(&mut ctx, nr::TIMER_CREATE, &[10, BUF, BUF + 0x100]),
        err(Errno::EINVAL)
    );
    space.poke(BUF, &sigevent(0, SIGUSR1 as i32, 3, 0));
    assert_eq!(
        sys(&mut ctx, nr::TIMER_CREATE, &[1, BUF, BUF + 0x100]),
        err(Errno::EINVAL)
    );
    space.poke(BUF, &sigevent(0, 0, 0, 0));
    assert_eq!(
        sys(&mut ctx, nr::TIMER_CREATE, &[1, BUF, BUF + 0x100]),
        err(Errno::EINVAL)
    );
    // A silent timer needs no signal.
    space.poke(BUF, &sigevent(0, 0, 1, 0));
    assert_eq!(sys(&mut ctx, nr::TIMER_CREATE, &[1, BUF, BUF + 0x100]), 0);
    // Every failure gave its charge back.
    assert_eq!(world.kernel.time.timers_of(0), 1);
    // An invalid setting never reaches the guest; an unknown timer answers after it.
    let mut bad = spec(0, 1);
    bad[8..16].copy_from_slice(&(-1i64).to_ne_bytes());
    space.poke(BUF, &bad);
    assert_eq!(
        sys(&mut ctx, nr::TIMER_SETTIME, &[77, 0, BUF, 0]),
        err(Errno::EINVAL)
    );
    assert_eq!(
        sys(&mut ctx, nr::TIMER_SETTIME, &[0, 0, 0, 0]),
        err(Errno::EINVAL)
    );
    assert_eq!(sys(&mut ctx, nr::TIMER_DELETE, &[77]), err(Errno::EINVAL));
    assert_eq!(
        sys(&mut ctx, nr::TIMER_GETOVERRUN, &[77]),
        err(Errno::EINVAL)
    );
    assert_eq!(sys(&mut ctx, nr::TIMER_DELETE, &[0]), 0);
    assert_eq!(world.kernel.time.timers_of(0), 0);
}

#[test]
fn the_timers_of_a_user_count_against_its_limit() {
    let world = watched_world();
    let mut ctx = {
        let made = world
            .made_with(&SpawnRequest {
                argv: vec![b"/bin/true".to_vec()],
                rlimits: vec![(11, 2, 2)],
                ..SpawnRequest::default()
            })
            .unwrap();
        ThreadContext::new(
            Arc::clone(&world.kernel),
            made.thread,
            made.process,
            made.space,
        )
    };
    for _ in 0..2 {
        assert_eq!(sys(&mut ctx, nr::TIMER_CREATE, &[1, 0, BUF]), 0);
    }
    assert_eq!(
        sys(&mut ctx, nr::TIMER_CREATE, &[1, 0, BUF]),
        err(Errno::EAGAIN)
    );
    assert_eq!(sys(&mut ctx, nr::TIMER_DELETE, &[1]), 0);
    assert_eq!(sys(&mut ctx, nr::TIMER_CREATE, &[1, 0, BUF]), 0);
    // An exec ends the POSIX timers and keeps the alarm.
    assert_eq!(sys(&mut ctx, nr::ALARM, &[100]), 0);
    exec_timers(&world.kernel, &ctx.process);
    assert_eq!(world.kernel.time.timers_of(0), 0);
    assert_eq!(ctx.process.time.timers.lock().count(), 0);
    assert_eq!(sys(&mut ctx, nr::ALARM, &[0]), 100);
}

#[test]
fn a_timer_expires_by_the_hosts_clock_with_its_overrun() {
    let world = watched_world();
    let mut ctx = world.context();
    let space = world.space_of(&ctx);
    space.poke(BUF, &sigevent(7, SIGUSR1 as i32, 0, 0));
    assert_eq!(sys(&mut ctx, nr::TIMER_CREATE, &[1, BUF, BUF + 0x100]), 0);
    let id = u32::from_ne_bytes(peek(&ctx, BUF + 0x100, 4).try_into().unwrap());
    assert_eq!(id, 0);
    ctx.thread
        .signals
        .blocked
        .store(bit(SIGUSR1), Ordering::SeqCst);
    space.poke(BUF, &spec(1_000_000, 1_000_000));
    assert_eq!(sys(&mut ctx, nr::TIMER_SETTIME, &[0, 0, BUF, 0]), 0);
    std::thread::sleep(Duration::from_millis(5));
    world.kernel.signals.watcher.take_round(&world.kernel);
    assert!(ctx.process.signals.pending.has(SIGUSR1));
    // A second expiry while the signal waits grows its overrun.
    std::thread::sleep(Duration::from_millis(3));
    world.kernel.signals.watcher.take_round(&world.kernel);
    assert_eq!(ctx.process.signals.pending.len(), 1);
    space.poke(BUF, &bit(SIGUSR1).to_ne_bytes());
    assert_eq!(
        sys(&mut ctx, nr::RT_SIGTIMEDWAIT, &[BUF, BUF + 0x200, 0, 8]),
        i64::from(SIGUSR1)
    );
    let info = peek(&ctx, BUF + 0x200, 128);
    assert_eq!(&info[8..12], &(-2i32).to_ne_bytes(), "SI_TIMER");
    assert_eq!(&info[16..20], &0i32.to_ne_bytes(), "the timer ID");
    let overrun = i32::from_ne_bytes(info[20..24].try_into().unwrap());
    assert!(overrun >= 3, "overrun {overrun}");
    assert_eq!(u64::from_ne_bytes(info[24..32].try_into().unwrap()), 7);
    assert_eq!(
        sys(&mut ctx, nr::TIMER_GETOVERRUN, &[0]),
        i64::from(overrun)
    );
    assert_eq!(sys(&mut ctx, nr::TIMER_GETTIME, &[0, BUF]), 0);
}

#[test]
fn a_timers_signal_has_its_own_entry_beside_a_pending_standard_one() {
    let world = watched_world();
    let mut ctx = world.context();
    ctx.thread
        .signals
        .blocked
        .store(bit(SIGALRM), Ordering::SeqCst);
    assert_eq!(sys(&mut ctx, nr::TIMER_CREATE, &[1, 0, BUF]), 0);
    send_process(&world.kernel, &ctx.process, SigInfo::kernel(SIGALRM), false).unwrap();
    world.space_of(&ctx).poke(BUF, &spec(0, 1));
    assert_eq!(sys(&mut ctx, nr::TIMER_SETTIME, &[0, 0, BUF, 0]), 0);
    std::thread::sleep(Duration::from_millis(2));
    world.kernel.signals.watcher.take_round(&world.kernel);
    assert_eq!(ctx.process.signals.pending.len(), 2);
    let first = ctx.process.signals.pending.take(0).unwrap();
    let second = ctx.process.signals.pending.take(0).unwrap();
    assert!(!first.has(MARK_TIMER));
    // No sigevent: SIGALRM with the timer ID as its value.
    assert!(second.has(MARK_TIMER));
    assert_eq!(second.value, 0);
}

#[test]
fn interval_timers_and_alarm() {
    let world = watched_world();
    let mut ctx = world.context();
    // Both times are read and checked before the kind.
    world.space_of(&ctx).fault_at(BUF + 0x300);
    assert_eq!(
        sys(&mut ctx, nr::SETITIMER, &[9, BUF + 0x300, 0]),
        err(Errno::EFAULT)
    );
    let mut b = [0u8; 32];
    b[24..32].copy_from_slice(&1_000_000i64.to_ne_bytes());
    world.space_of(&ctx).poke(BUF, &b);
    assert_eq!(
        sys(&mut ctx, nr::SETITIMER, &[0, BUF, 0]),
        err(Errno::EINVAL)
    );
    assert_eq!(sys(&mut ctx, nr::SETITIMER, &[9, 0, 0]), err(Errno::EINVAL));
    // A disarm of an ITIMER_REAL never made answers zeros and makes no timer.
    world.space_of(&ctx).poke(BUF + 64, &[0xff; 32]);
    assert_eq!(sys(&mut ctx, nr::SETITIMER, &[0, 0, BUF + 64]), 0);
    assert_eq!(peek(&ctx, BUF + 64, 32), vec![0; 32]);
    assert!(world.host.signals.timers().is_empty());
    assert_eq!(sys(&mut ctx, nr::GETITIMER, &[0, BUF + 64]), 0);
    // alarm takes the whole unsigned count and rounds what is left.
    assert_eq!(sys(&mut ctx, nr::ALARM, &[u64::from(u32::MAX)]), 0);
    let (_, t) = world.host.signals.timers()[0];
    assert_eq!(t.interval_ns, 0);
    assert!(t.next_ns.is_some());
    assert_eq!(sys(&mut ctx, nr::ALARM, &[0]), i64::from(u32::MAX));
    assert_eq!(alarm_seconds(0), 0);
    assert_eq!(alarm_seconds(1), 1);
    assert_eq!(alarm_seconds(1_400_000_000), 1);
    assert_eq!(alarm_seconds(1_500_000_000), 2);
    // The alarm's expiry sends SIGALRM.
    assert_eq!(sys(&mut ctx, nr::ALARM, &[1]), 0);
    let (id, _) = world.host.signals.timers()[0];
    let host = Arc::clone(&world.host);
    use crate::signals::HostSignals;
    host.timer_settime(id, 0, [0, 0, 0, 1]).unwrap();
    std::thread::sleep(Duration::from_millis(2));
    ctx.thread
        .signals
        .blocked
        .store(bit(SIGALRM), Ordering::SeqCst);
    world.kernel.signals.watcher.take_round(&world.kernel);
    assert!(ctx.process.signals.pending.has(SIGALRM));
}

#[test]
fn an_interval_past_the_clocks_end_expires_once() {
    let mut t = CpuTimer {
        next: 10,
        interval: u64::MAX - 5,
    };
    assert_eq!(t.expire(9), None);
    assert_eq!(t.expire(12), Some(0));
    assert_eq!(t.next, u64::MAX);
    assert_eq!(t.expire(u64::MAX - 1), None);
    let mut p = CpuTimer {
        next: 10,
        interval: 4,
    };
    assert_eq!(p.expire(21), Some(2));
    assert_eq!(p.next, 22);
    let mut once = CpuTimer {
        next: 5,
        interval: 0,
    };
    assert_eq!(once.expire(100), Some(0));
    assert_eq!(once.next, 0);
}

#[test]
fn the_tick_runs_cpu_timers_and_the_cpu_limit() {
    let world = watched_world();
    let mut ctx = {
        let made = world
            .made_with(&SpawnRequest {
                argv: vec![b"/bin/true".to_vec()],
                rlimits: vec![(0, 1, 3)],
                ..SpawnRequest::default()
            })
            .unwrap();
        made.thread.set_host_tid(4243);
        ThreadContext::new(
            Arc::clone(&world.kernel),
            made.thread,
            made.process,
            made.space,
        )
    };
    ctx.thread
        .signals
        .blocked
        .store(bit(SIGPROF) | bit(SIGXCPU) | bit(SIGUSR1), Ordering::SeqCst);
    world.host.set_cpu(4243, 0, 0);
    // The thread runs in its application at each tick.
    ctx.thread
        .progress
        .store(crate::task::thread::IN_APPLICATION, Ordering::SeqCst);
    // ITIMER_PROF of 10 ms; a POSIX timer on the process clock of 20 ms.
    let mut b = [0u8; 32];
    b[24..32].copy_from_slice(&10_000i64.to_ne_bytes());
    world.space_of(&ctx).poke(BUF, &b);
    assert_eq!(sys(&mut ctx, nr::SETITIMER, &[2, BUF, 0]), 0);
    world
        .space_of(&ctx)
        .poke(BUF + 64, &sigevent(0, SIGUSR1 as i32, 0, 0));
    assert_eq!(
        sys(&mut ctx, nr::TIMER_CREATE, &[2, BUF + 64, BUF + 128]),
        0
    );
    world.space_of(&ctx).poke(BUF, &spec(0, 20_000_000));
    assert_eq!(sys(&mut ctx, nr::TIMER_SETTIME, &[0, 0, BUF, 0]), 0);
    // The tick's guest timer exists; the first tick only records.
    assert!(world.host.signals.timers().iter().any(|(_, t)| t.key == 0));
    world.host.set_cpu(4243, 1_000, 0);
    fire(&world.kernel, 0, 0);
    assert!(ctx.process.signals.pending.is_empty());
    world.host.set_cpu(4243, 15_000_000, 0);
    fire(&world.kernel, 0, 0);
    assert!(ctx.process.signals.pending.has(SIGPROF));
    assert!(!ctx.process.signals.pending.has(SIGUSR1));
    world.host.set_cpu(4243, 1_500_000_000, 0);
    fire(&world.kernel, 0, 0);
    assert!(ctx.process.signals.pending.has(SIGUSR1));
    assert!(ctx.process.signals.pending.has(SIGXCPU));
    assert_eq!(ctx.process.state.lock().rlimits.get(0).soft, 2);
    world.host.set_cpu(4243, 3_000_000_000, 0);
    fire(&world.kernel, 0, 0);
    assert!(ctx.process.signals.pending.has(SIGKILL));
}

#[test]
fn the_profiling_signal_goes_to_a_thread_that_runs_in_its_application() {
    let world = watched_world();
    let mut ctx = {
        let made = world.made();
        made.thread.set_host_tid(4243);
        ThreadContext::new(
            Arc::clone(&world.kernel),
            made.thread,
            made.process,
            made.space,
        )
    };
    // The first thread sleeps in a call; a second one spends the time.
    let runner = crate::task::Thread::new(crate::task::ThreadInit {
        id: 77,
        process: Arc::downgrade(&ctx.process),
        start_ns: 0,
        creds: ctx.thread.creds.get(),
        fs: ctx.thread.fs.for_clone(true, true),
    });
    ctx.process.state.lock().threads.push(Arc::clone(&runner));
    world.kernel.table.lock().insert_thread(Arc::clone(&runner));
    runner.set_host_tid(4244);
    runner
        .progress
        .store(crate::task::thread::IN_APPLICATION, Ordering::SeqCst);
    world.host.set_cpu(4243, 0, 0);
    world.host.set_cpu(4244, 0, 0);
    // ITIMER_PROF of 10 ms, every 10 ms.
    let mut b = [0u8; 32];
    b[8..16].copy_from_slice(&10_000i64.to_ne_bytes());
    b[24..32].copy_from_slice(&10_000i64.to_ne_bytes());
    world.space_of(&ctx).poke(BUF, &b);
    assert_eq!(sys(&mut ctx, nr::SETITIMER, &[2, BUF, 0]), 0);
    // The first tick only records; the second finds the time spent.
    world.host.set_cpu(4244, 1_000, 0);
    fire(&world.kernel, 0, 0);
    world.host.set_cpu(4244, 15_000_000, 0);
    fire(&world.kernel, 0, 0);
    assert!(runner.signals.pending.has(SIGPROF));
    assert!(!ctx.process.signals.pending.has(SIGPROF));
    assert!(!ctx.thread.signals.pending.has(SIGPROF));
    // A runner that blocks it leaves it to the process.
    runner.signals.blocked.store(bit(SIGPROF), Ordering::SeqCst);
    world.host.set_cpu(4244, 30_000_000, 0);
    fire(&world.kernel, 0, 0);
    assert!(ctx.process.signals.pending.has(SIGPROF));
}

#[test]
fn timerfd_checks_its_flags_and_time_before_the_descriptor() {
    let world = World::new();
    let mut ctx = world.context();
    let space = world.space_of(&ctx);
    space.poke(BUF, &spec(0, 1_000_000));
    assert_eq!(
        sys(&mut ctx, nr::TIMERFD_CREATE, &[1, 1]),
        err(Errno::EINVAL)
    );
    assert_eq!(
        sys(&mut ctx, nr::TIMERFD_SETTIME, &[999, 4, BUF, 0]),
        err(Errno::EINVAL)
    );
    assert_eq!(
        sys(&mut ctx, nr::TIMERFD_SETTIME, &[999, 0, BUF, 0]),
        err(Errno::EBADF)
    );
    let fd = sys(&mut ctx, nr::TIMERFD_CREATE, &[1, 0]);
    assert!(fd >= 0, "{fd}");
    assert_eq!(
        sys(
            &mut ctx,
            nr::TIMERFD_SETTIME,
            &[fd as u64, 0, BUF, BUF + 64]
        ),
        0
    );
    assert!(world.host.log().iter().any(|l| matches!(
        l,
        crate::testhost::HostLog::TimerSet(_, [0, 0, 0, 1_000_000])
    )));
    assert_eq!(
        sys(&mut ctx, nr::TIMERFD_GETTIME, &[fd as u64, BUF + 64]),
        0
    );
}

/// The nanoseconds `clock_gettime(clock)` reads.
fn clock_ns(ctx: &mut ThreadContext, clock: u64) -> i64 {
    assert_eq!(sys(ctx, nr::CLOCK_GETTIME, &[clock, BUF]), 0, "{clock:#x}");
    let b = peek(ctx, BUF, 16);
    i64::from_ne_bytes(b[0..8].try_into().unwrap()) * 1_000_000_000
        + i64::from_ne_bytes(b[8..16].try_into().unwrap())
}

#[test]
fn a_processs_scheduling_clock_by_pid_reads_its_run_time() {
    let world = World::new();
    let mut a = world.context();
    let mut b = world.context();
    b.thread.set_host_tid(5001);
    world.host.set_runtime(4242, 250_000);
    world.host.set_cpu(4242, 3_000_000, 1_000_000);
    world.host.set_runtime(5001, 700_000);
    world.host.set_cpu(5001, 0, 0);
    // As Linux's `clock_getcpuclockid`: the scheduling clock of a process is its run time, to
    // the nanosecond, the same as `CLOCK_PROCESS_CPUTIME_ID`; the profiling one counts its user
    // and system time.
    let clock = |pid: i32, kind: i64| (((!i64::from(pid)) << 3) | kind) as u64;
    let me = a.process.id();
    assert_eq!(clock_ns(&mut a, 2), 250_000);
    assert_eq!(clock_ns(&mut a, clock(me, 2)), 250_000);
    assert_eq!(clock_ns(&mut a, clock(0, 2)), 250_000);
    assert_eq!(clock_ns(&mut a, clock(me, 0)), 4_000_000);
    // Another process's, by its pid.
    let other = b.process.id();
    assert_ne!(other, me);
    assert_eq!(clock_ns(&mut a, clock(other, 2)), 700_000);
    assert_eq!(clock_ns(&mut a, clock(other, 0)), 0);
    assert_eq!(clock_ns(&mut b, 2), 700_000);
}

#[test]
fn a_cpu_clock_id_reads_only_its_low_32_bits() {
    let world = World::new();
    let mut ctx = world.context();
    world.host.set_runtime(4242, 250_000);
    // As Linux takes a `clockid_t`: the id zero-extended, sign-extended or with any upper half
    // names the same clock.
    let own = ((!0i64) << 3) | 2;
    let low = u64::from(own as u32);
    for clock in [low, own as u64, low | 0xdead_beef_0000_0000] {
        assert_eq!(clock_ns(&mut ctx, clock), 250_000, "{clock:#x}");
    }
    for clock in [2u64, 0xdead_beef_0000_0002] {
        assert_eq!(clock_ns(&mut ctx, clock), 250_000, "{clock:#x}");
    }
}
