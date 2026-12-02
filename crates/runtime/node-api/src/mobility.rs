//! The node's mobility routes: the source's handoff pause, the target's inbound hold and its
//! hold of a handoff's closure.
//!
//! - A pause that carries a handoff plan is the source's handoff: the plan is kept unchanged in
//!   the archive row, and the node commits it itself (`archives:handoff`).
//! - `:hold-inbound` charges the guest's room as an offer under the migration for its ceiling;
//!   `:release-inbound` gives it back.
//! - `artifacts/{id}:hold` is the target's hold of the closure before the commit: it refuses a
//!   CPU template the node has not qualified and an agent wire it does not restore. The closure's
//!   bytes are read at the restore from the publication the handoff stored.

use std::time::Duration;

use agentrun_identity::{OperationId, SandboxId, SemanticDigest};
use agentrun_internal_api::models as internal;
use agentrun_launch::SandboxDemand;
use agentrun_node::{HandoffRecord, LaneKind, Mutation};
use agentrun_vmm_driver::Driver;
use axum::response::Response;
use http::StatusCode;
use snafu::ResultExt;

use crate::answer::json;
use crate::boundary::internal as decode;
use crate::error::{IdentitySnafu, NodeApiError, Result};
use crate::record::{disk_mib, node_record};
use crate::server::Shared;

/// The shortest replica period a start admits.
pub const MIN_REPLICA_PERIOD_SECS: u64 = 30;

/// The handoff a plan asks of this node, as the engine keeps it.
pub(crate) fn handoff_record(plan: &internal::HandoffPlan) -> Result<HandoffRecord> {
    let (running, stop_timeout_secs) = match &plan.mode {
        internal::HandoffMode::HandoffRunningMode(mode) => {
            (true, u64::from(mode.stop_timeout_secs))
        }
        internal::HandoffMode::HandoffPausedMode(_) => (false, 0),
    };
    Ok(HandoffRecord {
        plan: serde_json::to_value(plan)
            .map_err(|error| NodeApiError::invalid(format!("a handoff plan: {error}")))?,
        migration: plan.migration_id,
        running,
        stop_timeout_secs,
        stopped_at_ms: 0,
    })
}

/// The plan an engine's handoff record keeps.
pub fn handoff_plan(record: &HandoffRecord) -> Result<internal::HandoffPlan> {
    serde_json::from_value(record.plan.clone())
        .map_err(|error| NodeApiError::invalid(format!("a kept handoff plan: {error}")))
}

/// The source's pause of a handoff: the engine stops (a running plan) or keeps (a paused one)
/// the guest and commits the handoff itself.
pub(crate) async fn handoff_pause<D: Driver + 'static>(
    shared: &Shared<D>,
    sandbox: SandboxId,
    request: &internal::NodePauseRequest,
    plan: &internal::HandoffPlan,
) -> Result<Response> {
    let mutation = Mutation {
        operation_id: OperationId::from_uuid(request.mutation.operation_id),
        digest: SemanticDigest::parse(&request.mutation.operation_digest).context(
            IdentitySnafu {
                what: "operation digest",
            },
        )?,
        run: None,
    };
    let record = handoff_record(plan)?;
    let owner = shared.owner.clone();
    let view = shared
        .run(LaneKind::Mutations, move |engine| {
            let view = engine.handoff_pause(sandbox, mutation, record)?;
            node_record(&view, &owner, disk_mib(engine, &view))
        })
        .await?;
    Ok(json(StatusCode::OK, &view))
}

/// `:hold-inbound`.
pub(crate) async fn hold_inbound<D: Driver + 'static>(
    shared: &Shared<D>,
    sandbox: SandboxId,
    body: &[u8],
) -> Result<Response> {
    let request: internal::NodeInboundHoldRequest = decode(body)?;
    let demand = SandboxDemand {
        vcpus: request.resources.vcpus,
        memory_mib: request.resources.mem_mib,
        disk_mib: request.resources.disk_mib,
        scratch_mib: 0,
        native_network: request.egress_mode == internal::EgressMode::Native,
    };
    let ceiling = Duration::from_secs(u64::from(request.ceiling_secs.max(1)));
    let migration = request.migration_id;
    let held_before = shared
        .run(LaneKind::Mutations, move |engine| {
            if engine
                .get(sandbox)
                .is_ok_and(|view| !matches!(view.state(), agentrun_node_store::NodeState::Ended))
            {
                return Err(NodeApiError::refused(
                    agentrun_error::InternalCode::Conflict,
                    "the node holds a run of the sandbox: it is no target of its move",
                ));
            }
            Ok(engine.hold_inbound(migration, demand, ceiling)?)
        })
        .await?;
    Ok(json(
        StatusCode::OK,
        &internal::NodeInboundHoldResult {
            migration_id: migration,
            held_before,
        },
    ))
}

/// `:release-inbound`.
pub(crate) async fn release_inbound<D: Driver + 'static>(
    shared: &Shared<D>,
    body: &[u8],
) -> Result<Response> {
    let request: internal::NodeInboundReleaseRequest = decode(body)?;
    let migration = request.migration_id;
    let released = shared
        .run(LaneKind::Mutations, move |engine| {
            Ok(engine.release_inbound(migration))
        })
        .await?;
    Ok(json(
        StatusCode::OK,
        &internal::NodeInboundReleaseResult { released },
    ))
}

/// `artifacts/{id}:hold`: the target's hold of a handoff's closure before the commit.
pub(crate) async fn artifact_hold<D: Driver + 'static>(
    shared: &Shared<D>,
    id: &str,
    body: &[u8],
) -> Result<Response> {
    let request: internal::NodeArtifactHoldRequest = decode(body)?;
    if request.held.artifact_id != id {
        return Err(NodeApiError::invalid(
            "the hold names another artifact than its path",
        ));
    }
    let own_template = shared.settings.cpu_template.clone();
    if !own_template.is_empty() && request.held.cpu_template != own_template {
        return Err(NodeApiError::refused(
            agentrun_error::InternalCode::Infeasible,
            format!(
                "the closure's CPU template {} is not qualified on this node",
                request.held.cpu_template
            ),
        ));
    }
    let now = u64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_millis())
            .unwrap_or(0),
    )
    .unwrap_or(u64::MAX);
    if request.deadline_at != 0 && request.deadline_at <= now {
        return Err(NodeApiError::refused(
            agentrun_error::InternalCode::Conflict,
            "the hold's deadline passed",
        ));
    }
    let artifact = agentrun_identity::ArtifactId::parse(&request.held.artifact_id)
        .context(IdentitySnafu { what: "artifact" })?;
    let already_held = shared
        .run(LaneKind::Reads, move |engine| {
            Ok(engine.holds_artifact(&artifact))
        })
        .await?;
    Ok(json(
        StatusCode::OK,
        &internal::NodeArtifactHoldResult {
            artifact_id: request.held.artifact_id,
            already_held,
            objects: 0,
            bytes: 0,
        },
    ))
}

#[cfg(test)]
#[path = "mobility.test.rs"]
mod tests;
