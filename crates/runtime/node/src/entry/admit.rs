//! Native egress admissions: one lifetime of one run's permission to use the network, named by
//! a mark unique within the network epoch.
//!
//! The marks come from the mark ledger, which hands out only marks of a block the store records
//! as reserved (shard 0's `native_marks`), so a successor burns the reserved block and never
//! repeats a mark within the epoch. An open records the admission `open` in the sandbox's shard
//! before the network plane is told, and queues the admission, which nothing waits on. A close
//! records `closing`, has the plane retire the admission, and records `retired`; a run that
//! goes on after its network closed gets another admission with another mark. At a restart,
//! every admission recorded open of a run the node holds is told to the plane again, and every
//! other one is retired.

use std::sync::atomic::{AtomicBool, Ordering};

use agentrun_identity::{OperationId, SandboxId};
use agentrun_net::{AdmissionPhase, LedgerState, MarkLedger, MarkRange, NetworkEpoch, Take};
use agentrun_node_store::{BodyCodec, NativeAdmission, NativeMarks, NodeState, WriterUse};
use agentrun_vmm_driver::Driver;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use snafu::ResultExt;

use crate::engine::Core;
use crate::error::{EngineError, Result, StoreSnafu};
use crate::kp;
use crate::subsystems::{EgressAdmission, ExportTableEntry};

/// The shard table an admission's record is encoded for.
const TABLE: &str = "native_admissions";

/// The network an egress is admitted under: the effective policy digest, fixed for the
/// admission's life.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct NetworkBinding {
    /// The effective policy digest.
    pub policy_digest: String,
}

/// The row's `network` section: the binding its run's egress is admitted under, its revision
/// (one until a live update moves it) and the live update in flight or last settled.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct NetworkSection {
    /// The effective digest the active revision enforces.
    pub(crate) policy_digest: String,
    /// The binding revision; none is 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) revision: Option<u64>,
    /// The live update in flight or last settled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) update: Option<crate::entry::policy_update::UpdateRecord>,
}

impl NetworkSection {
    /// The binding revision.
    pub(crate) fn revision(&self) -> u64 {
        self.revision.unwrap_or(1).max(1)
    }
}

/// The row's network section, where it names one.
pub(crate) fn section_of(entry: &agentrun_node_store::SandboxEntry) -> Option<NetworkSection> {
    entry.record.network.as_ref()?.decode().ok()
}

/// The binding a row's run is admitted under, where it names one.
pub(crate) fn binding_of(entry: &agentrun_node_store::SandboxEntry) -> Option<NetworkBinding> {
    let decoded = section_of(entry)?;
    Some(NetworkBinding {
        policy_digest: decoded.policy_digest,
    })
}

/// The `network` section of a binding.
pub(crate) fn network_section(
    binding: Option<&NetworkBinding>,
) -> Result<Option<agentrun_node_store::Section>> {
    match binding {
        Some(binding) => crate::engine::section(&NetworkSection {
            policy_digest: binding.policy_digest.clone(),
            revision: None,
            update: None,
        }),
        None => Ok(None),
    }
}

/// An admission's record beside its row's columns.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct AdmissionRecord {
    pub(crate) epoch: u64,
    pub(crate) admission: u64,
    pub(crate) policy_digest: String,
    #[serde(default)]
    pub(crate) forwards: Vec<(u16, u16)>,
    /// The export table the admission serves; none where the run has neither a toolkit mount
    /// nor an export path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) exports: Option<Vec<ExportTableEntry>>,
}

/// The mark ledger, resumed from the store at its first use.
#[derive(Debug)]
pub(crate) struct Marks {
    pub(crate) range: MarkRange,
    pub(crate) ledger: Mutex<Option<MarkLedger>>,
    /// Whether the epoch is retiring: no mark is handed out, and the node's traffic is degraded.
    retiring: AtomicBool,
    /// Whether the next epoch's readmission of the running guests is still under way: marks are
    /// handed out again, and the node's traffic stays degraded until every guest is admitted.
    readmitting: AtomicBool,
}

impl Marks {
    /// The ledger of the node's range `(prefix, mask)`.
    pub(crate) fn new(prefix: u32, mask: u32) -> Result<Self> {
        let range = MarkRange::new(prefix, mask)
            .map_err(|error| EngineError::invalid(format!("the native mark range: {error}")))?;
        Ok(Marks {
            range,
            ledger: Mutex::new(None),
            retiring: AtomicBool::new(false),
            readmitting: AtomicBool::new(false),
        })
    }

