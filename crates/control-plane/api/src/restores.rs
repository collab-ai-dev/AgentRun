//! What a node is asked about the restore an anchor assigns to it: how it stands, that it may
//! never start, and that its run is discarded. A resume, a kill and a move ask alike.

use std::time::Duration;

use agentrun_identity::{ExecutionId, OperationId, SandboxId, Uuid};
use agentrun_internal_api::models as internal;
use agentrun_internal_api::path::InternalPath;
use agentrun_internal_api::validate::Validated;
use http::Method;
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::error::Result;
use crate::nodes::{NodeClient, NodeEntry};
use crate::store::{decode_reply, encode, refusal_of};

/// How long a node has for its answer: it only reads and writes its records.
const NODE_CALL: Duration = Duration::from_secs(10);

/// The restore of one attempt at one node.
#[derive(Clone, Copy, Debug)]
pub(crate) struct RestoreAt<'a> {
    pub client: &'a NodeClient,
    pub target: &'a NodeEntry,
    pub sandbox: SandboxId,
    pub tenancy: &'a str,
    pub operation_id: Uuid,
}

impl RestoreAt<'_> {
    /// How the restore stands, as its node says.
    pub async fn status(&self) -> Result<internal::NodeRestoreStatus> {
        let attempt = internal::NodeRestoreAttempt {
            tenancy: self.tenancy.to_owned(),
            operation_id: self.operation_id,
        };
        self.ask("restore-status", "restore status", &attempt).await
    }

    /// Has the node refuse every restore of the sandbox at this tenancy or below, which it does
    /// only where it has none: else it answers how that one stands.
    pub async fn fence(&self, lease_until: i64) -> Result<internal::NodeRestoreFenceOutcome> {
        let fence = internal::NodeRestoreFence {
            tenancy: self.tenancy.to_owned(),
            operation_id: self.operation_id,
            lease_until,
        };
        let answer: internal::NodeRestoreFenceAnswer =
            self.ask("fence-restore", "restore fence", &fence).await?;
        Ok(answer.outcome)
    }

    /// Has the node end the run of the attempt, where it holds one: its anchor moved on. Nothing
    /// waits for it: a run it misses ends at the obsolete-run check.
    pub async fn discard(&self) {
        let run = internal::NodeDiscardRunRequest {
            instance_uid: self.target.instance,
            tenancy: self.tenancy.to_owned(),
            execution_id: ExecutionId::resume_execution(OperationId::from_uuid(self.operation_id))
                .uuid(),
        };
        let discarded: Result<internal::NodeDiscardRunAnswer> = self
            .ask("discard-superseded-run", "run discard", &run)
            .await;
        match discarded {
            Ok(answer) => {
                tracing::debug!(sandbox = %self.sandbox, ?answer, "a reverted target's run");
            }
            Err(error) => {
                tracing::info!(sandbox = %self.sandbox, %error, "a reverted target's run was not discarded");
            }
        }
    }

    async fn ask<T: Validated + DeserializeOwned>(
        &self,
        verb: &'static str,
        what: &'static str,
        body: &impl Serialize,
    ) -> Result<T> {
        let path = InternalPath::new("/internal/v1/sandboxes")
            .segment(self.sandbox)
            .verb(verb);
        let body = Some(encode(what, body)?);
        let reply = self
            .client
            .send(self.target, Method::POST, &path, body, NODE_CALL)
            .await?;
        if !reply.status.is_success() {
            return Err(refusal_of(self.target.peer(), &reply));
        }
        decode_reply(self.target.peer(), &reply)
    }
}
