use agentrun_internal_api::models::{
    CoordinatorPlan, HandoffRecovery, InternalOperationView, MigrationError, MigrationView,
    NodeInstanceKey, OperationKind,
};

use super::*;
use crate::clock::Clock;
use crate::testkit::{Rig, node_record, sandbox, sid, view};
use std::sync::Arc;

const NOW: i64 = 1_000_000;

fn uuid(n: u128) -> Uuid {
    Uuid::from_bytes(n.to_be_bytes())
}

fn row(deadline_at: i64) -> Evacuation {
    Evacuation {
        node_id: "n1".to_owned(),
        instance_uid: uuid(1),
        state: EvacuationState::Running,
        deadline_at,
        ..Evacuation::default()
    }
}

fn node(drain: Drain, roster: Vec<RosterSandbox>) -> NodeView {
    let mut v = view("n1", 1, NOW);
    v.drain = drain;
    v.roster = Some(Arc::new(roster));
    v
}

fn held(id: &str, state: RosterState) -> RosterSandbox {
    sandbox(id, "t", state, None)
}

fn failure(id: &str, reason: MigrationReason, at: i64) -> EvacuationFailure {
    EvacuationFailure {
        sandbox_id: id.to_owned(),
        reason,
        at,
        ..EvacuationFailure::default()
    }
}

/// Nothing is on its way, and everything was read.
fn none() -> Moves {
    Moves {
        is_complete: true,
        ..Moves::default()
    }
}

fn decided(row: &Evacuation, view: Option<&NodeView>, moves: &Moves) -> Decision {
    decide(Look {
        row,
        admitted: Some(uuid(1)),
        view,
        moves,
        now_ms: NOW,
    })
}

fn started(decision: Decision) -> Vec<String> {
    match decision {
        Decision::Observe { start, .. } => start,
        other => panic!("not observed: {other:?}"),
    }
}

#[test]
fn another_incarnation_cancels_the_row() {
    let decision = decide(Look {
        row: &row(NOW + 1),
        admitted: Some(uuid(2)),
        view: None,
        moves: &none(),
        now_ms: NOW,
    });
    assert_eq!(decision, Decision::End(EvacuationState::Cancelled, vec![]));
}

#[test]
fn no_fresh_look_starts_nothing_until_the_deadline() {
    assert_eq!(decided(&row(NOW + 1), None, &none()), Decision::Nothing);
    assert_eq!(
        decided(&row(NOW), None, &none()),
        Decision::End(EvacuationState::Incomplete, vec![])
    );
}

#[test]
fn open_admission_starts_nothing_and_is_recorded_until_it_closes() {
    let mut v = node(Drain::Open, vec![held("a", RosterState::Running)]);
    let since = |row: &Evacuation, v: &NodeView| match decided(row, Some(v), &none()) {
        Decision::Observe {
            start,
            admission_open_since,
            ..
        } => (start.len(), admission_open_since),
        other => panic!("not observed: {other:?}"),
    };
    let mut r = row(NOW + 1);
    assert_eq!(since(&r, &v), (0, Some(NOW)));
    r.admission_open_since = Some(NOW - 9);
    assert_eq!(since(&r, &v), (0, Some(NOW - 9)));
    v.drain = Drain::Draining;
    assert_eq!(since(&r, &v), (1, None), "the operator drained it again");
}

#[test]
fn a_drained_node_with_only_warm_stock_completes_unless_a_handoff_is_open() {
    let v = node(Drain::Empty, vec![held("w", RosterState::Warm)]);
    let completed = Decision::End(EvacuationState::Completed, vec![]);
    assert_eq!(decided(&row(NOW + 1), Some(&v), &none()), completed);
    // Its last sandbox left as its time ran out: it is empty all the same.
    assert_eq!(decided(&row(NOW), Some(&v), &none()), completed);
    let serves = Moves {
        handoff_open: true,
        ..none()
    };
    assert!(started(decided(&row(NOW + 1), Some(&v), &serves)).is_empty());
    assert_eq!(
        decided(&row(NOW), Some(&v), &serves),
        Decision::End(EvacuationState::Incomplete, vec![]),
        "its checkpoints are still read there"
    );
}

