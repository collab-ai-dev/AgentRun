//! Live network policy updates: a running sandbox's run moves to another effective policy without
//! ending its flows.
//!
//! An update names the run, the expected binding revision and its operation. Updates of one
//! sandbox are serialized by its lock; at most [`MAX_PREPARATIONS`] prepare at once across the
//! node, and one past the bound is refused, retryably. The binding moves to another admission of
//! the same run (another mark, under the new digest):
//!
//! 1. The operation is journaled with both admissions and the row records the update
//!    `preparing`; nothing in the kernel has changed yet.
//! 2. **Stage**: the new digest's chains, a hold chain and the evidence `staged`.
//! 3. **Prepare**: the egress worker prepares the transfer and acknowledges it.
//! 4. **Commit**: the hub gate is transferred, then the root transaction swaps the marks and
//!    writes the evidence `committed`. A commit whose answer is lost or refused is read back from
//!    the evidence: evidence equal to the commit means it stands.
//! 5. The replacement admission is recorded open and the row records the update `transferring`.
//! 6. **Publish**: the worker publishes the replacement and acknowledges it; the row then records
//!    the new digest at the new revision, `applied`, with the operation's outcome.
//!
//! An update the kernel did not commit is abandoned: the replacement's mark is cut, the worker
//! closes the transfer and the binding that stood stays, its evidence written again. So is one
//! whose preparation left too little of its budget for the publication ([`PUBLISH_RESERVE`]). A
//! transfer that fails after the commit closes both marks (`closed`); a close the kernel refuses
//! leaves the binding `closing`, and the node closes it again until it is closed, before the next
//! update at the latest. An update of a closed binding is a repair: a fresh admission under the
//! new digest. An update to the digest that stands moves the revision alone.
//!
//! Recovery reads the kernel's evidence of an update a crash interrupted: a proven commit wins
//! over the older local records; anything else is abandoned, and the replacement never opens. A
//! commit whose publication nobody saw stays `transferring` until the worker serves the
//! replacement: no restart gives up what the kernel enforces.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use agentrun_error::{Disposition, InternalCode};
use agentrun_identity::{OperationId, SandboxId};
use agentrun_net::AdmissionPhase;
use agentrun_node_store::{NodeState, OperationEntry, SandboxEntry, WriterUse};
use agentrun_vmm_driver::Driver;
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use crate::engine::{
    Access, Core, Engine, ErrorRecord, OperationRequest, applied, begin, failed, replay, section,
};
use crate::entry::admit::{
    MarkUse, NetworkBinding, NetworkSection, StatedNetwork, open_admission, record_admission,
    section_of, standing, take_mark,
};
use crate::entry::reads::{BindingPhase, BindingView};
use crate::entry::{Mutation, check_run, live_row};
use crate::error::{EngineError, Result};
use crate::subsystems::{EgressAdmission, PolicyStep, PolicyTransfer};

/// The most live updates that prepare at once across the node.
pub const MAX_PREPARATIONS: usize = 32;

/// What the preparation leaves of an update's budget at least, for the publication: this, or a
/// quarter of the budget where that is less. A commit with no time left for it would end in a
/// closed network, where the binding that stood can stay.
pub const PUBLISH_RESERVE: Duration = Duration::from_secs(1);

/// The longest budget an update takes.
pub const MAX_BUDGET: Duration = Duration::from_secs(30);

static PREPARING: AtomicUsize = AtomicUsize::new(0);

/// One place among the preparations of the node, given back when dropped.
struct Preparation;

impl Preparation {
    fn take() -> Option<Self> {
        PREPARING
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |open| {
                (open < MAX_PREPARATIONS).then_some(open + 1)
            })
            .ok()
            .map(|_| Preparation)
    }
}

impl Drop for Preparation {
    fn drop(&mut self) {
        PREPARING.fetch_sub(1, Ordering::AcqRel);
    }
}

/// A live update of a running sandbox's network policy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PolicyUpdate {
    /// The mutation; an internal call names the run.
    pub mutation: Mutation,
    /// The binding revision the caller read.
    pub expected_revision: u64,
    /// The binding the update moves to, named by its effective digest.
    pub binding: NetworkBinding,
    /// How long the update may wait for the egress worker; at most [`MAX_BUDGET`].
    pub budget: Duration,
}

