//! What an operation's record must carry, and what a coordinator may write to it. The record is the
//! public answer to a pause, a fork, a publication, a build or a migration, and the plan that any
//! worker can go on from: one that cannot be carried out is refused when it is made, and none ever
//! goes back.

use std::collections::{BTreeSet, HashMap};

use agentrun_error::PublicCode;
use agentrun_internal_api::models::{
    ArtifactKind, ArtifactProgress, ArtifactProgressState, ArtifactStageRequest, CoordinatorPlan,
    InternalErrorCode, InternalOperationChild, InternalOperationView, OperationChildState,
    OperationCreateRequest, OperationKind, OperationPhase, OperationStatus, OperationUpdateRequest,
    RequestedCompletion, StoreTemplateRecord, TemplatePublishPlan,
};
use serde_json::Value;

use crate::error::{RefusedSnafu, Result};

fn malformed(message: &'static str) -> Result<()> {
    RefusedSnafu {
        code: PublicCode::InvalidRequest,
        message,
    }
    .fail()
}

fn conflict(message: &'static str) -> Result<()> {
    RefusedSnafu {
        code: PublicCode::LifecycleConflict,
        message,
    }
    .fail()
}

/// The kinds whose request a plan carries.
fn carried(plan: &CoordinatorPlan) -> Vec<OperationKind> {
    [
        (plan.fork_source_request.is_some(), OperationKind::Fork),
        (
            plan.template_prepare_request.is_some(),
            OperationKind::TemplatePrepare,
        ),
        (
            plan.template_publish.is_some(),
            OperationKind::TemplatePublish,
        ),
        (plan.toolkit_build.is_some(), OperationKind::ToolkitBuild),
    ]
    .into_iter()
    .filter_map(|(there, kind)| there.then_some(kind))
    .collect()
}

/// The result of an operation that ends with a template version: which one it made, or gave its
/// startup checkpoint `startup`. A caller starts from it without a look at the versions of the
/// name, the newest of which may be another build's.
pub fn version_result(version: &StoreTemplateRecord, startup: &str) -> HashMap<String, Value> {
    let template = serde_json::json!({
        "owner": version.owner,
        "name": version.name,
        "version": version.version,
        "artifact_id": version.artifact_id,
        "startup_artifact_id": startup,
    });
    HashMap::from([("template".to_owned(), template)])
}

/// The owner and the name of the version that a completed build ended with, as [`version_result`]
/// wrote it.
pub fn version_made(view: &InternalOperationView) -> Option<(&str, &str)> {
    let template = match (view.status, &view.result) {
        (OperationStatus::Completed, Some(result)) => result.get("template")?,
        _ => return None,
    };
    Some((template["owner"].as_str()?, template["name"].as_str()?))
}

/// Checks that a new operation carries what its kind is carried out by, and nothing of another.
pub fn check_create(request: &OperationCreateRequest) -> Result<()> {
    use OperationKind as Kind;
    let kind = request.kind;
    let of_sandbox = matches!(
        kind,
        Kind::Pause | Kind::Fork | Kind::TemplatePublish | Kind::Migrate
    );
    if request.sandbox_id.is_some() != of_sandbox {
        return malformed(
            "an operation names a sandbox where its kind works on one, and only there",
        );
    }
    let ends_at = match kind {
        Kind::Pause => &[RequestedCompletion::ArchiveCommitted][..],
        Kind::Fork => &[
            RequestedCompletion::ChildrenTerminal,
            RequestedCompletion::ChildrenTerminalAndArtifactReady,
        ],
        Kind::TemplatePrepare | Kind::ToolkitBuild => &[RequestedCompletion::ArtifactReady],
        Kind::TemplatePublish => &[RequestedCompletion::TemplateRegistered],
        Kind::Migrate => &[RequestedCompletion::MigrationSettled],
    };
    if !ends_at.contains(&request.requested_completion) {
        return malformed("the operation ends at a milestone that its kind never reaches");
    }
    let plan = request.coordinator_plan.as_ref();
    let carries = plan.map(carried).unwrap_or_default();
    let wanted: &[Kind] = match kind {
        Kind::Pause | Kind::Migrate => &[],
        _ => std::slice::from_ref(&kind),
    };
    if carries != wanted {
        return malformed("the plan carries the request of its operation's kind, and of no other");
    }
    let source = plan.is_some_and(|p| p.source_node.is_some());
    let target = plan.is_some_and(|p| p.target_node.is_some());
    let node = match kind {
        Kind::Pause => true,
        Kind::Fork | Kind::TemplatePublish | Kind::Migrate => source,
        Kind::TemplatePrepare | Kind::ToolkitBuild => target,
    };
    if !node {
        return malformed("the plan names no node that does the work");
    }
    let stages = !matches!(kind, Kind::Pause | Kind::Migrate);
    match &request.artifact_stage {
        Some(stage) if stages => {
            if stage.operation_id != request.operation_id || stage.tenant_id != request.tenant_id {
                return malformed("the staged artifact names another operation or tenant");
            }
        }
        None if !stages => {}
        _ => return malformed("an operation stages an artifact where its kind makes one"),
    }
    if request.deadline <= 0 {
        return malformed("an operation has a time by which it ends");
    }
    if let (Some(plan), Some(stage)) = (plan, &request.artifact_stage) {
        check_sent(request, plan, stage)?;
    }
    if kind != Kind::Fork && !request.children.is_empty() {
        return malformed("only a fork has children");
    }
    check_children(&request.children)
}

