use std::sync::Arc;
use std::time::{Duration, Instant};

use super::Wake;

const LONG: Duration = Duration::from_secs(30);

#[test]
fn a_wake_before_the_wait_is_not_lost() {
    let wake = Wake::new();
    wake.notify(1);
    wake.notify(2);
    wake.notify(1);
    let began = Instant::now();
    let woken = wake.wait(LONG).unwrap();
    assert!(woken.by_event);
    assert_eq!(woken.names, [1, 2].into_iter().collect());
    wake.nudge();
    let woken = wake.wait(LONG).unwrap();
    assert!(woken.by_event && woken.names.is_empty());
    assert!(began.elapsed() < LONG / 2);
}

#[test]
fn a_name_given_back_waits_for_the_next_wake_and_wakes_nothing() {
    let wake = Wake::new();
    wake.keep(7);
    let woken = wake.wait(Duration::from_millis(20)).unwrap();
    assert!(!woken.by_event, "the wait ran out");
    assert_eq!(woken.names, [7].into_iter().collect());
}

#[test]
fn a_closed_wake_ends_a_wait_and_opens_again() {
    let wake = Arc::new(Wake::<u8>::new());
    let waiting = {
        let wake = Arc::clone(&wake);
        std::thread::spawn(move || wake.wait(LONG))
    };
    wake.close();
    assert_eq!(waiting.join().unwrap(), None);
    assert_eq!(wake.wait(LONG), None, "it stays closed");
    wake.open();
    assert!(wake.wait(Duration::ZERO).is_some());
}
