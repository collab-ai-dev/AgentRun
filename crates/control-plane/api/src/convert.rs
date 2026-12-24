//! What a public record says of a node's record or an anchor: the state a client sees, the
//! effective network as a selection, and the data plane of a single read.

use std::collections::BTreeMap;

use agentrun_api::models as public;
use agentrun_error::PublicCode;
use agentrun_internal_api::models as internal;
use agentrun_internal_api::models::NodeSandboxLifecycle as Node;

use crate::answer::same_shape;
use crate::error::{ApiError, Result};

/// What a node's row means to a client.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Visibility {
    /// A sandbox a client sees, in this state.
    Visible(public::SandboxState),
    /// Idle warm stock: never listed, read or routed.
    WarmStock,
    /// A row of a run the node ended.
    Ended,
}

/// The public state of a node's lifecycle state.
pub fn visibility(state: Node) -> Visibility {
    use public::SandboxState as S;
    Visibility::Visible(match state {
        Node::Creating => S::Creating,
        Node::CreatingFromArtifact => S::Restoring,
        Node::Running => S::Running,
        Node::Snapshotting => S::Snapshotting,
        Node::Pausing => S::Pausing,
        Node::PausedLocalReady => S::Paused,
        Node::Resuming => S::Resuming,
        Node::Forking => S::Forking,
        Node::RollingBack => S::RollingBack,
        Node::Killing => S::Killing,
        Node::Archiving => S::Archiving,
        Node::Quarantined => S::Quarantined,
        Node::Warm => return Visibility::WarmStock,
        Node::TerminalLocal => return Visibility::Ended,
    })
}

/// The node states a public state filter asks a node for.
pub fn node_states(state: public::SandboxState) -> &'static [Node] {
    use public::SandboxState as S;
    match state {
        S::Creating => &[Node::Creating],
        S::Restoring => &[Node::CreatingFromArtifact],
        S::Running => &[Node::Running],
        S::Snapshotting => &[Node::Snapshotting],
        S::Forking => &[Node::Forking],
        S::Pausing => &[Node::Pausing],
        S::Paused => &[Node::PausedLocalReady],
        S::Archiving => &[Node::Archiving],
        S::Resuming => &[Node::Resuming],
        S::RollingBack => &[Node::RollingBack],
        S::Killing => &[Node::Killing],
        S::Quarantined => &[Node::Quarantined],
    }
}

fn backend(backend: internal::NodeBackend) -> public::Backend {
    match backend {
        internal::NodeBackend::Firecracker => public::Backend::Firecracker,
        internal::NodeBackend::CloudHv => public::Backend::CloudHv,
        internal::NodeBackend::Simulated => public::Backend::Simulated,
    }
}

fn millis(at: i64) -> u64 {
    u64::try_from(at).unwrap_or(0)
}

fn references(pins: &[internal::NetworkPolicyPin]) -> Vec<public::NetworkPolicyReference> {
    pins.iter()
        .map(|pin| public::NetworkPolicyReference {
            policy_id: pin.reference.policy_id.clone(),
            version: pin.reference.version.clone(),
        })
        .collect()
}

/// The public effective network of a node's.
pub fn effective_network(
    network: &internal::NodeEffectiveNetwork,
) -> Result<public::EffectiveNetwork> {
    Ok(public::EffectiveNetwork {
        egress_mode: same_shape("egress mode", &network.egress_mode)?,
        adapter_profile_version: network.adapter_profile_version,
        inspection: same_shape("inspection", &network.inspection)?,
        policy_digest: network.policy_digest.clone(),
        policy: public::NetworkPolicySelection {
            restrictions: references(&network.policy.restrictions),
            grants: network.policy.grants.as_deref().map(references),
            inline: None,
        },
        dns: network
            .dns
            .as_ref()
            .map(|dns| same_shape("dns", dns))
            .transpose()?,
        binding_revision: network.binding_revision,
    })
}

/// The data plane of an owner's address.
pub fn data_plane(address: &str) -> public::DataPlane {
    public::DataPlane {
        mode: public::data_plane::Mode::Redirect,
        endpoint: address.to_owned(),
        protocol: public::data_plane::Protocol::SandboxVsockHttpUpgradeV1,
    }
}

