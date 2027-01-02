use agentrun_internal_api::models::{
    ArtifactKind, ArtifactProgress, ArtifactProgressState, ArtifactStageRequest, CoordinatorPlan,
    InternalError, InternalErrorCode, InternalOperationChild, InternalOperationView,
    NodeForkSourceRequest, NodeMutationRequest, NodeNetworkInput, NodePublishStartup,
    NodeTemplatePrepareRequest, NodeTemplatePublishRequest, OperationChildState,
    OperationCreateRequest, OperationKind, OperationPhase, OperationStatus, OperationUpdateRequest,
    PublishedStartupPlan, RequestedCompletion, SandboxProgress, StartupSnapshotOf,
    TemplatePublishPlan, TemplateStart,
};

use super::{check_create, check_step};
use crate::testkit::{node, uuid};

/// Makes a request one the rules refuse.
type Break<T> = fn(&mut T);

const PHASES: [OperationPhase; 4] = [
    OperationPhase::Validating,
    OperationPhase::Checkpointing,
    OperationPhase::Distributing,
    OperationPhase::Finalizing,
];

fn child(slot: u32, state: OperationChildState) -> InternalOperationChild {
    InternalOperationChild {
        slot,
        state,
        sandbox_id: Some(format!("sandbox-{slot}")),
        node_operation_id: Some(uuid(100 + u128::from(slot))),
        nodes: vec![node("b", 2)],
        ..InternalOperationChild::default()
    }
}

/// What a node is told of the operation it works for.
fn mutation() -> NodeMutationRequest {
    NodeMutationRequest {
        operation_id: uuid(1),
        tenant_id: "aaaaaaaa".to_owned(),
        ..NodeMutationRequest::default()
    }
}

fn staged(kind: ArtifactKind) -> Option<ArtifactStageRequest> {
    Some(ArtifactStageRequest {
        artifact_id: "checkpoint".to_owned(),
        operation_id: uuid(1),
        tenant_id: "aaaaaaaa".to_owned(),
        kind,
        ..ArtifactStageRequest::default()
    })
}

fn fork() -> OperationCreateRequest {
    OperationCreateRequest {
        operation_id: uuid(1),
        tenant_id: "aaaaaaaa".to_owned(),
        sandbox_id: Some("sandbox".to_owned()),
        kind: OperationKind::Fork,
        requested_completion: RequestedCompletion::ChildrenTerminal,
        coordinator_plan: Some(CoordinatorPlan {
            source_node: Some(node("a", 1)),
            fork_source_request: Some(NodeForkSourceRequest {
                mutation: mutation(),
                artifact_id: "checkpoint".to_owned(),
                ..NodeForkSourceRequest::default()
            }),
            ..CoordinatorPlan::default()
        }),
        artifact_stage: staged(ArtifactKind::Snapshot),
        deadline: 60_000,
        children: vec![
            child(0, OperationChildState::Pending),
            child(1, OperationChildState::Pending),
        ],
        ..OperationCreateRequest::default()
    }
}

/// A build of a startup checkpoint.
fn prepare() -> OperationCreateRequest {
    let request = NodeTemplatePrepareRequest {
        mutation: mutation(),
        sandbox_id: "builder".to_owned(),
        artifact_id: "checkpoint".to_owned(),
        ..NodeTemplatePrepareRequest::default()
    };
    OperationCreateRequest {
        sandbox_id: None,
        kind: OperationKind::TemplatePrepare,
        requested_completion: RequestedCompletion::ArtifactReady,
        coordinator_plan: Some(CoordinatorPlan {
            target_node: Some(node("a", 1)),
            template_prepare_request: Some(request),
            ..CoordinatorPlan::default()
        }),
        children: Vec::new(),
        ..fork()
    }
}