    /// Whether the epoch is retiring.
    pub(crate) fn retiring(&self) -> bool {
        self.retiring.load(Ordering::Acquire)
    }

    pub(crate) fn set_retiring(&self, retiring: bool) {
        self.retiring.store(retiring, Ordering::Release);
    }

    /// Whether the node's traffic is degraded: the epoch is retiring, or its successor is still
    /// readmitting the running guests.
    pub(crate) fn degraded(&self) -> bool {
        self.retiring() || self.readmitting.load(Ordering::Acquire)
    }

    pub(crate) fn set_readmitting(&self, readmitting: bool) {
        self.readmitting.store(readmitting, Ordering::Release);
    }
}

/// The marks the epoch has left, as the node's metrics read them: published each time the
/// ledger changes (resumed, a mark taken, the next epoch begun), so a scrape reads the
/// ledger as it is.
pub(crate) fn publish_remaining(ledger: &MarkLedger) {
    agentrun_net::NET_METRICS.marks_remaining(ledger.remaining());
}

/// The ledger, resumed from the store where this process has not yet.
pub(crate) fn resumed<'a, D: Driver + 'static>(
    core: &Core<D>,
    ledger: &'a mut Option<MarkLedger>,
) -> Result<&'a mut MarkLedger> {
    if ledger.is_none() {
        let stored = stored_marks(core)?;
        let resumed = MarkLedger::resume(
            core.marks.range,
            stored.as_ref(),
            &core.store.identity().boot_id,
        );
        core.marks.set_retiring(resumed.retiring());
        publish_remaining(&resumed);
        *ledger = Some(resumed);
    }
    ledger
        .as_mut()
        .ok_or_else(|| EngineError::invalid("the mark ledger did not resume"))
}

fn stored_marks<D: Driver + 'static>(core: &Core<D>) -> Result<Option<LedgerState>> {
    let stored = core.store.shards()[0]
        .read(|view| view.marks())
        .context(StoreSnafu)?;
    Ok(stored.and_then(|marks| {
        Some(LedgerState {
            epoch: NetworkEpoch::new(marks.epoch).ok()?,
            boot_id: marks.boot_id,
            high_water: marks.high_water,
            retiring: !marks.retiring.is_empty(),
        })
    }))
}

pub(crate) fn put_marks<D: Driver + 'static>(
    core: &Core<D>,
    operation: &OperationId,
    state: &LedgerState,
) -> Result<()> {
    let marks = NativeMarks {
        epoch: state.epoch.get(),
        boot_id: state.boot_id.clone(),
        high_water: state.high_water,
        retiring: if state.retiring {
            vec![state.epoch.get()]
        } else {
            Vec::new()
        },
    };
    core.check_alive()?;
    kp::before_commit(operation);
    core.store.shards()[0]
        .write(WriterUse::Network, |txn| txn.put_marks(&marks))
        .context(StoreSnafu)?;
    kp::after_commit(operation);
    Ok(())
}

/// Takes a mark of the epoch: a reservation the ledger asks for is recorded first.
pub(crate) fn take_mark<D: Driver + 'static>(
    core: &Core<D>,
    operation: &OperationId,
) -> Result<(NetworkEpoch, u32)> {
    let mut ledger = core.marks.ledger.lock();
    let ledger = resumed(core, &mut ledger)?;
    loop {
        match ledger.take() {
            Ok(Take::Mark(mark)) => {
                publish_remaining(ledger);
                return Ok((ledger.epoch(), mark.get()));
            }
            Ok(Take::Reserve(state)) => {
                put_marks(core, operation, &state)?;
                ledger.reserved(&state);
            }
            // A spent or retiring epoch: the next start (or the retirement's retry) begins
            // another, so the refusal is the network's for now, not the node's fault.
            Err(error) => {
                return Err(EngineError::Recorded {
                    operation: *operation,
                    code: agentrun_error::InternalCode::NetworkUnavailable,
                    message: format!("no admission mark: {error}"),
                    retryable: true,
                    location: snafu::location!(),
                });
            }
        }
    }
}

fn record_of(admission: &NativeAdmission) -> Option<AdmissionRecord> {
    admission.body.decode(TABLE).ok()
}

