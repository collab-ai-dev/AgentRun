//! Identities that are UUIDs: operations, executions, instances, epochs, requests, offers and
//! archive attempts, with every derivation of an operation.

use crate::digest::SemanticDigest;
use crate::hash::{SharedHash, follow_on, v8};
use crate::names::TenantId;
use crate::sandbox::SandboxId;
use crate::uuid::{Uuid, uuid_identity};

uuid_identity!(
    /// An operation's ID. A mutation's is derived from its idempotency key; a create's is a
    /// random UUIDv7 the API server mints.
    OperationId,
    "operation",
    None
);

uuid_identity!(
    /// A boot incarnation of a host: a UUIDv7 layout whose time is the host's boot time.
    InstanceId,
    "instance",
    Some(7)
);

uuid_identity!(
    /// One start of the control process: a random UUIDv7.
    ProcessEpoch,
    "process epoch",
    None
);

uuid_identity!(
    /// One run of a sandbox. Internal: a public response may show it for correlation only.
    ExecutionId,
    "execution",
    None
);

uuid_identity!(
    /// A request's ID, minted by the first receiver when a request carries none. Never part of
    /// a semantic digest or an identity.
    RequestId,
    "request ID",
    None
);

uuid_identity!(
    /// A ready offer a node mints.
    OfferId,
    "offer",
    None
);

uuid_identity!(
    /// An archive attempt: a random UUIDv7 a node mints when the attempt starts and at each
    /// retry. It is not an artifact ID.
    ArchiveAttemptId,
    "archive attempt",
    Some(7)
);

uuid_identity!(
    /// The `copy` of a physical copy: a UUIDv7 the uploader mints for each upload of an object.
    CopyId,
    "physical copy",
    Some(7)
);

uuid_identity!(
    /// A scheduler replica's instance: a node addresses each settled create to the replica that
    /// sent it.
    SchedulerInstanceId,
    "scheduler instance",
    None
);

uuid_identity!(
    /// A wait ticket a scheduler places on a node for an operation it could not place at once.
    WaitTicketId,
    "wait ticket",
    None
);

impl OperationId {
    /// A create's operation: a random UUIDv7 whose hint is the receipt time.
    pub fn new_create() -> Self {
        OperationId::from_uuid(Uuid::now_v7())
    }

    /// A mutation that carries an idempotency key: `v8(H("agentrun-mutation", tenant,
    /// resource, key))`. `resource` is the target's text: a sandbox ID, a template name, the
    /// target's own ID, `{policy_id}@{version}`, or the collection name for a route that makes
    /// a new resource. A key reused on another resource is another operation.
    pub fn mutation(tenant: TenantId, resource: &str, key: &str) -> Self {
        let d = SharedHash::new("agentrun-mutation")
            .bytes(tenant.as_ascii())
            .text(resource)
            .text(key)
            .finish();
        OperationId::from_uuid(v8(&d))
    }

    /// An archived-resume attempt at tenancy `tenancy` (the archived anchor's tenancy plus
    /// one): `v8(H("agentrun-resume-attempt", request operation, tenancy))`.
    pub fn resume_attempt(request_operation: OperationId, tenancy: u64) -> Self {
        let d = SharedHash::new("agentrun-resume-attempt")
            .uuid(request_operation.uuid())
            .u64(tenancy)
            .finish();
        OperationId::from_uuid(v8(&d))
    }

    /// A handoff's pause of its source: `v8(H("agentrun-handoff-pause", migration operation))`.
    pub fn handoff_pause(migration_operation: OperationId) -> Self {
        let d = SharedHash::new("agentrun-handoff-pause")
            .uuid(migration_operation.uuid())
            .finish();
        OperationId::from_uuid(v8(&d))
    }

    /// A node's own pause: `v8(H("agentrun-own-pause", sandbox, cause, anchor, attempt))`.
    /// `anchor` is the moment that makes the pause the one it is (the expiry deadline, or the
    /// time the sandbox went quiet); `attempt` counts from 0.
    pub fn own_pause(sandbox: SandboxId, cause: OwnPauseCause, anchor: i64, attempt: u32) -> Self {
        let d = SharedHash::new("agentrun-own-pause")
            .text(&sandbox.to_string())
            .text(cause.as_str())
            .i64(anchor)
            .u32(attempt)
            .finish();
        OperationId::from_uuid(v8(&d))
    }

