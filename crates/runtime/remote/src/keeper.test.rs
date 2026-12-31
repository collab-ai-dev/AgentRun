use std::collections::HashSet;
use std::time::Duration;

use tokio::time::Instant;

use super::{
    DeviceKey, EndReason, Keeper, KeeperSettings, MANY_HANG_WAIT, Observed, ProcessState,
    SeenDevice, Verdict,
};
use crate::backing::{BackingKey, BackingKind};
use crate::testkit::sandbox;

fn key(kind: BackingKind, execution: u64) -> BackingKey {
    BackingKey {
        kind,
        sandbox: sandbox(),
        execution,
    }
}

fn device(id: u32) -> DeviceKey {
    DeviceKey {
        id,
        disk_sequence: u64::from(id) + 100,
    }
}

/// Device `id` with `in_flight` requests (none: unreadable) and `answered` answered.
fn seen(id: u32, in_flight: Option<u64>, answered: u64) -> SeenDevice {
    SeenDevice {
        device: device(id),
        in_flight,
        answered,
    }
}

fn observed(key: BackingKey, devices: Vec<SeenDevice>) -> Observed {
    Observed {
        key,
        ended: false,
        served: true,
        devices,
    }
}

fn reasons(verdicts: &[(BackingKey, Verdict)]) -> Vec<(BackingKey, EndReason)> {
    let reason = |(key, verdict): &(BackingKey, Verdict)| (key.clone(), verdict.reason);
    verdicts.iter().map(reason).collect()
}

const SERVING: ProcessState = ProcessState::Serving {
    pid: 10,
    start_time: 1,
};

fn settings() -> KeeperSettings {
    KeeperSettings {
        worker_stall: Duration::from_secs(120),
        guest_read_deadline: Duration::from_secs(30),
    }
}

fn after(start: Instant, secs: u64) -> Instant {
    start + Duration::from_secs(secs)
}

#[test]
fn nothing_is_judged_while_the_process_does_not_serve() {
    let mut keeper = Keeper::new(settings());
    let mut ended = observed(key(BackingKind::Rootfs, 1), vec![]);
    ended.ended = true;
    let verdicts = keeper.pass(Instant::now(), ProcessState::NotServing, &[ended]);
    assert!(verdicts.is_empty());
}

#[test]
fn an_ended_or_unreopened_backing_ends_its_vm() {
    let mut keeper = Keeper::new(settings());
    let mut ended = observed(key(BackingKind::Rootfs, 1), vec![]);
    ended.ended = true;
    let mut lost = observed(key(BackingKind::Memory, 2), vec![]);
    lost.served = false;
    let verdicts = keeper.pass(Instant::now(), SERVING, &[ended, lost]);
    assert_eq!(
        reasons(&verdicts),
        vec![
            (key(BackingKind::Rootfs, 1), EndReason::Ended),
            (key(BackingKind::Memory, 2), EndReason::NotReopened),
        ]
    );
}

#[test]
fn a_root_backing_hangs_after_its_stall_with_no_progress_and_names_its_device() {
    let mut keeper = Keeper::new(settings());
    let start = Instant::now();
    let root = [observed(
        key(BackingKind::Rootfs, 1),
        vec![seen(1, Some(3), 5)],
    )];
    assert!(keeper.pass(start, SERVING, &root).is_empty());
    assert!(keeper.pass(after(start, 119), SERVING, &root).is_empty());
    assert_eq!(keeper.oldest_unanswered(after(start, 119)).as_secs(), 119);
    let verdicts = keeper.pass(after(start, 120), SERVING, &root);
    assert_eq!(
        reasons(&verdicts),
        vec![(root[0].key.clone(), EndReason::Hung)]
    );
    let hung = verdicts[0].1.device.unwrap();
    assert_eq!(hung.device, device(1));
    assert_eq!((hung.in_flight, hung.answered), (3, 5));
    assert_eq!(hung.unmoved.as_secs(), 120);
}

#[test]
fn progress_or_an_empty_queue_resets_the_clock() {
    let mut keeper = Keeper::new(settings());
    let start = Instant::now();
    let root = |in_flight, answered| {
        [observed(
            key(BackingKind::Rootfs, 1),
            vec![seen(1, Some(in_flight), answered)],
        )]
    };
    keeper.pass(start, SERVING, &root(3, 1));
    keeper.pass(after(start, 100), SERVING, &root(3, 2));
    assert!(
        keeper
            .pass(after(start, 200), SERVING, &root(3, 2))
            .is_empty(),
        "the count moved at 100 s"
    );
    keeper.pass(after(start, 201), SERVING, &root(0, 2));
    assert_eq!(keeper.oldest_unanswered(after(start, 201)), Duration::ZERO);
    assert!(
        keeper
            .pass(after(start, 300), SERVING, &root(3, 2))
            .is_empty(),
        "an empty queue started the clock again"
    );
}