#[test]
fn each_state_has_one_rule() {
    let v = node(
        Drain::Draining,
        vec![
            held("b-run", RosterState::Running),
            held("a-paused", RosterState::Paused),
            held("c-pausing", RosterState::Pausing),
            held("d-quarantined", RosterState::Quarantined),
            held("e-forking", RosterState::Forking),
            held("f-warm", RosterState::Warm),
        ],
    );
    let Decision::Observe {
        start,
        remaining,
        failures,
        ..
    } = decided(&row(NOW + 1), Some(&v), &none())
    else {
        panic!("observed");
    };
    assert_eq!(start, ["a-paused", "b-run"], "moved in ID order");
    assert_eq!(remaining, 5);
    assert_eq!(failures.len(), 1);
    assert_eq!(failures[0].reason, MigrationReason::Unmovable);
    assert_eq!(failures[0].state, NodeSandboxLifecycle::Quarantined);
}

/// Every reason has its word here, so that a new one cannot come without a decision.
#[test]
fn a_reason_is_final_where_another_try_would_fail_the_same() {
    use MigrationReason as Reason;

    let is_final = |reason| match reason {
        Reason::Unmovable | Reason::SandboxEnded | Reason::Aborted | Reason::Deadline => true,
        Reason::OperationInFlight
        | Reason::NotRunning
        | Reason::NoTarget
        | Reason::StopTimeout
        | Reason::StoreUnavailable
        | Reason::TargetFailed
        | Reason::SourceFailed
        | Reason::NotConverging => false,
    };
    let every = [
        Reason::Unmovable,
        Reason::SandboxEnded,
        Reason::Aborted,
        Reason::Deadline,
        Reason::OperationInFlight,
        Reason::NotRunning,
        Reason::NoTarget,
        Reason::StopTimeout,
        Reason::StoreUnavailable,
        Reason::TargetFailed,
        Reason::SourceFailed,
        Reason::NotConverging,
    ];
    for reason in every {
        let forced = final_reason(reason, HandoffOnTimeout::ForceComplete);
        assert_eq!(forced, is_final(reason), "{reason:?}");
        // One that is given up rather than stopped converges no better the next time.
        let aborts = final_reason(reason, HandoffOnTimeout::Abort);
        let expected = is_final(reason) || reason == Reason::NotConverging;
        assert_eq!(aborts, expected, "{reason:?}");
    }
}

#[test]
fn final_failures_are_not_tried_again_and_others_wait_longer_each_time() {
    let mut r = row(NOW + 1);
    r.failures = vec![
        failure("a", MigrationReason::Aborted, NOW),
        failure("b", MigrationReason::NoTarget, NOW - 59_000),
        failure("c", MigrationReason::NoTarget, NOW - 61_000),
        failure("d", MigrationReason::NoTarget, NOW - 61_000),
        failure("e", MigrationReason::NoTarget, NOW - 601_000),
    ];
    let mut remembered = Remembered::default();
    remembered
        .tries
        .extend([("d".to_owned(), 2), ("e".to_owned(), 99)]);
    let mut moves = remembered.judge(&r, NOW);
    moves.is_complete = true;
    let roster = ["a", "b", "c", "d", "e"].map(|id| held(id, RosterState::Running));
    let v = node(Drain::Draining, roster.to_vec());
    assert_eq!(started(decided(&r, Some(&v), &moves)), ["c", "e"]);
    assert_eq!(
        [1, 2, 3, 4, 5, 40].map(pause_ms),
        [60_000, 120_000, 240_000, 480_000, 600_000, 600_000]
    );
}

#[test]
fn a_guest_that_does_not_converge_is_stopped_unless_the_operator_said_otherwise() {
    let r = row(NOW + 1);
    assert_eq!(on_timeout(&r), HandoffOnTimeout::ForceComplete);
    let reason = MigrationReason::NotConverging;
    assert!(!final_reason(reason, HandoffOnTimeout::ForceComplete));
    // It would be copied again and again, and never leave.
    assert!(final_reason(reason, HandoffOnTimeout::Abort));
}

