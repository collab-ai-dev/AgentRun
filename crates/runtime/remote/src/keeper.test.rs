use std::collections::HashMap;
use std::time::Duration;

use tokio::time::Instant;

use super::{EndReason, Keeper, KeeperSettings, MANY_HANG_WAIT, Observed, ProcessState};
use crate::backing::{BackingKey, BackingKind};
use crate::testkit::sandbox;

fn key(kind: BackingKind, execution: u64) -> BackingKey {
    BackingKey {
        kind,
        sandbox: sandbox(),
        execution,
    }
}

fn observed(key: BackingKey, in_flight: u64) -> Observed {
    Observed {
        key,
        ended: false,
        served: true,
        in_flight,
    }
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

#[test]
fn nothing_is_judged_while_the_process_does_not_serve() {
    let mut keeper = Keeper::new(settings());
    let now = Instant::now();
    let mut ended = observed(key(BackingKind::Rootfs, 1), 0);
    ended.ended = true;
    let verdicts = keeper.pass(now, ProcessState::NotServing, &[ended], |_| {
        panic!("no liveness is read")
    });
    assert!(verdicts.is_empty());
}

#[test]
fn an_ended_or_unreopened_backing_ends_its_vm() {
    let mut keeper = Keeper::new(settings());
    let mut ended = observed(key(BackingKind::Rootfs, 1), 0);
    ended.ended = true;
    let mut lost = observed(key(BackingKind::Memory, 2), 0);
    lost.served = false;
    let verdicts = keeper.pass(Instant::now(), SERVING, &[ended, lost], |_| None);
    assert_eq!(
        verdicts,
        vec![
            (key(BackingKind::Rootfs, 1), EndReason::Ended),
            (key(BackingKind::Memory, 2), EndReason::NotReopened),
        ]
    );
}

#[test]
fn a_root_backing_hangs_after_its_stall_with_no_progress() {
    let mut keeper = Keeper::new(settings());
    let start = Instant::now();
    let root = observed(key(BackingKind::Rootfs, 1), 3);
    let mut reads = 0;
    let mut progress = |_: &BackingKey| {
        reads += 1;
        Some(5)
    };
    assert!(
        keeper
            .pass(start, SERVING, std::slice::from_ref(&root), &mut progress)
            .is_empty()
    );
    assert!(
        keeper
            .pass(
                start + Duration::from_secs(119),
                SERVING,
                std::slice::from_ref(&root),
                &mut progress
            )
            .is_empty()
    );
    let verdicts = keeper.pass(
        start + Duration::from_secs(120),
        SERVING,
        std::slice::from_ref(&root),
        &mut progress,
    );
    assert_eq!(verdicts, vec![(root.key.clone(), EndReason::Hung)]);
    assert_eq!(reads, 3);
}

#[test]
fn progress_or_an_empty_queue_resets_the_clock() {
    let mut keeper = Keeper::new(settings());
    let start = Instant::now();
    let root = observed(key(BackingKind::Rootfs, 1), 3);
    let mut counts = HashMap::new();
    counts.insert(root.key.clone(), 1);
    keeper.pass(start, SERVING, std::slice::from_ref(&root), |k| {
        counts.get(k).copied()
    });
    counts.insert(root.key.clone(), 2);
    keeper.pass(
        start + Duration::from_secs(100),
        SERVING,
        std::slice::from_ref(&root),
        |k| counts.get(k).copied(),
    );
    assert!(
        keeper
            .pass(
                start + Duration::from_secs(200),
                SERVING,
                std::slice::from_ref(&root),
                |k| counts.get(k).copied()
            )
            .is_empty(),
        "the count moved at 100 s"
    );
    let idle = observed(root.key.clone(), 0);
    keeper.pass(start + Duration::from_secs(201), SERVING, &[idle], |_| {
        panic!("an idle backing's liveness is not read")
    });
    assert!(
        keeper
            .pass(
                start + Duration::from_secs(300),
                SERVING,
                std::slice::from_ref(&root),
                |k| counts.get(k).copied()
            )
            .is_empty(),
        "an empty queue started the clock again"
    );
}

#[test]
fn several_root_backings_hanging_at_once_wait_for_a_restart() {
    let mut keeper = Keeper::new(settings());
    let start = Instant::now();
    let both = [
        observed(key(BackingKind::Rootfs, 1), 1),
        observed(key(BackingKind::Rootfs, 2), 1),
    ];
    keeper.pass(start, SERVING, &both, |_| Some(0));
    let stalled = start + Duration::from_secs(120);
    assert!(keeper.pass(stalled, SERVING, &both, |_| Some(0)).is_empty());
    assert!(
        keeper
            .pass(
                stalled + MANY_HANG_WAIT - Duration::from_secs(1),
                SERVING,
                &both,
                |_| Some(0)
            )
            .is_empty()
    );
    let verdicts = keeper.pass(stalled + MANY_HANG_WAIT, SERVING, &both, |_| Some(0));
    assert_eq!(verdicts.len(), 2);
}

#[test]
fn a_memory_backing_hangs_past_the_read_deadline_and_thirty_seconds() {
    let mut keeper = Keeper::new(settings());
    let start = Instant::now();
    let memory = observed(key(BackingKind::Memory, 1), 4);
    keeper.pass(start, SERVING, std::slice::from_ref(&memory), |_| Some(9));
    assert!(
        keeper
            .pass(
                start + Duration::from_secs(59),
                SERVING,
                std::slice::from_ref(&memory),
                |_| Some(9)
            )
            .is_empty()
    );
    let verdicts = keeper.pass(
        start + Duration::from_secs(60),
        SERVING,
        std::slice::from_ref(&memory),
        |_| Some(9),
    );
    assert_eq!(verdicts, vec![(memory.key.clone(), EndReason::Hung)]);
}

#[test]
fn a_new_serving_process_starts_every_clock_again() {
    let mut keeper = Keeper::new(settings());
    let start = Instant::now();
    let root = observed(key(BackingKind::Rootfs, 1), 1);
    keeper.pass(start, SERVING, std::slice::from_ref(&root), |_| Some(0));
    let replacement = ProcessState::Serving {
        pid: 11,
        start_time: 2,
    };
    assert!(
        keeper
            .pass(
                start + Duration::from_secs(150),
                replacement,
                std::slice::from_ref(&root),
                |_| Some(0)
            )
            .is_empty()
    );
}