/// Checks that what the plan sends to a node is of this operation, and makes the artifact that the
/// operation stages. A worker sends it long after, and only then would the parts be seen to differ:
/// by a node that makes one artifact while the operation waits for another.
fn check_sent(
    request: &OperationCreateRequest,
    plan: &CoordinatorPlan,
    stage: &ArtifactStageRequest,
) -> Result<()> {
    if (stage.kind == ArtifactKind::Toolkit) != (request.kind == OperationKind::ToolkitBuild) {
        return malformed("the staged artifact is not of the kind that the operation makes");
    }
    let fork = plan.fork_source_request.as_ref();
    let build = plan.template_prepare_request.as_ref();
    let publish = plan.template_publish.as_ref();
    let toolkit = plan.toolkit_build.as_ref().map(|plan| &plan.request);
    let sent = [
        fork.map(|r| (&r.mutation, &r.artifact_id)),
        build.map(|r| (&r.mutation, &r.artifact_id)),
        publish.map(|p| {
            let checkpoint = p.startup.as_ref().map(|s| &s.snapshot_artifact_id);
            (&p.request.mutation, checkpoint.unwrap_or(&p.artifact_id))
        }),
    ];
    let mut sent = sent
        .into_iter()
        .flatten()
        .map(|(mutation, artifact)| (mutation.operation_id, &mutation.tenant_id, artifact))
        .chain(toolkit.map(|r| (r.operation_id, &r.tenant_id, &r.toolkit)));
    if !sent.all(|of| of == (request.operation_id, &request.tenant_id, &stage.artifact_id)) {
        return malformed("the plan's request names another operation, tenant or artifact");
    }
    publish.map_or(Ok(()), |plan| check_published(request, plan))
}

/// Checks that a publication asks its node for the version and the checkpoint that it registers.
fn check_published(request: &OperationCreateRequest, plan: &TemplatePublishPlan) -> Result<()> {
    if request.sandbox_id.as_ref() != Some(&plan.request.sandbox_id) {
        return malformed("the publication's node is asked for another sandbox");
    }
    let asked = plan.request.startup.as_ref();
    let told = asked.map(|s| {
        (
            &s.snapshot_artifact_id,
            &s.version_artifact_id,
            s.snapshot_of,
        )
    });
    let recorded = plan.startup.as_ref();
    let recorded = recorded.map(|s| (&s.snapshot_artifact_id, &plan.artifact_id, s.snapshot_of));
    if told != recorded {
        return malformed(
            "the publication's node is asked for another checkpoint than is recorded",
        );
    }
    if asked.is_some_and(|s| s.start != plan.start) {
        return malformed("the publication's node is told another start than is registered");
    }
    let booted = asked.and_then(|s| s.network.as_ref());
    let booted = booted.map(|n| (n.egress_mode, n.adapter_profile_version));
    let kept = plan.startup.as_ref().map(|s| &s.network);
    let kept = kept.map(|n| (n.egress_mode, n.adapter_profile_version));
    if booted.is_some() && booted != kept {
        return malformed("the publication's guest boots with another network than is recorded");
    }
    Ok(())
}

/// Children are numbered from 0 without a gap, and no two share an operation on their nodes.
fn check_children(children: &[InternalOperationChild]) -> Result<()> {
    let mut operations = BTreeSet::new();
    for (at, child) in children.iter().enumerate() {
        if usize::try_from(child.slot) != Ok(at) {
            return malformed("a fork's children are not numbered from 0 without a gap");
        }
        if child.state == OperationChildState::Pending && child.nodes.is_empty() {
            return malformed("a child waits for a node, and the plan names none that may take it");
        }
        let operation = child.node_operation_id;
        if operation.is_some_and(|operation| !operations.insert(operation)) {
            return malformed("two children of a fork share an operation");
        }
    }
    Ok(())
}

fn phase_rank(phase: OperationPhase) -> u8 {
    match phase {
        OperationPhase::Validating => 0,
        OperationPhase::Checkpointing => 1,
        OperationPhase::Distributing => 2,
        OperationPhase::Finalizing => 3,
    }
}