/// The public record of a node's record. `data_plane` is the owner's address on a single read;
/// a list leaves it out. Idle warm stock is not found; an ended row is gone.
pub fn record(
    node: &internal::NodeSandboxRecord,
    data_plane_address: Option<&str>,
) -> Result<public::Sandbox> {
    let state = match visibility(node.state) {
        Visibility::Visible(state) => state,
        Visibility::WarmStock => {
            return Err(ApiError::refused(PublicCode::NotFound, "no such sandbox"));
        }
        Visibility::Ended => {
            return Err(ApiError::refused(PublicCode::Gone, "the sandbox ended"));
        }
    };
    let paused = matches!(
        state,
        public::SandboxState::Paused | public::SandboxState::Archiving
    );
    Ok(public::Sandbox {
        sandbox_id: node.sandbox_id.clone(),
        tenant_id: node.tenant_id.clone(),
        template: node.template_ref.clone(),
        tools_image: node.tools_image.clone(),
        state,
        archived: false,
        execution_id: node.execution_id.map(|id| id.to_string()),
        backend: backend(node.backend),
        cpu_template: (!node.cpu_template.is_empty()).then(|| node.cpu_template.clone()),
        vcpus: node.resources.vcpus,
        mem_mib: node.resources.mem_mib,
        disk_mib: node.resources.disk_mib,
        vcpus_resize: node.vcpus_max.map(public::VcpusResize::new),
        mem_resize: node
            .mem_resize
            .as_ref()
            .map(|m| same_shape("memory resize", m))
            .transpose()?,
        class: same_shape("class", &node.class)?,
        limits: same_shape("limits", &node.limits)?,
        labels: node.labels.clone(),
        effective_lifecycle: same_shape("lifecycle", &node.effective_lifecycle)?,
        effective_network: effective_network(&node.effective_network)?,
        pause_kind: node
            .pause_kind
            .map(|k| same_shape("pause kind", &k))
            .transpose()?,
        resume_mode: node
            .resume_mode
            .map(|m| same_shape("resume mode", &m))
            .transpose()?,
        checkpoint_artifact_id: node.checkpoint_artifact_id.clone(),
        // A run whose start named a replica period survives the loss of its node.
        survives_node_failure: node.replica_period_secs.is_some(),
        served_from: None,
        connect_ticket: None,
        ticket_expires_at: None,
        application_start: node
            .application_start
            .as_ref()
            .map(|a| same_shape("application start", a))
            .transpose()?,
        data_plane: data_plane_address.map(data_plane),
        created_at_ms: millis(node.created_at),
        updated_at_ms: millis(node.updated_at),
        // The largest value is a node's spelling of no running deadline.
        expires_at_ms: (!paused && node.expires_at != i64::MAX).then(|| millis(node.expires_at)),
    })
}

/// The record of a sandbox that a resume made ready: the owner's record the resume was sent on,
/// with the new run the node's ready answer names. A ready run is running, so nothing of a pause
/// is left on it.
pub fn ready_record(
    before: &internal::NodeSandboxRecord,
    ready: &internal::NodeResumeReady,
) -> internal::NodeSandboxRecord {
    let mut record = before.clone();
    record.state = Node::Running;
    record.execution_id = Some(ready.execution_id);
    record.tenancy = ready.tenancy.clone();
    record.seq = ready.seq.clone();
    record.effective_lifecycle = ready.effective_lifecycle.clone();
    record.effective_network = ready.effective_network.clone();
    record.expires_at = ready.expires_at;
    record.application_start = Some(ready.application_start);
    if let Some(resources) = &ready.resources {
        record.resources = resources.clone();
    }
    record.pause_kind = None;
    record.resume_mode = None;
    record.checkpoint_artifact_id = None;
    record
}