/// The live update in flight or last settled, as the row's network section keeps it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct UpdateRecord {
    /// The update's operation.
    pub(crate) operation_id: OperationId,
    /// The revision it asked for.
    pub(crate) desired_revision: u64,
    /// The digest it binds.
    pub(crate) digest: String,
    /// Where the binding stands.
    pub(crate) phase: BindingPhase,
    /// Why it failed, where it did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) failure: Option<String>,
    /// The network of `digest` as the update's caller stated it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) stated: Option<StatedNetwork>,
}

impl UpdateRecord {
    /// Whether the update is still under way: its outcome is not in the row.
    pub(crate) fn in_flight(&self) -> bool {
        !matches!(self.phase, BindingPhase::Applied | BindingPhase::Closed)
    }
}

/// The statement the row keeps of the network `digest` names.
fn stated_of(entry: &SandboxEntry, digest: &str) -> Option<StatedNetwork> {
    section_of(entry)?.stated_of(digest)
}

/// The run's fence an update's evidence carries: the SHA-256 of the sandbox and its run.
fn fence_of(entry: &SandboxEntry) -> [u8; 32] {
    let run = entry
        .record
        .execution_id
        .map(|run| run.to_string())
        .unwrap_or_default();
    Sha256::digest(format!("{}:{run}", entry.sandbox_id).as_bytes()).into()
}

fn refused(operation: OperationId, message: String) -> EngineError {
    EngineError::Recorded {
        operation,
        code: InternalCode::NetworkUnavailable,
        message,
        retryable: true,
        location: snafu::location!(),
    }
}

/// The transfer an update's journal entry names, over the admission its run holds.
fn transfer_of(
    entry: &SandboxEntry,
    operation: OperationId,
    request: &OperationRequest,
    standing: &EgressAdmission,
    deadline: Instant,
) -> Option<PolicyTransfer> {
    let OperationRequest::NetworkPolicy {
        revision,
        previous_revision,
        previous,
        previous_digest,
        next,
        next_digest,
    } = request
    else {
        return None;
    };
    let admission = |(epoch, mark, count): (u64, u32, u64), digest: &str| EgressAdmission {
        sandbox: entry.sandbox_id,
        epoch,
        mark,
        generation: standing.generation,
        admission: count,
        policy_digest: digest.to_owned(),
        forwards: standing.forwards.clone(),
        exports: standing.exports.clone(),
        flows: standing.flows,
        group: standing.group,
    };
    Some(PolicyTransfer {
        operation: *operation.as_bytes(),
        fence: fence_of(entry),
        revision: *revision,
        previous_revision: *previous_revision,
        previous: admission(*previous, previous_digest),
        next: admission(*next, next_digest),
        deadline,
    })
}

fn tuple(admission: &EgressAdmission) -> (u64, u32, u64) {
    (admission.epoch, admission.mark, admission.admission)
}

/// The binding of a running row as its network section keeps it.
pub(crate) fn view_of<D: Driver + 'static>(
    core: &Core<D>,
    entry: &SandboxEntry,
) -> Result<BindingView> {
    let mut view = recorded_view(core, entry)?;
    // What the row records stands, and the run has nothing of it yet.
    if view.active_revision.is_some()
        && let Some(reason) = core.network_mends.missing(&entry.sandbox_id)
    {
        view.phase = BindingPhase::Pending;
        view.active_revision = None;
        view.failure = Some(reason);
    }
    Ok(view)
}