#[test]
fn every_sandbox_failed_for_good_ends_incomplete() {
    let mut r = row(NOW + 1);
    r.failures = vec![failure("a", MigrationReason::Unmovable, NOW)];
    let v = node(Drain::Draining, vec![held("a", RosterState::Running)]);
    let moves = Remembered::default().judge(&r, NOW);
    assert_eq!(
        decided(&r, Some(&v), &moves),
        Decision::End(EvacuationState::Incomplete, vec![])
    );
}

#[test]
fn at_most_sixteen_are_on_their_way() {
    let mut roster: Vec<RosterSandbox> = (0..20)
        .map(|i| held(&format!("s{i:02}"), RosterState::Running))
        .collect();
    // Two that somebody else stops, and one whose move is open.
    roster[18].state = RosterState::Pausing;
    roster[19].state = RosterState::Archiving;
    let v = node(Drain::Draining, roster);
    let mut moves = none();
    moves.in_flight = (0..4).map(|i| format!("s{i:02}")).collect();
    let start = started(decided(&row(NOW + 1), Some(&v), &moves));
    assert_eq!(start.len(), 10);
    assert_eq!(start[0], "s04");
    // Which moves are open is not known: none more is started.
    moves.is_complete = false;
    assert!(started(decided(&row(NOW + 1), Some(&v), &moves)).is_empty());
}

#[test]
fn the_deadline_names_what_is_left() {
    let mut r = row(NOW);
    r.failures = vec![failure("b", MigrationReason::NoTarget, NOW - 9)];
    let v = node(
        Drain::Draining,
        vec![
            held("a", RosterState::Running),
            held("b", RosterState::Running),
            held("c", RosterState::Pausing),
            held("d", RosterState::Quarantined),
            held("w", RosterState::Warm),
        ],
    );
    let mut moves = Remembered::default().judge(&r, NOW);
    moves.is_complete = true;
    let Decision::End(EvacuationState::Incomplete, left) = decided(&r, Some(&v), &moves) else {
        panic!("ended");
    };
    let mut named: Vec<_> = left
        .iter()
        .map(|f| (f.sandbox_id.as_str(), f.reason, f.state))
        .collect();
    named.sort_by_key(|(id, ..)| *id);
    use NodeSandboxLifecycle::{Pausing, Quarantined, Running};
    assert_eq!(
        named,
        [
            ("a", MigrationReason::Deadline, Running),
            ("c", MigrationReason::Deadline, Pausing),
            ("d", MigrationReason::Unmovable, Quarantined),
        ],
        "the reason of the other is on the row already"
    );
}

#[test]
fn a_row_holds_one_failure_for_each_sandbox_and_counts_the_rest() {
    let mut r = row(NOW);
    for at in 0..5 {
        (r.failures, r.failures_dropped) =
            with_failures(&r, [failure("a", MigrationReason::NoTarget, at)], None);
    }
    assert_eq!(r.failures, [failure("a", MigrationReason::NoTarget, 4)]);
    let many = (0..2_000).map(|n| failure(&format!("s{n}"), MigrationReason::Deadline, NOW));
    let (all, dropped) = with_failures(&r, many, None);
    assert_eq!((all.len(), dropped), (MAX_FAILURES, 977));
    // It is the number of this look, and what left the node is not on it.
    r.failures_dropped = 977;
    let roster = [held("a", RosterState::Paused)];
    let (all, dropped) = with_failures(&r, [], Some(&roster));
    assert_eq!((all.len(), dropped), (1, 0));
    assert_eq!(with_failures(&r, [], Some(&[])), (Vec::new(), 0));
}

/// A worker that evacuates one node of `n` running sandboxes.
struct Sweep {
    rig: Rig,
    memory: EvacuationMemory,
    registry: Registry,
}

impl Sweep {
    async fn of(n: u128) -> Self {
        let rig = Rig::new();
        let now = rig.clock.now_ms();
        rig.store.state.lock().evacuations = vec![row(now + 600_000)];
        let mut v = view("n1", 1, now);
        v.drain = Drain::Draining;
        let running = |i| sandbox(&sid("tenant01", i), "tenant01", RosterState::Running, None);
        v.roster = Some(Arc::new((1..=n).map(running).collect()));
        rig.facts.state.lock().views = vec![v];
        Sweep {
            rig,
            memory: EvacuationMemory::default(),
            registry: Registry::from_records(vec![node_record("n1", 1, true)]),
        }
    }

