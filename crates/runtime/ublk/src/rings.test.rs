use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;
use crate::request::BackendSlot;
use crate::worker::QueueEnd;
use crate::worker::tests::{Fake, Memory, SHAPE, WAIT, char_device, ring_thread, spec};

#[test]
fn only_a_shortage_goes_away() {
    let of = |errno: Errno| goes_away(&io::Error::from_raw_os_error(errno.raw_os_error()));
    assert_eq!(of(Errno::AGAIN), Some(EnterRetry::Again));
    assert_eq!(of(Errno::BUSY), Some(EnterRetry::Busy));
    assert_eq!(of(Errno::NOMEM), Some(EnterRetry::NoMemory));
    for errno in [Errno::BADF, Errno::INVAL, Errno::FAULT, Errno::NXIO] {
        assert_eq!(of(errno), None);
    }
    #[cfg(target_os = "linux")]
    assert_eq!(of(Errno::BADR), None, "a completion was lost");
    assert_eq!(goes_away(&io::Error::other("no errno")), None);
}

#[test]
fn the_waits_double_up_to_a_bound_and_end() {
    let mut patience = Patience::new();
    let begun = Instant::now();
    let waits: Vec<u128> = (0..8)
        .map(|_| patience.next(begun).unwrap().as_millis())
        .collect();
    assert_eq!(waits, [1, 2, 4, 8, 16, 32, 50, 50]);
    let last = begun + ENTER_GIVE_UP - Duration::from_millis(1);
    assert!(patience.next(last).is_some());
    assert!(patience.next(begun + ENTER_GIVE_UP).is_none());
}

#[test]
fn a_queue_goes_to_the_least_loaded_thread_and_never_to_one_that_ended() {
    let fakes = [Fake::default(), Fake::default()];
    let started = Arc::new(AtomicUsize::new(0));
    let rings = {
        let (fakes, started) = (fakes.clone(), Arc::clone(&started));
        RingThreads::start(2, move |n| {
            started.fetch_add(1, Ordering::SeqCst);
            Ok(ring_thread(&fakes[n]))
        })
        .unwrap()
    };
    let (_file, device) = char_device();
    let backend = Arc::new(BackendSlot::bound(Box::new(Memory::new())));
    let serve = |q_id| rings.serve(spec(&device, q_id, &backend)).unwrap();
    let first = serve(0);
    assert_eq!(rings.queues(), [1, 0]);
    let second = serve(1);
    assert_eq!(rings.queues(), [1, 1]);
    // The first ring breaks. The thread holds no queue any more, and is not the next one's.
    fakes[0].with(|d| d.broken = true);
    assert!(matches!(first.join(WAIT), Some(QueueEnd::Failed { .. })));
    fakes[0].with(|d| {
        d.broken = false;
        d.held.clear();
    });
    let mut queues = vec![second];
    queues.extend((2..12).map(serve));
    assert_eq!(started.load(Ordering::SeqCst), 3, "one took its place");
    let held = rings.queues();
    assert_eq!(held.iter().sum::<usize>(), 11);
    assert!(held.iter().all(|queues| *queues >= 5), "{held:?}");
    for q_id in 1..12 {
        let fake = &fakes[usize::from(fakes[1].with(|d| d.held.contains_key(&(q_id, 0))))];
        fake.abort_all(SHAPE.queue_depth, &[q_id]);
    }
    for queue in queues {
        assert_eq!(queue.join(WAIT), Some(QueueEnd::Stopped));
    }
}

#[test]
fn queues_that_start_together_are_spread_before_any_thread_has_seen_one() {
    let fakes = [Fake::default(), Fake::default()];
    let rings = {
        let fakes = fakes.clone();
        RingThreads::start(2, move |n| Ok(ring_thread(&fakes[n]))).unwrap()
    };
    let (_file, device) = char_device();
    let backend = Arc::new(BackendSlot::bound(Box::new(Memory::new())));
    let begin = |q_id| rings.begin(spec(&device, q_id, &backend)).unwrap();
    // Neither thread gets on while its ring is held.
    let arming: Vec<_> = fakes[0].with(|_| {
        fakes[1].with(|_| {
            let begun = (0..4).map(begin).collect();
            assert_eq!(rings.queues(), [2, 2]);
            begun
        })
    });
    let queues: Vec<_> = arming
        .into_iter()
        .map(|queue| queue.wait().unwrap())
        .collect();
    assert_eq!(rings.queues(), [2, 2]);
    fakes[0].abort_all(SHAPE.queue_depth, &[0, 2]);
    fakes[1].abort_all(SHAPE.queue_depth, &[1, 3]);
    for queue in queues {
        assert_eq!(queue.join(WAIT), Some(QueueEnd::Stopped));
    }
    assert_eq!(rings.queues(), [0, 0]);
}

#[test]
fn threads_that_cannot_be_started_again_leave_the_others_to_serve() {
    let fakes = [Fake::default(), Fake::default()];
    let started = AtomicUsize::new(0);
    let rings = {
        let fakes = fakes.clone();
        RingThreads::start(2, move |n| {
            if started.fetch_add(1, Ordering::SeqCst) < 2 {
                return Ok(ring_thread(&fakes[n]));
            }
            SettingsSnafu {
                reason: "no thread",
            }
            .fail()
        })
        .unwrap()
    };
    let (_file, device) = char_device();
    let backend = Arc::new(BackendSlot::bound(Box::new(Memory::new())));
    let broken = |n: usize| {
        let queue = rings.serve(spec(&device, 0, &backend)).unwrap();
        fakes[n].with(|d| d.broken = true);
        assert!(matches!(queue.join(WAIT), Some(QueueEnd::Failed { .. })));
    };
    broken(0);
    broken(1);
    let error = rings.serve(spec(&device, 0, &backend)).unwrap_err();
    assert!(error.to_string().contains("no ring thread"), "{error}");
}
