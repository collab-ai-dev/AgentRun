#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::{Duration, Instant};

use agentrun_identity::{ExecutionGeneration, SandboxId};

use super::{Due, DueKind, EnvdWatches, SLOW, SLOW_WORKERS};
use crate::metrics::EnvdClosed;
use crate::subsystems::EnvdWatchEnd;
use crate::testing::sandbox;

const RUN: ExecutionGeneration = ExecutionGeneration(3);

/// What is due of `id`, by name, and the pause until it is.
fn due(watches: &EnvdWatches, id: SandboxId) -> Option<(&'static str, Duration)> {
    let due = watches.due_of(&id)?;
    let kind = match due.kind {
        DueKind::Watch => "watch",
        DueKind::Replace => "replace",
        DueKind::Drain { .. } => "drain",
        DueKind::Commit(_) => "commit",
    };
    Some((kind, due.at.saturating_duration_since(Instant::now())))
}

/// Whether `kind` is due of `id` after `secs`, less what the test took.
fn due_in(watches: &EnvdWatches, id: SandboxId, kind: &str, secs: u64) -> bool {
    due(watches, id).is_some_and(|(due, pause)| {
        due == kind
            && pause <= Duration::from_secs(secs)
            && pause + Duration::from_millis(500) >= Duration::from_secs(secs)
    })
}

/// Takes what is due of `id` out of the table.
fn drop_due(watches: &EnvdWatches, id: SandboxId) {
    watches.state.lock().due.remove(&id);
}

#[test]
fn an_exit_is_replaced_at_once_or_after_a_pause_that_doubles_to_30_s() {
    let watches = EnvdWatches::new();
    let id = sandbox();
    let end = |end| {
        let watch = watches.watching(id, RUN);
        watches.ended(id, RUN, watch, end);
    };
    // A daemon that exits within 10 s of its start is replaced after 1 s, and each replacement
    // that fails is tried again after twice the pause, up to 30 s.
    watches.came_up(id, RUN);
    end(EnvdWatchEnd::Exited);
    assert!(due_in(&watches, id, "replace", 1));
    for pause in [2, 4, 8, 16, 30, 30] {
        watches.failed(id, RUN, DueKind::Replace);
        assert!(due_in(&watches, id, "replace", pause), "{pause}");
    }

    // One that ran longer is replaced at once, and its pause starts again at 1 s.
    drop_due(&watches, id);
    watches.came_up(id, RUN);
    watches.state.lock().lived.get_mut(&id).unwrap().since =
        Instant::now().checked_sub(Duration::from_secs(11));
    end(EnvdWatchEnd::Exited);
    assert!(due_in(&watches, id, "replace", 0));
    watches.failed(id, RUN, DueKind::Replace);
    assert!(due_in(&watches, id, "replace", 1));

    // A watch whose connection ended is attached again after 1 s, whatever failed before.
    drop_due(&watches, id);
    end(EnvdWatchEnd::Lost);
    assert!(due_in(&watches, id, "watch", 1));
}

#[test]
fn what_waits_for_its_sandbox_comes_back_soon_and_counts_as_no_failure() {
    let watches = EnvdWatches::new();
    let id = sandbox();
    let (first, most) = (Duration::from_millis(100), Duration::from_secs(1));
    watches.schedule(id, RUN, DueKind::Replace, Duration::ZERO);
    let mut taken: Due = watches.due_of(&id).unwrap();
    for pause in [100, 200, 400, 800, 1_000, 1_000] {
        watches.again(taken, first, most);
        taken = watches.due_of(&id).unwrap();
        assert_eq!(taken.waited, Duration::from_millis(pause));
    }
    watches.failed(id, RUN, DueKind::Replace);
    assert!(due_in(&watches, id, "replace", 1), "the first failure");
}

#[test]
fn only_the_latest_watch_speaks_and_the_latest_run_s_due_stands() {
    let watches = EnvdWatches::new();
    let id = sandbox();
    let first = watches.watching(id, RUN);
    let second = watches.watching(id, RUN);
    assert!(!watches.holds(id, RUN, first) && watches.holds(id, RUN, second));
    // The end of a watch a later one stands over says nothing, nor does a second end.
    watches.ended(id, RUN, first, EnvdWatchEnd::Exited);
    assert!(due(&watches, id).is_none());
    watches.ended(id, RUN, second, EnvdWatchEnd::Exited);
    assert!(due_in(&watches, id, "replace", 0));
    assert!(!watches.holds(id, RUN, second));
    drop_due(&watches, id);
    watches.ended(id, RUN, second, EnvdWatchEnd::Exited);
    assert!(due(&watches, id).is_none());

    // Of one run a replacement stands over what else is due, and nothing else over it.
    let drain = || DueKind::Drain {
        epoch: 4,
        since: Instant::now(),
    };
    for kind in [DueKind::Watch, drain(), DueKind::Watch] {
        watches.schedule(id, RUN, kind, Duration::ZERO);
    }
    assert_eq!(due(&watches, id).unwrap().0, "drain");
    watches.schedule(id, RUN, DueKind::Replace, Duration::ZERO);
    watches.schedule(id, RUN, drain(), Duration::ZERO);
    assert_eq!(due(&watches, id).unwrap().0, "replace");

    // A later run's due stands over an earlier run's, and the earlier run's end keeps it.
    let later = ExecutionGeneration(4);
    watches.schedule(id, later, DueKind::Watch, Duration::ZERO);
    watches.schedule(id, RUN, DueKind::Replace, Duration::ZERO);
    watches.forget(id, RUN);
    assert_eq!(watches.due_of(&id).unwrap().generation, later);
    assert!(watches.knows(id, later) && !watches.knows(id, RUN));
    // What a worker still says of the earlier run changes nothing of the later one.
    watches.launched(id, later, 2);
    let watch = watches.watching(id, later);
    let stale = watches.watching(id, RUN);
    watches.came_up(id, RUN);
    watches.launched(id, RUN, 9);
    watches.failed(id, RUN, DueKind::Replace);
    watches.ended(id, RUN, stale, EnvdWatchEnd::Exited);
    watches.forget(id, RUN);
    assert!(watches.holds(id, later, watch));
    assert_eq!(watches.last_launch(id, later), 2);
    assert_eq!(due(&watches, id).unwrap().0, "watch");
    watches.forget(id, later);
    assert_eq!(watches.held(), 0, "an ended run leaves nothing");
}