    /// One round; the store then holds the operations of the moves it started, and its row says
    /// what the round recorded.
    async fn round(&mut self) -> usize {
        let held = self.rig.hold().await;
        let started = run(
            &self.rig.ctx,
            &self.rig.api,
            (&self.registry, &RoundFacts::of(&self.rig.ctx)),
            &mut self.memory,
            held,
        )
        .await
        .unwrap();
        let api = self.rig.api.state.lock();
        let mut store = self.rig.store.state.lock();
        for m in api.migrations.values() {
            store.operations.insert(
                m.migration_id,
                InternalOperationView {
                    operation_id: m.migration_id,
                    kind: OperationKind::Migrate,
                    status: m.status,
                    sandbox_id: Some(m.sandbox_id.clone()),
                    coordinator_plan: Some(CoordinatorPlan {
                        source_node: Some(NodeInstanceKey {
                            node_id: "n1".to_owned(),
                            instance_uid: uuid(1),
                        }),
                        ..CoordinatorPlan::default()
                    }),
                    ..InternalOperationView::default()
                },
            );
        }
        if let Some((_, last)) = store.progress.last().cloned() {
            let row = &mut store.evacuations[0];
            row.state = last.state;
            row.started = last.started;
            row.remaining = last.remaining;
            row.failures = last.failures;
            row.admission_open_since = last.admission_open_since;
        }
        started
    }

    /// The `n`th move this worker started ends.
    fn ends(&self, n: u128, reason: Option<MigrationReason>) {
        let id = uuid(1_000 + n);
        let mut api = self.rig.api.state.lock();
        let sandbox_id = api.migrations[&id].sandbox_id.clone();
        let status = match reason {
            Some(_) => OperationStatus::Failed,
            None => OperationStatus::Completed,
        };
        let ended = MigrationView {
            migration_id: id,
            sandbox_id,
            status,
            error: reason.map(|reason| MigrationError {
                reason,
                ..MigrationError::default()
            }),
            ..MigrationView::default()
        };
        api.migrations.insert(id, ended);
        let mut store = self.rig.store.state.lock();
        store.operations.get_mut(&id).unwrap().status = status;
    }

    fn row(&self) -> Evacuation {
        self.rig.store.state.lock().evacuations[0].clone()
    }

    fn writes(&self) -> usize {
        self.rig.store.state.lock().progress.len()
    }

    /// Time passes, and the node goes on speaking.
    fn wait(&self, ms: i64) {
        self.rig.clock.advance(ms);
        let now = self.rig.clock.now_ms();
        let mut facts = self.rig.facts.state.lock();
        facts.views[0].last_frame_ms = Some(now);
        facts.views[0].report_ms = Some(now);
    }
}

#[tokio::test]
async fn the_sweep_starts_keyed_moves_and_hears_how_they_end() {
    let mut sweep = Sweep::of(1).await;
    let now = sweep.rig.clock.now_ms();
    sweep.rig.store.state.lock().evacuations[0].started = 3;
    assert_eq!(sweep.round().await, 1);
    let (request, key) = sweep.rig.api.state.lock().started[0].clone();
    assert_eq!(request.source_node_id.as_deref(), Some("n1"));
    assert_eq!(request.on_timeout, Some(HandoffOnTimeout::ForceComplete));
    assert!(key.starts_with("evac-"));
    assert!(key.ends_with(&format!("-{}", now / 1000 / 60)));
    assert_eq!((sweep.row().started, sweep.row().remaining), (4, Some(1)));

    assert_eq!(sweep.round().await, 0, "it is on its way");

    sweep.ends(1, Some(MigrationReason::Unmovable));
    assert_eq!(sweep.round().await, 0);
    let row = sweep.row();
    assert_eq!(row.failures.len(), 1);
    assert_eq!(row.failures[0].reason, MigrationReason::Unmovable);
    assert_eq!(row.state, EvacuationState::Incomplete);
}

