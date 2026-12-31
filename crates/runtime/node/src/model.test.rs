//! The lifecycle model: every command in every state, against the reference table of what each
//! state accepts; and every command that changes a sandbox with a crash of the control process at
//! every commit point (and every named kill point) of its run, against the state the reference
//! model requires after the restart. After each restart the invariants hold: no run is lost, no
//! VMM leaks, the ledger equals the charge of the rows, and no operation stays in flight.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use agentrun_identity::{ArtifactId, OperationId, SandboxId};
use agentrun_node_store::{NodeState, PreparedRow, SandboxEntry, SnapshotRecord, WriterUse};

use crate::kp::{Crash, Point, hook};
use crate::testing::{FakeNode, mutation, sandbox};
use crate::{
    CancelOutcome, Command, EngineError, KillOutcome, PauseRequest, ResizeRequest, RollbackRequest,
    SnapshotRequest, accepts,
};

// ---------------------------------------------------------------- every command in every state

/// What a command answered, by class.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Answer {
    /// It ran, or it refused for a reason other than the row's state.
    Proceeded,
    /// `lifecycle_conflict`.
    Conflict,
    /// `not_held`.
    NotHeld,
    /// `not_found`: a command on a run of a row that holds none.
    NotFound,
}

fn class<T>(result: &Result<T, EngineError>) -> Answer {
    match result {
        Err(EngineError::Conflict { .. }) => Answer::Conflict,
        Err(EngineError::NotHeld { .. }) => Answer::NotHeld,
        Err(EngineError::NotFound { .. }) => Answer::NotFound,
        _ => Answer::Proceeded,
    }
}

/// The reference model's answer of `command` in `state`.
fn reference(state: NodeState, command: Command) -> Answer {
    if command == Command::Kill && state == NodeState::Ended {
        return Answer::NotHeld;
    }
    // An ended row holds no run: a command on a run answers 404.
    if state == NodeState::Ended && !accepts(state, command) {
        return Answer::NotFound;
    }
    if accepts(state, command) {
        Answer::Proceeded
    } else {
        Answer::Conflict
    }
}

/// Fixtures the seeded rows borrow: the record of a real run, and a real checkpoint.
struct Fixtures {
    template: Arc<SandboxEntry>,
    snapshot: SnapshotRecord,
}

fn fixtures(node: &FakeNode) -> Fixtures {
    let engine = node.engine();
    let running = node.create();
    let template = engine.store().row(&running).unwrap();
    let paused = node.create();
    engine.pause(paused, pause()).unwrap();
    let snapshot = engine
        .store()
        .row(&paused)
        .unwrap()
        .record
        .snapshot
        .clone()
        .unwrap();
    Fixtures { template, snapshot }
}

/// Seeds a row in `state` that holds no VM, as a crash could leave it before recovery.
fn seed(node: &FakeNode, fixtures: &Fixtures, state: NodeState) -> SandboxId {
    let id = sandbox();
    let mut draft = fixtures.template.to_draft();
    draft.sandbox_id = id;
    draft.placement_operation_id = None;
    draft.state = state;
    draft.record.backend_id = None;
    if matches!(state, NodeState::Paused | NodeState::Archiving) {
        draft.record.snapshot = Some(fixtures.snapshot.clone());
        draft.record.deadline_ms = i64::MAX;
    }
    let prepared = PreparedRow::new(draft).unwrap();
    node.engine()
        .store()
        .shard_for(&id)
        .write(WriterUse::Step, |txn| txn.put_row(prepared))
        .unwrap();
    id
}

fn pause() -> PauseRequest {
    PauseRequest {
        mutation: mutation(),
        filesystem_only: false,
        drop_page_cache: false,
        hook_timeout_ms: None,
        archived: false,
    }
}

fn run(node: &FakeNode, sandbox: SandboxId, command: Command) -> Answer {
    let engine = node.engine();
    match command {
        Command::Kill => class(&engine.kill(sandbox, mutation())),
        Command::Pause => class(&engine.pause(sandbox, pause())),
        Command::Resume => class(&engine.resume(sandbox, mutation())),
        Command::Snapshot => class(&engine.snapshot(
            sandbox,
            SnapshotRequest {
                mutation: mutation(),
                hook_timeout_ms: None,
            },
        )),
        Command::Rollback => class(&engine.rollback(
            sandbox,
            RollbackRequest {
                mutation: mutation(),
                artifact_id: ArtifactId::new_v7(false, sandbox.tenant()),
            },
        )),
        Command::Resize => class(&engine.resize(
            sandbox,
            ResizeRequest {
                mutation: mutation(),
                vcpus: None,
                mem_mib: None,
                limits: None,
                budget: None,
            },
        )),
        Command::Touch => class(&engine.touch(sandbox, mutation())),
        Command::Patch => class(&engine.patch(
            sandbox,
            crate::PatchRequest {
                mutation: mutation(),
                labels: Some(std::collections::BTreeMap::new()),
                lifecycle: None,
            },
        )),
        Command::CancelCreate => class(&engine.cancel_create(sandbox, None)),
        Command::DeleteRow => class(&engine.delete_row(sandbox, None)),
        Command::Get => class(&engine.get(sandbox)),
    }
}

