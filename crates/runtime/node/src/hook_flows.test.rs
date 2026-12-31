//! What each flow that asks a guest's hook does with each thing that a hook may come to: one row
//! for a flow, one column for an outcome.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::time::Duration;

use agentrun_identity::{OperationId, SandboxId, Uuid};
use agentrun_node_store::{ExpiryAction, NodeState};

use crate::entry::warm::{StockBuild, TakeRequest};
use crate::subsystems::{HookOutcome, HookPoint, TemplateHooks};
use crate::testing::{FakeNode, mutation, sandbox, tenant};
use crate::{
    LifecyclePolicy, Mutation, PauseRequest, RollbackRequest, SnapshotRequest, StartOptions,
};

/// Everything that asks a hook of a guest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Flow {
    Pause,
    DiskPause,
    Snapshot,
    ForkSource,
    Move,
    Expiry,
    Idle,
    Resume,
    Rollback,
    Create,
    Take,
}

const FLOWS: [Flow; 11] = [
    Flow::Pause,
    Flow::DiskPause,
    Flow::Snapshot,
    Flow::ForkSource,
    Flow::Move,
    Flow::Expiry,
    Flow::Idle,
    Flow::Resume,
    Flow::Rollback,
    Flow::Create,
    Flow::Take,
];

/// Where a sandbox is after a flow, and whether its guest was told that it runs on.
type After = (NodeState, bool);

/// What `flow` leaves where its guest's hook lets it go on, and where it aborts.
const fn expected(flow: Flow) -> (After, After) {
    use NodeState::{Ended, Paused, Running};
    match flow {
        // The guest prepared, and runs on.
        Flow::Snapshot | Flow::ForkSource => ((Running, true), (Running, true)),
        Flow::Pause | Flow::DiskPause | Flow::Move | Flow::Idle => {
            ((Paused, false), (Running, true))
        }
        // Its time is over: it does not run on because its application says no.
        Flow::Expiry => ((Paused, false), (Ended, true)),
        // The checkpoint is the sandbox's own, and stays.
        Flow::Resume | Flow::Rollback => ((Running, false), (Paused, false)),
        Flow::Create | Flow::Take => ((Running, false), (Ended, false)),
    }
}

/// The hook that `flow` asks.
fn point(flow: Flow) -> HookPoint {
    match flow {
        Flow::Resume | Flow::Rollback | Flow::Create | Flow::Take => HookPoint::AfterRestore,
        _ => HookPoint::BeforeCheckpoint,
    }
}

fn snapshot(mutation: Mutation) -> SnapshotRequest {
    SnapshotRequest {
        mutation,
        hook_timeout_ms: None,
    }
}

fn pause(mutation: Mutation, filesystem_only: bool) -> PauseRequest {
    PauseRequest {
        mutation,
        filesystem_only,
        drop_page_cache: false,
        hook_timeout_ms: None,
        archived: false,
    }
}

fn take(key: &str) -> TakeRequest {
    TakeRequest {
        operation_id: OperationId::from_uuid(Uuid::now_v7()),
        target_instance: None,
        tenant: tenant(),
        key: key.to_owned(),
        offered: None,
        budget: Duration::from_secs(20),
        lifecycle: LifecyclePolicy::default(),
        labels: BTreeMap::new(),
        metadata: BTreeMap::new(),
        restart_application: false,
    }
}

