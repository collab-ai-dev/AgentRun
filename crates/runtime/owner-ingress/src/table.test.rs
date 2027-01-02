use std::time::Duration;

use tokio::time::Instant;

use super::*;
use crate::route::Lifecycle;
use crate::support::{in_state, run, running, sandbox};

fn found(lookup: Lookup) -> Slot {
    match lookup {
        Lookup::Found(slot) => slot,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_table_that_heard_no_full_state_answers_no_state() {
    let table = RouteTable::new();
    table.upsert(running(sandbox(1), run(1, 1)));
    assert!(matches!(table.lookup(&sandbox(1)), Lookup::NoState));
    table.restate(vec![running(sandbox(1), run(1, 1))]);
    assert!(table.has_full_state());
    assert!(matches!(table.lookup(&sandbox(2)), Lookup::Absent));
    assert_eq!(
        found(table.lookup(&sandbox(1))).route.sandbox_id,
        sandbox(1)
    );
}

#[test]
fn a_restatement_ends_left_out_and_rerun_sandboxes_and_keeps_the_rest() {
    let table = RouteTable::new();
    table.restate(vec![
        running(sandbox(1), run(1, 1)),
        running(sandbox(2), run(1, 2)),
        running(sandbox(3), run(1, 3)),
    ]);
    let kept = found(table.lookup(&sandbox(1)))
        .sessions
        .bind(Some(run(1, 1)))
        .unwrap();
    let left = found(table.lookup(&sandbox(2)))
        .sessions
        .bind(Some(run(1, 2)))
        .unwrap();
    let rerun = found(table.lookup(&sandbox(3)))
        .sessions
        .bind(Some(run(1, 3)))
        .unwrap();
    table.restate(vec![
        running(sandbox(1), run(1, 1)),
        running(sandbox(3), run(2, 4)),
    ]);
    assert!(!kept.is_cancelled());
    assert!(left.is_cancelled());
    assert!(rerun.is_cancelled());
    assert_eq!(table.len(), 2);
    assert_eq!(table.routes().len(), 2);
}

#[test]
fn an_unroute_ends_the_sessions_of_the_run() {
    let table = RouteTable::new();
    table.restate(vec![running(sandbox(1), run(1, 1))]);
    let ended = found(table.lookup(&sandbox(1)))
        .sessions
        .bind(Some(run(1, 1)))
        .unwrap();
    table.upsert(running(sandbox(1), run(1, 1)));
    assert!(!ended.is_cancelled());
    table.remove(&sandbox(1));
    assert!(ended.is_cancelled());
    assert!(table.is_empty());
}

/// The VM is gone with the pause, whichever way the route says so: what a session still holds goes
/// to its client, and a client that keeps its side open holds nothing for long.
#[tokio::test(start_paused = true)]
async fn a_pause_ends_the_sessions_once_they_handed_over_what_they_hold() {
    use crate::session::{Counts, LAST_BYTES, SessionLimits};
    let limits = Arc::new(SessionLimits::new(8, 8));
    let paused = || in_state(running(sandbox(1), run(1, 1)), Lifecycle::PausedLocalReady);
    for stated_anew in [false, true] {
        let table = RouteTable::new();
        table.restate(vec![running(sandbox(1), run(1, 1))]);
        let sessions = found(table.lookup(&sandbox(1))).sessions;
        let mut session = limits.reserve(&sessions, 1, Counts::Activity).unwrap();
        session.bind(Some(run(1, 1))).unwrap();
        if stated_anew {
            table.restate(vec![paused()]);
        } else {
            table.upsert(paused());
        }
        let ended = session.ended();
        let began = Instant::now();
        assert!(!ended.is_cancelled());
        ended.cancelled().await;
        assert_eq!(began.elapsed(), LAST_BYTES);
        // Its resume is another run, whose sessions the pause does not touch.
        table.upsert(running(sandbox(1), run(2, 1)));
        let mut next = limits.reserve(&sessions, 1, Counts::Activity).unwrap();
        next.bind(Some(run(2, 1))).unwrap();
        tokio::time::sleep(LAST_BYTES * 2).await;
        assert!(!next.ended().is_cancelled());
    }
}

#[tokio::test]
async fn a_route_on_its_way_is_waited_for_and_moves_on() {
    let table = Arc::new(RouteTable::new());
    table.restate(vec![in_state(
        running(sandbox(1), run(1, 1)),
        Lifecycle::Creating,
    )]);
    let writer = Arc::clone(&table);
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(20)).await;
        writer.upsert(running(sandbox(1), run(1, 1)));
    });
    let started = Instant::now();
    let slot = found(
        table
            .lookup_settled(&sandbox(1), Instant::now() + Duration::from_secs(5))
            .await,
    );
    assert_eq!(slot.route.meets(), Meets::Reach);
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[tokio::test]
async fn a_route_that_does_not_move_is_held_at_the_deadline() {
    let table = RouteTable::new();
    table.restate(vec![in_state(
        running(sandbox(1), run(1, 1)),
        Lifecycle::Resuming,
    )]);
    let slot = found(
        table
            .lookup_settled(&sandbox(1), Instant::now() + Duration::from_millis(30))
            .await,
    );
    assert_eq!(slot.route.meets(), Meets::OnItsWay);
}