#[test]
fn every_command_in_every_state_answers_as_the_reference_model() {
    let node = FakeNode::new();
    let fixtures = fixtures(&node);
    for state in NodeState::ALL {
        for command in Command::ALL {
            let id = seed(&node, &fixtures, *state);
            let answer = run(&node, id, command);
            assert_eq!(
                answer,
                reference(*state, command),
                "{} in {}",
                command.as_str(),
                state.short_name()
            );
            let after = node.engine().get(id);
            match (command, answer) {
                (Command::Kill, Answer::Proceeded) => {
                    assert_eq!(after.unwrap().state(), NodeState::Ended, "{state:?}");
                }
                (Command::DeleteRow, Answer::Proceeded) => assert!(after.is_err()),
                (Command::CancelCreate, _) => {
                    let ends = matches!(
                        state,
                        NodeState::Creating
                            | NodeState::Restoring
                            | NodeState::Quarantined
                            | NodeState::Ended
                    );
                    assert_eq!(
                        after.unwrap().state() == NodeState::Ended,
                        ends,
                        "cancel in {state:?}"
                    );
                }
                (_, Answer::Conflict | Answer::NotHeld | Answer::NotFound) => {
                    assert_eq!(after.unwrap().state(), *state, "a refusal changes nothing");
                }
                _ => {}
            }
        }
    }
}

#[test]
fn a_cancel_answers_ended_or_ready() {
    let node = FakeNode::new();
    let engine = node.engine();
    let running = node.create();
    assert!(matches!(
        engine.cancel_create(running, None).unwrap(),
        CancelOutcome::Ready(_)
    ));
    let unborn = sandbox();
    assert!(matches!(
        engine.cancel_create(unborn, None).unwrap(),
        CancelOutcome::Ended
    ));
    // The cancel is recorded before it is answered: the create that arrives after it never
    // starts.
    let refused = engine.create(node.boot_request(unborn)).unwrap_err();
    assert!(
        matches!(refused, EngineError::Cancelled { .. }),
        "{refused}"
    );
    assert!(engine.get(unborn).is_err());
}

// ---------------------------------------------------------------- a crash at every commit point

/// A command whose run is crashed at each of its points.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Case {
    CreateBoot,
    CreateRestore,
    Kill,
    KillPaused,
    Pause,
    Resume,
    Snapshot,
    Rollback,
    Grow,
    Shrink,
    Touch,
    WarmBuild,
    Take,
    RestoreRemote,
    RestorePublished,
    Publish,
    CreatePulled,
    CreateAdmitted,
    FrozenBuild,
    FrozenTake,
    TakeRestart,
    TakeEnvironment,
    ArchivedPause,
    Fork,
    Patch,
}

const WARM_KEY: &str = "boot:t0a1b2c3:none:2x2048:none.1:latency_sensitive:unlimited";

/// The take of the restart case: it restarts the application.
fn restart_request(operation: OperationId) -> crate::TakeRequest {
    crate::TakeRequest {
        restart_application: true,
        ..take_request(operation)
    }
}

/// The variables that a take delivers without a restart.
fn taken_variables() -> crate::StartOptions {
    crate::StartOptions {
        environment: std::collections::BTreeMap::from([("MODE".to_owned(), "taken".to_owned())]),
        ..crate::StartOptions::default()
    }
}

/// The take of frozen stock.
fn frozen_request(operation: OperationId) -> crate::TakeRequest {
    crate::TakeRequest {
        key: FROZEN_KEY.to_owned(),
        ..take_request(operation)
    }
}

/// The take every take case runs: its operation is fixed by the setup so a replay names it.
fn take_request(operation: OperationId) -> crate::TakeRequest {
    crate::TakeRequest {
        operation_id: operation,
        target_instance: None,
        tenant: crate::testing::tenant(),
        key: WARM_KEY.to_owned(),
        offered: None,
        budget: std::time::Duration::from_secs(5),
        lifecycle: crate::LifecyclePolicy::default(),
        labels: std::collections::BTreeMap::new(),
        metadata: std::collections::BTreeMap::new(),
        restart_application: false,
    }
}

const CASES: [Case; 25] = [
    Case::CreateBoot,
    Case::CreateRestore,
    Case::Kill,
    Case::KillPaused,
    Case::Pause,
    Case::Resume,
    Case::Snapshot,
    Case::Rollback,
    Case::Grow,
    Case::Shrink,
    Case::Touch,
    Case::WarmBuild,
    Case::Take,
    Case::RestoreRemote,
    Case::RestorePublished,
    Case::Publish,
    Case::CreatePulled,
    Case::CreateAdmitted,
    Case::FrozenBuild,
    Case::FrozenTake,
    Case::TakeRestart,
    Case::TakeEnvironment,
    Case::ArchivedPause,
    Case::Fork,
    Case::Patch,
];

const FROZEN_KEY: &str =
    "frozen:sha256:0000000000000000000000000000000000000000000000000000000000000009";

const DIGEST: &str = "sha256:0000000000000000000000000000000000000000000000000000000000000001";