/// The record of an archived sandbox that the restore of `anchor` made ready at `spec`: what the
/// node's ready answer names, and what the anchor knows of the sandbox.
pub fn restored(
    anchor: &internal::ActiveAnchor,
    spec: internal::SandboxRestoreSpec,
    ready: &internal::NodeResumeReady,
    replica_period_secs: Option<u64>,
    now_ms: i64,
) -> internal::NodeSandboxRecord {
    internal::NodeSandboxRecord {
        sandbox_id: anchor.sandbox_id.clone(),
        execution_id: Some(ready.execution_id),
        tenant_id: anchor.tenant_id.clone(),
        template_ref: spec.template_ref,
        tools_image: spec.tools_image,
        backend: spec.backend,
        cpu_template: spec.cpu_template,
        state: Node::Running,
        tenancy: ready.tenancy.clone(),
        owner: anchor.owner.clone(),
        seq: ready.seq.clone(),
        resources: ready.resources.clone().unwrap_or(spec.resources),
        vcpus_max: spec.vcpus_max,
        mem_resize: spec.mem_resize,
        class: spec.class,
        limits: spec.limits,
        diagnostics: spec.diagnostics,
        memory_guard: None,
        labels: spec.labels,
        effective_lifecycle: ready.effective_lifecycle.clone(),
        effective_network: ready.effective_network.clone(),
        pause_kind: None,
        resume_mode: None,
        checkpoint_artifact_id: None,
        memory_base: None,
        application_start: Some(ready.application_start),
        warm_key: None,
        end_reason: None,
        ended_here: None,
        archive_in_flight: None,
        mounts: spec.mounts,
        live_fs: spec.live_fs,
        toolkit_mounts: spec.toolkit_mounts,
        export_path: spec.export_path,
        exports: spec.exports,
        replica_period_secs,
        created_at: spec.created_at,
        updated_at: now_ms,
        expires_at: ready.expires_at,
    }
}

/// The public record of an archived sandbox, from its anchor: paused, archived, no owner node
/// and no data plane.
pub fn archived(anchor: &internal::ArchivedAnchor) -> Result<public::Sandbox> {
    Ok(public::Sandbox {
        state: public::SandboxState::Paused,
        archived: true,
        resume_mode: Some(same_shape("resume mode", &anchor.resume_mode)?),
        checkpoint_artifact_id: Some(anchor.artifact_id.clone()),
        survives_node_failure: true,
        ..without_a_run(
            &anchor.sandbox_id,
            &anchor.tenant_id,
            &anchor.restore_spec,
            anchor.updated_at,
        )?
    })
}

/// The answer of a kill, from the tombstone it wrote; none where the tombstone's writer knew
/// nothing of the sandbox but its ID.
pub fn deleted(anchor: &internal::DeletedAnchor) -> Result<Option<public::Sandbox>> {
    anchor
        .restore_spec
        .as_ref()
        .map(|spec| {
            without_a_run(
                &anchor.sandbox_id,
                &anchor.tenant_id,
                spec,
                anchor.updated_at,
            )
        })
        .transpose()
}

/// A sandbox that no node runs, as its anchor's restore spec tells it: one that is over, unless
/// the caller knows more.
fn without_a_run(
    sandbox_id: &str,
    tenant_id: &str,
    spec: &internal::SandboxRestoreSpec,
    updated_at: i64,
) -> Result<public::Sandbox> {
    Ok(public::Sandbox {
        sandbox_id: sandbox_id.to_owned(),
        tenant_id: tenant_id.to_owned(),
        template: spec.template_ref.clone(),
        tools_image: spec.tools_image.clone(),
        state: public::SandboxState::Killing,
        archived: false,
        execution_id: None,
        backend: backend(spec.backend),
        cpu_template: (!spec.cpu_template.is_empty()).then(|| spec.cpu_template.clone()),
        vcpus: spec.resources.vcpus,
        mem_mib: spec.resources.mem_mib,
        disk_mib: spec.resources.disk_mib,
        vcpus_resize: spec.vcpus_max.map(public::VcpusResize::new),
        mem_resize: spec
            .mem_resize
            .as_ref()
            .map(|m| same_shape("memory resize", m))
            .transpose()?,
        class: same_shape("class", &spec.class)?,
        limits: same_shape("limits", &spec.limits)?,
        labels: spec.labels.clone(),
        effective_lifecycle: same_shape("lifecycle", &spec.effective_lifecycle)?,
        effective_network: effective_network(&spec.effective_network)?,
        pause_kind: None,
        resume_mode: None,
        checkpoint_artifact_id: None,
        survives_node_failure: false,
        served_from: None,
        connect_ticket: None,
        ticket_expires_at: None,
        application_start: None,
        data_plane: None,
        created_at_ms: millis(spec.created_at),
        updated_at_ms: millis(updated_at),
        expires_at_ms: None,
    })
}