/// A publication of a sandbox, with a checkpoint of its version.
fn publication() -> OperationCreateRequest {
    let request = NodeTemplatePublishRequest {
        mutation: mutation(),
        sandbox_id: "sandbox".to_owned(),
        startup: Some(NodePublishStartup {
            snapshot_artifact_id: "checkpoint".to_owned(),
            version_artifact_id: "version".to_owned(),
            snapshot_of: StartupSnapshotOf::Source,
            ..NodePublishStartup::default()
        }),
        ..NodeTemplatePublishRequest::default()
    };
    OperationCreateRequest {
        kind: OperationKind::TemplatePublish,
        requested_completion: RequestedCompletion::TemplateRegistered,
        coordinator_plan: Some(CoordinatorPlan {
            source_node: Some(node("a", 1)),
            template_publish: Some(TemplatePublishPlan {
                request,
                artifact_id: "version".to_owned(),
                startup: Some(PublishedStartupPlan {
                    snapshot_artifact_id: "checkpoint".to_owned(),
                    snapshot_of: StartupSnapshotOf::Source,
                    ..PublishedStartupPlan::default()
                }),
                ..TemplatePublishPlan::default()
            }),
            ..CoordinatorPlan::default()
        }),
        children: Vec::new(),
        ..fork()
    }
}

fn view() -> InternalOperationView {
    let request = fork();
    InternalOperationView {
        kind: request.kind,
        status: OperationStatus::Running,
        requested_completion: request.requested_completion,
        children: request.children,
        ..InternalOperationView::default()
    }
}

fn step(view: &InternalOperationView) -> OperationUpdateRequest {
    OperationUpdateRequest {
        status: view.status,
        phase: view.phase,
        artifact_progress: view.artifact_progress.clone(),
        sandbox_progress: view.sandbox_progress,
        children: view.children.clone(),
        ..OperationUpdateRequest::default()
    }
}

fn progress(state: ArtifactProgressState) -> Option<ArtifactProgress> {
    Some(ArtifactProgress {
        state,
        ..ArtifactProgress::default()
    })
}

#[test]
fn an_operation_carries_what_its_kind_needs_and_nothing_else() {
    assert!(check_create(&fork()).is_ok());
    let breaks: [(&str, Break<OperationCreateRequest>); 11] = [
        ("no sandbox", |r| r.sandbox_id = None),
        ("another milestone", |r| {
            r.requested_completion = RequestedCompletion::ArtifactReady;
        }),
        ("no plan", |r| r.coordinator_plan = None),
        ("no node", |r| {
            r.coordinator_plan.as_mut().unwrap().source_node = None;
        }),
        ("no request", |r| {
            r.coordinator_plan.as_mut().unwrap().fork_source_request = None;
        }),
        ("no artifact", |r| r.artifact_stage = None),
        ("another operation's artifact", |r| {
            r.artifact_stage.as_mut().unwrap().operation_id = uuid(2);
        }),
        ("a gap", |r| r.children[1].slot = 2),
        ("one slot twice", |r| r.children[1].slot = 0),
        ("a child nobody may take", |r| r.children[1].nodes.clear()),
        ("one operation twice", |r| {
            r.children[1].node_operation_id = r.children[0].node_operation_id;
        }),
    ];
    for (what, change) in breaks {
        let mut request = fork();
        change(&mut request);
        assert!(check_create(&request).is_err(), "{what}");
    }
    // A child refused at once has neither.
    let mut request = fork();
    request.children[1].state = OperationChildState::Rejected;
    request.children[1].node_operation_id = None;
    request.children[1].sandbox_id = None;
    request.children[1].nodes.clear();
    assert!(check_create(&request).is_ok());

    // Another kind takes none of it: the node of an archived pause does all the work.
    let mut pause = fork();
    pause.kind = OperationKind::Pause;
    pause.requested_completion = RequestedCompletion::ArchiveCommitted;
    assert!(check_create(&pause).is_err());
    pause.coordinator_plan = None;
    assert!(check_create(&pause).is_err());
    pause.artifact_stage = None;
    assert!(check_create(&pause).is_err());
    pause.children = Vec::new();
    assert!(check_create(&pause).is_ok());
}