/// What a case starts from: the sandbox, the checkpoint a restore or a rollback names, and the
/// operation a take runs under.
struct Setup {
    sandbox: SandboxId,
    artifact: Option<ArtifactId>,
    operation: OperationId,
    remote: Option<crate::RemoteCheckpoint>,
    disks: Vec<crate::RemoteDisk>,
}

fn setup(node: &FakeNode, case: Case) -> Setup {
    let engine = node.engine();
    match case {
        Case::CreateBoot | Case::CreatePulled | Case::CreateAdmitted | Case::FrozenBuild => Setup {
            sandbox: sandbox(),
            artifact: None,
            operation: OperationId::new_create(),
            remote: None,
            disks: Vec::new(),
        },
        Case::CreateRestore => {
            let source = node.create();
            let artifact = engine
                .snapshot(
                    source,
                    SnapshotRequest {
                        mutation: mutation(),
                        hook_timeout_ms: None,
                    },
                )
                .unwrap()
                .artifact_id;
            Setup {
                sandbox: sandbox(),
                artifact: Some(artifact),
                operation: OperationId::new_create(),
                remote: None,
                disks: Vec::new(),
            }
        }
        Case::RestoreRemote => Setup {
            sandbox: sandbox(),
            artifact: None,
            operation: OperationId::new_create(),
            remote: Some(node.publish_remote()),
            disks: Vec::new(),
        },
        Case::RestorePublished => {
            let remote = node.publish_remote();
            let (disk, _) = node.publish_chain(1 << 30, 1, false);
            Setup {
                sandbox: sandbox(),
                artifact: None,
                operation: OperationId::new_create(),
                remote: Some(remote),
                disks: vec![disk],
            }
        }
        Case::Publish => {
            let source = node.create();
            let artifact = engine
                .snapshot(
                    source,
                    SnapshotRequest {
                        mutation: mutation(),
                        hook_timeout_ms: None,
                    },
                )
                .unwrap()
                .artifact_id;
            Setup {
                sandbox: source,
                artifact: Some(artifact),
                operation: OperationId::new_create(),
                remote: None,
                disks: Vec::new(),
            }
        }
        Case::WarmBuild => Setup {
            sandbox: sandbox(),
            artifact: None,
            operation: OperationId::new_create(),
            remote: None,
            disks: Vec::new(),
        },
        Case::FrozenTake => {
            let id = sandbox();
            engine
                .build_frozen(crate::entry::warm::warm_request(
                    node.boot_request(id),
                    FROZEN_KEY,
                ))
                .unwrap();
            engine.run_chores();
            Setup {
                sandbox: id,
                artifact: None,
                operation: OperationId::new_create(),
                remote: None,
                disks: Vec::new(),
            }
        }
        Case::Take | Case::TakeRestart | Case::TakeEnvironment => {
            let id = sandbox();
            engine
                .build_warm(crate::entry::warm::warm_request(
                    node.boot_request(id),
                    WARM_KEY,
                ))
                .unwrap();
            Setup {
                sandbox: id,
                artifact: None,
                operation: OperationId::new_create(),
                remote: None,
                disks: Vec::new(),
            }
        }
        Case::Kill
        | Case::Pause
        | Case::Snapshot
        | Case::Touch
        | Case::Patch
        | Case::ArchivedPause
        | Case::Fork => Setup {
            sandbox: node.create(),
            artifact: None,
            operation: OperationId::new_create(),
            remote: None,
            disks: Vec::new(),
        },
        Case::Grow | Case::Shrink => {
            let id = node.create_resizable();
            if case == Case::Shrink {
                grow(node, id, 3);
            }
            Setup {
                sandbox: id,
                artifact: None,
                operation: OperationId::new_create(),
                remote: None,
                disks: Vec::new(),
            }
        }
        Case::KillPaused | Case::Resume => {
            let id = node.create();
            engine.pause(id, pause()).unwrap();
            engine.run_chores();
            Setup {
                sandbox: id,
                artifact: None,
                operation: OperationId::new_create(),
                remote: None,
                disks: Vec::new(),
            }
        }
        Case::Rollback => {
            let id = node.create();
            let artifact = engine
                .snapshot(
                    id,
                    SnapshotRequest {
                        mutation: mutation(),
                        hook_timeout_ms: None,
                    },
                )
                .unwrap()
                .artifact_id;
            Setup {
                sandbox: id,
                artifact: Some(artifact),
                operation: OperationId::new_create(),
                remote: None,
                disks: Vec::new(),
            }
        }
    }
}

fn grow(node: &FakeNode, id: SandboxId, vcpus: u32) {
    node.engine()
        .resize(
            id,
            ResizeRequest {
                mutation: mutation(),
                vcpus: Some(vcpus),
                mem_mib: None,
                limits: None,
                budget: None,
            },
        )
        .unwrap();
}