/// Runs `flow` on a node of its own whose guests answer their hook with `outcome`: the sandbox,
/// and whether the caller had an error.
fn run(node: &FakeNode, flow: Flow, outcome: &HookOutcome) -> (SandboxId, bool) {
    let engine = node.engine();
    let asked = || {
        let mut script = node.guest.script.lock();
        script.hooks.clear();
        script.hook_answer = Some(outcome.clone());
    };
    let failed = |result: Result<(), crate::EngineError>| result.is_err();
    match flow {
        Flow::Create => {
            let (id, remote) = (sandbox(), node.publish_remote());
            asked();
            let request = node.remote_request(id, &remote);
            let created = engine.create_from_published(request, remote, Vec::new());
            (id, failed(created.map(drop)))
        }
        Flow::Take => {
            const KEY: &str = "restore:published:none.1:latency_sensitive:unlimited";
            let (id, remote) = (sandbox(), node.publish_remote());
            let build = StockBuild {
                key: KEY.to_owned(),
                network_open: false,
                frozen: false,
            };
            let request = node.remote_request(id, &remote);
            let options = StartOptions::default();
            engine
                .build_stock_from_published(request, build, remote, Vec::new(), options)
                .unwrap();
            asked();
            (id, failed(engine.take(take(KEY)).map(drop)))
        }
        Flow::Expiry => {
            let mut request = node.boot_request(sandbox());
            let id = request.sandbox_id;
            request.lifecycle.on_expiry = ExpiryAction::Pause;
            request.lifecycle.ttl_secs = Some(60);
            request.lifecycle.idle_timeout_secs = Some(0);
            engine.create(request).unwrap();
            asked();
            node.clock.advance(60_001);
            let report = engine.sweep();
            (id, report.own_pauses == 0)
        }
        _ => {
            let id = node.create();
            let artifact_id = match flow {
                Flow::Rollback => {
                    let taken = engine.snapshot(id, snapshot(mutation())).unwrap();
                    node.heard(id);
                    Some(taken.artifact_id)
                }
                Flow::Resume => {
                    engine.pause(id, pause(mutation(), false)).unwrap();
                    None
                }
                _ => None,
            };
            asked();
            let mutation = mutation();
            let result = match flow {
                Flow::Pause => engine.pause(id, pause(mutation, false)).map(drop),
                Flow::DiskPause => engine.pause(id, pause(mutation, true)).map(drop),
                Flow::Snapshot => engine.snapshot(id, snapshot(mutation)).map(drop),
                Flow::ForkSource => engine.fork_source(id, snapshot(mutation), None).map(drop),
                Flow::Move => {
                    let record = crate::entry::handoff::tests::record(true);
                    engine.handoff_pause(id, mutation, record).map(drop)
                }
                Flow::Resume => engine.resume(id, mutation).map(drop),
                Flow::Rollback => {
                    let artifact_id = artifact_id.unwrap();
                    let request = RollbackRequest {
                        mutation,
                        artifact_id,
                    };
                    engine.rollback(id, request).map(drop)
                }
                Flow::Idle => {
                    node.clock.advance(60_001);
                    return (id, engine.sweep().own_pauses == 0);
                }
                Flow::Create | Flow::Take | Flow::Expiry => unreachable!("handled before"),
            };
            (id, failed(result))
        }
    }
}

#[test]
fn every_flow_that_asks_a_hook_goes_on_without_its_answer_and_stops_at_its_abort() {
    let aborted = HookOutcome::Aborted {
        reason: "the application is busy".to_owned(),
        disks_alone_at_expiry: false,
    };
    let outcomes = [
        (HookOutcome::Ran, false),
        // It failed and does not ask for an abort, or gave no answer in its time.
        (HookOutcome::Ignored, false),
        (HookOutcome::Unanswered, false),
        (aborted, true),
    ];
    let hooks = TemplateHooks {
        before_checkpoint: true,
        after_restore: true,
    };
    for flow in FLOWS {
        for (outcome, aborts) in &outcomes {
            let node = FakeNode::with(hooks, |settings| settings.default_idle_secs = 60);
            let label = format!("{flow:?}, {outcome:?}");
            let (id, refused) = run(&node, flow, outcome);
            node.heard(id);
            assert_eq!(refused, *aborts, "{label}: what the caller hears");
            let (goes_on, stops) = expected(flow);
            let (state, told) = if *aborts { stops } else { goes_on };
            let row = node.engine().core.row_any(&id).unwrap().unwrap();
            assert_eq!(row.state, state, "{label}");
            // A move holds the VM that it stopped until its target has the sandbox.
            let held = flow == Flow::Move && state == NodeState::Paused;
            let live = usize::from(held || state == NodeState::Running);
            assert_eq!(node.host.live_of(id).len(), live, "{label}: its VMs");

            let asked: Vec<_> = (node.guest.script.lock().hooks.iter())
                .filter(|(of, ..)| *of == id)
                .map(|(_, point, _)| *point)
                .collect();
            let mut points = vec![point(flow)];
            points.extend(told.then_some(HookPoint::SourceResumed));
            assert_eq!(asked, points, "{label}");
        }
    }
}
