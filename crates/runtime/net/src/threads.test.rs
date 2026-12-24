use std::cell::Cell;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use super::*;

thread_local! {
    static ENTERED: Cell<bool> = const { Cell::new(false) };
}

/// Threads whose entry marks the thread and counts the entries.
fn marking(entries: &Arc<AtomicUsize>) -> HubThreads {
    let entries = Arc::clone(entries);
    HubThreads::with_entry(Arc::new(move || {
        entries.fetch_add(1, Ordering::SeqCst);
        ENTERED.with(|entered| entered.set(true));
        Ok(())
    }))
}

fn counts(threads: &HubThreads) -> (usize, usize) {
    let pool = threads.pool.0.lock();
    (pool.threads, pool.idle)
}

#[test]
fn a_job_runs_on_an_entered_thread_and_answers() {
    let entries = Arc::new(AtomicUsize::new(0));
    let threads = marking(&entries);
    assert!(!ENTERED.with(Cell::get));
    assert!(threads.run(|| ENTERED.with(Cell::get)).unwrap());
    // A job answers before its thread waits again.
    while counts(&threads).1 == 0 {
        std::thread::yield_now();
    }
    assert_eq!(threads.run(|| 6 * 7).unwrap(), 42);
    // The second job found the first thread idle: no second entry.
    assert_eq!(entries.load(Ordering::SeqCst), 1);
    assert_eq!(counts(&threads).0, 1);
}

#[test]
fn jobs_at_once_take_threads_up_to_the_most() {
    let entries = Arc::new(AtomicUsize::new(0));
    let threads = Arc::new(marking(&entries));
    let gate = Arc::new(std::sync::Barrier::new(4));
    let callers: Vec<_> = (0..4)
        .map(|n| {
            let threads = Arc::clone(&threads);
            let gate = Arc::clone(&gate);
            std::thread::spawn(move || {
                threads
                    .run(move || {
                        // Every job holds its thread until all four run at once.
                        gate.wait();
                        n
                    })
                    .unwrap()
            })
        })
        .collect();
    let mut answers: Vec<usize> = callers.into_iter().map(|c| c.join().unwrap()).collect();
    answers.sort_unstable();
    assert_eq!(answers, [0, 1, 2, 3]);
    assert_eq!(entries.load(Ordering::SeqCst), 4);
    assert!(counts(&threads).0 <= MAX_HUB_THREADS);
}

#[test]
fn a_thread_that_cannot_enter_fails_its_jobs_and_is_not_counted() {
    let threads = HubThreads::with_entry(Arc::new(|| {
        crate::error::ChannelSnafu {
            reason: "no namespace",
        }
        .fail()
    }));
    let error = threads.run(|| 1).unwrap_err();
    assert!(
        error.to_string().contains("ended before its answer"),
        "{error}"
    );
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while counts(&threads).0 != 0 && std::time::Instant::now() < deadline {
        std::thread::yield_now();
    }
    assert_eq!(counts(&threads), (0, 0));
}

#[test]
fn threads_past_the_kept_ones_end_when_idle() {
    let entries = Arc::new(AtomicUsize::new(0));
    let mut threads = marking(&entries);
    threads.idle_after = Duration::from_millis(30);
    let threads = Arc::new(threads);
    let busy = KEPT_HUB_THREADS + 2;
    let gate = Arc::new(std::sync::Barrier::new(busy));
    let callers: Vec<_> = (0..busy)
        .map(|_| {
            let threads = Arc::clone(&threads);
            let gate = Arc::clone(&gate);
            std::thread::spawn(move || threads.run(move || gate.wait()).unwrap())
        })
        .collect();
    for caller in callers {
        caller.join().unwrap();
    }
    // Counted by their entries: on a slow host an idle one may have ended by now.
    assert_eq!(entries.load(Ordering::SeqCst), busy);
    let kept = (KEPT_HUB_THREADS, KEPT_HUB_THREADS);
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while counts(&threads) != kept && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    // The kept threads stay, idle, and serve the next job without a new entry.
    assert_eq!(counts(&threads), kept);
    let before = entries.load(Ordering::SeqCst);
    threads.run(|| ()).unwrap();
    assert_eq!(entries.load(Ordering::SeqCst), before);
}
