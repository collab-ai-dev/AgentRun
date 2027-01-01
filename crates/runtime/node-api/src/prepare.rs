//! The node's startup builds: `POST /internal/v1/templates:prepare-startup` starts one build an
//! operation and answers it `202`; the operation's disposition answers it from memory while it
//! runs and for [`KEPT`] after it ended.
//!
//! A build runs on a thread of its own, outside the engine's lanes:
//!
//! 1. A create of the template under its owner and the request's network boots the build
//!    sandbox, whose ID derives from the operation, and waits until its application is ready
//!    (a registered template the node does not hold is pulled first, as any registered start).
//! 2. The engine runs the commands that the template names for its build, settles, trims and sheds the guest, stops its reclaim, captures it into the
//!    staged artifact as a fork source with no children, and ends the sandbox whatever the
//!    capture did.
//! 3. The disposition names the sealed checkpoint; the cell's worker publishes and records it.
//!
//! A node that restarts forgets a build: its operation has no disposition, and the caller asks
//! again.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use agentrun_identity::{ArtifactId, InstanceId, NodeTag, OperationId, SandboxId, TenantId, Uuid};
use agentrun_internal_api::models as internal;
use agentrun_node::{Engine, StartupPrime};
use agentrun_vmm_driver::Driver;
use parking_lot::Mutex;
use snafu::ResultExt;

use crate::answer::{node_answer, request_id};
use crate::error::{IdentitySnafu, NodeApiError, Result};
use crate::record::Owner;
use crate::resolve::ArtifactResolver;
use crate::start::WorkloadStart;

/// How long an ended build is answered from memory.
pub const KEPT: Duration = Duration::from_secs(3_600);

/// The builds that run at once on a node; one more is refused, retryable.
pub const BUILDS_AT_ONCE: usize = 4;

#[derive(Clone, Debug)]
struct Run {
    disposition: internal::NodeOperationDisposition,
    ended: Option<Instant>,
}

/// The startup builds this process started.
#[derive(Debug, Default)]
pub struct StartupBuilds {
    runs: Mutex<ahash::AHashMap<Uuid, Run>>,
}

/// Now, Unix milliseconds.
pub(crate) fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| {
            i64::try_from(since.as_millis()).unwrap_or(i64::MAX)
        })
}

fn running(operation: Uuid) -> internal::NodeOperationDisposition {
    internal::NodeOperationDisposition {
        operation_id: operation,
        disposition: internal::Disposition::Indeterminate,
        phase: internal::NodeOperationPhase::Checkpointing,
        execution_id: None,
        sandbox: None,
        pause_sealed: None,
        fork_source_sealed: None,
        checkpoint_failure: None,
        error: None,
        updated_at: now_ms(),
        template_published: None,
    }
}

/// A build a request asks, checked: its sandbox, operation and staged checkpoint.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct BuildOrder {
    /// The build sandbox, derived from the operation as a create attempt is.
    pub(crate) sandbox: SandboxId,
    /// The build's operation.
    pub(crate) operation: OperationId,
    /// The staged checkpoint the capture is sealed as.
    pub(crate) artifact: ArtifactId,
}

/// Checks a request against the node `instance` of tag `tag`: a boot of a template under its
/// owner, whose build sandbox and checkpoint are the owner's and derive from the operation.
pub(crate) fn order_of(
    request: &internal::NodeTemplatePrepareRequest,
    instance: InstanceId,
    tag: NodeTag,
) -> Result<BuildOrder> {
    let tenant =
        TenantId::parse(&request.workload.tenant_id).context(IdentitySnafu { what: "tenant" })?;
    if request.mutation.tenant_id != request.workload.tenant_id {
        return Err(NodeApiError::invalid(
            "the build's operation and its workload name other tenants",
        ));
    }
    match &request.workload.start {
        internal::NodeStart::NodeBootRegistered(boot) if boot.warm.is_none() => {}
        internal::NodeStart::NodeBootConfigured(boot) if boot.warm.is_none() => {}
        _ => {
            return Err(NodeApiError::invalid(
                "a startup build boots its template, building no stock",
            ));
        }
    }
    let operation = OperationId::from_uuid(request.mutation.operation_id);
    let sandbox = SandboxId::create_attempt(tenant, operation, instance, tag);
    if request.sandbox_id != sandbox.to_string() {
        return Err(NodeApiError::invalid(format!(
            "the build of operation {operation} on this node boots {sandbox}, not {}",
            request.sandbox_id
        )));
    }
    let artifact = ArtifactId::parse(&request.artifact_id).context(IdentitySnafu {
        what: "the staged checkpoint",
    })?;
    if artifact.tenant() != tenant {
        return Err(NodeApiError::invalid(
            "the staged checkpoint is not the template owner's",
        ));
    }
    Ok(BuildOrder {
        sandbox,
        operation,
        artifact,
    })
}

/// Refuses a build asked of the class `asked` on a node whose class is not that: the checkpoint
/// would be of another class than its operation records. The node can have started again under
/// another VMM or CPU template since it was chosen.
pub(crate) fn check_class(
    asked: Option<&internal::NodeClass>,
    format: &internal::RestoreFormat,
    cpu_template: &str,
) -> Result<()> {
    let Some(asked) = asked else { return Ok(()) };
    let wanted = &asked.restore_format;
    let is_ours = wanted.family == format.family
        && wanted.revision == format.revision
        && (wanted.virt.is_none() || wanted.virt == format.virt)
        && cpu_template == asked.cpu_template;
    if is_ours {
        return Ok(());
    }
    Err(NodeApiError::refused(
        agentrun_error::InternalCode::NodeInfeasible,
        format!(
            "the build is for restore format {} revision {} under CPU template {}, and this node saves {} revision {} under {}",
            wanted.family,
            wanted.revision,
            asked.cpu_template,
            format.family,
            format.revision,
            cpu_template,
        ),
    ))
}