#[tokio::test]
async fn a_new_holder_goes_on_where_the_last_one_stopped() {
    let mut sweep = Sweep::of(20).await;
    assert_eq!(sweep.round().await, MAX_IN_FLIGHT);
    // Another process holds the tenure, past the window of the keys.
    sweep.memory = EvacuationMemory::default();
    sweep.wait(120_000);
    assert_eq!(sweep.round().await, 0, "no seventeenth move");
    assert!(sweep.row().failures.is_empty());
    sweep.ends(1, None);
    sweep.ends(2, Some(MigrationReason::NoTarget));
    assert_eq!(sweep.round().await, 2, "as many as ended");
    assert_eq!(sweep.row().failures.len(), 1);
}

#[tokio::test]
async fn what_cannot_be_read_starts_nothing_and_completes_nothing() {
    let mut sweep = Sweep::of(1).await;
    let refuse = |sweep: &Sweep, what| {
        sweep.rig.store.state.lock().unavailable = [what].into_iter().collect();
    };
    refuse(&sweep, "pending_operations");
    assert_eq!(sweep.round().await, 0);
    {
        let mut facts = sweep.rig.facts.state.lock();
        facts.views[0].drain = Drain::Empty;
        facts.views[0].roster = Some(Arc::default());
    }
    refuse(&sweep, "handoffs");
    sweep.round().await;
    assert_eq!(sweep.row().state, EvacuationState::Running);
    sweep.rig.store.state.lock().unavailable.clear();
    sweep.round().await;
    assert_eq!(sweep.row().state, EvacuationState::Completed);
}

#[tokio::test]
async fn an_unfinished_handoff_on_a_later_page_keeps_the_row_open() {
    let mut sweep = Sweep::of(0).await;
    sweep.rig.facts.state.lock().views[0].drain = Drain::Empty;
    let handoff = |n: u128| HandoffRecovery {
        sandbox_id: sid("tenant01", n),
        source: NodeInstanceKey {
            node_id: format!("n{}", if n == 290 { 1 } else { 2 }),
            instance_uid: uuid(if n == 290 { 1 } else { 2 }),
        },
        ..HandoffRecovery::default()
    };
    sweep.rig.store.state.lock().handoffs = (1..=300).map(handoff).collect();
    sweep.round().await;
    assert_eq!(sweep.row().state, EvacuationState::Running);
    sweep.rig.store.state.lock().handoffs.clear();
    sweep.round().await;
    assert_eq!(sweep.row().state, EvacuationState::Completed);
}

#[tokio::test]
async fn an_unchanged_row_is_written_as_a_sign_of_life() {
    let mut sweep = Sweep::of(1).await;
    sweep.round().await;
    let first = sweep.writes();
    for _ in 0..12 {
        sweep.wait(5_000);
        sweep.round().await;
    }
    assert_eq!(sweep.writes() - first, 2, "in a minute");
}

#[tokio::test]
async fn an_evacuation_that_ends_records_what_its_last_look_saw_left() {
    let mut sweep = Sweep::of(0).await;
    let now = sweep.rig.clock.now_ms();
    sweep.rig.store.state.lock().evacuations[0].remaining = Some(3);
    sweep.rig.facts.state.lock().views[0].drain = Drain::Empty;
    sweep.round().await;
    let row = sweep.row();
    assert_eq!(row.state, EvacuationState::Completed);
    assert_eq!(row.remaining, Some(0), "nothing is left of the 3 last seen");

    // With no look at the node, the row keeps what was last seen.
    let mut late = crate::master::evacuation::tests::row(now);
    late.remaining = Some(3);
    sweep.rig.store.state.lock().evacuations = vec![late];
    sweep.rig.facts.state.lock().views = Vec::new();
    sweep.round().await;
    let row = sweep.row();
    assert_eq!(row.state, EvacuationState::Incomplete);
    assert_eq!(row.remaining, Some(3));
}

