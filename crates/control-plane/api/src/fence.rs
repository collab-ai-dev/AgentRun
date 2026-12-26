//! The fence between a node's answer and the caller. A node's answer to a create or a take
//! becomes a signed ticket, a directory entry, or a kill sent with the control plane's authority,
//! so what this replica does with it depends on what it asked, never on what it was told: a
//! compromised node, an old incarnation or a mixed-up answer names a sandbox of its own or none.
//!
//! Two steps, in this order. [`own`] says whether the sandbox can be this operation's at all: it
//! reads the ID alone, which both sides derive. Where it cannot, nothing is done to the sandbox:
//! no ticket, no entry and no kill, since it may be another tenant's. [`fit`] then reads the
//! record of a sandbox that is the caller's own: one that is of no use is killed.

use agentrun_cp_placement::engine::Born;
use agentrun_identity::{InstanceId, OperationId, SandboxId, TenantId};
use agentrun_internal_api::models as internal;

use crate::metrics::{API_METRICS, NodeAnswerLabel};
use crate::nodes::NodeEntry;

/// What a create asked of the node that answers it.
#[derive(Clone, Copy, Debug)]
pub struct Asked<'a> {
    /// The caller's tenant.
    pub tenant: TenantId,
    /// The operation.
    pub operation: OperationId,
    /// How the sandbox came to be: stock carries the ID of the operation that built it.
    pub born: Born,
    /// The node, as the registry admits it.
    pub node: &'a NodeEntry,
}

impl Asked<'_> {
    /// The sandbox an attempt of the operation names at the node.
    pub fn derived(&self) -> SandboxId {
        SandboxId::create_attempt(
            self.tenant,
            self.operation,
            InstanceId::from_uuid(self.node.instance),
            self.node.tag,
        )
    }
}

/// Whether `sandbox` can be what `asked` asked for, or the field that says it is not.
pub fn own(asked: &Asked<'_>, sandbox: SandboxId) -> Result<(), &'static str> {
    if sandbox.tenant() != asked.tenant {
        return Err("tenant");
    }
    if sandbox.tag() != asked.node.tag {
        return Err("tag");
    }
    match asked.born {
        // Built earlier, by an operation this one does not know.
        Born::Stock => Ok(()),
        Born::Attempt | Born::Build if sandbox == asked.derived() => Ok(()),
        Born::Attempt | Born::Build => Err("operation"),
    }
}

/// Whether `record` is of `sandbox`, new-born and running at the node `asked` asked, or the first
/// field that says it is not. A birth has exactly this form, and so has a sandbox a take was
/// given: one that still carries a stock key was not taken.
pub fn fit(
    asked: &Asked<'_>,
    sandbox: SandboxId,
    record: &internal::NodeSandboxRecord,
) -> Result<(), &'static str> {
    let number = |text: &str| text.parse::<u64>().ok();
    let node = asked.node;
    let tests = [
        ("sandbox_id", record.sandbox_id == sandbox.to_string()),
        ("tenant_id", record.tenant_id == asked.tenant.as_str()),
        (
            "owner",
            record.owner.node_id == node.node_id.as_str()
                && record.owner.instance_uid == node.instance,
        ),
        (
            "state",
            record.state == internal::NodeSandboxLifecycle::Running,
        ),
        ("tenancy", number(&record.tenancy) == Some(0)),
        ("seq", number(&record.seq).is_some_and(|seq| seq > 0)),
        ("execution_id", record.execution_id.is_some()),
        ("warm_key", record.warm_key.is_none()),
    ];
    match tests.into_iter().find(|(_, passed)| !passed) {
        Some((field, _)) => Err(field),
        None => Ok(()),
    }
}

/// Counts and logs an answer that is not used, and what is wrong with it.
pub fn refused(asked: &Asked<'_>, verdict: NodeAnswerLabel, field: &'static str, sandbox: &str) {
    API_METRICS.node_answers_refused_total.with(verdict).inc();
    let (node, operation) = (&asked.node.node_id, asked.operation);
    match verdict {
        NodeAnswerLabel::Foreign => {
            tracing::error!(%node, %operation, %sandbox, field, "a node answered with a sandbox it was not asked for; nothing is done to it");
        }
        NodeAnswerLabel::Unfit => {
            tracing::warn!(%node, %operation, %sandbox, field, "a node's sandbox is of no use to its caller; it is killed");
        }
    }
}

#[cfg(test)]
#[path = "fence.test.rs"]
mod tests;