/// The binding as the row alone tells it.
fn recorded_view<D: Driver + 'static>(core: &Core<D>, entry: &SandboxEntry) -> Result<BindingView> {
    let run_id = entry
        .record
        .execution_id
        .ok_or_else(|| EngineError::invalid("a running row names no execution"))?;
    let section = section_of(entry);
    let revision = section.as_ref().map_or(1, NetworkSection::revision);
    let mut view = BindingView {
        run_id,
        operation_id: None,
        desired_revision: revision,
        prepared_revision: None,
        active_revision: Some(revision),
        last_applied_revision: revision,
        recorded_revision: revision,
        phase: BindingPhase::Applied,
        active_digest: section
            .as_ref()
            .map(|section| section.policy_digest.clone()),
        observed_at_ms: core.now_ms(),
        failure: None,
    };
    if let Some(update) = section.and_then(|section| section.update) {
        view.operation_id = Some(update.operation_id);
        view.phase = update.phase;
        view.failure = update.failure;
        match update.phase {
            BindingPhase::Preparing => {
                view.desired_revision = update.desired_revision;
                view.prepared_revision = Some(update.desired_revision);
            }
            BindingPhase::Transferring => {
                view.desired_revision = update.desired_revision;
                view.prepared_revision = Some(update.desired_revision);
                // After a restart the row may record the revision already.
                view.last_applied_revision =
                    revision.min(update.desired_revision.saturating_sub(1));
                // The kernel enforces the new revision once the commit stood.
                view.active_revision = Some(update.desired_revision);
                view.active_digest = Some(update.digest);
            }
            BindingPhase::Closing | BindingPhase::Closed => view.active_revision = None,
            BindingPhase::Pending | BindingPhase::Applied => {}
        }
    }
    Ok(view)
}

/// The row draft of `entry` with its network section replaced.
fn with_section(
    entry: &SandboxEntry,
    network: &NetworkSection,
    now_ms: i64,
) -> Result<agentrun_node_store::RowDraft> {
    let mut draft = entry.to_draft();
    draft.record.network = section(network)?;
    draft.updated_at_ms = now_ms;
    Ok(draft)
}

/// Commits the row's network section, with the operation records `operations`.
pub(crate) fn commit_section<D: Driver + 'static>(
    core: &Core<D>,
    operation: &OperationId,
    entry: &SandboxEntry,
    network: &NetworkSection,
    operations: &[agentrun_node_store::OperationDraft],
) -> Result<std::sync::Arc<SandboxEntry>> {
    let draft = with_section(entry, network, core.now_ms())?;
    core.commit(
        operation,
        WriterUse::Step,
        entry.sandbox_id,
        Some(draft),
        operations,
        None,
    )?
    .ok_or_else(|| EngineError::invalid("a network policy update wrote no row"))
}

/// The section of a binding settled at `revision` under `digest`, whose network its caller
/// stated as `stated`.
fn settled(
    digest: String,
    stated: Option<StatedNetwork>,
    revision: u64,
    operation: OperationId,
    phase: BindingPhase,
    failure: Option<String>,
) -> NetworkSection {
    NetworkSection {
        policy_digest: digest.clone(),
        revision: Some(revision),
        stated: stated.clone(),
        update: Some(UpdateRecord {
            operation_id: operation,
            desired_revision: revision,
            digest,
            phase,
            failure,
            stated,
        }),
    }
}