    /// A node's internal kill: `v8(H("agentrun-internal-kill", what, sandbox))`. The same kill
    /// asked again carries the same ID.
    pub fn internal_kill(kill: &InternalKill, sandbox: SandboxId) -> Self {
        let d = SharedHash::new("agentrun-internal-kill")
            .text(&kill.what())
            .text(&sandbox.to_string())
            .finish();
        OperationId::from_uuid(v8(&d))
    }

    /// A traffic resume of a paused run:
    /// `v8(H("agentrun-traffic-resume", sandbox, tenancy, execution))`.
    pub fn traffic_resume(sandbox: SandboxId, tenancy: u64, execution: ExecutionId) -> Self {
        let d = SharedHash::new("agentrun-traffic-resume")
            .text(&sandbox.to_string())
            .u64(tenancy)
            .uuid(execution.uuid())
            .finish();
        OperationId::from_uuid(v8(&d))
    }

    /// A replica round: `v8(H("agentrun-replica-round", sandbox, tenancy, round))`.
    pub fn replica_round(sandbox: SandboxId, tenancy: u64, round: u64) -> Self {
        let d = SharedHash::new("agentrun-replica-round")
            .text(&sandbox.to_string())
            .u64(tenancy)
            .u64(round)
            .finish();
        OperationId::from_uuid(v8(&d))
    }

    /// A warm refill after a take, following the take's operation `source`: it keeps a v7
    /// source's time hint, and takes `fallback_ms` (the API server's clock) otherwise.
    pub fn warm_refill(source: OperationId, fallback_ms: u64) -> Self {
        let d = SharedHash::new("agentrun-warm-refill")
            .uuid(source.uuid())
            .finish();
        OperationId::from_uuid(follow_on(source.uuid(), fallback_ms, &d))
    }

    /// A warm stock create the warm controller asks of the API server:
    /// `v8(H("agentrun-warm-stock-create", tenant, fence, epoch, counter))`, `fence` the
    /// controller's tenure fence (u64), `epoch` its process start and `counter` a u64 it counts
    /// within that start. No clock is an input, so a retry of one create names one operation and
    /// two starts of the controller never share one.
    pub fn warm_stock_create(
        tenant: TenantId,
        fence: u64,
        epoch: ProcessEpoch,
        counter: u64,
    ) -> Self {
        let d = SharedHash::new("agentrun-warm-stock-create")
            .bytes(tenant.as_ascii())
            .u64(fence)
            .uuid(epoch.uuid())
            .u64(counter)
            .finish();
        OperationId::from_uuid(v8(&d))
    }

    /// The resize that follows a resume naming a size: `v8(H("agentrun-resume-resize", resume))`,
    /// so a retried resume resizes once.
    pub fn resume_resize(resume: OperationId) -> Self {
        let d = SharedHash::new("agentrun-resume-resize")
            .uuid(resume.uuid())
            .finish();
        OperationId::from_uuid(v8(&d))
    }

    /// The idempotency key of the migration an evacuation starts:
    /// `evac-{instance}-{sandbox}-{window}`, `window` the admin worker's Unix time in seconds
    /// divided by 60. Another try after one that failed has `-{failed_at}` behind it, the time in
    /// Unix milliseconds that the evacuation's row gives that failure.
    pub fn evacuation_key(
        instance: InstanceId,
        sandbox: SandboxId,
        unix_secs: u64,
        failed_at: Option<i64>,
    ) -> String {
        let window = unix_secs / 60;
        match failed_at {
            None => format!("evac-{instance}-{sandbox}-{window}"),
            Some(at) => format!("evac-{instance}-{sandbox}-{window}-{at}"),
        }
    }
}

impl ExecutionId {
    /// A create's execution: a random UUIDv7 the node mints.
    pub fn new_v7() -> Self {
        ExecutionId::from_uuid(Uuid::now_v7())
    }

    /// A local resume's execution is its operation ID, so recovery that retries the resume
    /// keeps one execution.
    pub fn of_local_resume(operation: OperationId) -> Self {
        ExecutionId::from_uuid(operation.uuid())
    }