fn write_admission<D: Driver + 'static>(
    core: &Core<D>,
    operation: &OperationId,
    sandbox: SandboxId,
    generation: u64,
    mark: u32,
    phase: AdmissionPhase,
    record: &AdmissionRecord,
) -> Result<()> {
    let row = NativeAdmission {
        sandbox_id: sandbox,
        generation,
        mark: u64::from(mark),
        phase: phase.as_str().to_owned(),
        body: BodyCodec::shard(TABLE, record).context(StoreSnafu)?,
    };
    core.check_alive()?;
    kp::before_commit(operation);
    core.store
        .shard_for(&sandbox)
        .write(WriterUse::Network, |txn| txn.put_admission(&row))
        .context(StoreSnafu)?;
    kp::after_commit(operation);
    Ok(())
}

pub(crate) fn grant(
    sandbox: SandboxId,
    generation: u64,
    mark: u32,
    record: &AdmissionRecord,
) -> EgressAdmission {
    EgressAdmission {
        sandbox,
        epoch: record.epoch,
        mark,
        generation,
        admission: record.admission,
        policy_digest: record.policy_digest.clone(),
        forwards: record.forwards.clone(),
        exports: record.exports.clone(),
    }
}

/// The admission of a sandbox as its record holds it: its phase, mark and digest.
pub(crate) fn admission_of<D: Driver + 'static>(
    core: &Core<D>,
    sandbox: &SandboxId,
) -> Result<Option<(AdmissionPhase, u32, String, u64)>> {
    let stored = core
        .store
        .shard_for(sandbox)
        .read(|view| view.admission(sandbox))
        .context(StoreSnafu)?;
    Ok(stored.and_then(|row| {
        let record = record_of(&row)?;
        Some((
            AdmissionPhase::read(&row.phase),
            u32::try_from(row.mark).ok()?,
            record.policy_digest,
            row.generation,
        ))
    }))
}

/// The admission a sandbox's record holds: its phase and the admission it names.
pub(crate) fn standing<D: Driver + 'static>(
    core: &Core<D>,
    sandbox: &SandboxId,
) -> Result<Option<(AdmissionPhase, EgressAdmission)>> {
    let stored = core
        .store
        .shard_for(sandbox)
        .read(|view| view.admission(sandbox))
        .context(StoreSnafu)?;
    Ok(stored.and_then(|row| {
        let record = record_of(&row)?;
        let mark = u32::try_from(row.mark).ok()?;
        Some((
            AdmissionPhase::read(&row.phase),
            grant(*sandbox, row.generation, mark, &record),
        ))
    }))
}

/// Records `admission` in its sandbox's shard at `phase`: the record a live update moves to
/// its replacement, or back.
pub(crate) fn record_admission<D: Driver + 'static>(
    core: &Core<D>,
    operation: &OperationId,
    admission: &EgressAdmission,
    phase: AdmissionPhase,
) -> Result<()> {
    write_admission(
        core,
        operation,
        admission.sandbox,
        admission.generation,
        admission.mark,
        phase,
        &AdmissionRecord {
            epoch: admission.epoch,
            admission: admission.admission,
            policy_digest: admission.policy_digest.clone(),
            forwards: admission.forwards.clone(),
            exports: admission.exports.clone(),
        },
    )
}