/// Runs the case's command once; its answer is not judged here.
fn command(node: &FakeNode, case: Case, setup: &Setup) {
    let engine = node.engine();
    let id = setup.sandbox;
    let _ = match case {
        Case::CreateBoot => engine.create(node.boot_request(id)).map(|_| ()),
        Case::CreatePulled => engine
            .create_pulling(pulled_request(node, id), pulled(node))
            .map(|_| ()),
        Case::CreateRestore => engine
            .create(node_restore(node, id, setup.artifact.unwrap()))
            .map(|_| ()),
        Case::Kill | Case::KillPaused => engine.kill(id, mutation()).map(|_| ()),
        Case::Pause => engine.pause(id, pause()).map(|_| ()),
        Case::Fork => engine.fork(id, fork_request(node, setup)).map(|_| ()),
        Case::ArchivedPause => engine
            .pause(
                id,
                PauseRequest {
                    archived: true,
                    ..pause()
                },
            )
            .map(|_| settle_archives(node)),
        Case::Resume => engine.resume(id, mutation()).map(|_| ()),
        Case::Snapshot => engine
            .snapshot(
                id,
                SnapshotRequest {
                    mutation: mutation(),
                    hook_timeout_ms: None,
                },
            )
            .map(|_| ()),
        Case::Rollback => engine
            .rollback(
                id,
                RollbackRequest {
                    mutation: mutation(),
                    artifact_id: setup.artifact.unwrap(),
                },
            )
            .map(|_| ()),
        Case::Grow => engine
            .resize(
                id,
                ResizeRequest {
                    mutation: mutation(),
                    vcpus: Some(2),
                    mem_mib: Some(2_048 + 256),
                    limits: None,
                    budget: None,
                },
            )
            .map(|_| ()),
        Case::Shrink => engine
            .resize(
                id,
                ResizeRequest {
                    mutation: mutation(),
                    vcpus: Some(1),
                    mem_mib: None,
                    limits: None,
                    budget: None,
                },
            )
            .map(|_| ()),
        Case::Touch => engine.touch(id, mutation()).map(|_| ()),
        Case::Patch => engine
            .patch(
                id,
                crate::PatchRequest {
                    mutation: mutation(),
                    labels: Some(std::collections::BTreeMap::from([(
                        "k".to_owned(),
                        "v".to_owned(),
                    )])),
                    lifecycle: None,
                },
            )
            .map(|_| ()),
        Case::WarmBuild => engine
            .build_warm(crate::entry::warm::warm_request(
                node.boot_request(id),
                WARM_KEY,
            ))
            .map(|_| ()),
        Case::Take => engine.take(take_request(setup.operation)).map(|_| ()),
        Case::TakeRestart => engine.take(restart_request(setup.operation)).map(|_| ()),
        Case::TakeEnvironment => engine
            .take_with(take_request(setup.operation), taken_variables())
            .map(|_| ()),
        Case::FrozenTake => engine.take(frozen_request(setup.operation)).map(|_| ()),
        Case::CreateAdmitted => engine
            .create_with_options(node.boot_request(id), crate::testing::networked(DIGEST))
            .map(|_| ()),
        Case::FrozenBuild => engine
            .build_frozen(crate::entry::warm::warm_request(
                node.boot_request(id),
                FROZEN_KEY,
            ))
            .map(|_| ()),
        Case::RestoreRemote => {
            let remote = setup.remote.clone().unwrap();
            engine
                .create_from_remote(node.remote_request(id, &remote), remote)
                .map(|_| ())
        }
        Case::RestorePublished => {
            let remote = setup.remote.clone().unwrap();
            engine
                .create_from_published(
                    node.remote_request(id, &remote),
                    remote,
                    setup.disks.clone(),
                )
                .map(|_| ())
        }
        Case::Publish => {
            let artifact = setup.artifact.unwrap();
            engine
                .ensure_publication(publication_order(artifact, setup.operation))
                .and_then(|_| engine.turn_publication(artifact))
                .map(|_| ())
        }
    };
}

const PULLED: &str = "t0a1b2c3/pulled:1";

/// The pull of a template the node does not hold, its disk an image of the origin.
fn pulled(node: &FakeNode) -> crate::TemplatePull {
    let path = node.dir.path().join("origin-image");
    std::fs::write(&path, b"image").unwrap();
    node.remote
        .objects
        .lock()
        .insert("sha256:image".to_owned(), path);
    node.template_pull(
        PULLED,
        "origin-1",
        crate::TemplateDisk::Image(crate::subsystems::RemoteFile {
            digest: "sha256:image".to_owned(),
            size: 5,
            name: String::new(),
            source: None,
        }),
    )
}

fn pulled_request(node: &FakeNode, id: SandboxId) -> crate::CreateRequest {
    node.template_request(id, PULLED)
}

fn publication_order(artifact: ArtifactId, operation: OperationId) -> crate::PublicationOrder {
    crate::entry::publish::tests::order(artifact, operation)
}

/// The fork every fork case runs: its operation is the setup's, so a retry names it.
fn fork_request(node: &FakeNode, setup: &Setup) -> crate::ForkRequest {
    crate::ForkRequest {
        mutation: crate::Mutation {
            operation_id: setup.operation,
            digest: agentrun_identity::SemanticDigest::of_bytes(b"fork"),
            run: None,
        },
        count: 2,
        hook_timeout_ms: None,
        child: node.boot_request(sandbox()),
    }
}