/// A root with a disk base and two image devices: a busy image that moves and idle ones are no
/// hang; an image that holds a request and does not move while another moves is one.
#[test]
fn each_device_of_a_backing_is_judged_alone() {
    let mut keeper = Keeper::new(settings());
    let start = Instant::now();
    let root = |base, first, second| {
        [observed(
            key(BackingKind::Rootfs, 1),
            vec![base, first, second],
        )]
    };
    keeper.pass(
        start,
        SERVING,
        &root(
            seen(1, Some(0), 0),
            seen(2, Some(4), 10),
            seen(3, Some(0), 0),
        ),
    );
    let moving = root(
        seen(1, Some(0), 0),
        seen(2, Some(4), 99),
        seen(3, Some(0), 0),
    );
    assert!(
        keeper.pass(after(start, 130), SERVING, &moving).is_empty(),
        "a busy image that answers is no hang, whatever the idle base does"
    );
    keeper.pass(
        after(start, 131),
        SERVING,
        &root(
            seen(1, Some(0), 0),
            seen(2, Some(4), 100),
            seen(3, Some(1), 7),
        ),
    );
    let stuck = root(
        seen(1, Some(0), 0),
        seen(2, Some(4), 400),
        seen(3, Some(1), 7),
    );
    let verdicts = keeper.pass(after(start, 251), SERVING, &stuck);
    assert_eq!(
        reasons(&verdicts),
        vec![(key(BackingKind::Rootfs, 1), EndReason::Hung)]
    );
    assert_eq!(verdicts[0].1.device.unwrap().device, device(3));
}

/// One device that hangs ends every guest that reads through it at once: it is counted once.
#[test]
fn a_shared_device_that_hangs_is_one_device_for_all_its_guests() {
    let mut keeper = Keeper::new(settings());
    let start = Instant::now();
    let guests = [
        observed(key(BackingKind::Rootfs, 1), vec![seen(1, Some(2), 9)]),
        observed(key(BackingKind::Rootfs, 2), vec![seen(1, Some(2), 9)]),
        observed(key(BackingKind::Rootfs, 3), vec![seen(1, Some(2), 9)]),
    ];
    keeper.pass(start, SERVING, &guests);
    let verdicts = keeper.pass(after(start, 120), SERVING, &guests);
    assert_eq!(verdicts.len(), 3, "no wait for a restart: one device hangs");
}

/// Ten guests share a device that answers on: none ends, however long the queue stays full.
#[test]
fn guests_of_a_busy_shared_device_are_never_ended() {
    let mut keeper = Keeper::new(settings());
    let start = Instant::now();
    for second in 0..300 {
        let guests: Vec<_> = (1..=10)
            .map(|n| observed(key(BackingKind::Rootfs, n), vec![seen(1, Some(8), second)]))
            .collect();
        assert!(
            keeper
                .pass(after(start, second), SERVING, &guests)
                .is_empty()
        );
    }
}

#[test]
fn several_devices_hanging_at_once_wait_for_a_restart() {
    let mut keeper = Keeper::new(settings());
    let start = Instant::now();
    let both = [
        observed(key(BackingKind::Rootfs, 1), vec![seen(1, Some(1), 0)]),
        observed(key(BackingKind::Memory, 2), vec![seen(2, Some(1), 0)]),
    ];
    keeper.pass(start, SERVING, &both);
    let stalled = after(start, 120);
    assert!(keeper.pass(stalled, SERVING, &both).is_empty());
    let almost = stalled + MANY_HANG_WAIT - Duration::from_secs(1);
    assert!(keeper.pass(almost, SERVING, &both).is_empty());
    let verdicts = keeper.pass(stalled + MANY_HANG_WAIT, SERVING, &both);
    assert_eq!(verdicts.len(), 2);
}

