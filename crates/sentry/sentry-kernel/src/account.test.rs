use super::*;
use crate::testhost::World;

#[test]
fn bucket_edges() {
    assert_eq!(bucket(0), 0);
    assert_eq!(bucket(255), 0);
    assert_eq!(bucket(256), 1);
    assert_eq!(bucket(511), 1);
    assert_eq!(bucket(512), 2);
    assert_eq!(bucket(1 << 24), 17);
    assert_eq!(bucket((1 << 24) - 1), 16);
    assert_eq!(bucket(u64::MAX), 17);
}

#[test]
fn a_flush_adds_and_a_second_adds_nothing() {
    let totals = CallTotals::default();
    let mut m = CallMetrics::default();
    m.count(0);
    m.count(0);
    m.count(600);
    m.count(u64::MAX);
    m.time(300);
    m.flush(&totals);
    assert_eq!(totals.calls[0].load(Ordering::Relaxed), 2);
    // Numbers above the table go to the last slot.
    assert_eq!(totals.calls[CALL_SLOTS - 1].load(Ordering::Relaxed), 2);
    assert_eq!(totals.buckets[1].load(Ordering::Relaxed), 1);
    assert_eq!(totals.cycles_sum.load(Ordering::Relaxed), 300);
    m.flush(&totals);
    assert_eq!(totals.calls[0].load(Ordering::Relaxed), 2);
    assert_eq!(totals.count.load(Ordering::Relaxed), 1);
}

#[test]
fn counts_saturate() {
    let mut m = CallMetrics::default();
    m.counts[3] = u32::MAX;
    m.count(3);
    assert_eq!(m.slot(3), u32::MAX);
}

#[test]
fn switches() {
    let totals = CallTotals::default();
    assert_eq!(totals.switches(), 0);
    totals.set_switches(0xff);
    assert_eq!(totals.switches(), SWITCH_CALLS | SWITCH_LATENCY);
}

#[test]
fn io_counts_by_call() {
    let c = IoCounters::default();
    c.account(u64::from(nr::READ), &Ok(10));
    c.account(u64::from(nr::PREADV2), &Err(Errno::EIO));
    c.account(u64::from(nr::READ), &Err(Errno::EBADF));
    c.account(u64::from(nr::WRITEV), &Err(Errno::EINVAL));
    c.account(u64::from(nr::PWRITE64), &Ok(7));
    c.account(u64::from(nr::SENDFILE), &Ok(100));
    c.account(u64::from(nr::GETPID), &Ok(1));
    assert_eq!(c.read(), [3, 110, 2, 107]);
    assert_eq!(io_kind(u64::from(nr::COPY_FILE_RANGE)), IoKind::Both);
    assert_eq!(io_kind(u64::MAX), IoKind::None);
}

#[test]
fn cpu_time_never_goes_back() {
    let mut kept = (0, 0);
    assert_eq!(monotonic_times(&mut kept, (100, 50)), (100, 50));
    // A read that divides the run time otherwise: system cannot go back.
    assert_eq!(monotonic_times(&mut kept, (130, 40)), (120, 50));
    // User cannot go back either.
    assert_eq!(monotonic_times(&mut kept, (60, 120)), (120, 60));
    // A read of less run time answers the kept pair.
    assert_eq!(monotonic_times(&mut kept, (10, 10)), (120, 60));
    let mut last = (0, 0);
    let mut kept = (0, 0);
    for (u, s) in [(5, 5), (2, 9), (9, 2), (1, 20), (30, 1), (30, 1), (0, 40)] {
        let (nu, ns) = monotonic_times(&mut kept, (u, s));
        assert!(
            nu >= last.0 && ns >= last.1,
            "{:?} after {:?}",
            (nu, ns),
            last
        );
        last = (nu, ns);
    }
}

#[test]
fn a_threads_reads_of_its_time_never_go_back() {
    let world = World::new();
    let made = world.made();
    let host = &**world.kernel.host();
    // A thread with no host thread answers its last read.
    assert_eq!(made.thread.cpu_times(host), Ok((0, 0)));
    made.thread.set_host_tid(31);
    world.host.set_cpu(31, 100, 10);
    assert_eq!(made.thread.cpu_times(host), Ok((100, 10)));
    world.host.set_cpu(31, 90, 30);
    assert_eq!(made.thread.cpu_times(host), Ok((100, 20)));
    made.thread.set_host_tid(0);
    assert_eq!(made.thread.cpu_times(host), Ok((100, 20)));
}

#[test]
fn exit_kinds() {
    assert_eq!(
        ExitKind::ALL.map(ExitKind::name),
        ["syscall", "fault", "exception", "signal", "kick"]
    );
    assert_eq!(call_slot(5), 5);
    assert_eq!(call_slot(511), 511);
    assert_eq!(call_slot(512), 511);
}