/// Runs the archives and the publication jobs until nothing moves.
fn settle_archives(node: &FakeNode) {
    for _ in 0..8 {
        // Time passes between the passes, as the background loop's tick.
        node.clock.advance(1_000);
        let engine = node.engine();
        engine.run_chores();
        engine.run_archives();
        for status in engine.owed_publications().unwrap() {
            let _ = engine.turn_publication(status.artifact_id);
        }
    }
}

fn node_restore(node: &FakeNode, id: SandboxId, artifact: ArtifactId) -> crate::CreateRequest {
    let mut request = node.boot_request(id);
    request.source = crate::StartSource::Checkpoint {
        artifact_id: artifact,
    };
    request
}

/// The points a case's run reaches, in order, with no crash.
fn points_of(case: Case) -> Vec<Point> {
    let node = FakeNode::new();
    let setup = setup(&node, case);
    let seen = Arc::new(parking_lot::Mutex::new(Vec::new()));
    let record = Arc::clone(&seen);
    hook::arm(move |point, _| {
        record.lock().push(point);
        false
    });
    command(&node, case, &setup);
    hook::disarm();
    seen.lock().clone()
}

/// The state the reference model requires after a crash at a point of a case, by the commits
/// that landed before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Expected {
    /// No row.
    Absent,
    /// The row in this state, its run held (running) or none (paused, ended).
    State(NodeState),
}

fn expected(case: Case, committed: usize, total: usize) -> Expected {
    use Expected::{Absent, State};
    use NodeState as S;
    match case {
        Case::CreateBoot | Case::CreateRestore | Case::CreatePulled => match committed {
            0 => Absent,
            1 => State(S::Ended),
            _ => State(S::Running),
        },
        // The row, the mark block, the admission recorded open, then the `running` commit.
        Case::CreateAdmitted => match committed {
            0 => Absent,
            done if done == total => State(S::Running),
            _ => State(S::Ended),
        },
        // An unfinished frozen build is discarded; the seal commit makes it frozen stock.
        Case::FrozenBuild => match committed {
            0 => Absent,
            1 => State(S::Ended),
            _ => State(S::Paused),
        },
        // An unfinished frozen take is discarded; before its journal the stock stays.
        Case::FrozenTake => match committed {
            0 => State(S::Paused),
            1 => State(S::Ended),
            _ => State(S::Running),
        },
        // Stock with an unfinished configuration intent is discarded.
        Case::TakeRestart | Case::TakeEnvironment => match committed {
            0 => State(S::Warm),
            1 => State(S::Ended),
            _ => State(S::Running),
        },
        Case::Kill => match committed {
            0 => State(S::Running),
            _ => State(S::Ended),
        },
        Case::KillPaused => match committed {
            0 => State(S::Paused),
            _ => State(S::Ended),
        },
        Case::Pause => match committed {
            0 => State(S::Running),
            _ => State(S::Paused),
        },
        // Once the pause's journal landed the pause seals again and owes its archive, which
        // settles after the restart: the sandbox ends archived.
        Case::ArchivedPause => match committed {
            0 => State(S::Running),
            _ => State(S::Ended),
        },
        Case::Resume => match committed {
            0 => State(S::Paused),
            _ => State(S::Running),
        },
        // A fork source and its children leave the parent running.
        Case::Snapshot
        | Case::Rollback
        | Case::Grow
        | Case::Shrink
        | Case::Touch
        | Case::Patch
        | Case::Fork => State(S::Running),
        Case::WarmBuild => match committed {
            0 => Absent,
            1 => State(S::Ended),
            _ => State(S::Warm),
        },
        Case::Take => match committed {
            0 => State(S::Warm),
            _ => State(S::Running),
        },
        // A publication changes no sandbox: its source runs on.
        Case::Publish => State(S::Running),
        // The node database's record of the fetched closure, then the create's two commits.
        Case::RestoreRemote | Case::RestorePublished => match committed {
            0 | 1 => Absent,
            2 => State(S::Ended),
            _ => State(S::Running),
        },
    }
}

