use std::sync::Arc;
use std::time::Duration;

use agentrun_internal_api::models::{
    ArtifactStageRequest, CoordinatorPlan, InternalErrorCode, InternalOperationChild,
    NodeForkSourceRequest, NodeNoticeKind, OperationChildState, OperationKind, OperationStatus,
    TemplatePublishPlan,
};

use super::*;
use crate::clock::Clock;
use crate::config::Settings;
use crate::testkit::{Fake, Rig, T0, capture, node_record, operation};

fn uuid(id: u128) -> agentrun_identity::Uuid {
    agentrun_identity::Uuid::from_bytes(id.to_be_bytes())
}

#[test]
fn node_driven_operations_fail_ambiguous_at_their_deadline() {
    let mut pause = operation(OperationKind::Pause, 1);
    pause.deadline = Some(T0);
    assert_eq!(
        expiry(&pause, T0),
        Some(InternalErrorCode::OperationOutcomeAmbiguous)
    );
    assert_eq!(expiry(&pause, T0 - 1), None);
    let mut migrate = operation(OperationKind::Migrate, 2);
    migrate.deadline = Some(T0);
    assert_eq!(
        expiry(&migrate, T0 + 1),
        Some(InternalErrorCode::OperationOutcomeAmbiguous)
    );
}

#[test]
fn an_operation_with_no_deadline_or_ended_is_left() {
    let op = operation(OperationKind::ToolkitBuild, 1);
    assert_eq!(expiry(&op, i64::MAX), None);
    let mut ended = operation(OperationKind::ToolkitBuild, 2);
    ended.deadline = Some(T0);
    ended.status = OperationStatus::Completed;
    assert_eq!(expiry(&ended, T0 + 1), None);
}

#[test]
fn the_round_leaves_a_coordinated_operation_to_its_pass_for_a_minute() {
    for (kind, code) in [
        (OperationKind::Fork, InternalErrorCode::AttemptExpired),
        (
            OperationKind::TemplatePrepare,
            InternalErrorCode::AttemptExpired,
        ),
        (
            OperationKind::TemplatePublish,
            InternalErrorCode::OperationOutcomeAmbiguous,
        ),
        (
            OperationKind::ToolkitBuild,
            InternalErrorCode::AttemptExpired,
        ),
    ] {
        let mut view = operation(kind, 1);
        view.deadline = Some(T0);
        assert!(past_deadline(&view, T0));
        assert_eq!(expiry(&view, T0 + 59_999), None, "{kind}");
        assert_eq!(expiry(&view, T0 + 60_000), Some(code), "{kind}");
    }
}

#[test]
fn only_four_kinds_are_coordinated() {
    assert!(coordinated(OperationKind::Fork));
    assert!(coordinated(OperationKind::ToolkitBuild));
    assert!(!coordinated(OperationKind::Pause));
    assert!(!coordinated(OperationKind::Migrate));
}

/// A build whose node is not in the registry.
fn build(id: u128) -> InternalOperationView {
    let mut view = operation(OperationKind::ToolkitBuild, id);
    view.artifact_stage = Some(ArtifactStageRequest {
        artifact_id: format!("tk{id}"),
        ..ArtifactStageRequest::default()
    });
    view
}

#[tokio::test]
async fn a_round_fails_expired_operations_and_starts_one_pass_each() {
    let rig = Rig::new();
    let mut expired = build(1);
    expired.deadline = Some(T0 - 60_001);
    rig.store.add_operation(expired);
    rig.store.add_operation(operation(OperationKind::Pause, 2));
    rig.store
        .add_operation(operation(OperationKind::ToolkitBuild, 3));
    let r = Reconciler::new(Arc::clone(&rig.ctx), "w/1".to_owned());
    let report = r.round().await.unwrap();
    assert_eq!(report.expired, vec![uuid(1)]);
    assert_eq!(report.started, vec![uuid(3)]);
    let s = rig.store.state.lock();
    assert_eq!(s.failed.len(), 1);
    assert_eq!(s.failed[0].1.error.code, InternalErrorCode::AttemptExpired);
}

