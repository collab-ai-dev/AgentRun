#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_identity::SandboxId;
use agentrun_node_store::{ReplicaRow, WriterUse};
use agentrun_publication::{EncodedContent, FailureClass, PublicationOutcome};
use parking_lot::Mutex;

use super::{DueRound, ReplicaWork};
use crate::engine::Claimed;
use crate::entry::ReplicaReport;
use crate::metrics::METRICS;
use crate::testing::{FakeNode, OnReplicaCommit};

/// A sandbox protected with a period of `period` seconds.
fn protected(node: &FakeNode, period: u64) -> SandboxId {
    let id = crate::testing::sandbox();
    let options = crate::StartOptions {
        replica_period_secs: Some(period),
        ..crate::StartOptions::default()
    };
    node.engine()
        .create_with_options(node.boot_request(id), options)
        .unwrap();
    id
}

fn row(node: &FakeNode, id: SandboxId) -> ReplicaRow {
    let row = node.engine().store().node().read(|view| view.replica(&id));
    row.unwrap().unwrap()
}

/// One pass, then every job that is owed as far as it goes; answers what the pass did.
fn turn(node: &FakeNode) -> ReplicaReport {
    let report = node.engine().run_replicas();
    for status in node.engine().owed_publications().unwrap() {
        let _ = node.engine().turn_publication(status.artifact_id);
    }
    report
}

/// The next encodes succeed and the sends after them do not: the origin is away.
fn origin_away(node: &FakeNode, jobs: usize) {
    let mut state = node.publisher.state.lock();
    for index in 0..jobs {
        state.outcomes.push(PublicationOutcome::Encoded {
            content: EncodedContent {
                manifest_digest: agentrun_identity::ContentDigest::of_bytes(&[index as u8]),
                manifest: "{}".to_owned(),
                memory_chain: None,
                rootfs_chain: None,
                objects: 1,
                bytes: 1,
            },
        });
        state.outcomes.push(PublicationOutcome::Failed {
            class: FailureClass::Retryable,
            reason: "the origin is away".to_owned(),
            open: Default::default(),
        });
    }
}

#[test]
fn idle_guests_cost_a_look_a_period() {
    let node = FakeNode::new();
    for _ in 0..20 {
        protected(&node, 300);
    }
    assert_eq!(node.engine().run_replicas().begun, 20);
    // Every guest has one round, and does nothing after it.
    node.clock.advance(300_000);
    let mut captured = 0;
    for _ in 0..40 {
        captured += turn(&node).captured;
        node.clock.advance(1_000);
    }
    assert_eq!(captured, 20);
    let mut looks = 0;
    for _ in 0..300 {
        let report = turn(&node);
        assert_eq!(report.captured, 0);
        looks += report.skipped;
        node.clock.advance(1_000);
    }
    assert_eq!(looks, 20, "one look a guest in its period");
}

#[test]
fn a_round_holds_its_place_until_its_capture_is_encoded_and_no_longer() {
    let node = FakeNode::with(Default::default(), |settings| {
        settings.replicas.at_once = 1;
    });
    let ids: Vec<SandboxId> = (0..3).map(|_| protected(&node, 300)).collect();
    let engine = node.engine();
    engine.run_replicas();
    node.clock.advance(300_000);
    let pass = || engine.run_replicas().captured;
    assert_eq!(pass(), 1);
    assert_eq!(engine.core.replica_tasks.rounds(), 1);
    assert_eq!(pass(), 0, "the one before is not encoded yet");
    // Encoded, its objects wait for an origin that is away: that holds nobody's round.
    for left in [1, 1, 0] {
        origin_away(&node, 1);
        for status in engine.owed_publications().unwrap() {
            let _ = engine.turn_publication(status.artifact_id);
        }
        assert_eq!(pass(), left);
    }
    assert!(
        ids.iter()
            .all(|id| row(&node, *id).flight_artifact.is_some())
    );
}

#[test]
fn the_most_overdue_against_its_own_period_goes_first() {
    let round = |index: u128, since_ms, period_ms| DueRound {
        sandbox: SandboxId::new(
            crate::testing::tenant(),
            index,
            agentrun_identity::NodeTag::from_value(5).unwrap(),
        ),
        since_ms,
        due_ms: since_ms + period_ms,
        period_ms,
    };
    let now = 10_000_000;
    // An hour's period 90 s over, a minute's period 90 s over, an hour's period three hours over.
    let mut rounds = [
        round(1, now - 3_690_000, 3_600_000),
        round(2, now - 150_000, 60_000),
        round(3, now - 14_400_000, 3_600_000),
    ];
    rounds.sort_by(|a, b| a.before(b, now));
    let order: Vec<i64> = rounds.iter().map(|round| now - round.since_ms).collect();
    assert_eq!(order, [14_400_000, 150_000, 3_690_000]);

    let node = FakeNode::with(Default::default(), |settings| {
        settings.replicas.at_once = 1;
    });
    let (slow, quick) = (protected(&node, 3_600), protected(&node, 60));
    let engine = node.engine();
    engine.run_replicas();
    node.clock.advance(3_600_000);
    engine.run_replicas();
    assert!(row(&node, quick).flight_artifact.is_some());
    assert!(row(&node, slow).flight_artifact.is_none());
}