/// The API server writes the parts of a build and of a publication together, and the worker acts on
/// them long after, maybe as another build of the program.
#[test]
fn the_parts_of_an_operation_agree() {
    fn plan(r: &mut OperationCreateRequest) -> &mut CoordinatorPlan {
        r.coordinator_plan.as_mut().unwrap()
    }
    fn build(r: &mut OperationCreateRequest) -> &mut NodeTemplatePrepareRequest {
        plan(r).template_prepare_request.as_mut().unwrap()
    }
    fn publish(r: &mut OperationCreateRequest) -> &mut TemplatePublishPlan {
        plan(r).template_publish.as_mut().unwrap()
    }
    fn asked(r: &mut OperationCreateRequest) -> &mut NodePublishStartup {
        publish(r).request.startup.as_mut().unwrap()
    }
    let refused = |good: OperationCreateRequest,
                   breaks: &[(&str, Break<OperationCreateRequest>)]| {
        assert!(check_create(&good).is_ok());
        let of_any: [(&str, Break<OperationCreateRequest>); 5] = [
            ("another completion", |r| {
                r.requested_completion = RequestedCompletion::ChildrenTerminal;
            }),
            ("a toolkit", |r| {
                r.artifact_stage = staged(ArtifactKind::Toolkit)
            }),
            ("another artifact", |r| {
                r.artifact_stage.as_mut().unwrap().artifact_id = "other".to_owned();
            }),
            ("another tenant's artifact", |r| {
                r.artifact_stage.as_mut().unwrap().tenant_id = "bbbbbbbb".to_owned();
            }),
            ("no deadline", |r| r.deadline = 0),
        ];
        for (what, change) in of_any.iter().chain(breaks) {
            let mut request = good.clone();
            change(&mut request);
            assert!(check_create(&request).is_err(), "{:?}: {what}", good.kind);
        }
    };
    refused(
        prepare(),
        &[
            ("another operation", |r| {
                build(r).mutation.operation_id = uuid(2)
            }),
            ("another tenant", |r| {
                build(r).mutation.tenant_id = "bbbbbbbb".to_owned();
            }),
        ],
    );
    refused(
        publication(),
        &[
            ("another operation", |r| {
                publish(r).request.mutation.operation_id = uuid(2);
            }),
            ("another tenant", |r| {
                publish(r).request.mutation.tenant_id = "bbbbbbbb".to_owned();
            }),
            ("another sandbox", |r| {
                publish(r).request.sandbox_id = "other".to_owned();
            }),
            ("a build of the version", |r| {
                asked(r).snapshot_of = StartupSnapshotOf::Version;
            }),
            ("another checkpoint", |r| {
                asked(r).snapshot_artifact_id = "other".to_owned();
            }),
            ("another version", |r| {
                asked(r).version_artifact_id = "other".to_owned();
            }),
            ("another start", |r| {
                asked(r).start = Some(TemplateStart::default());
            }),
            ("another network", |r| {
                asked(r).network = Some(NodeNetworkInput {
                    adapter_profile_version: 2,
                    ..NodeNetworkInput::default()
                });
            }),
            ("no checkpoint", |r| publish(r).request.startup = None),
            ("a checkpoint not recorded", |r| publish(r).startup = None),
        ],
    );
}

#[test]
fn a_phase_and_an_artifact_only_go_forward() {
    for (i, was) in PHASES.into_iter().enumerate() {
        for (j, is) in PHASES.into_iter().enumerate() {
            let mut view = view();
            view.phase = was;
            let mut step = step(&view);
            step.phase = is;
            assert_eq!(check_step(&view, &step).is_ok(), j >= i, "{was:?} {is:?}");
        }
    }
    use ArtifactProgressState as State;
    for (was, is, goes) in [
        (State::Building, State::Sealed, true),
        (State::Sealed, State::Building, false),
        (State::Publishing, State::PublicationFailed, true),
        (State::PublicationFailed, State::Publishing, true),
        (State::Ready, State::Publishing, false),
        (State::Publishing, State::Ready, true),
    ] {
        let mut view = view();
        view.artifact_progress = progress(was);
        let mut next = step(&view);
        next.artifact_progress = progress(is);
        assert_eq!(check_step(&view, &next).is_ok(), goes, "{was:?} {is:?}");
        next.artifact_progress = None;
        assert!(check_step(&view, &next).is_err());
    }
    let mut view = view();
    view.sandbox_progress = Some(SandboxProgress::RunningSource);
    let mut back = step(&view);
    back.sandbox_progress = None;
    assert!(check_step(&view, &back).is_err());
    back = step(&view);
    back.status = OperationStatus::Accepted;
    assert!(check_step(&view, &back).is_err());
}