/// The invariants after a restart: the row's run is held where it runs, no VMM leaks, the
/// ledger equals the rows' charge, no operation of the shard is in flight, and the node serves.
fn check_invariants(node: &FakeNode, label: &str) {
    let engine = node.engine();
    engine.run_chores();
    assert_eq!(engine.phase(), crate::Phase::Serving, "{label}");
    assert!(
        !engine.fence().is_closed(),
        "{label}: fence {:?}",
        engine.fence().reasons()
    );
    let rows = engine.store().live_rows();
    let mut held = Vec::new();
    for row in &rows {
        match row.state {
            NodeState::Running | NodeState::Warm => {
                let backend = row.record.backend_id.expect("a running row names its VMM");
                assert!(
                    node.host.live().contains(&backend),
                    "{label}: the run is lost"
                );
                let filed = engine
                    .live_vms()
                    .into_iter()
                    .find(|(id, _, _)| *id == row.sandbox_id)
                    .unwrap_or_else(|| panic!("{label}: the node holds no handle"));
                assert_eq!(filed.1, backend, "{label}");
                assert_eq!(filed.2, row.record.execution_generation, "{label}");
                held.push(backend);
            }
            NodeState::Paused | NodeState::Ended => {}
            other => panic!("{label}: a row left {other:?}"),
        }
    }
    let mut live = node.host.live();
    live.sort();
    held.sort();
    assert_eq!(live, held, "{label}: a VMM leaked or a run was lost");
    let expected = rows.iter().fold(agentrun_launch::Charge::ZERO, |sum, row| {
        sum.checked_add(&engine.with_book(|book| book.charge_of(row)))
            .unwrap()
    });
    let view = engine.ledger_view();
    assert_eq!(view.committed, expected, "{label}: the ledger drifted");
    assert!(view.admitting.is_zero(), "{label}: room left in flight");
    assert!(
        view.exiting.is_zero(),
        "{label}: an exited VMM stays charged"
    );
    for shard in engine.store().shards() {
        assert!(
            shard.journal().in_flight().unwrap().is_empty(),
            "{label}: an operation stays in flight"
        );
    }
    // Every admission the node records open is a run it holds, and the network serves exactly
    // those.
    let mut recorded = std::collections::BTreeSet::new();
    for row in &rows {
        if let Some((phase, mark, _, _)) =
            crate::entry::admit::admission_of(&engine.core, &row.sandbox_id).unwrap()
        {
            match phase {
                agentrun_net::AdmissionPhase::Retired => {}
                agentrun_net::AdmissionPhase::Open => {
                    assert!(
                        matches!(row.state, NodeState::Running | NodeState::Warm),
                        "{label}: an admission open for no run"
                    );
                    recorded.insert(mark);
                }
                other => panic!("{label}: an admission left {other:?}"),
            }
        }
    }
    let served: std::collections::BTreeSet<u32> = node
        .network
        .open
        .lock()
        .keys()
        .map(|(_, mark)| *mark)
        .collect();
    assert_eq!(
        served, recorded,
        "{label}: the network serves other admissions"
    );
}