#[test]
fn a_round_waits_for_a_burst_of_starts_and_not_longer_than_its_bound() {
    let node = FakeNode::new();
    protected(&node, 60);
    let engine = node.engine();
    engine.run_replicas();
    let starting = engine.core.hydration.create_running();
    node.clock.advance(60_000);
    assert_eq!(engine.run_replicas().captured, 0);
    node.clock.advance(29_000);
    assert_eq!(engine.run_replicas().captured, 0);
    node.clock.advance(1_000);
    assert_eq!(engine.run_replicas().captured, 1, "30 s after it was due");
    drop(starting);
    // With no start the round is taken at once.
    let node = FakeNode::new();
    protected(&node, 60);
    node.engine().run_replicas();
    node.clock.advance(60_000);
    assert_eq!(node.engine().run_replicas().captured, 1);
}

#[test]
fn lateness_is_counted_and_the_oldest_replica_s_age_is_shown() {
    let node = FakeNode::with(Default::default(), |settings| {
        settings.replicas.at_once = 1;
    });
    let ids = [protected(&node, 60), protected(&node, 60)];
    let engine = node.engine();
    let late = || METRICS.replica_rounds_late_total.get(());
    let age = || engine.oldest_replica_secs(crate::Clock::now_ms(&node.clock));
    engine.run_replicas();
    assert_eq!(age(), 0);
    node.clock.advance(60_000);
    let before = late();
    assert_eq!(engine.run_replicas().captured, 1);
    assert_eq!(age(), 60, "a guest's age counts from its start");
    // The one round holds its place: the other waits past a whole period.
    node.clock.advance(61_000);
    assert_eq!(engine.run_replicas().captured, 0);
    for _ in 0..4 {
        turn(&node);
    }
    assert!(late() > before, "a round began a period late");
    assert_eq!(age(), 0, "both replicas are current");
    assert!(ids.iter().all(|id| row(&node, *id).round == 1));
}

/// A pass that read a row before its step ended would take the round again that the step committed,
/// and show the guest's replica as old for another period.
#[test]
fn a_row_read_before_the_end_of_its_step_is_not_acted_on() {
    let node = FakeNode::new();
    let (first, stepped) = (protected(&node, 60), protected(&node, 300));
    let engine = node.engine();
    engine.run_replicas();
    node.clock.advance(300_000);
    let now = crate::Clock::now_ms(&node.clock);
    let tasks = &engine.core.replica_tasks;
    let claimed = tasks.tasks.claim(stepped, ReplicaWork::Call, 1, false);
    assert_eq!(claimed, Claimed::Taken);
    let unseen = protected(&node, 300);
    let work = std::thread::scope(|threads| {
        let pass = node.host.unanswered(|| {
            let pass =
                threads.spawn(|| engine.plan_replicas(Default::default(), &mut Default::default()));
            // The pass notes the unseen run, reads the rows, and waits for the host's word on the
            // first guest.
            while !tasks.state.lock().known.contains(&unseen) {
                std::thread::sleep(Duration::from_millis(1));
            }
            std::thread::sleep(Duration::from_millis(50));
            let mut committed = row(&node, stepped);
            committed.committed_at_ms = Some(now);
            committed.next_at_ms = now + 300_000;
            let store = engine.store().node();
            store
                .write(WriterUse::StepRecords, |txn| txn.put_replica(&committed))
                .unwrap();
            tasks.caught_up(&stepped);
            tasks.tasks.stepped(stepped, false, None);
            pass
        });
        pass.join().unwrap()
    });
    assert_eq!(work, [(first, ReplicaWork::Round)]);
    let behind: Vec<SandboxId> = tasks.state.lock().behind.keys().copied().collect();
    assert_eq!(behind, [first]);
}

#[test]
fn a_run_that_ends_gives_its_replica_up_at_once() {
    let node = FakeNode::new();
    let id = protected(&node, 300);
    node.engine().run_replicas();
    node.clock.advance(300_000);
    for _ in 0..3 {
        turn(&node);
    }
    assert_eq!(row(&node, id).round, 1);
    node.engine().kill(id, crate::testing::mutation()).unwrap();
    // Its next look was a whole period away.
    node.engine().run_replicas();
    assert_eq!(*node.archives.releases.lock(), [(id, 0)]);
}

#[test]
fn a_slow_commit_does_not_stop_the_loop() {
    let node = FakeNode::with(Default::default(), |settings| {
        settings.sweep_interval = Duration::from_secs(3_600);
        settings.agent_probe_period = Duration::from_secs(3_600);
    });
    let slow = protected(&node, 300);
    let others: Vec<SandboxId> = (0..3).map(|_| protected(&node, 600)).collect();
    let (release, hang) = std::sync::mpsc::channel::<()>();
    let hang = Mutex::new(hang);
    *node.archives.on_replica_commit.lock() = Some(OnReplicaCommit(Arc::new(move |sandbox| {
        if sandbox == slow {
            // Ends once the test lets go of the sender.
            let _ = hang.lock().recv();
        }
    })));
    let engine = node.engine();
    engine.run_replicas();
    node.clock.advance(300_000);
    let background = engine.start_background().unwrap();
    let until = |what: &str, done: &dyn Fn() -> bool| {
        let began = Instant::now();
        while !done() {
            assert!(began.elapsed() < Duration::from_secs(20), "{what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    until("the slow commit is sent", &|| {
        node.archives
            .rounds
            .lock()
            .iter()
            .any(|r| r.sandbox == slow)
    });
    node.clock.advance(300_000);
    until("the others' rounds are committed", &|| {
        others.iter().all(|id| row(&node, *id).round == 1)
    });
    assert_eq!(row(&node, slow).round, 0, "its commit still hangs");
    drop(release);
    until("the slow round is committed", &|| {
        row(&node, slow).round == 1
    });
    background.stop();
}
