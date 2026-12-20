use std::sync::Arc;

use super::*;
use crate::platform::HostCore;
use crate::proc::wait;
use crate::sys::Handler;
use crate::task::ThreadInit;
use crate::testhost::World;

const SECOND: u64 = 1_000_000_000;

fn sys(ctx: &mut ThreadContext, f: Handler, args: [u64; 6]) -> SysResult<u64> {
    ctx.regs.set_args(args);
    f(ctx)
}

fn ok(r: SysResult<u64>) -> u64 {
    r.unwrap_or_else(|e| panic!("{e}"))
}

fn usage(user: u64, sys: u64, maxrss: u64, switches: [u64; 2]) -> Usage {
    Usage {
        user_ns: user,
        sys_ns: sys,
        maxrss_kb: maxrss,
        voluntary_switches: switches[0],
        involuntary_switches: switches[1],
    }
}

/// A second thread of the caller's process on sentry thread `host_tid`, and its context.
fn second_thread(world: &World, first: &ThreadContext, id: i32, host_tid: i32) -> ThreadContext {
    let t = Thread::new(ThreadInit {
        id,
        process: Arc::downgrade(&first.process),
        start_ns: 0,
        creds: first.thread.creds.get(),
        fs: first.thread.fs.for_clone(true, true),
    });
    first.process.state.lock().threads.push(Arc::clone(&t));
    world.kernel.table.lock().insert_thread(Arc::clone(&t));
    t.set_host_tid(host_tid);
    drop(t.set_space(Some(Arc::clone(&first.space))));
    ThreadContext::new(
        Arc::clone(&world.kernel),
        t,
        Arc::clone(&first.process),
        Arc::clone(&first.space),
    )
}

fn read_words(ctx: &ThreadContext, at: u64, n: usize) -> Vec<u64> {
    let mut b = vec![0u8; n * 8];
    ctx.space.read(at, &mut b).unwrap_or_else(|e| panic!("{e}"));
    b.chunks(8)
        .map(|c| u64::from_ne_bytes(c.try_into().unwrap_or_default()))
        .collect()
}

/// `getrusage(who)`: user and system time in microseconds, most resident KiB, switches.
fn rusage(ctx: &mut ThreadContext, who: i32) -> SysResult<(u64, u64, u64, u64, u64)> {
    sys(ctx, getrusage, [who as i64 as u64, 0x7000, 0, 0, 0, 0])?;
    let w = read_words(ctx, 0x7000, 18);
    Ok((
        w[0] * 1_000_000 + w[1],
        w[2] * 1_000_000 + w[3],
        w[4],
        w[16],
        w[17],
    ))
}

/// The CPU fields of a `stat` file: `utime`, `stime`, `cutime`, `cstime` in ticks.
fn stat_times(text: &[u8]) -> [u64; 4] {
    let text = String::from_utf8_lossy(text);
    let after = text.rsplit_once(") ").map_or("", |(_, r)| r);
    let f: Vec<&str> = after.split(' ').collect();
    // Fields 14 to 17 of the line; the rest starts at field 3.
    let n = |i: usize| f[i - 3].trim().parse::<u64>().unwrap_or(u64::MAX);
    [n(14), n(15), n(16), n(17)]
}