    /// An archived restore's execution: `v8(H("agentrun-resume-execution", attempt))`.
    pub fn resume_execution(attempt_operation: OperationId) -> Self {
        let d = SharedHash::new("agentrun-resume-execution")
            .uuid(attempt_operation.uuid())
            .finish();
        ExecutionId::from_uuid(v8(&d))
    }
}

impl InstanceId {
    /// The instance of a host boot: a UUIDv7 layout whose time is `btime_secs * 1000` and whose
    /// other bits are bytes 6..16 of the boot ID, with version and variant set.
    pub fn from_boot(btime_secs: u64, boot_id: Uuid) -> Self {
        let mut b = *boot_id.as_bytes();
        let t = btime_secs.saturating_mul(1000).to_be_bytes();
        b[0..6].copy_from_slice(&t[2..8]);
        b[6] = (b[6] & 0x0f) | 0x70;
        b[8] = (b[8] & 0x3f) | 0x80;
        InstanceId::from_uuid(Uuid::from_bytes(b))
    }
}

impl ProcessEpoch {
    /// A new process epoch: a random UUIDv7.
    pub fn new_v7() -> Self {
        ProcessEpoch::from_uuid(Uuid::now_v7())
    }
}

impl RequestId {
    /// A new request ID: a random UUIDv7.
    pub fn new_v7() -> Self {
        RequestId::from_uuid(Uuid::now_v7())
    }
}

impl OfferId {
    /// A new ready offer: a random UUIDv7.
    pub fn new_v7() -> Self {
        OfferId::from_uuid(Uuid::now_v7())
    }
}

impl ArchiveAttemptId {
    /// A new archive attempt: a random UUIDv7.
    pub fn new_v7() -> Self {
        ArchiveAttemptId::from_uuid(Uuid::now_v7())
    }
}

impl SchedulerInstanceId {
    /// A new scheduler instance: a random UUIDv7.
    pub fn new_v7() -> Self {
        SchedulerInstanceId::from_uuid(Uuid::now_v7())
    }
}

impl WaitTicketId {
    /// A new wait ticket: a random UUIDv7.
    pub fn new_v7() -> Self {
        WaitTicketId::from_uuid(Uuid::now_v7())
    }
}

impl CopyId {
    /// A new physical copy: a random UUIDv7.
    pub fn new_v7() -> Self {
        CopyId::from_uuid(Uuid::now_v7())
    }
}

/// The cause of a node's own pause.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OwnPauseCause {
    /// The sandbox reached its expiry deadline and pauses.
    ExpiryPause,
    /// The sandbox was idle.
    AutoPause,
    /// The disk-only pause after a hook aborted the expiry pause.
    ExpiryDiskPause,
    /// The network slot of the run was lost: the next run has another.
    NetworkLost,
}

impl OwnPauseCause {
    /// The cause's text in the derivation.
    pub const fn as_str(self) -> &'static str {
        match self {
            OwnPauseCause::ExpiryPause => "expiry-pause",
            OwnPauseCause::AutoPause => "auto-pause",
            OwnPauseCause::ExpiryDiskPause => "expiry-disk-pause",
            OwnPauseCause::NetworkLost => "network-lost",
        }
    }
}

/// A kill the node asks of itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum InternalKill {
    /// The kill that ends a failed archived restore.
    EndFailedRestore { operation: OperationId },
    /// The kill that discards a superseded run.
    DiscardSupersededRun {
        tenancy: u64,
        execution: ExecutionId,
    },
}

impl InternalKill {
    /// The `what` of the derivation.
    pub fn what(&self) -> String {
        match self {
            InternalKill::EndFailedRestore { operation } => {
                format!("end-failed-restore/{operation}")
            }
            InternalKill::DiscardSupersededRun { tenancy, execution } => {
                format!("discard-superseded-run/{tenancy}/{execution}")
            }
        }
    }

    /// The kill's request digest: the SHA-256 of `what` and the sandbox ID joined by `/`.
    pub fn request_digest(&self, sandbox: SandboxId) -> SemanticDigest {
        SemanticDigest::of_bytes(format!("{}/{}", self.what(), sandbox).as_bytes())
    }
}

#[cfg(test)]
#[path = "operation.test.rs"]
mod tests;