/// A publication that failed may be tried again, and a retry may fail.
fn artifact_rank(progress: Option<&ArtifactProgress>) -> u8 {
    match progress.map(|p| p.state) {
        None => 0,
        Some(ArtifactProgressState::Building) => 1,
        Some(ArtifactProgressState::Sealed) => 2,
        Some(ArtifactProgressState::Publishing | ArtifactProgressState::PublicationFailed) => 3,
        Some(ArtifactProgressState::Ready) => 4,
    }
}

fn settled(state: OperationChildState) -> bool {
    matches!(
        state,
        OperationChildState::Ready | OperationChildState::Rejected
    )
}

/// Whether a child nobody can tell the outcome of was given up, its cancel owed to its node: that
/// node may admit it still, and no one else would end it.
fn cancelled(child: &InternalOperationChild) -> bool {
    let error = child.error.as_ref();
    child.state == OperationChildState::Indeterminate
        && error.is_some_and(|error| error.code == InternalErrorCode::AttemptCancelled)
}

/// Whether the node that a child was asked of is no longer among its candidates: that node refused
/// it, and the next one makes it under IDs of its own.
fn went_on(was: &InternalOperationChild, is: &InternalOperationChild) -> bool {
    is.nodes.len() < was.nodes.len() && was.nodes.ends_with(&is.nodes)
}

/// Checks that a coordinator's step goes forward: a client that polls the operation never sees it
/// go back, and what has ended stands.
pub fn check_step(view: &InternalOperationView, step: &OperationUpdateRequest) -> Result<()> {
    if phase_rank(step.phase) < phase_rank(view.phase) {
        return conflict("the operation's phase does not go back");
    }
    if step.status == OperationStatus::Accepted && view.status != OperationStatus::Accepted {
        return conflict("an operation that runs is not accepted again");
    }
    if artifact_rank(step.artifact_progress.as_ref())
        < artifact_rank(view.artifact_progress.as_ref())
    {
        return conflict("the artifact's progress does not go back");
    }
    if view.sandbox_progress.is_some() && step.sandbox_progress.is_none() {
        return conflict("the sandbox's progress does not go back");
    }
    if step.children.len() != view.children.len() {
        return malformed("a step names every child of the operation, and no other");
    }
    for (was, is) in view.children.iter().zip(&step.children) {
        let renamed = (was.node_operation_id.is_some()
            && was.node_operation_id != is.node_operation_id)
            || (was.sandbox_id.is_some() && was.sandbox_id != is.sandbox_id);
        if was.slot != is.slot || (renamed && !went_on(was, is)) {
            return malformed("a step names every child of the operation, and no other");
        }
        if settled(was.state) && was.state != is.state {
            return conflict("a child that has ended does not change");
        }
    }
    match step.status {
        OperationStatus::Failed if step.error.is_none() => {
            malformed("an operation that fails says why")
        }
        OperationStatus::Completed => check_completed(view, step),
        _ => Ok(()),
    }
}

/// Whether the operation may complete by `step` only with its artifact ready. A fork that publishes
/// ends as its children did where the publication failed: they run, whatever became of the copy. A
/// snapshot has no child, so without its artifact it made nothing.
pub fn needs_artifact(view: &InternalOperationView, step: &OperationUpdateRequest) -> bool {
    match view.requested_completion {
        RequestedCompletion::ChildrenTerminal => false,
        RequestedCompletion::ChildrenTerminalAndArtifactReady => {
            let progress = step.artifact_progress.as_ref();
            step.children.is_empty()
                || progress.is_none_or(|p| p.state != ArtifactProgressState::PublicationFailed)
        }
        _ => true,
    }
}

/// Whether the step itself shows the milestone the operation was asked to end at.
fn check_completed(view: &InternalOperationView, step: &OperationUpdateRequest) -> Result<()> {
    let ready = step
        .artifact_progress
        .as_ref()
        .is_some_and(|p| p.state == ArtifactProgressState::Ready);
    let children = step
        .children
        .iter()
        .all(|c| settled(c.state) || cancelled(c));
    let reached = match view.requested_completion {
        RequestedCompletion::ChildrenTerminal => children,
        RequestedCompletion::ChildrenTerminalAndArtifactReady => {
            children && (ready || !needs_artifact(view, step))
        }
        RequestedCompletion::ArtifactReady => ready,
        RequestedCompletion::TemplateRegistered => step.result.is_some(),
        // The commit of the archive and the end of the handoff write these.
        RequestedCompletion::ArchiveCommitted | RequestedCompletion::MigrationSettled => false,
    };
    if reached {
        return Ok(());
    }
    conflict("the operation has not reached the milestone it was asked for")
}

#[cfg(test)]
#[path = "operation.test.rs"]
mod tests;
