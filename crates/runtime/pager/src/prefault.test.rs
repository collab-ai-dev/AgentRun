use std::io::Write;
use std::thread;
use std::time::Duration;

use super::*;
use crate::chain::tests::layered;

#[test]
fn the_limit_leaves_half_the_tags() {
    let defaults = PrefaultLimit::new(32, 4, 64, 256 << 10, 32);
    assert_eq!(defaults.per_device, 32);
    assert_eq!(PrefaultLimit::new(8, 4, 64, 256 << 10, 32).per_device, 8);
    // 4 queues of 64 tags, 256 KiB: 128 tags over 4 transfers a read.
    assert_eq!(PrefaultLimit::new(64, 4, 64, 256 << 10, 32).per_device, 32);
    assert_eq!(PrefaultLimit::new(64, 1, 2, 4096, 0).per_device, 1);
    assert_eq!(PrefaultLimit::new(64, 1, 2, 4096, 0).per_node, 1);
}

#[test]
fn reads_follow_the_plan_through_the_packing() {
    let part = layered().window(1, 1).unwrap();
    let packed = crate::source::PackedRanges::of(&part);
    // Pages 2..4 and 5 of the image are device pages 0..2 and 2.
    let reads = prefault_reads(&[5..6, 0..4], Some(&packed));
    assert_eq!(reads, vec![2 * 4096..3 * 4096, 0..2 * 4096]);
    let whole = prefault_reads(std::slice::from_ref(&(0..600)), None);
    assert_eq!(whole.len(), 3);
    assert_eq!(whole[0], 0..1 << 20);
    assert_eq!(whole[2], 2 << 20..600 * 4096);
}

#[test]
fn permits_bound_and_queue_in_order() {
    let permits = FairPermits::new(2);
    let a = permits.acquire();
    let _b = permits.acquire();
    assert_eq!(permits.in_use(), 2);
    let waiter = {
        let permits = Arc::clone(&permits);
        thread::spawn(move || {
            let _c = permits.acquire();
        })
    };
    thread::sleep(Duration::from_millis(20));
    assert!(!waiter.is_finished());
    drop(a);
    waiter.join().unwrap();
}

#[test]
fn a_read_fills_from_the_device() {
    let mut file = tempfile::tempfile().unwrap();
    file.write_all(&vec![7u8; 3 << 20]).unwrap();
    let (node, device) = (FairPermits::new(32), FairPermits::new(8));
    prefault_read(&file, 0..1 << 20, &node, &device).unwrap();
    prefault_read(&file, 2 << 20..3 << 20, &node, &device).unwrap();
    assert!(prefault_read(&file, 3 << 20..4 << 20, &node, &device).is_err());
    assert_eq!(node.in_use(), 0);
}

