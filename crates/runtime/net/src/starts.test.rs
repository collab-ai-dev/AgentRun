use std::time::{Duration, Instant};

use super::*;

#[test]
fn the_node_is_busy_from_a_starts_begin_until_shortly_after_its_end() {
    let starts = RunningStarts::default();
    let now = Instant::now();
    assert!(!starts.busy(now), "none ever ran");
    starts.began();
    starts.began();
    assert_eq!(starts.running(), 2);
    assert!(starts.busy(now));
    assert!(!starts.ended(), "another runs");
    assert!(starts.busy(now + Duration::from_secs(60)));
    assert!(starts.ended(), "the last");
    let ended = Instant::now();
    assert!(starts.busy(ended));
    assert!(!starts.busy(ended + START_QUIET));
    // An end with no begin counts nothing below none.
    assert!(!starts.ended());
    assert_eq!(starts.running(), 0);
}

#[test]
fn starts_of_many_threads_leave_the_count_at_rest() {
    let starts = std::sync::Arc::new(RunningStarts::default());
    let threads: Vec<_> = (0..4)
        .map(|_| {
            let starts = std::sync::Arc::clone(&starts);
            std::thread::spawn(move || {
                for _ in 0..1_000 {
                    starts.began();
                    assert!(starts.busy(Instant::now()));
                    starts.ended();
                    assert!(starts.busy(Instant::now()), "never quiet at once");
                }
            })
        })
        .collect();
    for thread in threads {
        thread.join().unwrap();
    }
    assert_eq!(starts.running(), 0);
}