#[tokio::test]
async fn a_route_that_goes_while_waited_for_is_absent() {
    let table = Arc::new(RouteTable::new());
    table.restate(vec![in_state(
        running(sandbox(1), run(1, 1)),
        Lifecycle::RollingBack,
    )]);
    let writer = Arc::clone(&table);
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(10)).await;
        writer.remove(&sandbox(1));
    });
    let lookup = table
        .lookup_settled(&sandbox(1), Instant::now() + Duration::from_secs(5))
        .await;
    assert!(matches!(lookup, Lookup::Absent));
}

#[test]
fn activity_lists_only_sandboxes_that_had_a_session() {
    let table = RouteTable::new();
    table.restate(vec![
        running(sandbox(1), run(1, 1)),
        running(sandbox(2), run(1, 2)),
    ]);
    let limits = Arc::new(crate::session::SessionLimits::new(10, 10));
    let slot = found(table.lookup(&sandbox(2)));
    let _permit = limits
        .reserve(&slot.sessions, 1, crate::session::Counts::Activity)
        .unwrap();
    let activity = table.activity();
    assert_eq!(activity, vec![(sandbox(2), Ok(()))]);
}

#[test]
fn the_routes_gauge_follows_the_table() {
    // The gauge is the process's and other tests hold a few routes of their own: this table
    // holds far more than all of them.
    const MANY: u128 = 10_000;
    let many = i64::try_from(MANY).unwrap();
    let table = RouteTable::new();
    table.restate((1..=MANY).map(|n| running(sandbox(n), run(1, 1))).collect());
    assert!(METRICS.routes.value() >= many);
    table.upsert(running(sandbox(MANY + 1), run(1, 1)));
    // A route of a sandbox the table holds adds none.
    table.upsert(running(sandbox(MANY + 1), run(1, 2)));
    table.remove(&sandbox(1));
    table.remove(&sandbox(1));
    assert_eq!(table.len(), MANY as usize);
    assert!(METRICS.routes.value() >= many);
    table.restate(Vec::new());
    assert!(METRICS.routes.value() < many);
}

/// A request that comes to an idle sandbox once the control process asked about it meets the route
/// that ends its pause, and no other.
#[tokio::test(start_paused = true)]
async fn a_request_to_a_sandbox_that_is_to_pause_waits_for_the_end_of_that() {
    let of = |state| in_state(running(sandbox(1), run(1, 1)), state);
    let (long, short) = (Duration::from_secs(60), Duration::from_secs(2));
    for (ends, expected) in [
        (Lifecycle::PausedLocalReady, Meets::Wake(run(1, 1))),
        (Lifecycle::Running, Meets::Reach),
    ] {
        let table = Arc::new(RouteTable::new());
        table.restate(vec![of(Lifecycle::Running)]);
        assert_eq!(table.hold_if_idle(&sandbox(1)), None, "it had no session");
        let writer = Arc::clone(&table);
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(1)).await;
            writer.upsert(of(Lifecycle::Pausing));
            // Longer than a hold without a route.
            tokio::time::sleep(Duration::from_secs(20)).await;
            writer.restate(vec![of(ends)]);
        });
        let began = Instant::now();
        // One that does not wait for so long goes on with what it finds.
        let slot = found(table.lookup_settled(&sandbox(1), began + short).await);
        assert_eq!(slot.route.meets(), Meets::Pausing);
        assert_eq!(began.elapsed(), short);
        let slot = found(table.lookup_settled(&sandbox(1), began + long).await);
        assert_eq!(slot.route.meets(), expected);
        assert_eq!(began.elapsed(), Duration::from_secs(21));
    }

    // Nobody says anything more: it reaches the guest, which runs.
    let table = RouteTable::new();
    table.restate(vec![of(Lifecycle::Running)]);
    table.hold_if_idle(&sandbox(1));
    let began = Instant::now();
    let slot = found(table.lookup_settled(&sandbox(1), began + long).await);
    assert_eq!(slot.route.meets(), Meets::Reach);
    assert_eq!(began.elapsed(), crate::session::PAUSE_COMES);
    assert_eq!(table.hold_if_idle(&sandbox(2)), None, "not routed here");
}