/// Waits until `done` holds, at most 5 s.
fn until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while !done() {
        assert!(std::time::Instant::now() < deadline, "{what}");
        thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn a_permit_let_go_passes_to_the_first_waiter() {
    let permits = FairPermits::new(1);
    let held = permits.acquire();
    let order = Arc::new(parking_lot::Mutex::new(Vec::new()));
    let mut waiters = Vec::new();
    for name in ["first", "second", "third"] {
        let line = Arc::clone(&permits);
        let order = Arc::clone(&order);
        waiters.push(thread::spawn(move || {
            let permit = line.acquire();
            order.lock().push(name);
            thread::sleep(Duration::from_millis(5));
            drop(permit);
        }));
        let queued = waiters.len();
        until("the waiter is in line", || permits.waiting() == queued);
    }
    drop(held);
    for waiter in waiters {
        waiter.join().unwrap();
    }
    assert_eq!(*order.lock(), vec!["first", "second", "third"]);
    assert_eq!(permits.in_use(), 0);
}

#[test]
fn many_waiters_never_hold_more_than_the_bound() {
    let permits = FairPermits::new(3);
    let holding = Arc::new(std::sync::atomic::AtomicU32::new(0));
    let most = Arc::new(std::sync::atomic::AtomicU32::new(0));
    let threads: Vec<_> = (0..16)
        .map(|_| {
            let (permits, holding, most) = (
                Arc::clone(&permits),
                Arc::clone(&holding),
                Arc::clone(&most),
            );
            thread::spawn(move || {
                for _ in 0..50 {
                    let _permit = permits.acquire();
                    let now = holding.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
                    most.fetch_max(now, std::sync::atomic::Ordering::SeqCst);
                    thread::yield_now();
                    holding.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
                }
            })
        })
        .collect();
    for thread in threads {
        thread.join().unwrap();
    }
    assert!(most.load(std::sync::atomic::Ordering::SeqCst) <= 3);
    assert_eq!(permits.in_use(), 0);
    assert_eq!(permits.waiting(), 0);
}

fn device(bytes: usize) -> Arc<dyn PrefaultDevice> {
    let mut file = tempfile::tempfile().unwrap();
    file.write_all(&vec![7u8; bytes]).unwrap();
    Arc::new(file)
}

#[test]
fn the_pool_reads_in_the_order_handed_in_and_says_which_failed() {
    let pool = PrefaultPool::new(1, Duration::from_millis(500));
    let file = device(2 << 20);
    let answers = Arc::new(parking_lot::Mutex::new(Vec::new()));
    let (done, all) = std::sync::mpsc::channel();
    for (n, range) in [0..1 << 20, 3 << 20..4 << 20, 1 << 20..2 << 20]
        .into_iter()
        .enumerate()
    {
        let (answers, done) = (Arc::clone(&answers), done.clone());
        pool.submit(
            Arc::clone(&file),
            range,
            &PrefaultStop::default(),
            move |read| {
                answers.lock().push((n, read.is_ok()));
                let _ = done.send(());
            },
        );
    }
    for _ in 0..3 {
        all.recv_timeout(Duration::from_secs(5)).unwrap();
    }
    assert_eq!(*answers.lock(), vec![(0, true), (1, false), (2, true)]);
    assert_eq!(pool.threads(), 1);
}

#[test]
fn the_pool_runs_no_more_threads_than_its_bound_and_they_end_once_idle() {
    let pool = PrefaultPool::new(2, Duration::from_millis(50));
    let file = device(1 << 20);
    let (done, all) = std::sync::mpsc::channel();
    let gate = Arc::new(std::sync::Barrier::new(3));
    // Two reads hold both threads until the test lets them go; six more wait in line.
    for n in 0..8 {
        let (done, gate) = (done.clone(), Arc::clone(&gate));
        pool.submit(
            Arc::clone(&file),
            0..4096,
            &PrefaultStop::default(),
            move |read| {
                if n < 2 {
                    gate.wait();
                }
                let _ = done.send(read.is_ok());
            },
        );
    }
    until("both threads run", || pool.threads() == 2);
    assert_eq!(pool.threads(), 2);
    gate.wait();
    for _ in 0..8 {
        assert!(all.recv_timeout(Duration::from_secs(5)).unwrap());
    }
    assert!(pool.threads() <= 2);
    until("the idle threads end", || pool.threads() == 0);
}

#[test]
fn reads_queued_past_the_idle_threads_each_get_a_thread() {
    let pool = PrefaultPool::new(8, Duration::from_secs(30));
    let file = device(1 << 20);
    // One read leaves one thread idle.
    let (done, first) = std::sync::mpsc::channel();
    pool.submit(
        Arc::clone(&file),
        0..4096,
        &PrefaultStop::default(),
        move |read| {
            let _ = done.send(read.is_ok());
        },
    );
    assert!(first.recv_timeout(Duration::from_secs(5)).unwrap());
    until("the thread is idle", || pool.state.lock().idle == 1);
    assert_eq!(pool.threads(), 1);
    // Four reads that each hold their thread until let go: each gets a thread.
    let gate = Arc::new((
        parking_lot::Mutex::new((0u32, false)),
        parking_lot::Condvar::new(),
    ));
    let (done, all) = std::sync::mpsc::channel();
    for _ in 0..4 {
        let (gate, done) = (Arc::clone(&gate), done.clone());
        pool.submit(
            Arc::clone(&file),
            0..4096,
            &PrefaultStop::default(),
            move |read| {
                let (state, opened) = &*gate;
                let mut state = state.lock();
                state.0 += 1;
                opened.notify_all();
                while !state.1 {
                    opened.wait(&mut state);
                }
                drop(state);
                let _ = done.send(read.is_ok());
            },
        );
    }
    until("four reads are in flight at once", || gate.0.lock().0 == 4);
    assert_eq!(pool.threads(), 4);
    gate.0.lock().1 = true;
    gate.1.notify_all();
    for _ in 0..4 {
        assert!(all.recv_timeout(Duration::from_secs(5)).unwrap());
    }
}

#[test]
fn the_prefault_takes_its_reads_in_the_order_they_land_and_the_rest_once_the_fetch_ends() {
    let warms: Vec<crate::fetch::Warm> = (0..4)
        .map(|read| crate::fetch::Warm {
            generation: 0,
            range: read * 4096..(read + 1) * 4096,
            reads: vec![read as usize],
        })
        .collect();
    let landed = crate::fetch::Landed::new(5, &warms);
    // Read 4 has no bytes to warm: it is first.
    assert_eq!(landed.take_next(), Some(4));
    landed.warm_ended(&warms[2].reads);
    landed.warm_ended(&warms[0].reads);
    assert_eq!(landed.take_next(), Some(2));
    assert_eq!(landed.take_next(), Some(0));
    landed.end();
    assert_eq!(landed.take_next(), Some(1));
    // A read that lands after it was taken is not taken again.
    landed.warm_ended(&warms[1].reads);
    assert_eq!(landed.take_next(), Some(3));
    assert_eq!(landed.take_next(), None);
    // The whole prefault over the pool reads every read once.
    let pool = PrefaultPool::new(2, Duration::from_millis(50));
    let file = device(5 * 4096);
    let reads: Vec<Range<u64>> = (0..5u64).map(|r| r * 4096..(r + 1) * 4096).collect();
    let landed = crate::fetch::Landed::new(5, &warms);
    let prefaulting = {
        let (file, pool, landed, reads) = (
            Arc::clone(&file),
            Arc::clone(&pool),
            Arc::clone(&landed),
            reads.clone(),
        );
        let stop = PrefaultStop::default();
        thread::spawn(move || prefault_device(&file, &reads, 2, &pool, Some(&landed), &stop))
    };
    thread::sleep(Duration::from_millis(20));
    assert!(!prefaulting.is_finished(), "four reads have not landed");
    landed.end();
    let prefaulted = prefaulting.join().unwrap();
    assert!(prefaulted.failed.is_none());
    assert_eq!(prefaulted.reads, 5);
    assert_eq!(prefaulted.bytes, 5 * 4096);
    // Without a fetch, in plan order; the first failure ends it.
    let short: Vec<Range<u64>> = vec![0..4096, 1 << 20..(1 << 20) + 4096, 4096..8192];
    let failed = prefault_device(&file, &short, 1, &pool, None, &PrefaultStop::default());
    assert!(failed.failed.is_some());
    assert_eq!(failed.reads, 1);
}

/// A device whose reads wait until the test lets them go, each noted as it begins.
#[derive(Default)]
struct Held {
    begun: std::sync::atomic::AtomicUsize,
    open: (parking_lot::Mutex<bool>, parking_lot::Condvar),
}

impl Held {
    fn begun(&self) -> usize {
        self.begun.load(std::sync::atomic::Ordering::SeqCst)
    }

    fn let_go(&self) {
        *self.open.0.lock() = true;
        self.open.1.notify_all();
    }
}

impl PrefaultDevice for Arc<Held> {
    fn read_range(&self, _buf: &mut [u8], _offset: u64) -> io::Result<()> {
        self.begun.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let mut open = self.open.0.lock();
        while !*open {
            self.open.1.wait(&mut open);
        }
        Ok(())
    }
}

#[test]
fn a_stopped_prefault_ends_with_its_reads_in_flight_and_makes_none_that_waits() {
    let reads: Vec<Range<u64>> = (0..100u64).map(|n| n * 4096..(n + 1) * 4096).collect();
    // One thread for two devices: the second one's reads are in line when it is stopped.
    let pool = PrefaultPool::new(1, Duration::from_millis(50));
    let start = |held: &Arc<Held>, landed: Option<Arc<crate::fetch::Landed>>| {
        let stop = PrefaultStop::new(landed.clone());
        let device: Arc<dyn PrefaultDevice> = Arc::new(Arc::clone(held));
        let (pool, reads, ended) = (Arc::clone(&pool), reads.clone(), stop.clone());
        let prefaulting = thread::spawn(move || {
            let done = prefault_device(&device, &reads, 3, &pool, landed.as_deref(), &ended);
            // Nothing else has the device open: its owner may close it.
            assert_eq!(Arc::strong_count(&device), 1);
            done
        });
        (prefaulting, stop)
    };
    let (first, second) = (Arc::new(Held::default()), Arc::new(Held::default()));
    let (one, stop_one) = start(&first, None);
    until("the first device's read runs", || first.begun() == 1);
    let (two, stop_two) = start(&second, None);
    until("the second one's reads are in line", || {
        pool.state.lock().jobs.len() == 5
    });
    stop_two.stop();
    stop_one.stop();
    thread::sleep(Duration::from_millis(20));
    assert!(!one.is_finished(), "a read is in flight");
    first.let_go();
    let (one, two) = (one.join().unwrap(), two.join().unwrap());
    assert!(one.stopped && two.stopped);
    assert!(
        one.failed.is_none() && two.failed.is_none(),
        "{one:?} {two:?}"
    );
    assert_eq!((one.reads, first.begun()), (1, 1));
    assert_eq!((two.reads, second.begun()), (0, 0));

    // One that waits for its fetch ends at once.
    let warm = crate::fetch::Warm {
        generation: 0,
        range: 0..4096,
        reads: (0..100).collect(),
    };
    let landed = crate::fetch::Landed::new(100, &[warm]);
    let (waiting, stop) = start(&first, Some(landed));
    thread::sleep(Duration::from_millis(20));
    assert!(!waiting.is_finished(), "nothing landed");
    stop.stop();
    let done = waiting.join().unwrap();
    assert_eq!((done.stopped, done.reads, first.begun()), (true, 0, 1));
}
