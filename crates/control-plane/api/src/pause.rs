//! A pause, as its plan says: a local one, a local one its node archives later, or an archived
//! one.
//!
//! The node ends the first two within its answer. An archived pause goes on after it, so it is a
//! cluster operation, and one that nothing can end must never be written. The operation is written
//! only once a node has said that it runs the sandbox, it carries a deadline, and the node's final
//! refusal ends it.
//!
//! | A crash, or a lost answer, after | Leaves | Who ends it |
//! |---|---|---|
//! | the operation was written | an open operation | the caller's repeat sends the pause again under it; else its deadline |
//! | the node journaled the pause | an operation that its node commits | the node; a repeat is answered the operation |
//! | the node refused for good | an operation no node works on | the caller's repeat, refused again; else its deadline |

use agentrun_api::models as public;
use agentrun_cp_rules::pause::{ArchivePolicy, PauseAsk, PausePlan, pause_plan};
use agentrun_domain::IdempotencyKey;
use agentrun_error::{OperationKind, PublicCode};
use agentrun_identity::{DigestRoute, OperationId, SandboxId};
use agentrun_internal_api::models::{self as internal, SandboxAnchor};
use agentrun_internal_api::path::InternalPath;
use http::{Method, StatusCode};

use crate::answer::same_shape;
use crate::convert;
use crate::error::{ApiError, Result};
use crate::nodes;
use crate::policy::TenantCaller;
use crate::service::{
    ApiService, OwnerCall, Paused, Reply, Sent, mutation, no_node, operation_deadline, uuid_of,
};
use crate::store::{decode_reply, encode};

fn archive_policy(policy: &internal::TenantPolicy) -> ArchivePolicy {
    ArchivePolicy {
        target: policy.archive_target,
        after_secs: policy.archive_after_secs,
    }
}

/// How long after a pause that a node takes on its own (an expiry, an idle sandbox) it archives
/// the sandbox: none where the tenant archives nothing.
pub(crate) fn own_pause_delay(policy: &internal::TenantPolicy) -> Option<u64> {
    archive_policy(policy).delay()
}

/// An archived pause on its way.
struct ArchivedPause<'a> {
    caller: &'a TenantCaller,
    sandbox: SandboxId,
    key: &'a IdempotencyKey,
    operation: OperationId,
    digest: String,
}

impl ApiService {
    /// Pauses a sandbox: a local pause answers the record, an archived one the operation.
    pub async fn pause(
        &self,
        caller: &TenantCaller,
        sandbox: SandboxId,
        request: public::PauseRequest,
        key: &IdempotencyKey,
    ) -> Result<Reply<Paused>> {
        let policy = &caller.policy;
        let plan = pause_plan(
            PauseAsk {
                retention: request
                    .retention
                    .map(|retention| same_shape("pause retention", &retention))
                    .transpose()?,
                archive_after_secs: request.archive_after_secs,
            },
            archive_policy(policy),
        )
        .map_err(|refused| ApiError::refused(refused.code(), refused.to_string()))?;
        let hook_timeout_ms = request
            .hook_timeout_ms
            .map(|ms| {
                u32::try_from(ms).map_err(|_| {
                    ApiError::refused(PublicCode::InvalidRequest, "hook_timeout_ms is too large")
                })
            })
            .transpose()?;
        let (operation, mutation) = mutation(
            caller.tenant,
            &sandbox,
            DigestRoute::SandboxesPause,
            &request,
            key,
        )?;
        let digest = mutation.operation_digest.clone();
        let (retention, archive_after_secs) = plan.of_node();
        let node_request = internal::NodePauseRequest {
            mutation,
            kind: match request.kind {
                Some(kind) => same_shape("pause kind", &kind)?,
                None => internal::PauseKind::Memory,
            },
            retention,
            reuse: None,
            archive_after_secs,
            archive_target: Some(policy.archive_target),
            memory_compression: request
                .memory_compression
                .map(|c| same_shape("memory compression", &c))
                .transpose()?,
            handoff: None,
            hook_timeout_ms,
            drop_page_cache: request.drop_page_cache,
        };
        let body = encode("pause", &node_request)?;
        let path = InternalPath::new("/internal/v1/sandboxes")
            .segment(sandbox)
            .verb("pause");
        let call = OwnerCall {
            method: Method::POST,
            path: &path,
            deadline: nodes::pause_deadline(request.hook_timeout_ms),
        };
        if plan == PausePlan::Archived {
            let pause = ArchivedPause {
                caller,
                sandbox,
                key,
                operation,
                digest,
            };
            return self.pause_archived(&pause, call, body).await;
        }
        let (node, reply) = match self.send_owner(caller, sandbox, call, Some(body)).await? {
            Sent::Node(node, reply) => (node, reply),
            Sent::NoNode(anchor) => return Err(no_node(&anchor)),
        };
        let record: internal::NodeSandboxRecord = decode_reply(node.peer(), &reply)?;
        self.owner().publish(&node, &record);
        Ok(Reply {
            status: StatusCode::OK,
            body: Paused::Record(Box::new(convert::record(
                &record,
                Some(&node.data_plane_address),
            )?)),
            replayed: nodes::replayed(&reply),
        })
    }

