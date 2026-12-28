use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use super::*;

/// Waits until `backs` counts `calls` calls.
fn until_calls(backs: &WriteBacks, calls: usize) {
    for _ in 0..2_000 {
        if backs.calls() == calls {
            return;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    panic!("{} calls and not {calls}", backs.calls());
}

#[test]
fn a_call_alone_runs_its_own_write_back_and_each_later_one_runs_again() {
    let backs = Arc::new(WriteBacks::default());
    let ran = AtomicUsize::new(0);
    for _ in 0..3 {
        let call = backs.enter().unwrap();
        call.run(|| {
            ran.fetch_add(1, Ordering::SeqCst);
            Ok(())
        })
        .unwrap();
    }
    // No answer of an earlier call serves a later one.
    assert_eq!(ran.load(Ordering::SeqCst), 3);
    assert_eq!(backs.calls(), 0);
}

#[test]
fn calls_that_come_while_one_runs_wait_for_it_and_share_the_next() {
    let backs = Arc::new(WriteBacks::default());
    let ran = Arc::new(AtomicUsize::new(0));
    let (begun, has_begun) = mpsc::channel();
    let (release, released) = mpsc::channel::<()>();
    let first = {
        let (backs, ran) = (Arc::clone(&backs), Arc::clone(&ran));
        std::thread::spawn(move || {
            let call = backs.enter().unwrap();
            call.run(|| {
                ran.fetch_add(1, Ordering::SeqCst);
                begun.send(()).unwrap();
                released.recv().unwrap();
                Ok(())
            })
        })
    };
    has_begun.recv().unwrap();
    // Three calls come while the first runs: what they wrote may be missing from it.
    let later: Vec<_> = (0..3)
        .map(|_| {
            let (backs, ran) = (Arc::clone(&backs), Arc::clone(&ran));
            std::thread::spawn(move || {
                let call = backs.enter().unwrap();
                call.run(|| {
                    ran.fetch_add(1, Ordering::SeqCst);
                    Ok(())
                })
            })
        })
        .collect();
    until_calls(&backs, 4);
    assert_eq!(ran.load(Ordering::SeqCst), 1, "one runs, the others wait");
    release.send(()).unwrap();
    first.join().unwrap().unwrap();
    for call in later {
        call.join().unwrap().unwrap();
    }
    // The three shared one write-back, which began after all of them came.
    assert_eq!(ran.load(Ordering::SeqCst), 2);
    assert_eq!(backs.calls(), 0);
}

#[test]
fn a_failed_write_back_fails_the_calls_that_shared_it_and_not_the_next() {
    let backs = Arc::new(WriteBacks::default());
    let (begun, has_begun) = mpsc::channel();
    let (release, released) = mpsc::channel::<()>();
    let first = {
        let backs = Arc::clone(&backs);
        std::thread::spawn(move || {
            backs.enter().unwrap().run(|| {
                begun.send(()).unwrap();
                released.recv().unwrap();
                Ok(())
            })
        })
    };
    has_begun.recv().unwrap();
    let failing = || Err(agentrun_agent_core::internal("the device is gone"));
    let waiters: Vec<_> = (0..2)
        .map(|_| {
            let backs = Arc::clone(&backs);
            std::thread::spawn(move || backs.enter().unwrap().run(failing))
        })
        .collect();
    until_calls(&backs, 3);
    release.send(()).unwrap();
    first.join().unwrap().unwrap();
    for waiter in waiters {
        assert!(waiter.join().unwrap().is_err());
    }
    backs.enter().unwrap().run(|| Ok(())).unwrap();
}

#[test]
fn an_unmount_waits_for_the_calls_and_gives_up_at_its_bound() {
    let backs = Arc::new(WriteBacks::default());
    let (begun, has_begun) = mpsc::channel();
    let (release, released) = mpsc::channel::<()>();
    let running = {
        let backs = Arc::clone(&backs);
        std::thread::spawn(move || {
            backs.enter().unwrap().run(|| {
                begun.send(()).unwrap();
                released.recv().unwrap();
                Ok(())
            })
        })
    };
    has_begun.recv().unwrap();
    // The write-back hangs: the unmount ends at its bound, and calls are taken again.
    assert!(!backs.close(Duration::from_millis(30)));
    assert!(backs.enter().is_some());
    // It ends: the unmount goes on, and no call is taken while it does.
    let closer = {
        let backs = Arc::clone(&backs);
        std::thread::spawn(move || backs.close(Duration::from_secs(20)))
    };
    release.send(()).unwrap();
    running.join().unwrap().unwrap();
    assert!(closer.join().unwrap());
    assert!(backs.enter().is_none());
    backs.reopen();
    assert!(backs.enter().is_some());
}