fn check_case(node: &FakeNode, case: Case, setup: &Setup, want: Expected, label: &str) {
    let engine = node.engine();
    let id = setup.sandbox;
    if case == Case::ArchivedPause {
        // The archive goes on after the restart, where the pause owes one.
        settle_archives(node);
    }
    match (want, engine.get(id)) {
        (Expected::Absent, Err(EngineError::NotFound { .. })) => {}
        (Expected::Absent, other) => panic!("{label}: {other:?}"),
        (Expected::State(state), Ok(view)) => {
            assert_eq!(view.state(), state, "{label}");
            if state == NodeState::Paused {
                assert!(
                    view.checkpoint().is_some(),
                    "{label}: a paused row names its checkpoint"
                );
            }
        }
        (Expected::State(_), Err(error)) => panic!("{label}: {error}"),
    }
    match case {
        Case::Grow if want == Expected::State(NodeState::Running) => {
            let view = engine.get(id).unwrap();
            let backend = view.backend_id().unwrap();
            assert_eq!(
                node.host.size(backend),
                Some(view.size()),
                "{label}: the VMM runs at the size the row is charged for"
            );
        }
        Case::Take => {
            let view = engine.get(id).unwrap();
            if view.state() == NodeState::Warm {
                // The stock stays, idle and takeable.
                assert!(
                    engine
                        .warm_index()
                        .list()
                        .iter()
                        .any(|stock| stock.sandbox_id == id && stock.claim.is_none()),
                    "{label}: the stock left the index"
                );
            }
            // The take, delivered again, answers the sandbox it took.
            let taken = engine.take(take_request(setup.operation)).unwrap();
            assert_eq!(taken.sandbox.sandbox_id(), id, "{label}");
            assert_eq!(
                taken.replayed,
                view.state() == NodeState::Running,
                "{label}"
            );
        }
        Case::WarmBuild if want == Expected::State(NodeState::Warm) => {
            assert!(
                engine
                    .warm_index()
                    .list()
                    .iter()
                    .any(|stock| stock.sandbox_id == id),
                "{label}: the restart lost the stock"
            );
        }
        Case::RestoreRemote | Case::RestorePublished => {
            let remote = setup.remote.clone().unwrap();
            let again = engine.create_from_published(
                node.remote_request(id, &remote),
                remote,
                setup.disks.clone(),
            );
            match want {
                // A create a restart ended is refused at its redelivery.
                Expected::State(NodeState::Ended) => {
                    assert!(again.is_err(), "{label}: a redelivery started");
                }
                // Nothing of the create stood: the redelivery fetches again and restores.
                Expected::Absent => {
                    assert_eq!(
                        again.unwrap().sandbox.state(),
                        NodeState::Running,
                        "{label}"
                    );
                    node.engine().kill(id, mutation()).unwrap();
                }
                _ => {
                    assert!(again.unwrap().replayed, "{label}");
                }
            }
        }
        Case::Fork => {
            // A retry with the fork's operation finishes it: every child runs.
            let forked = engine.fork(id, fork_request(node, setup)).unwrap();
            assert!(forked.failure.is_none(), "{label}: {:?}", forked.failure);
            assert_eq!(forked.children.len(), 2, "{label}");
            for child in &forked.children {
                assert_eq!(child.state(), NodeState::Running, "{label}");
            }
        }
        Case::ArchivedPause if want == Expected::State(NodeState::Ended) => {
            let view = engine.get(id).unwrap();
            assert_eq!(view.end_reason(), Some("archived"), "{label}");
            let artifact = view.checkpoint();
            let commits = node.archives.commits.lock().clone();
            assert!(!commits.is_empty(), "{label}: no commit was sent");
            assert!(
                commits
                    .iter()
                    .all(|commit| Some(commit.artifact) == artifact || artifact.is_none()),
                "{label}"
            );
            assert!(
                engine.owed_publications().unwrap().is_empty(),
                "{label}: a publication stays owed"
            );
        }
        Case::CreateAdmitted => {
            let open = node.network.open_of(id);
            let running = want == Expected::State(NodeState::Running);
            assert_eq!(open.len(), usize::from(running), "{label}: {open:?}");
        }
        Case::FrozenBuild if want == Expected::State(NodeState::Paused) => {
            assert!(
                engine
                    .warm_index()
                    .list()
                    .iter()
                    .any(|stock| stock.sandbox_id == id && stock.frozen),
                "{label}: the restart lost the frozen stock"
            );
        }
        Case::FrozenTake | Case::TakeRestart | Case::TakeEnvironment => {
            let view = engine.get(id).unwrap();
            if matches!(view.state(), NodeState::Paused | NodeState::Warm) {
                // The stock stays, idle and takeable.
                assert!(
                    engine
                        .warm_index()
                        .list()
                        .iter()
                        .any(|stock| stock.sandbox_id == id && stock.claim.is_none()),
                    "{label}: the stock left the index"
                );
            }
            if view.state() == NodeState::Running {
                let taken = match case {
                    Case::FrozenTake => engine.take(frozen_request(setup.operation)),
                    Case::TakeRestart => engine.take(restart_request(setup.operation)),
                    _ => engine.take_with(take_request(setup.operation), taken_variables()),
                }
                .unwrap();
                if case == Case::TakeEnvironment {
                    let script = node.guest.script.lock();
                    assert_eq!(
                        script.environments[&id].2,
                        taken_variables().environment,
                        "{label}: it runs without its variables"
                    );
                }
                assert!(taken.replayed, "{label}");
                assert_eq!(taken.sandbox.sandbox_id(), id, "{label}");
            }
        }
        Case::Publish => {
            // The job resumes where the crash left it: each step is carried out once, its
            // outcome recorded under its fence and answered again to the step ordered again.
            let artifact = setup.artifact.unwrap();
            let status = engine
                .ensure_publication(publication_order(artifact, setup.operation))
                .unwrap();
            assert_ne!(status.phase, crate::JobPhase::Blocked, "{label}");
            let done = engine.turn_publication(artifact).unwrap();
            assert_eq!(done.phase, crate::JobPhase::Published, "{label}");
            for kind in [
                agentrun_publication::StepKind::Encode,
                agentrun_publication::StepKind::Send,
            ] {
                assert_eq!(
                    node.publisher.ran(artifact, kind),
                    1,
                    "{label}: {kind:?} ran again"
                );
            }
        }
        Case::CreateBoot | Case::CreateRestore if want == Expected::State(NodeState::Ended) => {
            // A redelivery of the attempt is refused.
            let request = match case {
                Case::CreateBoot => node.boot_request(id),
                _ => node_restore(node, id, setup.artifact.unwrap()),
            };
            assert!(
                engine.create(request).is_err(),
                "{label}: a redelivery started"
            );
        }
        Case::CreatePulled => {
            // The pulled template stays held whatever the crash: a redelivery pulls nothing
            // again, and is refused where the restart ended the attempt.
            let fetches = node
                .remote
                .fetches
                .load(std::sync::atomic::Ordering::SeqCst);
            let again = engine.create_pulling(pulled_request(node, id), pulled(node));
            if want == Expected::State(NodeState::Ended) {
                assert!(again.is_err(), "{label}: a redelivery started");
            }
            assert_eq!(
                node.remote
                    .fetches
                    .load(std::sync::atomic::Ordering::SeqCst),
                fetches,
                "{label}: the template was pulled again"
            );
        }
        _ => {}
    }
}