#[tokio::test]
async fn a_pass_running_here_is_not_started_again() {
    let rig = Rig::new();
    rig.store.add_operation(build(3));
    let r = Reconciler::new(Arc::clone(&rig.ctx), "w/1".to_owned());
    // The first round's pass had no chance to run before the second round.
    assert_eq!(r.round().await.unwrap().started, vec![uuid(3)]);
    assert_eq!(r.running().len(), 1);
    assert!(r.round().await.unwrap().started.is_empty());
}

#[tokio::test]
async fn one_failing_read_holds_up_no_other_part_of_the_round() {
    let rig = Rig::new();
    rig.store.add_operation(build(3));
    rig.store
        .state
        .lock()
        .unavailable
        .insert("expired_operations");
    let r = Reconciler::new(Arc::clone(&rig.ctx), "w/1".to_owned());
    assert!(
        r.round().await.is_err(),
        "the round says that a read failed"
    );
    assert_eq!(r.running().len(), 1, "and starts what it can");
}

#[tokio::test]
async fn a_crowd_of_open_pauses_hides_no_build() {
    let rig = Rig::new();
    for id in 1..=2_000 {
        rig.store.add_operation(operation(OperationKind::Pause, id));
    }
    rig.store
        .add_operation(operation(OperationKind::ToolkitBuild, 5_000));
    let r = Reconciler::new(Arc::clone(&rig.ctx), "w/1".to_owned());
    let started = r.round().await.unwrap().started;
    assert_eq!(started, vec![uuid(5_000)]);
}

#[tokio::test]
async fn a_milestone_without_the_lease_loses_it() {
    let rig = Rig::new();
    let view = operation(OperationKind::ToolkitBuild, 9);
    rig.store.add_operation(view.clone());
    let lease = crate::testkit::lease(&rig, &view).await;
    // Another pass takes the lease over after it lapsed.
    rig.clock.advance(16_000);
    rig.store
        .state
        .lock()
        .leases
        .insert(view.operation_id, ("pass-b".to_owned(), 2, T0 + 60_000));
    let lease_fixed = Lease::fixed(
        view.operation_id,
        "pass-a",
        lease.fence(),
        Duration::from_secs(u64::MAX / 4),
        rig.ctx.clock.clone(),
    );
    assert!(
        milestone(&rig.store, &lease_fixed, &view, |_| {})
            .await
            .is_err()
    );
    assert!(!lease_fixed.valid());
    assert!(lease_fixed.check().is_err());
}

#[tokio::test]
async fn a_lease_held_elsewhere_ends_the_pass_with_nothing_sent() {
    let rig = Rig::new();
    let view = operation(OperationKind::ToolkitBuild, 4);
    rig.store.add_operation(view.clone());
    rig.store
        .state
        .lock()
        .leases
        .insert(view.operation_id, ("other".to_owned(), 1, T0 + 60_000));
    let registry = crate::registry::Registry::default();
    let ended = run_pass(&rig.ctx, &registry, view.operation_id, "w/1").await;
    let ttl = rig.ctx.settings.lease_ttl;
    assert_eq!(ended.unwrap(), (Outcome::Elsewhere(ttl), None));
    assert!(rig.store.state.lock().updates.is_empty());
}

// ---- workers that run over the runtime's own time

/// One worker's loops beside the test, until it is dropped.
struct Beside {
    reconciler: Arc<Reconciler<Fake>>,
    stop: watch::Sender<bool>,
    tasks: Vec<tokio::task::JoinHandle<()>>,
}

fn start(rig: &Rig, holder: &str) -> Beside {
    let (stop, stopped) = watch::channel(false);
    let r = Arc::new(Reconciler::new(Arc::clone(&rig.ctx), holder.to_owned()));
    let (rounds, passes) = (Arc::clone(&r), Arc::clone(&r));
    let tasks = vec![
        tokio::spawn(async move {
            loop {
                let _ = rounds.round().await;
                tokio::time::sleep(Duration::from_secs(5)).await;
            }
        }),
        tokio::spawn(async move { passes.dispatch(stopped).await }),
    ];
    Beside {
        reconciler: r,
        stop,
        tasks,
    }
}

impl Drop for Beside {
    fn drop(&mut self) {
        let _ = self.stop.send(true);
        for task in &self.tasks {
            task.abort();
        }
    }
}

/// A cell of one node, `n1`, in which everything that is asked for goes on for ever.
fn endless() -> Rig {
    let rig = Rig::live(Settings::default());
    rig.store.state.lock().registry = vec![node_record("n1", 1, true)];
    rig
}

