use agentrun_internal_api::models::{MigrationError, MigrationView};

use super::*;
use crate::clock::Clock;
use crate::testkit::{Rig, node_record, sandbox, sid, view};

const NOW: i64 = 1_000_000;

fn row(deadline_at: i64) -> Evacuation {
    Evacuation {
        node_id: "n1".to_owned(),
        instance_uid: agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(1)),
        state: EvacuationState::Running,
        deadline_at,
        ..Evacuation::default()
    }
}

fn node(drain: Drain, roster: Vec<RosterSandbox>) -> NodeView {
    let mut v = view("n1", 1, NOW);
    v.drain = drain;
    v.roster = Some(roster);
    v
}

fn me() -> Option<agentrun_identity::Uuid> {
    Some(agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(1)))
}

#[test]
fn another_incarnation_cancels_the_row() {
    let d = decide(
        &row(NOW + 1),
        Some(agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(2))),
        None,
        &Migrations::default(),
        false,
        NOW,
    );
    assert_eq!(d, Decision::End(EvacuationState::Cancelled));
}

#[test]
fn no_fresh_look_starts_nothing_until_the_deadline() {
    assert_eq!(
        decide(
            &row(NOW + 1),
            me(),
            None,
            &Migrations::default(),
            false,
            NOW
        ),
        Decision::Nothing
    );
    assert_eq!(
        decide(&row(NOW), me(), None, &Migrations::default(), false, NOW),
        Decision::End(EvacuationState::Incomplete)
    );
}

#[test]
fn open_admission_starts_nothing_and_is_recorded() {
    let v = node(
        Drain::Open,
        vec![sandbox("a", "t", RosterState::Running, None)],
    );
    let Decision::Observe {
        start,
        admission_open_since,
        ..
    } = decide(
        &row(NOW + 1),
        me(),
        Some(&v),
        &Migrations::default(),
        false,
        NOW,
    )
    else {
        panic!("observed");
    };
    assert!(start.is_empty());
    assert_eq!(admission_open_since, Some(NOW));
}

#[test]
fn a_drained_node_with_only_warm_stock_completes_unless_a_handoff_is_open() {
    let v = node(
        Drain::Empty,
        vec![sandbox("w", "t", RosterState::Warm, None)],
    );
    assert_eq!(
        decide(
            &row(NOW + 1),
            me(),
            Some(&v),
            &Migrations::default(),
            false,
            NOW
        ),
        Decision::End(EvacuationState::Completed)
    );
    assert!(matches!(
        decide(
            &row(NOW + 1),
            me(),
            Some(&v),
            &Migrations::default(),
            true,
            NOW
        ),
        Decision::Observe { .. }
    ));
}

#[test]
fn each_state_has_one_rule() {
    let v = node(
        Drain::Draining,
        vec![
            sandbox("b-run", "t", RosterState::Running, None),
            sandbox("a-paused", "t", RosterState::Paused, None),
            sandbox("c-pausing", "t", RosterState::Pausing, None),
            sandbox("d-quarantined", "t", RosterState::Quarantined, None),
            sandbox("e-forking", "t", RosterState::Forking, None),
            sandbox("f-warm", "t", RosterState::Warm, None),
        ],
    );
    let Decision::Observe {
        start,
        remaining,
        failures,
        ..
    } = decide(
        &row(NOW + 1),
        me(),
        Some(&v),
        &Migrations::default(),
        false,
        NOW,
    )
    else {
        panic!("observed");
    };
    assert_eq!(
        start,
        vec!["a-paused".to_owned(), "b-run".to_owned()],
        "moved in ID order"
    );
    assert_eq!(remaining, 5);
    assert_eq!(failures.len(), 1);
    assert_eq!(failures[0].reason, MigrationReason::Unmovable);
}

#[test]
fn final_failures_are_not_tried_again_and_others_wait_a_minute() {
    let mut r = row(NOW + 1);
    r.failures = vec![
        EvacuationFailure {
            sandbox_id: "a".to_owned(),
            reason: MigrationReason::Aborted,
            at: NOW,
            ..EvacuationFailure::default()
        },
        EvacuationFailure {
            sandbox_id: "b".to_owned(),
            reason: MigrationReason::NoTarget,
            at: NOW - 1_000,
            ..EvacuationFailure::default()
        },
        EvacuationFailure {
            sandbox_id: "c".to_owned(),
            reason: MigrationReason::NoTarget,
            at: NOW - 61_000,
            ..EvacuationFailure::default()
        },
    ];
    let m = Migrations::of_row(&r, NOW);
    let v = node(
        Drain::Draining,
        vec![
            sandbox("a", "t", RosterState::Running, None),
            sandbox("b", "t", RosterState::Running, None),
            sandbox("c", "t", RosterState::Running, None),
        ],
    );
    let Decision::Observe { start, .. } = decide(&r, me(), Some(&v), &m, false, NOW) else {
        panic!("observed");
    };
    assert_eq!(start, vec!["c".to_owned()]);
}