impl<D: Driver + 'static> Engine<D> {
    /// Updates a running sandbox's network policy live, and answers the binding once the
    /// worker applied it.
    pub fn update_network_policy(
        &self,
        sandbox: SandboxId,
        update: PolicyUpdate,
    ) -> Result<BindingView> {
        let core = &self.core;
        core.check_alive()?;
        let mutation = update.mutation;
        let operation = mutation.operation_id;
        let _lock = core.lock(sandbox, Access::Beside)?;
        if let Some(journaled) = core.operation(&sandbox, &operation)? {
            if journaled.record.digest != Some(mutation.digest) {
                return Err(EngineError::IdempotencyConflict {
                    operation,
                    location: snafu::location!(),
                });
            }
            return match replay(&journaled)? {
                Some(value) => serde_json::from_value(value).map_err(|error| {
                    EngineError::invalid(format!("a recorded binding does not decode: {error}"))
                }),
                None => view_of(core, &*live_row(core, sandbox)?),
            };
        }
        let mut entry = live_row(core, sandbox)?;
        if entry.state != NodeState::Running {
            return Err(EngineError::conflict(
                sandbox,
                entry.state,
                "a network policy update",
            ));
        }
        check_run(&entry, mutation.run)?;
        let Some(mut network) = section_of(&entry) else {
            return Err(EngineError::Unsupported {
                what: "a live policy update of a run with no native network".to_owned(),
                location: snafu::location!(),
            });
        };
        if !core.network.transfers_policy() {
            return Err(EngineError::Unsupported {
                what: "a live policy update on a node whose egress no worker serves".to_owned(),
                location: snafu::location!(),
            });
        }
        let deadline = Instant::now() + update.budget.min(MAX_BUDGET);
        // A close the kernel refused is finished before anything else.
        if network
            .update
            .as_ref()
            .is_some_and(|record| record.phase == BindingPhase::Closing)
        {
            entry = self.finish_close(&entry, &network, deadline)?;
            network = section_of(&entry)
                .ok_or_else(|| EngineError::invalid("a closed binding lost its section"))?;
        }
        let revision = network.revision();
        if update.expected_revision != revision {
            return Err(EngineError::conflict(
                sandbox,
                entry.state,
                "a network policy update of another binding revision",
            ));
        }
        let desired = revision.saturating_add(1);
        let next_digest = update.binding.policy_digest.clone();
        let standing = standing(core, &sandbox)?;
        let closed = network
            .update
            .as_ref()
            .is_some_and(|record| record.phase == BindingPhase::Closed);
        match standing {
            Some((AdmissionPhase::Open, previous)) if !closed => {
                if previous.policy_digest == next_digest {
                    // The digest that stands: the revision moves alone, under the network
                    // as this update states it.
                    return self.settle_without_transfer(&entry, mutation, desired, update.binding);
                }
                self.transfer(
                    &entry,
                    network,
                    mutation,
                    previous,
                    update.binding,
                    deadline,
                )
            }
            standing => self.repair(
                &entry,
                mutation,
                desired,
                &update.binding,
                standing.map(|(_, admission)| admission),
            ),
        }
    }

    /// Records the revision `desired` over the digest that stands.
    fn settle_without_transfer(
        &self,
        entry: &SandboxEntry,
        mutation: Mutation,
        desired: u64,
        binding: NetworkBinding,
    ) -> Result<BindingView> {
        let core = &self.core;
        let operation = mutation.operation_id;
        let NetworkBinding {
            policy_digest: digest,
            stated,
        } = binding;
        let request = OperationRequest::NetworkPolicy {
            revision: desired,
            previous_revision: desired - 1,
            previous: (0, 0, 0),
            previous_digest: digest.clone(),
            next: (0, 0, 0),
            next_digest: digest.clone(),
        };
        let draft = begin(operation, entry.sandbox_id, &request, Some(mutation.digest))?;
        let network = settled(
            digest,
            stated,
            desired,
            operation,
            BindingPhase::Applied,
            None,
        );
        let mut view_entry = entry.clone();
        view_entry.record.network = section(&network)?;
        let view = recorded_view(core, &view_entry)?;
        let done = applied(&draft, serde_json::to_value(&view).ok(), core.now_ms());
        commit_section(core, &operation, entry, &network, &[done])?;
        Ok(view)
    }

    /// Repairs a binding whose admission is not open: a fresh admission under the new digest
    /// (the one that stood was cut), then the revision recorded.
    fn repair(
        &self,
        entry: &SandboxEntry,
        mutation: Mutation,
        desired: u64,
        binding: &NetworkBinding,
        cut: Option<EgressAdmission>,
    ) -> Result<BindingView> {
        let core = &self.core;
        let operation = mutation.operation_id;
        let sandbox = entry.sandbox_id;
        let generation = cut
            .as_ref()
            .map_or(entry.record.execution_generation.0, |cut| cut.generation);
        // A guest that waits for its live mounts: the servers of this run. Where they do not come
        // now, the network opens without them, and the next pass has it forward to them.
        let owed = core.network_mends.mounts(&sandbox);
        let forwards = if owed.live {
            let generation = agentrun_identity::ExecutionGeneration(generation);
            let servers =
                core.mounts
                    .set_up_live(sandbox, operation, entry.record.tenancy, generation);
            servers.map(|servers| servers.forwards).unwrap_or_default()
        } else {
            cut.as_ref()
                .map(|cut| cut.forwards.clone())
                .unwrap_or_default()
        };
        let request = OperationRequest::NetworkPolicy {
            revision: desired,
            previous_revision: desired - 1,
            previous: cut.as_ref().map_or((0, 0, 0), tuple),
            previous_digest: cut.map(|cut| cut.policy_digest).unwrap_or_default(),
            next: (0, 0, 0),
            next_digest: binding.policy_digest.clone(),
        };
        let draft = begin(operation, sandbox, &request, Some(mutation.digest))?;
        let exports = crate::entry::toolkits::export_table_of(entry);
        open_admission(
            core,
            &operation,
            sandbox,
            generation,
            binding,
            &forwards,
            exports.as_deref(),
        )?;
        let network = settled(
            binding.policy_digest.clone(),
            binding.stated.clone(),
            desired,
            operation,
            BindingPhase::Applied,
            None,
        );
        let mut view_entry = entry.clone();
        view_entry.record.network = section(&network)?;
        let view = recorded_view(core, &view_entry)?;
        let done = applied(&draft, serde_json::to_value(&view).ok(), core.now_ms());
        commit_section(core, &operation, entry, &network, &[done])?;
        core.network_mends.opened(&sandbox);
        // The next pass has the guest mount them.
        core.network_mends.owe_mounts(sandbox, owed);
        Ok(view)
    }

    /// Transfers the open admission `previous` to a replacement under `binding`.
    fn transfer(
        &self,
        entry: &SandboxEntry,
        mut network: NetworkSection,
        mutation: Mutation,
        previous: EgressAdmission,
        binding: NetworkBinding,
        deadline: Instant,
    ) -> Result<BindingView> {
        let core = &self.core;
        let operation = mutation.operation_id;
        let sandbox = entry.sandbox_id;
        let budget = deadline.saturating_duration_since(Instant::now());
        let Some(_preparation) = Preparation::take() else {
            return Err(EngineError::Recorded {
                operation,
                code: InternalCode::CapacityUnavailable,
                message: format!(
                    "{MAX_PREPARATIONS} network policy updates prepare on this node already"
                ),
                retryable: true,
                location: snafu::location!(),
            });
        };
        let revision = network.revision();
        let desired = revision.saturating_add(1);
        let (epoch, mark) = take_mark(core, &operation, MarkUse::Update)?;
        let next = EgressAdmission {
            sandbox,
            epoch: epoch.get(),
            mark,
            generation: previous.generation,
            admission: previous.admission.saturating_add(1),
            policy_digest: binding.policy_digest.clone(),
            forwards: previous.forwards.clone(),
            exports: previous.exports.clone(),
            flows: previous.flows,
            group: previous.group,
        };
        let request = OperationRequest::NetworkPolicy {
            revision: desired,
            previous_revision: revision,
            previous: tuple(&previous),
            previous_digest: previous.policy_digest.clone(),
            next: tuple(&next),
            next_digest: binding.policy_digest.clone(),
        };
        let transfer = PolicyTransfer {
            operation: *operation.as_bytes(),
            fence: fence_of(entry),
            revision: desired,
            previous_revision: revision,
            previous,
            next,
            deadline,
        };
        let draft = begin(operation, sandbox, &request, Some(mutation.digest))?;
        network.update = Some(UpdateRecord {
            operation_id: operation,
            desired_revision: desired,
            digest: binding.policy_digest.clone(),
            phase: BindingPhase::Preparing,
            failure: None,
            stated: binding.stated.clone(),
        });
        let entry = commit_section(
            core,
            &operation,
            entry,
            &network,
            std::slice::from_ref(&draft),
        )?;
        let step = |step| core.network.policy_step(sandbox, &transfer, step);
        if let Err(error) = step(PolicyStep::Stage) {
            return Err(self.abandon(&entry, &draft, &transfer, format!("the stage: {error}")));
        }
        crate::kp::kp_np1(&operation);
        if let Err(error) = step(PolicyStep::Prepare) {
            return Err(self.abandon(
                &entry,
                &draft,
                &transfer,
                format!("the worker's preparation: {error}"),
            ));
        }
        if deadline.saturating_duration_since(Instant::now()) < PUBLISH_RESERVE.min(budget / 4) {
            return Err(self.abandon(
                &entry,
                &draft,
                &transfer,
                "the worker's preparation left too little time for its publication".to_owned(),
            ));
        }
        if let Err(error) = step(PolicyStep::Commit) {
            // A lost or refused answer is read back: a lost acknowledgement is never a rollback.
            match core.network.policy_evidence(sandbox) {
                Ok(evidence) if committed(evidence.as_ref(), &transfer) => {
                    tracing::info!(%sandbox, %error, "a commit's answer was lost: its evidence proves it");
                }
                Ok(_) => {
                    return Err(self.abandon(
                        &entry,
                        &draft,
                        &transfer,
                        format!("the commit: {error}"),
                    ));
                }
                Err(read) => {
                    return Err(self.close(
                        &entry,
                        &draft,
                        &transfer,
                        format!("the commit: {error}; its evidence does not read: {read}"),
                    ));
                }
            }
        }
        crate::kp::kp_np2(&operation);
        record_admission(core, &operation, &transfer.next, AdmissionPhase::Open)?;
        if let Some(update) = network.update.as_mut() {
            update.phase = BindingPhase::Transferring;
        }
        let entry = commit_section(core, &operation, &entry, &network, &[])?;
        if let Err(error) = step(PolicyStep::Publish) {
            return Err(self.close(
                &entry,
                &draft,
                &transfer,
                format!("the worker's publication: {error}"),
            ));
        }
        crate::kp::kp_np3(&operation);
        self.committed(&entry, &draft, &transfer, BindingPhase::Applied)
    }

    /// Records the transfer the kernel committed: the new digest at its revision, where it
    /// stands, and the outcome.
    fn committed(
        &self,
        entry: &SandboxEntry,
        draft: &agentrun_node_store::OperationDraft,
        transfer: &PolicyTransfer,
        phase: BindingPhase,
    ) -> Result<BindingView> {
        let core = &self.core;
        let network = settled(
            transfer.next.policy_digest.clone(),
            stated_of(entry, &transfer.next.policy_digest),
            transfer.revision,
            draft.operation_id,
            phase,
            None,
        );
        let mut view_entry = entry.clone();
        view_entry.record.network = section(&network)?;
        let view = recorded_view(core, &view_entry)?;
        let done = applied(draft, serde_json::to_value(&view).ok(), core.now_ms());
        commit_section(core, &draft.operation_id, entry, &network, &[done])?;
        // Its admission is open, whatever the run lacked before.
        core.network_mends.opened(&entry.sandbox_id);
        Ok(view)
    }

    /// Undoes an update the kernel did not commit: the binding that stood stays. Answers the
    /// refusal the caller gets.
    fn abandon(
        &self,
        entry: &SandboxEntry,
        draft: &agentrun_node_store::OperationDraft,
        transfer: &PolicyTransfer,
        why: String,
    ) -> EngineError {
        let core = &self.core;
        let sandbox = entry.sandbox_id;
        let operation = draft.operation_id;
        if let Err(error) = core
            .network
            .policy_step(sandbox, transfer, PolicyStep::Abandon)
        {
            // The replacement's mark was never recorded open: recovery and the sweep cut it.
            tracing::warn!(%sandbox, %error, "an abandoned update's mark was not cut");
        }
        let message = format!(
            "the network policy update did not apply ({why}); the binding that stood stays"
        );
        let network = settled(
            transfer.previous.policy_digest.clone(),
            stated_of(entry, &transfer.previous.policy_digest),
            transfer.previous_revision,
            operation,
            BindingPhase::Applied,
            Some(message.clone()),
        );
        if let Err(error) = record_failed(
            core,
            entry,
            draft,
            &network,
            Disposition::NotApplied,
            &message,
        ) {
            return error;
        }
        refused(operation, message)
    }

    /// Closes both marks of a transfer that failed after its commit. Answers the refusal the
    /// caller gets.
    fn close(
        &self,
        entry: &SandboxEntry,
        draft: &agentrun_node_store::OperationDraft,
        transfer: &PolicyTransfer,
        why: String,
    ) -> EngineError {
        let core = &self.core;
        let sandbox = entry.sandbox_id;
        let operation = draft.operation_id;
        let (phase, admission_phase) = match core.network.policy_step(
            sandbox,
            transfer,
            PolicyStep::Close,
        ) {
            Ok(()) => (BindingPhase::Closed, AdmissionPhase::Retired),
            Err(error) => {
                tracing::warn!(%sandbox, %error, "a failed transfer's close was refused: it is tried again");
                core.network_mends.owe(sandbox);
                (BindingPhase::Closing, AdmissionPhase::Closing)
            }
        };
        if let Err(error) = record_admission(core, &operation, &transfer.next, admission_phase) {
            return error;
        }
        let message = format!(
            "the network policy transfer failed ({why}); the binding is {}: a later update repairs it",
            match phase {
                BindingPhase::Closed => "closed",
                _ => "closing",
            }
        );
        let mut network = settled(
            transfer.previous.policy_digest.clone(),
            stated_of(entry, &transfer.previous.policy_digest),
            transfer.previous_revision,
            operation,
            phase,
            Some(message.clone()),
        );
        if let Some(update) = network.update.as_mut() {
            update.desired_revision = transfer.revision;
            update.digest = transfer.next.policy_digest.clone();
            update.stated = stated_of(entry, &transfer.next.policy_digest);
        }
        if let Err(error) =
            record_failed(core, entry, draft, &network, Disposition::Applied, &message)
        {
            return error;
        }
        refused(operation, message)
    }

    /// Finishes a close the kernel refused before: answers the row once it is `closed`. Where the
    /// run stopped and was resumed since, neither mark of the update is its own any more, and
    /// the binding stands as recorded.
    pub(crate) fn finish_close(
        &self,
        entry: &SandboxEntry,
        network: &NetworkSection,
        deadline: Instant,
    ) -> Result<std::sync::Arc<SandboxEntry>> {
        let core = &self.core;
        let sandbox = entry.sandbox_id;
        let Some(record) = &network.update else {
            return Err(EngineError::invalid("a closing binding names no update"));
        };
        let operation = record.operation_id;
        let journaled = core
            .operation(&sandbox, &operation)?
            .ok_or_else(|| EngineError::invalid("a closing binding's operation is gone"))?;
        let request = OperationRequest::of(&journaled)?;
        let Some((phase, standing)) = standing(core, &sandbox)? else {
            return Err(EngineError::invalid("a closing binding names no admission"));
        };
        let transfer = transfer_of(entry, operation, &request, &standing, deadline)
            .ok_or_else(|| EngineError::invalid("a closing binding's operation is no update"))?;
        if phase == AdmissionPhase::Open
            && ![&transfer.previous, &transfer.next]
                .into_iter()
                .any(|named| (named.epoch, named.mark) == (standing.epoch, standing.mark))
        {
            return self.stands(entry, network);
        }
        if let Err(error) = core
            .network
            .policy_step(sandbox, &transfer, PolicyStep::Close)
        {
            return Err(refused(
                operation,
                format!("the binding is closing and its close is refused again: {error}"),
            ));
        }
        record_admission(core, &operation, &transfer.next, AdmissionPhase::Retired)?;
        let mut closed = network.clone();
        if let Some(update) = closed.update.as_mut() {
            update.phase = BindingPhase::Closed;
        }
        commit_section(core, &operation, entry, &closed, &[])
    }

    /// Records that the binding the row names stands: its worker serves it, or a resume opened
    /// it again after a failed update had closed it.
    pub(crate) fn stands(
        &self,
        entry: &SandboxEntry,
        network: &NetworkSection,
    ) -> Result<std::sync::Arc<SandboxEntry>> {
        let mut stands = network.clone();
        if let Some(update) = stands.update.as_mut() {
            update.phase = BindingPhase::Applied;
            update.failure = update.failure.is_some().then(|| {
                "the network policy update did not apply; the binding that stood stands again"
                    .to_owned()
            });
        }
        commit_section(&self.core, &OperationId::new_create(), entry, &stands, &[])
    }

    /// Settles an update a crash interrupted, by the kernel's evidence: a proven commit wins
    /// over the older local records; a proven close stays closed; anything else is abandoned.
    pub(crate) fn settle_interrupted_update(
        &self,
        entry: &SandboxEntry,
        journaled: &OperationEntry,
    ) -> Result<()> {
        let core = &self.core;
        let sandbox = entry.sandbox_id;
        let operation = journaled.operation_id;
        let request = OperationRequest::of(journaled)?;
        let draft = journaled.to_draft();
        let Some((_, standing)) = standing(core, &sandbox)? else {
            let network = section_of(entry).unwrap_or(NetworkSection {
                policy_digest: String::new(),
                revision: None,
                stated: None,
                update: None,
            });
            let message = "a restart interrupted the update before its admission".to_owned();
            return record_failed(
                core,
                entry,
                &draft,
                &network,
                Disposition::NotApplied,
                &message,
            );
        };
        let Some(transfer) = transfer_of(entry, operation, &request, &standing, Instant::now())
        else {
            return Err(EngineError::invalid(
                "an interrupted update names no transfer",
            ));
        };
        let evidence = core
            .network
            .policy_evidence(sandbox)
            .unwrap_or_else(|error| {
                tracing::warn!(%sandbox, %error, "an interrupted update's evidence does not read");
                None
            });
        if committed(evidence.as_ref(), &transfer) {
            // The worker may serve the one that stood still: it is stated the replacement, and
            // says when it serves it.
            record_admission(core, &operation, &transfer.next, AdmissionPhase::Open)?;
            self.committed(entry, &draft, &transfer, BindingPhase::Transferring)?;
            return Ok(());
        }
        if evidence.as_ref().is_some_and(|evidence| {
            evidence.operation == transfer.operation && evidence.phase == 'c'
        }) {
            record_admission(core, &operation, &transfer.next, AdmissionPhase::Retired)?;
            let message = "a restart interrupted the update after its close".to_owned();
            let mut network = settled(
                transfer.previous.policy_digest.clone(),
                stated_of(entry, &transfer.previous.policy_digest),
                transfer.previous_revision,
                operation,
                BindingPhase::Closed,
                Some(message.clone()),
            );
            if let Some(update) = network.update.as_mut() {
                update.desired_revision = transfer.revision;
            }
            return record_failed(
                core,
                entry,
                &draft,
                &network,
                Disposition::Applied,
                &message,
            );
        }
        if let Err(error) = core
            .network
            .policy_step(sandbox, &transfer, PolicyStep::Abandon)
        {
            tracing::warn!(%sandbox, %error, "an interrupted update's mark was not cut");
        }
        if standing.mark == transfer.next.mark {
            record_admission(core, &operation, &transfer.previous, AdmissionPhase::Open)?;
        }
        let message = "a restart interrupted the update before the kernel committed it".to_owned();
        let network = settled(
            transfer.previous.policy_digest.clone(),
            stated_of(entry, &transfer.previous.policy_digest),
            transfer.previous_revision,
            operation,
            BindingPhase::Applied,
            Some(message.clone()),
        );
        record_failed(
            core,
            entry,
            &draft,
            &network,
            Disposition::NotApplied,
            &message,
        )
    }
}

/// Whether `evidence` proves the commit of `transfer`.
fn committed(
    evidence: Option<&crate::subsystems::PolicyEvidence>,
    transfer: &PolicyTransfer,
) -> bool {
    evidence.is_some_and(|evidence| {
        evidence.operation == transfer.operation
            && evidence.phase == 'a'
            && evidence.mark == transfer.next.mark
            && evidence.revision == transfer.revision
    })
}

/// Records an update failed: the row's section and the journal's outcome, one commit.
fn record_failed<D: Driver + 'static>(
    core: &Core<D>,
    entry: &SandboxEntry,
    draft: &agentrun_node_store::OperationDraft,
    network: &NetworkSection,
    disposition: Disposition,
    message: &str,
) -> Result<()> {
    let error = ErrorRecord::new(InternalCode::NetworkUnavailable, message, true);
    let done = failed(draft, disposition, &error, core.now_ms())?;
    commit_section(core, &draft.operation_id, entry, network, &[done]).map(drop)
}

#[cfg(test)]
#[path = "policy_update.test.rs"]
mod tests;