fn crash_case(case: Case) {
    let points = points_of(case);
    assert!(
        points.contains(&Point::AfterCommit),
        "{case:?} commits nothing"
    );
    for (index, point) in points.iter().enumerate() {
        let label = format!("{case:?} crashed at point {index} ({point:?})");
        let mut node = FakeNode::new();
        let setup = setup(&node, case);
        let committed = points[..=index]
            .iter()
            .filter(|seen| **seen == Point::AfterCommit)
            .count();
        let total = points
            .iter()
            .filter(|seen| **seen == Point::AfterCommit)
            .count();
        let mut seen = 0;
        hook::arm(move |_, _| {
            seen += 1;
            seen == index + 1
        });
        let outcome = catch_unwind(AssertUnwindSafe(|| command(&node, case, &setup)));
        hook::disarm();
        let payload = outcome.expect_err(&label);
        assert!(
            payload.downcast_ref::<Crash>().is_some(),
            "{label}: another panic"
        );
        node.restart();
        check_case(
            &node,
            case,
            &setup,
            expected(case, committed, total),
            &label,
        );
        check_invariants(&node, &label);
        // The node still serves a fresh start and a kill.
        let fresh = node.create();
        assert!(matches!(
            node.engine().kill(fresh, mutation()).unwrap(),
            KillOutcome::Ended(_)
        ));
        check_invariants(&node, &format!("{label}, then a fresh create and kill"));
    }
}

#[test]
fn a_crash_at_every_point_of_a_create_by_boot() {
    crash_case(Case::CreateBoot);
}

#[test]
fn a_crash_at_every_point_of_a_create_by_restore() {
    crash_case(Case::CreateRestore);
}

#[test]
fn a_crash_at_every_point_of_a_kill() {
    crash_case(Case::Kill);
    crash_case(Case::KillPaused);
}

#[test]
fn a_crash_at_every_point_of_a_pause() {
    crash_case(Case::Pause);
}

#[test]
fn a_crash_at_every_point_of_a_resume() {
    crash_case(Case::Resume);
}

#[test]
fn a_crash_at_every_point_of_a_snapshot() {
    crash_case(Case::Snapshot);
}

#[test]
fn a_crash_at_every_point_of_a_rollback() {
    crash_case(Case::Rollback);
}

#[test]
fn a_crash_at_every_point_of_a_resize() {
    crash_case(Case::Grow);
    crash_case(Case::Shrink);
}

#[test]
fn a_crash_at_every_point_of_a_touch() {
    crash_case(Case::Touch);
}

#[test]
fn a_crash_at_every_point_of_a_patch() {
    crash_case(Case::Patch);
}

#[test]
fn a_crash_at_every_point_of_a_warm_build() {
    crash_case(Case::WarmBuild);
}

#[test]
fn a_crash_at_every_point_of_a_take() {
    crash_case(Case::Take);
}

#[test]
fn a_crash_at_every_point_of_a_restore_of_a_checkpoint_not_held() {
    crash_case(Case::RestoreRemote);
}

#[test]
fn a_crash_at_every_point_of_a_restore_of_a_published_disk_chain() {
    crash_case(Case::RestorePublished);
}

#[test]
fn a_crash_at_every_point_of_a_create_of_a_template_pulled_first() {
    crash_case(Case::CreatePulled);
}

#[test]
fn a_crash_at_every_point_of_a_create_that_admits_native_egress() {
    crash_case(Case::CreateAdmitted);
}

#[test]
fn a_crash_at_every_point_of_a_frozen_build() {
    crash_case(Case::FrozenBuild);
}

#[test]
fn a_crash_at_every_point_of_a_take_of_frozen_stock() {
    crash_case(Case::FrozenTake);
}

#[test]
fn a_crash_at_every_point_of_a_take_that_restarts_the_application() {
    crash_case(Case::TakeRestart);
}

#[test]
fn a_crash_at_every_point_of_a_take_that_delivers_an_environment() {
    crash_case(Case::TakeEnvironment);
}

#[test]
fn a_crash_at_every_point_of_an_archived_pause_and_its_archive() {
    crash_case(Case::ArchivedPause);
}

#[test]
fn a_crash_at_every_point_of_a_standalone_fork() {
    crash_case(Case::Fork);
}

#[test]
fn a_crash_at_every_point_of_a_publication_job() {
    crash_case(Case::Publish);
}

#[test]
fn every_named_kill_point_of_the_slice_is_reached() {
    let mut named: Vec<&str> = Vec::new();
    for case in CASES {
        for point in points_of(case) {
            if let Point::Named(name) = point
                && !named.contains(&name)
            {
                named.push(name);
            }
        }
    }
    named.sort_unstable();
    assert_eq!(
        named,
        [
            "CR1", "CR2", "CR3", "CR4", "CR5", "FT1", "FZ1", "FZ2", "K1", "P1", "P2", "P3", "P4",
            "P5", "PJ1", "PJ2", "PJ3", "RR1", "RS2", "S1", "S2", "T1", "T2"
        ]
    );
}

#[test]
fn an_operation_journal_replays_after_a_restart() {
    let mut node = FakeNode::new();
    let id = node.create();
    let pause_request = pause();
    node.engine().pause(id, pause_request).unwrap();
    node.restart();
    // The same pause answers its record; another request under its key is a conflict.
    let replay = node.engine().pause(id, pause_request).unwrap();
    assert_eq!(replay.state(), NodeState::Paused);
    let mut other = pause_request;
    other.mutation.digest = agentrun_identity::SemanticDigest::of_bytes(b"another");
    assert!(matches!(
        node.engine().pause(id, other),
        Err(EngineError::IdempotencyConflict { .. })
    ));
    let _ = OperationId::new_create();
}