/// Opens an admission of the run of `sandbox` at `generation` under `binding`, with the live
/// mounts' `forwards` and the run's export table, `exports`: a new mark, recorded `open`, then
/// told to the network plane. An admission that may still be open is closed first. Answers the
/// mark.
pub(crate) fn open_admission<D: Driver + 'static>(
    core: &Core<D>,
    operation: &OperationId,
    sandbox: SandboxId,
    generation: u64,
    binding: &NetworkBinding,
    forwards: &[(u16, u16)],
    exports: Option<&[ExportTableEntry]>,
) -> Result<u32> {
    let previous = core
        .store
        .shard_for(&sandbox)
        .read(|view| view.admission(&sandbox))
        .context(StoreSnafu)?;
    let mut count = 1;
    if let Some(previous) = &previous {
        // A previous admission whose cut the kernel refused is still closing: no admission
        // opens over it.
        if AdmissionPhase::read(&previous.phase) != AdmissionPhase::Retired
            && !close_admission(core, operation, sandbox)?
        {
            return Err(EngineError::Recorded {
                operation: *operation,
                code: agentrun_error::InternalCode::NetworkUnavailable,
                message: format!("the previous admission of {sandbox} is still closing"),
                retryable: true,
                location: snafu::location!(),
            });
        }
        if previous.generation == generation
            && let Some(record) = record_of(previous)
        {
            count = record.admission.saturating_add(1);
        }
    }
    let (epoch, mark) = take_mark(core, operation)?;
    let record = AdmissionRecord {
        epoch: epoch.get(),
        admission: count,
        policy_digest: binding.policy_digest.clone(),
        forwards: forwards.to_vec(),
        exports: exports.map(<[ExportTableEntry]>::to_vec),
    };
    // A place in an egress worker group before anything records the admission open: with
    // none prepared the start is refused, retryably, and the mark taken is never used.
    if let Err(reason) = core
        .network
        .assign(&grant(sandbox, generation, mark, &record))
    {
        return Err(EngineError::Recorded {
            operation: *operation,
            code: agentrun_error::InternalCode::NetworkUnavailable,
            message: format!("no egress worker place for {sandbox}: {reason}"),
            retryable: true,
            location: snafu::location!(),
        });
    }
    write_admission(
        core,
        operation,
        sandbox,
        generation,
        mark,
        AdmissionPhase::Open,
        &record,
    )?;
    // The queueing never fails: an error is the kernel's refusal of the binding or the gates,
    // and the admission does not stand. A create ends its run; a take destroys its stock.
    if let Err(error) = core
        .network
        .admit(&grant(sandbox, generation, mark, &record))
    {
        match close_admission(core, operation, sandbox) {
            Ok(true) => {}
            Ok(false) => {
                tracing::warn!(%sandbox, mark, "a refused admission stays closing");
            }
            Err(closing) => {
                tracing::warn!(%sandbox, mark, error = %closing, "a refused admission was not closed");
            }
        }
        return Err(EngineError::Recorded {
            operation: *operation,
            code: agentrun_error::InternalCode::NetworkUnavailable,
            message: format!("the admission of {sandbox} was refused: {error}"),
            retryable: true,
            location: snafu::location!(),
        });
    }
    Ok(mark)
}

/// The NICs of a VM a start boots: the plane's guest NIC where the start binds a network and
/// the node runs a native one, else none. A restore keeps the NICs its checkpoint names.
pub(crate) fn guest_nics(
    plane: &dyn crate::subsystems::NetworkPlane,
    binding: Option<&NetworkBinding>,
) -> Vec<agentrun_vmm_ir::Nic> {
    match (binding, plane.native_guest()) {
        (Some(_), Some(guest)) => vec![guest.nic],
        _ => Vec::new(),
    }
}

/// The network a VM about to start for run `generation` of `sandbox` is lent, where its
/// description has a NIC: one TAP queue copy for each queue pair. A VM with no NIC is lent
/// none.
pub(crate) fn lend_network<D: Driver + 'static>(
    core: &Core<D>,
    operation: &OperationId,
    sandbox: SandboxId,
    generation: u64,
    spec: &agentrun_vmm_ir::VmSpec,
) -> Result<Option<crate::subsystems::LentNetwork>> {
    let queues: usize = spec
        .nics
        .iter()
        .map(|nic| usize::from(nic.queue_pairs))
        .sum();
    if queues == 0 {
        return Ok(None);
    }
    match core.network.lend(sandbox, generation, queues) {
        Ok(Some(lent)) => Ok(Some(lent)),
        Ok(None) => Err(EngineError::Unsupported {
            what: "a VM with a NIC on a node with no native network".to_owned(),
            location: snafu::location!(),
        }),
        Err(error) => Err(EngineError::Recorded {
            operation: *operation,
            code: agentrun_error::InternalCode::NetworkUnavailable,
            message: format!("no network slot for {sandbox}: {error}"),
            retryable: true,
            location: snafu::location!(),
        }),
    }
}