#[test]
fn a_step_keeps_every_child_and_what_has_ended() {
    let mut view = view();
    view.children[0].state = OperationChildState::Ready;
    let breaks: [(&str, Break<OperationUpdateRequest>); 5] = [
        ("one left out", |s| drop(s.children.pop())),
        ("another slot", |s| s.children[1].slot = 5),
        ("another operation", |s| {
            s.children[1].node_operation_id = Some(uuid(9));
        }),
        ("another sandbox", |s| {
            s.children[1].sandbox_id = Some("other".to_owned());
        }),
        ("an ended one", |s| {
            s.children[0].state = OperationChildState::Rejected;
        }),
    ];
    for (what, change) in breaks {
        let mut step = step(&view);
        change(&mut step);
        assert!(check_step(&view, &step).is_err(), "{what}");
    }
    let mut on = step(&view);
    on.children[1].state = OperationChildState::Indeterminate;
    assert!(check_step(&view, &on).is_ok());
}

/// A child is known by its ID while the node that was asked for it may have it, and by another
/// at the next node.
#[test]
fn a_child_takes_another_id_only_with_another_node() {
    let mut view = view();
    let node = |id: &str| node(id, 1);
    view.children[1].nodes = vec![node("a"), node("b"), node("c")];
    for (nodes, goes) in [
        (vec![node("a"), node("b"), node("c")], false),
        (vec![node("b"), node("c")], true),
        (vec![node("c")], true),
        (Vec::new(), true),
        (vec![node("a"), node("c")], false),
        (vec![node("d")], false),
    ] {
        for (id, operation) in [(None, None), (Some("other".to_owned()), Some(uuid(9)))] {
            let mut step = step(&view);
            let child = &mut step.children[1];
            (child.sandbox_id, child.node_operation_id) = (id, operation);
            child.nodes = nodes.clone();
            assert_eq!(check_step(&view, &step).is_ok(), goes, "{nodes:?}");
        }
    }
}

#[test]
fn an_operation_ends_at_its_milestone_or_says_why_not() {
    let mut view = view();
    let mut step = step(&view);
    step.status = OperationStatus::Completed;
    assert!(check_step(&view, &step).is_err());
    for child in &mut step.children {
        child.state = OperationChildState::Ready;
    }
    assert!(check_step(&view, &step).is_ok());
    // Its node may still admit a child that nobody heard of, until it was told not to.
    step.children[1].state = OperationChildState::Indeterminate;
    assert!(check_step(&view, &step).is_err());
    step.children[1].error = Some(InternalError {
        code: InternalErrorCode::AttemptCancelled,
        ..InternalError::default()
    });
    assert!(check_step(&view, &step).is_ok());
    view.requested_completion = RequestedCompletion::ChildrenTerminalAndArtifactReady;
    assert!(check_step(&view, &step).is_err());
    step.artifact_progress = progress(ArtifactProgressState::Ready);
    assert!(check_step(&view, &step).is_ok());
    // The children of a fork run though the copy of their parent was not published; a snapshot
    // is nothing else than that copy.
    step.artifact_progress = progress(ArtifactProgressState::Publishing);
    assert!(check_step(&view, &step).is_err());
    step.artifact_progress = progress(ArtifactProgressState::PublicationFailed);
    assert!(check_step(&view, &step).is_ok());
    let (mut snapshot, mut last) = (view.clone(), step.clone());
    (snapshot.children, last.children) = (Vec::new(), Vec::new());
    assert!(check_step(&snapshot, &last).is_err());
    last.artifact_progress = progress(ArtifactProgressState::Ready);
    assert!(check_step(&snapshot, &last).is_ok());
    // What a commit writes, no coordinator does.
    view.requested_completion = RequestedCompletion::ArchiveCommitted;
    assert!(check_step(&view, &step).is_err());

    step.status = OperationStatus::Failed;
    assert!(check_step(&view, &step).is_err());
    step.error = Some(InternalError::default());
    assert!(check_step(&view, &step).is_ok());
}