#[test]
fn every_sandbox_failed_for_good_ends_incomplete() {
    let mut r = row(NOW + 1);
    r.failures = vec![EvacuationFailure {
        sandbox_id: "a".to_owned(),
        reason: MigrationReason::Unmovable,
        at: NOW,
        ..EvacuationFailure::default()
    }];
    let v = node(
        Drain::Draining,
        vec![sandbox("a", "t", RosterState::Running, None)],
    );
    let m = Migrations::of_row(&r, NOW);
    assert_eq!(
        decide(&r, me(), Some(&v), &m, false, NOW),
        Decision::End(EvacuationState::Incomplete)
    );
}

#[test]
fn at_most_sixteen_are_in_flight() {
    let roster: Vec<RosterSandbox> = (0..20)
        .map(|i| sandbox(&format!("s{i:02}"), "t", RosterState::Running, None))
        .collect();
    let v = node(Drain::Draining, roster);
    let m = Migrations {
        in_flight: (0..4).map(|i| format!("s{i:02}")).collect(),
        ..Migrations::default()
    };
    let Decision::Observe { start, .. } = decide(&row(NOW + 1), me(), Some(&v), &m, false, NOW)
    else {
        panic!("observed");
    };
    assert_eq!(start.len(), 12);
    assert_eq!(start[0], "s04");
}

#[tokio::test]
async fn the_sweep_starts_keyed_migrations_and_reads_them_before_asking_again() {
    let rig = Rig::new();
    let held = rig.hold().await;
    let now = rig.clock.now_ms();
    let mut r = row(now + 600_000);
    r.started = 3;
    rig.store.state.lock().evacuations = vec![r];
    let a = sid("tenant01", 1);
    let mut v = view("n1", 1, now);
    v.drain = Drain::Draining;
    v.roster = Some(vec![sandbox(&a, "tenant01", RosterState::Running, None)]);
    rig.facts.state.lock().views = vec![v];
    let registry = Registry::from_records(vec![node_record("n1", 1, true)]);
    let mut memory = EvacuationMemory::default();
    assert_eq!(
        run(&rig.ctx, &rig.api, &registry, &mut memory, held)
            .await
            .unwrap(),
        1
    );
    let (request, key) = rig.api.state.lock().started[0].clone();
    assert_eq!(request.source_node_id.as_deref(), Some("n1"));
    assert!(key.starts_with("evac-"));
    assert!(key.ends_with(&format!("-{}", now / 1000 / 60)));
    let progress = rig.store.state.lock().progress[0].1.clone();
    assert_eq!(progress.started, 4);
    assert_eq!(progress.remaining, Some(1));

    // Still running: not asked again.
    assert_eq!(
        run(&rig.ctx, &rig.api, &registry, &mut memory, held)
            .await
            .unwrap(),
        0
    );

    // Failed for good: recorded, and never asked again.
    {
        let mut api = rig.api.state.lock();
        let id = *api.migrations.keys().next().unwrap();
        api.migrations.insert(
            id,
            MigrationView {
                migration_id: id,
                status: OperationStatus::Failed,
                error: Some(MigrationError {
                    reason: MigrationReason::Unmovable,
                    ..MigrationError::default()
                }),
                ..MigrationView::default()
            },
        );
    }
    run(&rig.ctx, &rig.api, &registry, &mut memory, held)
        .await
        .unwrap();
    let last = rig.store.state.lock().progress.last().unwrap().1.clone();
    assert_eq!(last.failures.len(), 1);
    assert_eq!(last.failures[0].reason, MigrationReason::Unmovable);
    assert_eq!(last.state, EvacuationState::Incomplete);
    assert_eq!(rig.api.state.lock().started.len(), 1);
}

#[tokio::test]
async fn an_evacuation_that_ends_records_what_its_last_look_saw_left() {
    let rig = Rig::new();
    let held = rig.hold().await;
    let now = rig.clock.now_ms();
    let mut r = row(now + 600_000);
    r.remaining = Some(3);
    rig.store.state.lock().evacuations = vec![r];
    let registry = Registry::from_records(vec![node_record("n1", 1, true)]);
    let mut memory = EvacuationMemory::default();
    let mut v = view("n1", 1, now);
    v.drain = Drain::Empty;
    v.roster = Some(Vec::new());
    rig.facts.state.lock().views = vec![v];
    run(&rig.ctx, &rig.api, &registry, &mut memory, held)
        .await
        .unwrap();
    let last = rig.store.state.lock().progress.last().unwrap().1.clone();
    assert_eq!(last.state, EvacuationState::Completed);
    assert_eq!(
        last.remaining,
        Some(0),
        "nothing is left of the 3 last seen"
    );

    // With no look at the node, the row keeps what was last seen.
    let mut late = row(now);
    late.remaining = Some(3);
    rig.store.state.lock().evacuations = vec![late];
    rig.facts.state.lock().views = Vec::new();
    run(&rig.ctx, &rig.api, &registry, &mut memory, held)
        .await
        .unwrap();
    let last = rig.store.state.lock().progress.last().unwrap().1.clone();
    assert_eq!(last.state, EvacuationState::Incomplete);
    assert_eq!(last.remaining, Some(3));
}