#[test]
fn a_threads_own_end_adds_its_time_its_switches_and_its_memory() {
    let world = World::new();
    let mut first = world.context();
    let mut second = second_thread(&world, &first, 77, 5001);
    world.host.set_cpu(4242, 2 * SECOND, SECOND / 2);
    let me = world.host.gettid();
    // The space holds 200 resident pages: the most resident memory is the space's, not the
    // sentry thread's own (its 9,999 KiB).
    let space = world.space_of(&first);
    space.set_resident(200);
    // The second thread's one read of its own usage at its own end.
    world
        .host
        .set_usage(me, usage(3 * SECOND, SECOND, 9_999, [5, 6]));
    crate::proc::thread_end(&mut second);
    {
        let s = first.process.state.lock();
        assert_eq!(s.threads.len(), 1);
        assert_eq!((s.ended_user_ns, s.ended_sys_ns), (3 * SECOND, SECOND));
        assert_eq!(s.ended_switches, [5, 6]);
        assert_eq!(s.ended_maxrss_kb, 800);
    }
    // The process's time: the ended thread's and the live one's.
    assert_eq!(
        process_times(&world.kernel, &first.process),
        (5 * SECOND, 3 * SECOND / 2)
    );
    // `times`: four counts of ticks of 10 ms; the caller's own one read stands for its clocks.
    world
        .host
        .set_usage(me, usage(2 * SECOND, SECOND / 2, 100, [1, 2]));
    ok(sys(&mut first, times, [0x6000, 0, 0, 0, 0, 0]));
    assert_eq!(read_words(&first, 0x6000, 4), [500, 150, 0, 0]);
    // `RUSAGE_SELF`: the ended thread's switches count; the space's peak is the most resident
    // memory, which a smaller count leaves as it was and a larger one raises.
    space.set_resident(100);
    assert_eq!(
        rusage(&mut first, RUSAGE_SELF),
        Ok((5_000_000, 1_500_000, 800, 6, 8))
    );
    space.set_resident(300);
    // `RUSAGE_THREAD`: the caller's own usage alone.
    assert_eq!(
        rusage(&mut first, RUSAGE_THREAD),
        Ok((2_000_000, 500_000, 1200, 1, 2))
    );
    assert_eq!(rusage(&mut first, 7).err(), Some(Errno::EINVAL));
    // `/proc/<pid>/stat` sums the threads; the thread's own file reads that thread.
    let whole =
        crate::pseudo::proc::stat(&first, &first.process, None).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(stat_times(&whole), [500, 150, 0, 0]);
    let own = crate::pseudo::proc::stat(&first, &first.process, Some(&first.thread))
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(stat_times(&own), [200, 50, 0, 0]);
}

#[test]
fn a_threads_end_never_adds_less_than_a_reader_saw() {
    let world = World::new();
    let first = world.context();
    let mut second = second_thread(&world, &first, 78, 5002);
    world.host.set_cpu(4242, 0, 0);
    // A reader saw the second thread at 4 s and 4 s.
    world.host.set_cpu(5002, 4 * SECOND, 4 * SECOND);
    assert_eq!(
        process_times(&world.kernel, &first.process),
        (4 * SECOND, 4 * SECOND)
    );
    // Its own read at its end divides less run time: the end adds the reader's answer.
    let me = world.host.gettid();
    world
        .host
        .set_usage(me, usage(3 * SECOND, 3 * SECOND, 0, [0, 0]));
    crate::proc::thread_end(&mut second);
    assert_eq!(
        process_times(&world.kernel, &first.process),
        (4 * SECOND, 4 * SECOND)
    );
    // A read that moved one way only keeps the other at its last value.
    let mut third = second_thread(&world, &first, 79, 5003);
    world.host.set_cpu(5003, SECOND, 2 * SECOND);
    assert_eq!(
        process_times(&world.kernel, &first.process),
        (5 * SECOND, 6 * SECOND)
    );
    world
        .host
        .set_usage(me, usage(4 * SECOND, SECOND, 0, [0, 0]));
    crate::proc::thread_end(&mut third);
    // Run 5 s: system time keeps its 2 s, user time takes the rest.
    assert_eq!(
        process_times(&world.kernel, &first.process),
        (7 * SECOND, 6 * SECOND)
    );
}