impl StartupBuilds {
    /// No build yet.
    pub fn new() -> Arc<StartupBuilds> {
        Arc::new(StartupBuilds::default())
    }

    /// The disposition of `operation`, where this process holds it.
    pub fn disposition(&self, operation: Uuid) -> Option<internal::NodeOperationDisposition> {
        let mut runs = self.runs.lock();
        runs.retain(|_, run| run.ended.is_none_or(|ended| ended.elapsed() < KEPT));
        runs.get(&operation).map(|run| run.disposition.clone())
    }

    /// Takes a place for `operation`: true where it starts now, false where it runs or ran
    /// already; refused, retryable, where every place is taken.
    pub(crate) fn admit(&self, operation: Uuid) -> Result<bool> {
        let mut runs = self.runs.lock();
        runs.retain(|_, run| run.ended.is_none_or(|ended| ended.elapsed() < KEPT));
        if runs.contains_key(&operation) {
            return Ok(false);
        }
        if runs.values().filter(|run| run.ended.is_none()).count() >= BUILDS_AT_ONCE {
            return Err(NodeApiError::refused(
                agentrun_error::InternalCode::CapacityUnavailable,
                format!("{BUILDS_AT_ONCE} startup builds run on this node: ask again"),
            ));
        }
        runs.insert(
            operation,
            Run {
                disposition: running(operation),
                ended: None,
            },
        );
        Ok(true)
    }

    /// Records how the build of `operation` ended.
    pub(crate) fn end(
        &self,
        operation: Uuid,
        outcome: std::result::Result<internal::NodeForkSourceSealed, NodeApiError>,
    ) {
        let mut disposition = running(operation);
        match outcome {
            Ok(sealed) => {
                disposition.disposition = internal::Disposition::Applied;
                disposition.phase = internal::NodeOperationPhase::Applied;
                disposition.execution_id = Some(sealed.execution_id);
                disposition.fork_source_sealed = Some(sealed);
            }
            Err(error) => {
                disposition.disposition = internal::Disposition::NotApplied;
                disposition.phase = internal::NodeOperationPhase::Failed;
                disposition.error = Some(
                    node_answer(&error, agentrun_error::OperationKind::Other).body(request_id()),
                );
            }
        }
        self.runs.lock().insert(
            operation,
            Run {
                disposition,
                ended: Some(Instant::now()),
            },
        );
    }

    /// Starts the build `order` names, booted by `start`, or answers the one its operation
    /// started.
    pub(crate) fn start<D: Driver + 'static>(
        self: &Arc<Self>,
        engine: Engine<D>,
        resolver: Option<Arc<dyn ArtifactResolver>>,
        owner: Owner,
        order: BuildOrder,
        start: WorkloadStart,
    ) -> Result<()> {
        let operation = order.operation.uuid();
        if !self.admit(operation)? {
            return Ok(());
        }
        let builds = Arc::clone(self);
        let spawned = std::thread::Builder::new()
            .name("startup-build".to_owned())
            .spawn(move || {
                let outcome = build(&engine, resolver.as_deref(), &owner, order, start);
                if let Err(error) = &outcome {
                    tracing::warn!(operation = %order.operation, %error, "a startup build failed");
                }
                builds.end(operation, outcome);
            });
        if let Err(error) = spawned {
            self.end(
                operation,
                Err(NodeApiError::refused(
                    agentrun_error::InternalCode::CapacityUnavailable,
                    format!("the build did not start: {error}"),
                )),
            );
        }
        Ok(())
    }
}

/// The commands that a template's `start` names for its startup build.
pub(crate) fn prime_of(start: Option<&serde_json::Value>) -> Result<Option<StartupPrime>> {
    Ok(start.map(StartupPrime::of).transpose()?.flatten())
}

/// One build, start to end.
fn build<D: Driver + 'static>(
    engine: &Engine<D>,
    resolver: Option<&dyn ArtifactResolver>,
    owner: &Owner,
    order: BuildOrder,
    start: WorkloadStart,
) -> Result<internal::NodeForkSourceSealed> {
    let prime = prime_of(start.options.start.as_ref())?;
    let created = crate::control::start_workload(engine, resolver, start)?;
    let Some(execution) = created.sandbox.execution_id() else {
        engine.end_build(order.sandbox, order.operation);
        return Err(NodeApiError::invalid(
            "the build sandbox names no execution",
        ));
    };
    let artifact = engine.capture_startup(
        order.sandbox,
        order.operation,
        Some(order.artifact),
        prime.as_ref(),
    )?;
    let mut sealed = crate::cell::sealed_descriptor(engine, owner, &artifact)?;
    // The store staged the artifact under the build's operation; the capture journaled one of
    // its own, which no seal of the artifact names.
    sealed.operation_id = order.operation.uuid();
    Ok(internal::NodeForkSourceSealed {
        network_policy_content: None,
        sandbox_id: order.sandbox.to_string(),
        execution_id: execution.uuid(),
        continuation: internal::ParentContinuation::Continued,
        artifact: sealed,
    })
}

#[cfg(test)]
#[path = "prepare.test.rs"]
mod tests;