/// A sandbox that failed once and moved then is on the row no more.
#[tokio::test]
async fn a_failure_leaves_the_row_with_its_sandbox() {
    let mut sweep = Sweep::of(2).await;
    assert_eq!(sweep.round().await, 2);
    sweep.ends(1, Some(MigrationReason::NoTarget));
    sweep.round().await;
    assert_eq!(sweep.row().failures.len(), 1);
    sweep.wait(60_000);
    assert_eq!(sweep.round().await, 1, "once more");
    sweep.ends(3, None);
    let roster = sweep.rig.facts.state.lock().views[0]
        .roster
        .clone()
        .unwrap();
    let left = roster.iter().filter(|s| s.sandbox_id != sid("tenant01", 1));
    let left: Vec<_> = left.cloned().collect();
    sweep.rig.facts.state.lock().views[0].roster = Some(Arc::new(left));
    sweep.round().await;
    assert_eq!(sweep.row().failures, []);
}

/// No server begins the move: the row says why, and the sandbox waits as after a failure.
#[tokio::test]
async fn a_refused_start_is_named_and_not_repeated_in_every_round() {
    let mut sweep = Sweep::of(1).await;
    sweep.rig.api.state.lock().migrate_refused = Some(InternalErrorCode::CapacityUnavailable);
    let calls = |sweep: &Sweep| sweep.rig.api.state.lock().started.len();
    for _ in 0..36 {
        assert_eq!(sweep.round().await, 0);
        sweep.wait(5_000);
    }
    // At 0, 60 and 180 s; three minutes end before the third.
    assert_eq!(calls(&sweep), 2);
    let row = sweep.row();
    assert_eq!(row.failures.len(), 1);
    assert_eq!(row.failures[0].reason, MigrationReason::NoTarget);
    assert_eq!((row.started, row.state), (0, EvacuationState::Running));
    sweep.rig.api.state.lock().migrate_refused = None;
    assert_eq!(sweep.round().await, 1);
}

#[tokio::test]
async fn an_open_handoff_counts_as_a_sandbox_that_is_left() {
    let mut sweep = Sweep::of(1).await;
    let id = sid("tenant01", 9);
    sweep.rig.store.state.lock().handoffs = vec![HandoffRecovery {
        sandbox_id: id,
        source: NodeInstanceKey {
            node_id: "n1".to_owned(),
            instance_uid: uuid(1),
        },
        ..HandoffRecovery::default()
    }];
    sweep.round().await;
    assert_eq!(sweep.row().remaining, Some(2));
}

/// The row could not be written: what the round learned is on it after the next one.
#[tokio::test]
async fn what_a_lost_write_said_is_said_again() {
    let mut sweep = Sweep::of(2).await;
    sweep
        .rig
        .store
        .state
        .lock()
        .unavailable
        .insert("evacuation_progress");
    assert_eq!(sweep.round().await, 2);
    sweep.ends(1, Some(MigrationReason::NoTarget));
    sweep.round().await;
    assert_eq!((sweep.row().started, sweep.row().failures.len()), (0, 0));
    sweep.rig.store.state.lock().unavailable.clear();
    sweep.round().await;
    let row = sweep.row();
    assert_eq!((row.started, row.failures.len()), (2, 1));
    assert_eq!(row.failures[0].migration_id, Some(uuid(1_001)));
}

/// The store says that the sandbox ended while its node still holds it: the evacuation waits for
/// the node, and does not end with a sandbox on it.
#[tokio::test]
async fn a_sandbox_that_is_being_killed_does_not_end_the_row() {
    let mut sweep = Sweep::of(1).await;
    sweep.rig.api.state.lock().migrate_refused = Some(InternalErrorCode::Gone);
    sweep.round().await;
    sweep.round().await;
    let row = sweep.row();
    assert_eq!(row.state, EvacuationState::Running);
    assert_eq!(row.failures[0].reason, MigrationReason::OperationInFlight);
    {
        let mut facts = sweep.rig.facts.state.lock();
        facts.views[0].drain = Drain::Empty;
        facts.views[0].roster = Some(Arc::default());
    }
    sweep.round().await;
    assert_eq!(sweep.row().state, EvacuationState::Completed);
}
