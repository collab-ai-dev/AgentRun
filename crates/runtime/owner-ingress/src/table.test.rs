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
fn a_pause_keeps_the_run_and_its_sessions_and_an_unroute_ends_them() {
    let table = RouteTable::new();
    table.restate(vec![running(sandbox(1), run(1, 1))]);
    let ended = found(table.lookup(&sandbox(1)))
        .sessions
        .bind(Some(run(1, 1)))
        .unwrap();
    table.upsert(in_state(
        running(sandbox(1), run(1, 1)),
        Lifecycle::PausedLocalReady,
    ));
    assert!(!ended.is_cancelled());
    table.remove(&sandbox(1));
    assert!(ended.is_cancelled());
    assert!(table.is_empty());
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