fn at_n1() -> Option<agentrun_internal_api::models::NodeInstanceKey> {
    Some(node_record("n1", 1, true).instance)
}

/// A publication at `n1`, which never says that it ended.
fn publication(rig: &Rig, id: u128, tenant: &str) -> InternalOperationView {
    let mut view = operation(OperationKind::TemplatePublish, id);
    view.tenant_id = tenant.to_owned();
    view.coordinator_plan = Some(CoordinatorPlan {
        source_node: at_n1(),
        template_publish: Some(TemplatePublishPlan {
            startup: Some(Default::default()),
            ..TemplatePublishPlan::default()
        }),
        ..CoordinatorPlan::default()
    });
    let mut nodes = rig.nodes.state.lock();
    nodes.dispositions.insert(uuid(id), capture(false));
    drop(nodes);
    rig.store.add_operation(view.clone());
    view
}

/// A fork at `n1` whose parent is never captured.
fn fork(id: u128) -> InternalOperationView {
    let mut view = operation(OperationKind::Fork, id);
    view.sandbox_id = Some("parent".to_owned());
    let mut source = NodeForkSourceRequest {
        artifact_id: "fork-ck".to_owned(),
        ..NodeForkSourceRequest::default()
    };
    source.mutation.operation_id = uuid(id + 1_000_000);
    view.coordinator_plan = Some(CoordinatorPlan {
        source_node: at_n1(),
        fork_source_request: Some(source),
        accepted_at: T0 as u64,
        ..CoordinatorPlan::default()
    });
    view
}

async fn seconds(n: u64) {
    tokio::time::sleep(Duration::from_secs(n)).await;
}

