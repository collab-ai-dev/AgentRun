use std::collections::HashSet;
use std::sync::Barrier;
use std::sync::mpsc::{Receiver, sync_channel};
use std::thread::ThreadId;
use std::time::Instant;

use super::*;

fn threads(most: usize, kept: usize, idle_ms: u64) -> KeptThreads {
    let idle_after = Duration::from_millis(idle_ms);
    KeptThreads::new(
        "test",
        Limits {
            most,
            kept,
            idle_after,
        },
    )
}

/// The answer of `job`; its end alone where it panics.
fn asked<T: Send + 'static>(
    threads: &KeptThreads,
    job: impl FnOnce() -> T + Send + 'static,
) -> Receiver<T> {
    let (answer, answered) = sync_channel(1);
    threads
        .push(move || drop(answer.send(job())))
        .expect("a thread");
    answered
}

fn on() -> ThreadId {
    std::thread::current().id()
}

fn until(threads: &KeptThreads, expected: Census) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while threads.census() != expected {
        assert!(Instant::now() < deadline, "{threads:?}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn idle(threads: usize) -> Census {
    Census {
        threads,
        idle: threads,
        waiting: 0,
    }
}

#[test]
fn one_job_after_another_takes_one_thread() {
    let threads = threads(4, 0, 60_000);
    let first = asked(&threads, on).recv().unwrap();
    assert_ne!(first, on());
    for _ in 0..20 {
        until(&threads, idle(1));
        assert_eq!(asked(&threads, on).recv().unwrap(), first);
    }
    let name = asked(&threads, || {
        std::thread::current().name().map(str::to_owned)
    });
    assert_eq!(name.recv().unwrap().as_deref(), Some("test"));
}

#[test]
fn jobs_at_once_take_a_thread_each_up_to_the_most_and_the_others_wait_their_turn() {
    let threads = threads(3, 0, 60_000);
    let gate = Arc::new(Barrier::new(4));
    let held: Vec<_> = (0..3)
        .map(|_| {
            let gate = Arc::clone(&gate);
            asked(&threads, move || {
                gate.wait();
                on()
            })
        })
        .collect();
    let order = Arc::new(Mutex::new(Vec::new()));
    let later: Vec<_> = (0..20)
        .map(|n| {
            let order = Arc::clone(&order);
            asked(&threads, move || order.lock().push(n))
        })
        .collect();
    let all_at_work = Census {
        threads: 3,
        idle: 0,
        waiting: 20,
    };
    until(&threads, all_at_work);
    assert!(order.lock().is_empty());
    gate.wait();
    let on: HashSet<_> = held.iter().map(|held| held.recv().unwrap()).collect();
    assert_eq!(on.len(), 3);
    for answered in later {
        answered.recv().unwrap();
    }
    assert_eq!(order.lock().len(), 20);
    until(&threads, idle(3));
}

/// Two jobs that come while one thread waits take two threads: the second does not wait for the
/// end of the first.
#[test]
fn a_job_waits_for_no_other_while_a_thread_may_start() {
    let threads = threads(4, 0, 60_000);
    asked(&threads, || ()).recv().unwrap();
    until(&threads, idle(1));
    let gate = Arc::new(Barrier::new(2));
    let met: Vec<_> = (0..2)
        .map(|_| {
            let gate = Arc::clone(&gate);
            asked(&threads, move || {
                gate.wait();
            })
        })
        .collect();
    for met in met {
        met.recv_timeout(Duration::from_secs(10)).unwrap();
    }
}

#[test]
fn a_job_that_panics_ends_alone() {
    let threads = threads(1, 0, 60_000);
    for _ in 0..3 {
        let panicked = asked(&threads, || panic!("a job of a test"));
        assert!(panicked.recv().is_err());
        assert_eq!(asked(&threads, || 7).recv(), Ok(7));
        until(&threads, idle(1));
    }
}

#[test]
fn threads_with_no_job_end_except_those_that_are_kept() {
    for kept in [0, 2] {
        let threads = threads(4, kept, 20);
        let gate = Arc::new(Barrier::new(4));
        let held: Vec<_> = (0..4)
            .map(|_| {
                let gate = Arc::clone(&gate);
                asked(&threads, move || {
                    gate.wait();
                })
            })
            .collect();
        for held in held {
            held.recv().unwrap();
        }
        until(&threads, idle(kept));
        // The next job finds a thread, or starts one.
        assert_eq!(asked(&threads, || 7).recv(), Ok(7));
    }
}