/// Opens another admission of a run that goes on, or starts again, under the binding its row
/// names, with `forwards` where named (a run whose live mounts' servers were acquired again on
/// other ports), else the forwards of its last admission: a pause whose capture failed, a
/// resume, a rollback. A row that names no network opens none.
pub(crate) fn reopen_admission_with<D: Driver + 'static>(
    core: &Core<D>,
    operation: &OperationId,
    entry: &agentrun_node_store::SandboxEntry,
    generation: u64,
    forwards: Option<&[(u16, u16)]>,
) -> Result<Option<u32>> {
    let Some(binding) = binding_of(entry) else {
        return Ok(None);
    };
    let sandbox = entry.sandbox_id;
    let last = core
        .store
        .shard_for(&sandbox)
        .read(|view| view.admission(&sandbox))
        .context(StoreSnafu)?
        .and_then(|row| record_of(&row));
    let forwards = match forwards {
        Some(forwards) => forwards.to_vec(),
        None => last
            .as_ref()
            .map(|record| record.forwards.clone())
            .unwrap_or_default(),
    };
    // The run serves the same export table, its indexes kept: the guest's handles name them.
    let exports = crate::entry::toolkits::export_table_of(entry)
        .or_else(|| last.and_then(|record| record.exports));
    open_admission(
        core,
        operation,
        sandbox,
        generation,
        &binding,
        &forwards,
        exports.as_deref(),
    )
    .map(Some)
}

/// Closes the sandbox's admission where one may be open: recorded `closing`, retired by the
/// network plane, recorded `retired`.
pub(crate) fn close_admission<D: Driver + 'static>(
    core: &Core<D>,
    operation: &OperationId,
    sandbox: SandboxId,
) -> Result<bool> {
    let stored = core
        .store
        .shard_for(&sandbox)
        .read(|view| view.admission(&sandbox))
        .context(StoreSnafu)?;
    let Some(row) = stored else {
        return Ok(true);
    };
    let phase = AdmissionPhase::read(&row.phase);
    if phase == AdmissionPhase::Retired {
        return Ok(true);
    }
    let Some(record) = record_of(&row) else {
        return Err(EngineError::invalid(format!(
            "the admission record of {sandbox} does not decode"
        )));
    };
    let mark = u32::try_from(row.mark).map_err(|_| EngineError::invalid("an admission mark"))?;
    write_admission(
        core,
        operation,
        sandbox,
        row.generation,
        mark,
        AdmissionPhase::Closing,
        &record,
    )?;
    // A refused cut leaves the admission closing, its mark still in the open sets: the next
    // close, or a restart's reconciliation, finishes it.
    if let Err(error) = core.network.retire(sandbox, record.epoch, mark) {
        tracing::warn!(%sandbox, mark, %error, "an admission's cut was refused: it stays closing");
        return Ok(false);
    }
    write_admission(
        core,
        operation,
        sandbox,
        row.generation,
        mark,
        AdmissionPhase::Retired,
        &record,
    )?;
    Ok(true)
}

/// After a restart: an admission recorded open of a run the node holds is told to the network
/// plane again; every other admission that may be open is closed. Answers the admissions told.
pub(crate) fn reconcile_admissions<D: Driver + 'static>(core: &Core<D>) -> usize {
    let mut told = 0;
    for shard in core.store.shards() {
        let admissions = match shard.read(|view| view.admissions()) {
            Ok(admissions) => admissions,
            Err(error) => {
                tracing::warn!(%error, "the admissions do not read");
                continue;
            }
        };
        for row in admissions {
            let sandbox = row.sandbox_id;
            let phase = AdmissionPhase::read(&row.phase);
            if phase == AdmissionPhase::Retired {
                continue;
            }
            let runs = core.row(&sandbox).is_some_and(|entry| {
                matches!(entry.state, NodeState::Running | NodeState::Warm)
                    && entry.record.execution_generation.0 == row.generation
            }) && core.live.filed(&sandbox).is_some();
            match (phase, runs, record_of(&row), u32::try_from(row.mark)) {
                (AdmissionPhase::Open, true, Some(record), Ok(mark)) => {
                    let mut admission = grant(sandbox, row.generation, mark, &record);
                    // The row's exports are the table's: an export recorded there after the
                    // admission opened is served too.
                    if let Some(table) = core
                        .row(&sandbox)
                        .and_then(|entry| crate::entry::toolkits::export_table_of(&entry))
                    {
                        admission.exports = Some(table);
                    }
                    if let Err(error) = core.network.admit(&admission) {
                        tracing::warn!(%sandbox, %error, "an admission was not restated");
                    }
                    told += 1;
                }
                _ => {
                    if let Err(error) = close_admission(core, &OperationId::new_create(), sandbox) {
                        tracing::warn!(%sandbox, %error, "a stale admission was not closed");
                    }
                }
            }
        }
    }
    told
}

