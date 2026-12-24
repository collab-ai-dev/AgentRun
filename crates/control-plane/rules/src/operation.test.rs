use agentrun_internal_api::models::{
    ArtifactProgress, ArtifactProgressState, ArtifactStageRequest, CoordinatorPlan, InternalError,
    InternalErrorCode, InternalOperationChild, InternalOperationView, NodeForkSourceRequest,
    OperationChildState, OperationCreateRequest, OperationKind, OperationPhase, OperationStatus,
    OperationUpdateRequest, RequestedCompletion, SandboxProgress,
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

fn fork() -> OperationCreateRequest {
    OperationCreateRequest {
        operation_id: uuid(1),
        tenant_id: "aaaaaaaa".to_owned(),
        sandbox_id: Some("sandbox".to_owned()),
        kind: OperationKind::Fork,
        requested_completion: RequestedCompletion::ChildrenTerminal,
        coordinator_plan: Some(CoordinatorPlan {
            source_node: Some(node("a", 1)),
            fork_source_request: Some(NodeForkSourceRequest::default()),
            ..CoordinatorPlan::default()
        }),
        artifact_stage: Some(ArtifactStageRequest {
            operation_id: uuid(1),
            tenant_id: "aaaaaaaa".to_owned(),
            ..ArtifactStageRequest::default()
        }),
        children: vec![
            child(0, OperationChildState::Pending),
            child(1, OperationChildState::Pending),
        ],
        ..OperationCreateRequest::default()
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
    // What a commit writes, no coordinator does.
    view.requested_completion = RequestedCompletion::ArchiveCommitted;
    assert!(check_step(&view, &step).is_err());

    step.status = OperationStatus::Failed;
    assert!(check_step(&view, &step).is_err());
    step.error = Some(InternalError::default());
    assert!(check_step(&view, &step).is_ok());
}
