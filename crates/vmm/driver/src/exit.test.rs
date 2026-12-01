use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;

#[test]
fn a_watch_sees_the_first_exit_only() {
    let (signal, watch) = ExitSignal::new();
    assert_eq!(watch.status(), None);
    assert_eq!(watch.wait(Duration::from_millis(5)), None);
    assert!(!signal.fired());
    signal.fire(ExitStatus::KILLED);
    signal.fire(ExitStatus::Exited(0));
    assert!(signal.fired());
    assert_eq!(watch.status(), Some(ExitStatus::Signaled(9)));
    assert_eq!(
        signal.watch().wait(Duration::ZERO),
        Some(ExitStatus::KILLED)
    );
}

#[test]
fn a_waiter_on_another_thread_wakes_at_the_exit() {
    let (signal, watch) = ExitSignal::new();
    let waiter = std::thread::spawn(move || watch.wait(Duration::from_secs(10)));
    std::thread::sleep(Duration::from_millis(10));
    signal.fire(ExitStatus::Exited(3));
    assert_eq!(waiter.join().unwrap(), Some(ExitStatus::Exited(3)));
}

#[test]
fn callbacks_run_once_at_the_exit_or_at_once_after_it() {
    let calls = std::sync::Arc::new(AtomicUsize::new(0));
    let (signal, watch) = ExitSignal::new();
    let c = std::sync::Arc::clone(&calls);
    watch.on_exit(move |status| {
        assert_eq!(status, ExitStatus::KILLED);
        c.fetch_add(1, Ordering::SeqCst);
    });
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    signal.fire(ExitStatus::KILLED);
    signal.fire(ExitStatus::KILLED);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    let c = std::sync::Arc::clone(&calls);
    watch.on_exit(move |_| {
        c.fetch_add(10, Ordering::SeqCst);
    });
    assert_eq!(calls.load(Ordering::SeqCst), 11);
    assert_eq!(ExitStatus::KILLED.to_string(), "ended by signal 9");
}

#[test]
fn an_unbounded_wait_ends_at_the_exit() {
    let (signal, watch) = ExitSignal::new();
    let waiter = std::thread::spawn(move || watch.wait(Duration::MAX));
    std::thread::sleep(Duration::from_millis(10));
    signal.fire(ExitStatus::Exited(0));
    assert_eq!(waiter.join().unwrap(), Some(ExitStatus::Exited(0)));
}