#[tokio::test(start_paused = true)]
async fn publications_that_go_on_for_ever_hold_back_no_fork() {
    let rig = endless();
    for id in 1..=200 {
        publication(&rig, id, "busy");
    }
    let _worker = start(&rig, "w/1");
    seconds(60).await;
    assert!(rig.nodes.state.lock().fork_sources.is_empty());
    let before = rig.clock.now_ms();
    rig.store.add_operation(fork(9_000));
    while rig.nodes.state.lock().fork_sources.is_empty() {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let took = rig.clock.now_ms() - before;
    assert!(took <= 1_100, "{took} ms");
}

#[tokio::test(start_paused = true)]
async fn five_hundred_waiting_operations_ask_their_nodes_a_hundred_times_a_second() {
    let rig = endless();
    for id in 1..=500 {
        publication(&rig, id, "busy");
    }
    let _worker = start(&rig, "w/1");
    seconds(60).await;
    let asked = rig.nodes.state.lock().disposition_reads;
    seconds(60).await;
    let rate = (rig.nodes.state.lock().disposition_reads - asked) / 60;
    assert!((50..=100).contains(&rate), "{rate} a second");
}

#[tokio::test(start_paused = true)]
async fn two_replicas_share_the_operations_and_run_each_one_once() {
    let rig = endless();
    for id in 1..=64 {
        publication(&rig, id, "t1");
    }
    let (_a, _b) = (start(&rig, "w/a"), start(&rig, "w/b"));
    seconds(20).await;
    let s = rig.store.state.lock();
    let of = |holder: &str| s.leases.values().filter(|(h, ..)| h == holder).count();
    assert_eq!(of("w/a") + of("w/b"), 64);
    assert!(of("w/a") >= 8 && of("w/b") >= 8, "both do work");
    assert!(
        s.leases.values().all(|(_, fence, _)| *fence == 1),
        "nobody takes an operation from the other"
    );
}

#[tokio::test(start_paused = true)]
async fn a_pass_that_panics_gives_its_place_back_and_is_started_again() {
    let rig = endless();
    publication(&rig, 1, "t1");
    rig.nodes.state.lock().disposition_panics = 1;
    let worker = start(&rig, "w/1");
    seconds(1).await;
    assert!(worker.reconciler.running().is_empty());
    assert_eq!(rig.nodes.state.lock().disposition_reads, 1);
    seconds(10).await;
    assert!(rig.nodes.state.lock().disposition_reads > 1);
}

/// Each kind whose node never says that it ended, and whose node says nothing.
#[tokio::test(start_paused = true)]
async fn every_kind_ends_once_at_its_deadline() {
    use InternalErrorCode::{AttemptExpired, OperationOutcomeAmbiguous};
    for silent in [false, true] {
        let rig = endless();
        let publish = publication(&rig, 1, "t1");
        let mut prepare = operation(OperationKind::TemplatePrepare, 2);
        prepare.coordinator_plan = Some(CoordinatorPlan {
            target_node: at_n1(),
            template_prepare_request: Some(Default::default()),
            ..CoordinatorPlan::default()
        });
        let mut toolkit = build(3);
        toolkit.coordinator_plan = Some(CoordinatorPlan {
            target_node: at_n1(),
            ..CoordinatorPlan::default()
        });
        let pause = operation(OperationKind::Pause, 4);
        let migrate = operation(OperationKind::Migrate, 6);
        for mut view in [publish, prepare, toolkit, pause, fork(5), migrate] {
            view.deadline = Some(T0 + 1_800_000);
            rig.store.add_operation(view);
        }
        {
            let mut nodes = rig.nodes.state.lock();
            nodes.dispositions.insert(uuid(2), capture(false));
            if silent {
                nodes.silent.insert("n1".to_owned());
            }
        }
        let _worker = start(&rig, "w/1");
        let code = |id: u128| {
            let view = rig.store.operation_view(uuid(id));
            view.error.map(|error| error.code)
        };
        seconds(1_799).await;
        for id in [1, 2, 3, 4, 6] {
            assert_eq!(code(id), None, "{id}");
        }
        // A snapshot whose parent was never captured does not wait for a publication's time.
        assert_eq!(code(5), Some(AttemptExpired));
        seconds(7).await;
        assert_eq!(code(1), Some(OperationOutcomeAmbiguous));
        assert_eq!(code(2), Some(AttemptExpired));
        assert_eq!(code(3), Some(AttemptExpired));
        assert_eq!(code(4), Some(OperationOutcomeAmbiguous));
        assert_eq!(code(6), Some(OperationOutcomeAmbiguous));
        seconds(120).await;
        // The round failed the two that nobody coordinates; the passes ended the others.
        let s = rig.store.state.lock();
        let mut failed: Vec<_> = s.failed.iter().map(|(id, _)| *id).collect();
        failed.sort();
        assert_eq!(failed, vec![uuid(4), uuid(6)], "each one once");
    }
}

#[tokio::test]
async fn a_fork_that_no_pass_ended_owes_its_cancels_before_the_round_ends_it() {
    let rig = Rig::new();
    let mut view = fork(1);
    view.phase = OperationPhase::Distributing;
    view.deadline = Some(T0 - 60_001);
    view.children = (0..2)
        .map(|slot| InternalOperationChild {
            slot,
            state: OperationChildState::Indeterminate,
            sandbox_id: Some(format!("child-{slot}")),
            nodes: vec![node_record("n2", 2, true).instance],
            ..InternalOperationChild::default()
        })
        .collect();
    view.children[1].state = OperationChildState::Ready;
    rig.store.add_operation(view);
    let r = Reconciler::new(Arc::clone(&rig.ctx), "w/1".to_owned());
    assert_eq!(r.round().await.unwrap().expired, vec![uuid(1)]);
    let s = rig.store.state.lock();
    let owed: Vec<_> = s
        .owed
        .iter()
        .map(|n| (n.kind, n.subject.as_str()))
        .collect();
    let cancel = (NodeNoticeKind::CancelForkChild, "child-0");
    let release = (NodeNoticeKind::ReleaseKeptCopy, "fork-ck");
    assert_eq!(owed, vec![cancel, release]);
}

#[tokio::test(start_paused = true)]
async fn the_gauges_tell_how_many_operations_are_open_and_how_old_the_oldest_is() {
    let rig = endless();
    for id in 1..=3 {
        publication(&rig, id, "t1");
    }
    let _worker = start(&rig, "w/1");
    seconds(91).await;
    let open = &rig.ctx.metrics.open_operations;
    let age = &rig.ctx.metrics.oldest_open_operation_age_seconds;
    assert_eq!(open.get(PassKind::TemplatePublish), 3);
    assert_eq!(open.get(PassKind::Fork), 0);
    assert_eq!(age.get(PassKind::TemplatePublish), 90);
    assert_eq!(age.get(PassKind::Fork), 0);
}