#[test]
fn a_launch_number_is_kept_for_its_run_alone() {
    let watches = EnvdWatches::new();
    let id = sandbox();
    watches.launched(id, RUN, 3);
    watches.launched(id, RUN, 2);
    assert_eq!(watches.last_launch(id, RUN), 3);
    assert_eq!(watches.last_launch(id, ExecutionGeneration(4)), 0);
}

#[test]
fn the_owner_s_word_makes_what_waited_for_it_due() {
    let watches = EnvdWatches::new();
    let id = sandbox();
    let since = Instant::now();
    let wait = Duration::from_secs(5);
    watches.schedule(id, RUN, DueKind::Drain { epoch: 4, since }, wait);
    watches.drained(id, 3);
    watches.drained(sandbox(), 4);
    assert!(due_in(&watches, id, "drain", 5));
    watches.drained(id, 4);
    assert!(due_in(&watches, id, "drain", 0));
    // It ripens nothing else.
    watches.schedule(id, ExecutionGeneration(4), DueKind::Replace, wait);
    watches.drained(id, 4);
    assert!(due_in(&watches, id, "replace", 5));
}

#[test]
fn a_sandbox_s_due_waits_for_the_worker_that_serves_it_and_others_go_on() {
    let watches = EnvdWatches::new();
    let (one, two) = (sandbox(), sandbox());
    let take = || watches.next(Duration::from_millis(20));
    watches.schedule(one, RUN, DueKind::Watch, Duration::ZERO);
    let serving = take().unwrap();
    assert_eq!(serving.due.sandbox, one);
    watches.schedule(one, RUN, DueKind::Replace, Duration::ZERO);
    watches.schedule(two, RUN, DueKind::Watch, Duration::ZERO);
    let other = take().unwrap();
    assert_eq!(other.due.sandbox, two);
    assert!(take().is_none());
    // Of two that wait, the closed route comes before the missing watch, however late.
    drop(other);
    watches.schedule(two, RUN, DueKind::Watch, Duration::ZERO);
    std::thread::sleep(Duration::from_millis(2));
    watches.schedule(one, RUN, DueKind::Replace, Duration::ZERO);
    drop(serving);
    let next = take().unwrap();
    assert_eq!(next.due.sandbox, one);
    assert!(matches!(next.due.kind, DueKind::Replace));
    drop(next);
    assert_eq!(take().unwrap().due.sandbox, two);

    watches.schedule(one, RUN, DueKind::Watch, Duration::ZERO);
    watches.stop();
    assert!(watches.next(Duration::from_secs(5)).is_none());
    watches.start();
    assert!(take().is_some(), "what was due waited");
}

#[test]
fn guests_that_hold_a_worker_for_long_take_half_of_them_at_most() {
    let watches = EnvdWatches::new();
    let slow: Vec<SandboxId> = (0..=SLOW_WORKERS).map(|_| sandbox()).collect();
    for id in &slow {
        watches.schedule(*id, RUN, DueKind::Replace, Duration::ZERO);
        let mut serving = watches.next(Duration::ZERO).unwrap();
        serving.since = Instant::now().checked_sub(SLOW).unwrap();
    }
    for id in &slow {
        watches.schedule(*id, RUN, DueKind::Replace, Duration::ZERO);
    }
    let mut serving: Vec<_> = (0..SLOW_WORKERS)
        .map(|_| watches.next(Duration::ZERO).unwrap())
        .collect();
    assert!(watches.next(Duration::ZERO).is_none(), "the last one waits");
    // A sandbox that is not slow is served beside them.
    let quick = sandbox();
    watches.schedule(quick, RUN, DueKind::Watch, Duration::ZERO);
    assert_eq!(watches.next(Duration::ZERO).unwrap().due.sandbox, quick);
    // One that was served quickly this time is slow no more, and gives its place back.
    drop(serving.pop());
    assert_eq!(watches.state.lock().slow.len(), SLOW_WORKERS);
    assert!(watches.next(Duration::ZERO).is_some());
}

#[test]
fn a_closed_route_is_counted_from_its_first_word_until_it_opens() {
    let watches = EnvdWatches::new();
    let id = sandbox();
    let next = ExecutionGeneration(RUN.0 + 1);
    assert_eq!(watches.opened(id, RUN), None);
    let watch = watches.watching(id, RUN);
    watches.ended(id, RUN, watch, EnvdWatchEnd::OomKilled);
    assert!(watches.is_closed(&id));
    std::thread::sleep(Duration::from_millis(20));
    // What else is heard of it does not begin it again.
    watches.closed(id, RUN, Some(EnvdClosed::Gone));
    let closed = watches.opened(id, RUN).unwrap();
    assert!(closed >= Duration::from_millis(20), "{closed:?}");
    assert!(!watches.is_closed(&id));
    // An earlier run opens nothing of a later one, and its end forgets nothing of it.
    watches.closed(id, next, None);
    assert_eq!(watches.opened(id, RUN), None);
    watches.forget(id, RUN);
    assert!(watches.is_closed(&id));
    watches.forget(id, next);
    assert!(!watches.is_closed(&id));
}
