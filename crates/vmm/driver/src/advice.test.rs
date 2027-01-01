#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

use agentrun_identity::BackendKind;

use super::*;
use crate::exit::{ExitSignal, ExitStatus};

fn id(n: u64) -> BackendId {
    BackendId::new(BackendKind::Firecracker, 7, n).unwrap()
}

struct Rig {
    advice: Arc<NormalAdvice<u64>>,
    unanswered: Arc<AtomicU32>,
    told: Arc<Mutex<Vec<u64>>>,
    failures: Arc<AtomicUsize>,
}

/// A queue held back by 10 unanswered restores, whose VMM of number 13 cannot be told.
fn rig() -> Rig {
    let unanswered = Arc::new(AtomicU32::new(0));
    let told = Arc::new(Mutex::new(Vec::new()));
    let failures = Arc::new(AtomicUsize::new(0));
    let (count, log, failed) = (
        Arc::clone(&unanswered),
        Arc::clone(&told),
        Arc::clone(&failures),
    );
    let advice = NormalAdvice::new(
        "test-advice",
        Box::new(move || count.load(Ordering::SeqCst) >= 10),
        Box::new(move |_, api: &u64| {
            log.lock().push(*api);
            *api != 13
        }),
        Box::new(move || {
            failed.fetch_add(1, Ordering::SeqCst);
        }),
    );
    Rig {
        advice,
        unanswered,
        told,
        failures,
    }
}

impl Rig {
    fn answered(&self, n: u64, now: Instant) -> ExitSignal {
        let (signal, watch) = ExitSignal::new();
        self.advice.answered(id(n), n, watch, now);
        signal
    }
}

#[test]
fn nobody_is_told_inside_a_burst_and_then_each_in_the_order_of_the_answers() {
    let rig = rig();
    let start = Instant::now();
    let _signals: Vec<_> = (1..=3).map(|n| rig.answered(n, start)).collect();
    let due = start + NORMAL_AFTER;
    assert_eq!(rig.advice.pass(start), Some(due), "not before its time");
    rig.unanswered.store(10, Ordering::SeqCst);
    assert_eq!(rig.advice.pass(due), Some(due + HELD_LOOK));
    assert!(rig.told.lock().is_empty());

    rig.unanswered.store(9, Ordering::SeqCst);
    let mut at = due + HELD_LOOK;
    for _ in 0..3 {
        let next = rig.advice.pass(at);
        // One each pace: another look in between tells nobody.
        assert_eq!(rig.advice.pass(at), next);
        at += NORMAL_PACE;
    }
    assert_eq!(*rig.told.lock(), [1, 2, 3]);
    assert_eq!(rig.advice.pass(at), None);
    assert_eq!(rig.failures.load(Ordering::SeqCst), 0);
}

#[test]
fn a_node_that_never_leaves_the_burst_tells_each_all_the_same() {
    let rig = rig();
    let start = Instant::now();
    let _signal = rig.answered(1, start);
    rig.unanswered.store(500, Ordering::SeqCst);
    let due = start + NORMAL_AFTER;
    let last = due + HELD_AT_MOST;
    assert!(rig.advice.pass(last - Duration::from_millis(1)).is_some());
    assert!(rig.told.lock().is_empty());
    assert_eq!(rig.advice.pass(last), None);
    assert_eq!(*rig.told.lock(), [1]);
}

#[test]
fn a_vmm_that_ended_is_not_told_and_is_no_failure() {
    let rig = rig();
    let start = Instant::now();
    let _gone = rig.answered(1, start);
    let refuses = rig.answered(13, start);
    rig.advice.forget(id(1));
    assert_eq!(rig.advice.waiting(), 1);
    let due = start + NORMAL_AFTER;
    // It ended just before it was told: the call fails, and it is not counted.
    refuses.fire(ExitStatus::KILLED);
    assert_eq!(rig.advice.pass(due), None);
    assert_eq!(*rig.told.lock(), [13]);
    assert_eq!(rig.failures.load(Ordering::SeqCst), 0);
    // One that lives and cannot be told is.
    let _lives = rig.answered(13, start);
    rig.advice.pass(due + NORMAL_PACE);
    assert_eq!(rig.failures.load(Ordering::SeqCst), 1);
}

#[test]
fn the_thread_tells_those_that_wait_and_ends() {
    let rig = rig();
    // Answered so long ago that they are due now.
    let Some(long_ago) = Instant::now().checked_sub(NORMAL_AFTER) else {
        return;
    };
    let _signals: Vec<_> = (1..=4).map(|n| rig.answered(n, long_ago)).collect();
    let deadline = Instant::now() + Duration::from_secs(10);
    while rig.told.lock().len() < 4 || rig.advice.state.lock().running {
        assert!(Instant::now() < deadline, "{:?}", rig.told.lock());
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(*rig.told.lock(), [1, 2, 3, 4]);
    // The next to wait starts it again.
    let _signal = rig.answered(5, long_ago);
    while rig.told.lock().len() < 5 {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(2));
    }
    rig.advice.stop();
}