/// The public record of a sandbox whose restore is pending, from its anchor: its bytes are still
/// the archive's, and no node answers for it yet.
pub fn restoring(anchor: &internal::ActiveAnchor) -> Result<public::Sandbox> {
    let Some(pending) = &anchor.pending else {
        return Err(ApiError::refused(
            PublicCode::Internal,
            "the anchor names no pending restore",
        ));
    };
    let from = internal::ArchivedAnchor {
        state: internal::archived_anchor::State::Archived,
        sandbox_id: anchor.sandbox_id.clone(),
        tenant_id: anchor.tenant_id.clone(),
        tenancy: anchor.tenancy.clone(),
        artifact_id: pending.artifact_id.clone(),
        manifest_digest: pending.manifest_digest.clone(),
        source: pending.source.clone(),
        reverted_owner: None,
        resume_mode: pending.resume_mode,
        restore_spec: anchor.restore_spec.clone(),
        expires_at: anchor.expires_at,
        updated_at: anchor.updated_at,
        resume_wanted: None,
    };
    Ok(public::Sandbox {
        state: public::SandboxState::Restoring,
        ..archived(&from)?
    })
}

/// The public state of a cluster operation's status.
pub fn operation_state(status: internal::OperationStatus) -> public::OperationState {
    match status {
        internal::OperationStatus::Accepted => public::OperationState::Accepted,
        internal::OperationStatus::Running | internal::OperationStatus::Reconciling => {
            public::OperationState::Running
        }
        internal::OperationStatus::Completed => public::OperationState::Succeeded,
        internal::OperationStatus::Failed => public::OperationState::Failed,
    }
}

/// The public kind of a cluster operation's.
pub fn operation_kind(kind: internal::OperationKind) -> public::OperationKind {
    match kind {
        internal::OperationKind::Pause => public::OperationKind::Pause,
        internal::OperationKind::Fork => public::OperationKind::Fork,
        internal::OperationKind::TemplatePrepare => public::OperationKind::TemplatePrepare,
        internal::OperationKind::TemplatePublish => public::OperationKind::TemplatePublish,
        internal::OperationKind::Migrate => public::OperationKind::Migrate,
        internal::OperationKind::ToolkitBuild => public::OperationKind::ToolkitBuild,
    }
}

/// The descriptor a restore of a ready artifact reads: its record as the store readied it, read
/// from its durable location. None where the record is not ready or lacks what a restore checks.
pub fn ready_descriptor(
    record: &internal::InternalArtifactRecord,
) -> Option<internal::ReadyArtifactDescriptor> {
    if record.state != internal::ArtifactState::Ready {
        return None;
    }
    Some(internal::ReadyArtifactDescriptor {
        artifact_id: record.artifact_id.clone(),
        kind: record.kind,
        manifest_digest: record.manifest_digest.clone()?,
        tenant_id: record.tenant_id.clone(),
        compatibility_fingerprint: record.compatibility_fingerprint.clone()?,
        cpu_template: record.cpu_template.clone()?,
        restore_format: record.restore_format.clone()?,
        agent_wire: record.agent_wire.clone()?,
        memory_base: record.memory_base.clone(),
        boot_fingerprint: record.boot_fingerprint.clone()?,
        vcpus: record.vcpus,
        mem_mib: record.mem_mib,
        disk_mib: record.disk_mib,
        ready_revision: record.ready_revision?,
        object_url: record.durable_locations.first()?.clone(),
        object_access_expires_at: 0,
        memory_chain: record.memory_chain.clone(),
        rootfs_chain: record.rootfs_chain.clone(),
        holders: None,
    })
}

/// The public code and retryability of a stored error.
fn public_answer(error: &internal::InternalError) -> agentrun_error::PublicAnswer {
    crate::error::peer_status(error.code, error.public_detail.as_deref(), error.retryable)
        .public_answer(agentrun_error::OperationKind::Other)
        .unwrap_or_else(|| PublicCode::Internal.answer())
}

fn public_code(code: PublicCode) -> public::ErrorCode {
    same_shape("error code", &code.as_str()).unwrap_or(public::ErrorCode::Internal)
}