    async fn pause_archived(
        &self,
        pause: &ArchivedPause<'_>,
        call: OwnerCall<'_>,
        body: Vec<u8>,
    ) -> Result<Reply<Paused>> {
        let (caller, sandbox) = (pause.caller, pause.sandbox);
        if sandbox.tenant() != caller.tenant {
            return Err(ApiError::refused(PublicCode::NotFound, "no such sandbox"));
        }
        // The operation comes before the owner: its archive may have committed since the caller
        // first asked, and the sandbox then has no owner to answer the repeat.
        let known = self.store().operation(uuid_of(pause.operation)).await?;
        let repeated = known.is_some();
        let answer = |view: &internal::InternalOperationView, replayed| {
            Ok(Reply {
                status: StatusCode::ACCEPTED,
                body: Paused::Operation(Box::new(convert::operation(view)?)),
                replayed,
            })
        };
        let view = match known {
            Some(view) if view.request_digest != pause.digest => {
                return Err(ApiError::refused(
                    PublicCode::IdempotencyConflict,
                    "the idempotency key was used with another request",
                ));
            }
            Some(view) if crate::migration::terminal(view.status) => return answer(&view, true),
            Some(view) => view,
            None => {
                self.owner_node(caller, sandbox).await?;
                self.create_pause(pause).await?
            }
        };
        let refused = match self.send_owner(caller, sandbox, call, Some(body)).await {
            Ok(Sent::Node(node, reply)) => {
                if reply.status == StatusCode::OK {
                    self.owner()
                        .publish(&node, &decode_reply(node.peer(), &reply)?);
                }
                return answer(&view, repeated || nodes::replayed(&reply));
            }
            Ok(Sent::NoNode(anchor)) => {
                // The archive of this very pause may have committed since the operation was read:
                // the commit ends the operation with the anchor. One that is still open is not the
                // archive's, and no node will end it.
                if matches!(*anchor, SandboxAnchor::ArchivedAnchor(_))
                    && let Some(view) = self.store().operation(view.operation_id).await?
                    && crate::migration::terminal(view.status)
                {
                    return answer(&view, true);
                }
                no_node(&anchor)
            }
            Err(refused) => refused,
        };
        if refused.is_final() {
            self.end_pause(&view, &refused).await;
        }
        Err(refused)
    }

    async fn create_pause(
        &self,
        pause: &ArchivedPause<'_>,
    ) -> Result<internal::InternalOperationView> {
        let ttl = self.archive_settings().pause_operation_ttl.as_millis();
        let request = internal::OperationCreateRequest {
            operation_id: uuid_of(pause.operation),
            tenant_id: pause.caller.tenant.to_string(),
            idempotency_key: pause.key.as_str().to_owned(),
            request_digest: pause.digest.clone(),
            sandbox_id: Some(pause.sandbox.to_string()),
            kind: internal::OperationKind::Pause,
            requested_completion: internal::RequestedCompletion::ArchiveCommitted,
            coordinator_plan: None,
            artifact_stage: None,
            children: Vec::new(),
            deadline: operation_deadline(self, i64::try_from(ttl).unwrap_or(i64::MAX)),
        };
        let (view, _) = self.store().create_operation(&request).await?;
        Ok(view)
    }

    /// Ends the operation of a pause that no node will work on. One that ended meanwhile stays as
    /// it is, and one that this misses ends at its deadline.
    async fn end_pause(&self, view: &internal::InternalOperationView, refused: &ApiError) {
        let answer = refused.public_answer(OperationKind::Other);
        let failure = internal::OperationFailureRequest {
            error: internal::InternalError {
                code: same_shape("error code", &answer.code.to_string())
                    .unwrap_or(internal::InternalErrorCode::Internal),
                message: refused.public_message(OperationKind::Other),
                public_detail: Some(refused.public_message(OperationKind::Other)),
                request_id: OperationId::new_create().uuid(),
                ..internal::InternalError::default()
            },
            caller: None,
        };
        let path = InternalPath::new("/internal/v1/operations")
            .segment(view.operation_id)
            .fixed("failure");
        let ended = async {
            let body = encode("operation failure", &failure)?;
            self.store()
                .call::<internal::InternalOperationView>(Method::POST, &path, Some(body))
                .await
        };
        if let Err(error) = ended.await {
            tracing::warn!(
                operation = %view.operation_id, error = ?error,
                "a refused pause's operation stays open until its deadline"
            );
        }
    }
}