/// Fifty memory devices hang under one process: none ends for 60 s, and none at all where
/// another process serves at 40 s.
#[test]
fn many_hung_memory_devices_are_held_and_saved_by_a_new_process() {
    let start = Instant::now();
    let memory: Vec<_> = (1..=50)
        .map(|n| {
            observed(
                key(BackingKind::Memory, n),
                vec![seen(u32::try_from(n).unwrap(), Some(1), 0)],
            )
        })
        .collect();
    let mut held = Keeper::new(settings());
    held.pass(start, SERVING, &memory);
    assert!(held.pass(after(start, 60), SERVING, &memory).is_empty());
    assert!(held.pass(after(start, 119), SERVING, &memory).is_empty());
    assert_eq!(held.pass(after(start, 120), SERVING, &memory).len(), 50);

    let mut saved = Keeper::new(settings());
    saved.pass(start, SERVING, &memory);
    assert!(saved.pass(after(start, 60), SERVING, &memory).is_empty());
    let replacement = ProcessState::Serving {
        pid: 11,
        start_time: 2,
    };
    for second in [100, 119, 120, 150] {
        assert!(
            saved
                .pass(after(start, second), replacement, &memory)
                .is_empty(),
            "a new process started every clock again at 100 s"
        );
    }
}

#[test]
fn a_memory_backing_hangs_past_the_read_deadline_and_thirty_seconds() {
    let mut keeper = Keeper::new(settings());
    let start = Instant::now();
    let memory = [observed(
        key(BackingKind::Memory, 1),
        vec![seen(1, Some(4), 9)],
    )];
    keeper.pass(start, SERVING, &memory);
    assert!(keeper.pass(after(start, 59), SERVING, &memory).is_empty());
    let verdicts = keeper.pass(after(start, 60), SERVING, &memory);
    assert_eq!(
        reasons(&verdicts),
        vec![(memory[0].key.clone(), EndReason::Hung)]
    );
}

/// A device whose count of requests in flight cannot be read is neither judged nor reset that
/// pass: one unreadable every second pass is still found at its limit.
#[test]
fn an_unreadable_count_neither_ends_nor_resets() {
    let mut keeper = Keeper::new(settings());
    let start = Instant::now();
    let root = |in_flight| {
        [observed(
            key(BackingKind::Rootfs, 1),
            vec![seen(1, in_flight, 3)],
        )]
    };
    keeper.pass(start, SERVING, &root(Some(2)));
    for second in 1..=130 {
        let readable = second % 2 == 0;
        let verdicts = keeper.pass(after(start, second), SERVING, &root(readable.then_some(2)));
        if second < 120 || !readable {
            assert!(verdicts.is_empty(), "nothing is judged at {second} s");
        } else {
            assert_eq!(verdicts.len(), 1, "found at {second} s");
            return;
        }
    }
    panic!("the device was never found");
}

#[test]
fn a_new_serving_process_starts_every_clock_again() {
    let mut keeper = Keeper::new(settings());
    let start = Instant::now();
    let root = [observed(
        key(BackingKind::Rootfs, 1),
        vec![seen(1, Some(1), 0)],
    )];
    keeper.pass(start, SERVING, &root);
    let replacement = ProcessState::Serving {
        pid: 11,
        start_time: 2,
    };
    assert!(
        keeper
            .pass(after(start, 150), replacement, &root)
            .is_empty()
    );
}

#[test]
fn a_backing_that_is_listed_no_longer_is_missing_after_three_passes_under_one_process() {
    let mut keeper = Keeper::new(settings());
    let (stood_on, given_back) = (key(BackingKind::Memory, 1), key(BackingKind::Rootfs, 2));
    let all: HashSet<BackingKey> = [stood_on.clone(), given_back].into();
    let none = HashSet::new();
    let stands = |key: &BackingKey| key.execution == 1;
    assert!(keeper.missing(SERVING, &all, stands).is_empty());
    for _ in 0..2 {
        assert!(keeper.missing(SERVING, &none, stands).is_empty());
    }
    // Another process serves: what it takes back it may list later. A pass in which none serves
    // counts for nothing.
    let next = ProcessState::Serving {
        pid: 11,
        start_time: 2,
    };
    for process in [next, ProcessState::NotServing, next] {
        assert!(keeper.missing(process, &none, stands).is_empty());
    }
    assert_eq!(
        keeper.missing(next, &none, stands),
        std::slice::from_ref(&stood_on)
    );
    // Listed again it starts over; once no run stands on it, it is forgotten.
    let one: HashSet<BackingKey> = [stood_on].into();
    assert!(keeper.missing(next, &one, stands).is_empty());
    for _ in 0..5 {
        assert!(keeper.missing(next, &none, |_| false).is_empty());
    }
}