/// The VMM process a start took before it laid out its disks ([`Driver::take_process`]): its ID
/// names the chain directory the disks are laid out in, and the start's `create` or `restore`
/// claims it. Dropped, it is given back: a process no VM started in ends with its directories,
/// and one a start claimed is no longer the driver's to give back.
pub(crate) struct TakenProcess<'a, D: Driver> {
    driver: &'a D,
    operation: OperationId,
    backend_id: Option<agentrun_identity::BackendId>,
}

/// The shape of the process `spec`'s VM runs in: a VM with no NIC is a different jailed shape
/// from one with a NIC, so a claim never takes a process born holding a queue it cannot use.
fn shape_of(spec: &agentrun_vmm_ir::VmSpec) -> agentrun_vmm_ir::JailShape {
    agentrun_vmm_ir::JailShape::new(
        if spec.nics.is_empty() {
            agentrun_vmm_ir::JailNetwork::Isolated
        } else {
            agentrun_vmm_ir::JailNetwork::Jailed
        },
        spec.boot.resizable(),
    )
}

/// The claim a start whose VM has a NIC makes before it lends its network: a stocked process of
/// its jailed shape, born holding a slot's TAP queue, with that slot, where the driver keeps
/// one. The network takes the process's slot as run `generation`'s slot, and the start's lend
/// then finds it; a plane that refuses the slot (the run holds one already) sends the process
/// back. None where the VM has no NIC or no process was claimed: the start lends and spawns as
/// before.
pub(crate) fn claim_pooled<'a, D: Driver>(
    core: &'a Core<D>,
    operation: &OperationId,
    sandbox: SandboxId,
    generation: u64,
    spec: &agentrun_vmm_ir::VmSpec,
) -> Option<TakenProcess<'a, D>> {
    if spec.nics.is_empty() {
        return None;
    }
    let network = &core.network;
    let backend_id = core
        .driver
        .claim_pooled(*operation, shape_of(spec), &|token| {
            network.take_pooled(sandbox, generation, token)
        })?;
    // The process was born holding the slot's queue, so the slot counts it from the claim: a
    // start that fails before its launch releases the slot while the process may still be
    // ending, and the slot is never readied for a recycle under a queue the process holds. The
    // launch counts the same VMM once; one whose exit is never reported leaves its slot to be
    // destroyed at the release bound.
    network.vmm_launched(sandbox, generation, backend_id);
    Some(TakenProcess {
        driver: &core.driver,
        operation: *operation,
        backend_id: Some(backend_id),
    })
}

impl<'a, D: Driver> TakenProcess<'a, D> {
    /// Takes a process of the shape `spec` needs, with the TAP queues of `network`; a driver
    /// with no process to take answers none, and the start spawns at its call.
    pub(crate) fn take(
        driver: &'a D,
        operation: OperationId,
        spec: &agentrun_vmm_ir::VmSpec,
        network: &agentrun_vmm_driver::NetworkAttachment<'_>,
        deadline: std::time::Instant,
    ) -> Result<Self> {
        let shape = shape_of(spec);
        let taps: Vec<std::os::fd::BorrowedFd<'_>> = match network {
            agentrun_vmm_driver::NetworkAttachment::None => Vec::new(),
            agentrun_vmm_driver::NetworkAttachment::JailTaps { queues, .. } => {
                queues.iter().filter_map(|queue| queue.fd()).collect()
            }
        };
        let backend_id = driver
            .take_process(operation, shape, &taps, deadline)
            .map_err(|source| EngineError::Driver {
                operation: "take a VMM process",
                source,
                location: snafu::location!(),
            })?;
        Ok(TakenProcess {
            driver,
            operation,
            backend_id,
        })
    }

    /// The process's ID, where one was taken.
    pub(crate) fn id(&self) -> Option<agentrun_identity::BackendId> {
        self.backend_id
    }
}

impl<D: Driver> Drop for TakenProcess<'_, D> {
    fn drop(&mut self) {
        if let Some(backend_id) = self.backend_id.take() {
            self.driver.give_back_process(self.operation, backend_id);
        }
    }
}

#[cfg(test)]
#[path = "admit.test.rs"]
mod tests;