/// How far the children of a fork are. No node is named: how the ready ones are spread is told in
/// numbers, over nodes and not over their incarnations, because the children on one machine fail
/// together however often its node started again.
fn fork_progress(view: &internal::InternalOperationView) -> Option<public::ForkProgress> {
    use internal::OperationChildState as State;
    if view.kind != internal::OperationKind::Fork || view.children.is_empty() {
        return None;
    }
    let ended = matches!(
        operation_state(view.status),
        public::OperationState::Succeeded
            | public::OperationState::Failed
            | public::OperationState::Cancelled
    );
    let count = |n: usize| u64::try_from(n).unwrap_or(u64::MAX);
    let mut ready: BTreeMap<Option<&str>, u64> = BTreeMap::new();
    let mut failures: BTreeMap<(&'static str, bool), (PublicCode, u64)> = BTreeMap::new();
    for child in &view.children {
        match child.state {
            State::Ready => {
                let node = child.nodes.first().map(|node| node.node_id.as_str());
                *ready.entry(node).or_default() += 1;
            }
            State::Pending | State::Indeterminate if !ended => {}
            State::Pending | State::Indeterminate | State::Rejected => {
                let answer = child
                    .error
                    .as_ref()
                    .map_or_else(|| PublicCode::CapacityUnavailable.answer(), public_answer);
                failures
                    .entry((answer.code.as_str(), answer.retryable))
                    .or_insert((answer.code, 0))
                    .1 += 1;
            }
        }
    }
    let requested = count(view.children.len());
    let started = ready.values().sum();
    let failed = failures.values().map(|(_, count)| count).sum();
    Some(public::ForkProgress {
        requested,
        ready: started,
        failed,
        pending: requested.saturating_sub(started).saturating_sub(failed),
        ready_nodes: count(ready.len()),
        max_ready_per_node: ready.values().copied().max().unwrap_or(0),
        failures: failures
            .into_iter()
            .map(|((_, retryable), (code, count))| public::ForkFailure {
                code: public_code(code),
                retryable,
                count,
            })
            .collect(),
    })
}

/// The result a fork operation answers when the store recorded none: its checkpoint and the
/// children that started.
fn fork_result(
    view: &internal::InternalOperationView,
) -> Option<std::collections::HashMap<String, serde_json::Value>> {
    if view.kind != internal::OperationKind::Fork {
        return None;
    }
    let mut result = std::collections::HashMap::new();
    if let Some(stage) = &view.artifact_stage {
        result.insert(
            "artifact_id".to_owned(),
            serde_json::Value::String(stage.artifact_id.clone()),
        );
    }
    let children: Vec<serde_json::Value> = view
        .children
        .iter()
        .filter(|c| c.state == internal::OperationChildState::Ready)
        .filter_map(|c| c.sandbox_id.clone().map(serde_json::Value::String))
        .collect();
    if !view.children.is_empty() {
        result.insert("sandbox_ids".to_owned(), serde_json::Value::Array(children));
    }
    Some(result)
}

/// The public snapshot of a cluster operation.
pub fn operation(view: &internal::InternalOperationView) -> Result<public::Operation> {
    let resource = match (view.kind, &view.sandbox_id) {
        (_, Some(sandbox)) => public::OperationResource {
            kind: public::operation_resource::Kind::Sandbox,
            id: sandbox.clone(),
        },
        (internal::OperationKind::ToolkitBuild, None) => public::OperationResource {
            kind: public::operation_resource::Kind::Toolkit,
            id: view
                .artifact_stage
                .as_ref()
                .map(|stage| stage.artifact_id.clone())
                .unwrap_or_default(),
        },
        (_, None) => public::OperationResource {
            kind: public::operation_resource::Kind::Template,
            id: view
                .artifact_stage
                .as_ref()
                .map(|stage| stage.artifact_id.clone())
                .unwrap_or_default(),
        },
    };
    let error = view.error.as_ref().map(|error| {
        let detail = error.public_detail.as_deref();
        let answer = public_answer(error);
        public::ErrorBody {
            code: public_code(answer.code),
            message: crate::error::peer_message(error.code, answer, detail, None),
            retryable: answer.retryable,
            request_id: error.request_id.to_string(),
            sandbox_ids: None,
            retry_after_ms: None,
        }
    });
    Ok(public::Operation {
        operation_id: view.operation_id.to_string(),
        kind: operation_kind(view.kind),
        state: operation_state(view.status),
        revision: view.revision,
        resource,
        result: view
            .result
            .clone()
            .or_else(|| fork_result(view))
            .map(|r| serde_json::Value::Object(r.into_iter().collect())),
        fork: fork_progress(view),
        error,
        created_at_ms: millis(view.created_at),
        updated_at_ms: millis(view.updated_at),
    })
}

#[cfg(test)]
#[path = "convert.test.rs"]
mod tests;
