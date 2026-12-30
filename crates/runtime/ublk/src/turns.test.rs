use std::thread;
use std::time::{Duration, Instant};

use super::*;

#[test]
fn sixteen_stops_run_at_once() {
    let turns = DeviceTurns::new();
    let held: Vec<_> = (0..MAX_STOPS)
        .map(|_| turns.stop_turn(Duration::from_secs(1)))
        .collect();
    assert_eq!(turns.stops(), 16);
    let started = Instant::now();
    let counted = crate::metrics::METRICS.late_stops();
    let late = turns.stop_turn(Duration::from_millis(50));
    assert!(crate::metrics::METRICS.late_stops() > counted);
    // The seventeenth went ahead after its wait.
    assert!(started.elapsed() >= Duration::from_millis(50));
    assert_eq!(turns.stops(), 17);
    drop(late);
    drop(held);
    assert_eq!(turns.stops(), 0);
}

#[test]
fn one_stop_at_a_time_while_a_device_starts() {
    let turns = DeviceTurns::new();
    let start = turns.begin_start();
    assert!(turns.starting());
    let first = turns.stop_turn(Duration::from_secs(1));
    let waiter = {
        let turns = std::sync::Arc::clone(&turns);
        thread::spawn(move || {
            let begun = Instant::now();
            let _turn = turns.stop_turn(Duration::from_secs(5));
            begun.elapsed()
        })
    };
    thread::sleep(Duration::from_millis(50));
    drop(first);
    let waited = waiter.join().unwrap();
    assert!(waited >= Duration::from_millis(40));
    assert!(waited < Duration::from_secs(5));
    drop(start);
    assert!(!turns.starting());
    assert!(turns.last_start().is_some());
}

#[test]
fn a_deletion_waits_for_the_start() {
    let turns = DeviceTurns::new();
    assert!(turns.wait_no_start(Duration::ZERO));
    let start = turns.begin_start();
    assert!(!turns.wait_no_start(Duration::from_millis(10)));
    let ender = thread::spawn(move || {
        thread::sleep(Duration::from_millis(30));
        drop(start);
    });
    assert!(turns.wait_no_start(Duration::from_secs(5)));
    ender.join().unwrap();
}