#[test]
fn a_reaped_childs_time_reaches_its_parents_children_counts() {
    let world = World::new();
    let mut parent = world.context();
    world.host.set_cpu(4242, 0, 0);
    let made = world.made();
    {
        let mut s = made.process.state.lock();
        s.parent = Arc::downgrade(&parent.process);
        // A grandchild the child waited for counts too.
        s.time.children_user_ns = SECOND;
        s.time.children_switches = [10, 20];
    }
    made.process.set_parent_id(parent.process.id());
    world
        .kernel
        .init()
        .state
        .lock()
        .children
        .retain(|c| !Arc::ptr_eq(c, &made.process));
    parent
        .process
        .state
        .lock()
        .children
        .push(Arc::clone(&made.process));
    let mut child = ThreadContext::new(
        Arc::clone(&world.kernel),
        Arc::clone(&made.thread),
        Arc::clone(&made.process),
        Arc::clone(&made.space),
    );
    let me = world.host.gettid();
    world
        .host
        .set_usage(me, usage(2 * SECOND, 3 * SECOND, 9_999, [1, 2]));
    world.space_of(&child).set_resident(125);
    crate::proc::thread_end(&mut child);
    assert!(made.process.state.lock().zombie.is_some());
    // wait4's record holds the child's time and its waited children's.
    let got = ok(sys(
        &mut parent,
        wait::wait4,
        [u64::MAX, 0, 0, 0x8000, 0, 0],
    ));
    assert_eq!(got as i32, made.process.id());
    let w = read_words(&parent, 0x8000, 18);
    assert_eq!((w[0], w[2], w[4], w[16], w[17]), (3, 3, 500, 11, 22));
    assert_eq!(
        rusage(&mut parent, RUSAGE_CHILDREN),
        Ok((3_000_000, 3_000_000, 500, 11, 22))
    );
    // The parent's own one read: no time of its own.
    world.host.set_usage(me, usage(0, 0, 0, [0, 0]));
    ok(sys(&mut parent, times, [0x6000, 0, 0, 0, 0, 0]));
    assert_eq!(read_words(&parent, 0x6000, 4), [0, 0, 300, 300]);
    let text =
        crate::pseudo::proc::stat(&parent, &parent.process, None).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(stat_times(&text), [0, 0, 300, 300]);
}

#[test]
fn a_threads_end_adds_the_io_its_page_counted_once() {
    let world = World::new();
    let first = world.context();
    let mut second = second_thread(&world, &first, 80, 5004);
    world.host.set_cpu(4242, 0, 0);
    // The switcher answered 3 reads of 300 bytes and 1 write of 10 for the second thread, in the
    // page of its sentry thread; the sentry served 1 read of 5 bytes itself.
    world.host.set_answered(5004, [3, 300, 1, 10]);
    second
        .thread
        .io_counts
        .account(u64::from(crate::sys::nr::READ), &Ok(5));
    assert_eq!(
        second
            .thread
            .io_counts
            .page_owner
            .load(std::sync::atomic::Ordering::Relaxed),
        5004
    );
    let me = world.host.gettid();
    world.host.set_usage(me, usage(0, 0, 0, [0, 0]));
    crate::proc::thread_end(&mut second);
    assert_eq!(first.process.state.lock().ended_io, [4, 305, 1, 10]);
    // The page counts for the ended thread no more.
    assert_eq!(
        second
            .thread
            .io_counts
            .page_owner
            .load(std::sync::atomic::Ordering::Relaxed),
        0
    );
    assert_eq!(second.thread.io_counts.total(&*world.host), [1, 5, 0, 0]);
}

#[test]
fn the_processs_cpu_clock_keeps_the_run_time_of_a_thread_shorter_than_a_tick() {
    let world = World::new();
    let first = world.context();
    let host_tid = 5_001;
    let mut second = second_thread(&world, &first, 77, host_tid);
    // The test's own host thread, the first thread's and the second's: no tick of user or
    // system time.
    let own = world.host.gettid();
    for tid in [own, first.thread.host_tid(), host_tid] {
        world.host.set_cpu(tid, 0, 0);
    }
    // 250 µs of run time on the second.
    world.host.set_runtime(host_tid, 250_000);
    let before = process_runtime(&world.kernel, &first.process);
    assert_eq!(before, 250_000);
    // The second thread ends through the real end path, its own read of its usage all zeros.
    world.host.set_usage(own, usage(0, 0, 0, [0, 0]));
    crate::proc::thread_end(&mut second);
    let s = first.process.state.lock();
    assert_eq!((s.ended_user_ns, s.ended_sys_ns), (0, 0));
    assert_eq!(s.ended_run_ns, 250_000);
    drop(s);
    let after = process_runtime(&world.kernel, &first.process);
    assert_eq!(after, before);
}
