//! A template publication's pass (`template_publish`): the API server asked the source's node to
//! publish the sandbox as a template; the pass reads that publication's disposition at the source
//! node and ends the operation when the node failed it.
//!
//! Recording the published version (and its source's memory) needs the registration's inputs the
//! node's answer and the plan do not carry, so an applied publication stays open in its
//! finalizing phase until the operation's deadline; see the crate's report.

use agentrun_internal_api::models::{
    Disposition, InternalErrorCode, InternalOperationView, NodeOperationPhase, OperationPhase,
};

use crate::context::{Context, Ports};
use crate::error::{MalformedSnafu, Result};
use crate::nodes::NodeApi;
use crate::reconcile::{Lease, fail_with, internal_error, milestone};
use crate::registry::Registry;

/// Drives one template publication as far as the worker can.
pub async fn pass<P: Ports>(
    ctx: &Context<P>,
    registry: &Registry,
    lease: &Lease,
    view: InternalOperationView,
) -> Result<()> {
    let plan = view.coordinator_plan.as_ref();
    let (Some(publish), Some(source)) = (
        plan.and_then(|p| p.template_publish.clone()),
        plan.and_then(|p| p.source_node.clone()),
    ) else {
        return MalformedSnafu {
            what: "a template publication",
            reason: "the plan names no publication or no source node".to_owned(),
        }
        .fail();
    };
    let Some(target) = registry.target(&source) else {
        return Ok(());
    };
    let operation = publish.request.mutation.operation_id;
    let Ok(disposition) = ctx.nodes.disposition(&target, operation).await else {
        return Ok(());
    };
    let failed = disposition.phase == NodeOperationPhase::Failed
        || matches!(
            disposition.disposition,
            Disposition::NotApplied | Disposition::Gone
        );
    if failed {
        let error = disposition.error.clone().unwrap_or_else(|| {
            internal_error(
                InternalErrorCode::PublicationFailed,
                "the template publication did not apply",
                false,
            )
        });
        return fail_with(&ctx.store, lease, &view, error).await.map(|_| ());
    }
    let applied =
        disposition.disposition == Disposition::Applied && disposition.template_published.is_some();
    if applied && view.phase != OperationPhase::Finalizing {
        tracing::warn!(
            operation_id = %view.operation_id,
            "a template publication applied; its version waits to be recorded"
        );
        milestone(&ctx.store, lease, &view, |u| {
            u.phase = OperationPhase::Finalizing
        })
        .await?;
    }
    Ok(())
}
