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
use std::time::{Duration, Instant};

use agentrun_domain::FlowLimits;
use agentrun_identity::{OperationId, SandboxId};
use agentrun_internal_api::models as internal;
use agentrun_net::{AdmissionPhase, LedgerState, MarkLedger, MarkRange, NetworkEpoch, Take};
use agentrun_node_store::{BodyCodec, NativeAdmission, NativeMarks, NodeState, WriterUse};
use agentrun_vmm_driver::{Driver, GivenBack};
use parking_lot::{Mutex, MutexGuard};
use serde::{Deserialize, Serialize};
use snafu::ResultExt;

use crate::engine::Core;
use crate::entry::authority::{lapsed, policy_of, revocation_of};
use crate::entry::network_mend::OwedMounts;
use crate::entry::reads::BindingPhase;
use crate::error::{EngineError, PolicyRevokedSnafu, Result, StoreSnafu};
use crate::kp;
use crate::metrics::{PHASES, PhaseLabel};
use crate::policies::{NamedPolicies, PolicyCatalog};
use crate::subsystems::{EgressAdmission, ExportTableEntry, HeldSlot, NetworkPlane};

/// The shard table an admission's record is encoded for.
const TABLE: &str = "native_admissions";

/// The network as a binding's caller stated it, in the caller's own shape: what the row's record
/// answers back. The engine keeps it beside the digest and reads none of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct StatedNetwork(pub serde_json::Value);

impl std::hash::Hash for StatedNetwork {
    // The digest beside a statement tells bindings apart; equal statements hash alike with
    // nothing of theirs hashed.
    fn hash<H: std::hash::Hasher>(&self, _state: &mut H) {}
}

/// The network an egress is admitted under: the effective policy digest, fixed for the
/// admission's life.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct NetworkBinding {
    /// The effective policy digest.
    pub policy_digest: String,
    /// The network as the caller stated it; none where the caller keeps no statement.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stated: Option<StatedNetwork>,
}

impl NetworkBinding {
    /// The binding of an effective digest alone.
    pub fn of(policy_digest: impl Into<String>) -> Self {
        NetworkBinding {
            policy_digest: policy_digest.into(),
            stated: None,
        }
    }
}

/// A row's network as its record states it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowNetwork {
    /// The effective digest in force.
    pub policy_digest: String,
    /// The binding revision.
    pub revision: u64,
    /// The network as the binding's caller stated it.
    pub stated: Option<StatedNetwork>,
}

/// The network a row's record states, where its run holds one.
pub fn row_network(entry: &agentrun_node_store::SandboxEntry) -> Option<RowNetwork> {
    let section = section_of(entry)?;
    Some(RowNetwork {
        revision: section.revision(),
        policy_digest: section.policy_digest,
        stated: section.stated,
    })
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
    /// The network of `policy_digest` as its caller stated it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) stated: Option<StatedNetwork>,
    /// The live update in flight or last settled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) update: Option<crate::entry::policy_update::UpdateRecord>,
}

impl NetworkSection {
    /// The binding revision.
    pub(crate) fn revision(&self) -> u64 {
        self.revision.unwrap_or(1).max(1)
    }

    /// Whether a live update that failed closed the binding, or is closing it: it has no network
    /// by decision, until another update or a resume.
    pub(crate) fn is_closed(&self) -> bool {
        let update = self.update.as_ref();
        update.is_some_and(|update| {
            matches!(update.phase, BindingPhase::Closing | BindingPhase::Closed)
        })
    }

    /// Whether a live update of the binding is under way or did not end: which digest its kernel
    /// holds is not known from here. One the kernel committed, whose worker alone is waited for,
    /// is recorded with its own digest already.
    pub(crate) fn unsettled(&self) -> bool {
        let update = self.update.as_ref();
        update.is_some_and(|update| update.in_flight() && update.digest != self.policy_digest)
    }

    /// The statement kept of the network `digest` names: the update's, in flight or last
    /// settled, where it binds that digest; else the one in force.
    pub(crate) fn stated_of(&self, digest: &str) -> Option<StatedNetwork> {
        let updated = self
            .update
            .as_ref()
            .filter(|update| update.digest == digest)
            .and_then(|update| update.stated.clone());
        updated.or_else(|| {
            (self.policy_digest == digest)
                .then(|| self.stated.clone())
                .flatten()
        })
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
        stated: decoded.stated,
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
            stated: binding.stated.clone(),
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
    /// The slot the run held as the admission opened, which is the run's until it ends.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) slot: Option<HeldSlot>,
    /// The egress worker group the run's execution has its place in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) group: Option<agentrun_identity::Uuid>,
}

/// The mark ledger, resumed from the store at its first use.
#[derive(Debug)]
pub(crate) struct Marks {
    pub(crate) range: MarkRange,
    pub(crate) ledger: Mutex<Option<MarkLedger>>,
    /// Held over every record of the ledger, before `ledger` and past it: a reservation is
    /// written without the ledger's lock, which every start takes, and never over a retirement.
    pub(crate) recording: Mutex<()>,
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
            recording: Mutex::new(()),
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

/// The ledger as recorded; none on a node that never admitted. A record that does not read, or
/// one that is gone while admissions are recorded, is an error: an epoch begun anew would hand
/// out marks that guests of the lost one still hold open.
fn stored_marks<D: Driver + 'static>(core: &Core<D>) -> Result<Option<LedgerState>> {
    let shards = core.store.shards();
    let stored = shards[0].read(|view| view.marks()).context(StoreSnafu)?;
    let Some(marks) = stored else {
        for shard in shards {
            let admissions = shard
                .read(|view| view.admissions())
                .context(StoreSnafu)?
                .len();
            if admissions > 0 {
                return Err(EngineError::invalid(format!(
                    "the mark ledger's record is gone, and {admissions} admissions are recorded: \
                     no mark is handed out"
                )));
            }
        }
        return Ok(None);
    };
    let epoch = NetworkEpoch::new(marks.epoch).map_err(|error| {
        EngineError::invalid(format!(
            "the mark ledger's record does not read, and no mark is handed out: {error}"
        ))
    })?;
    Ok(Some(LedgerState {
        epoch,
        boot_id: marks.boot_id,
        high_water: marks.high_water,
        retiring: !marks.retiring.is_empty(),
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

/// What a mark is taken for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MarkUse {
    /// The admission of a run that starts, or goes on.
    Admission,
    /// The replacement of a live policy update, or a closed binding's repair by one.
    Update,
}

/// Takes a mark of the epoch: a reservation the ledger asks for is recorded first. The last
/// marks of an epoch are not an update's. One taker in a block records the next block's
/// reservation while half of its own is left; the others go on.
pub(crate) fn take_mark<D: Driver + 'static>(
    core: &Core<D>,
    operation: &OperationId,
    used: MarkUse,
) -> Result<(NetworkEpoch, u32)> {
    loop {
        let taken = {
            let mut ledger = core.marks.ledger.lock();
            let ledger = resumed(core, &mut ledger).map_err(|error| no_mark(operation, &error))?;
            if used == MarkUse::Update && ledger.kept_for_starts() {
                return Err(no_mark(
                    operation,
                    &"the last marks of the epoch are kept for sandboxes that start",
                ));
            }
            match ledger.take() {
                Ok(Take::Mark(mark)) => {
                    publish_remaining(ledger);
                    let is_half_spent = ledger.next_reservation().is_some();
                    Some((ledger.epoch(), mark.get(), is_half_spent))
                }
                Ok(Take::Reserve(_)) => None,
                // A spent or retiring epoch: the next start (or the retirement's retry) begins
                // another, so the refusal is the network's for now, not the node's fault.
                Err(error) => return Err(no_mark(operation, &error)),
            }
        };
        let Some((epoch, mark, is_half_spent)) = taken else {
            reserve(core, operation, &core.marks.recording.lock())?;
            continue;
        };
        if is_half_spent
            && let Some(recording) = core.marks.recording.try_lock()
            && let Err(error) = reserve(core, operation, &recording)
        {
            tracing::warn!(%error, "the next marks were not reserved ahead: the next start tries again");
        }
        return Ok((epoch, mark));
    }
}

/// Records the reservation of the next block, where it is still due.
fn reserve<D: Driver + 'static>(
    core: &Core<D>,
    operation: &OperationId,
    _recording: &MutexGuard<'_, ()>,
) -> Result<()> {
    let due = resumed(core, &mut core.marks.ledger.lock())?.next_reservation();
    let Some(state) = due else {
        return Ok(());
    };
    put_marks(core, operation, &state)?;
    resumed(core, &mut core.marks.ledger.lock())?.reserved(&state);
    Ok(())
}

fn no_mark(operation: &OperationId, reason: &dyn std::fmt::Display) -> EngineError {
    EngineError::Recorded {
        operation: *operation,
        code: agentrun_error::InternalCode::NetworkUnavailable,
        message: format!("no admission mark: {reason}"),
        retryable: true,
        location: snafu::location!(),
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
    // On file before the record names it: after a kill the record alone tells the policy.
    if let Some(catalog) = &core.policies
        && matches!(phase, AdmissionPhase::Preparing | AdmissionPhase::Open)
    {
        catalog.keep_now(&record.policy_digest);
    }
    kp::before_commit(operation);
    core.store
        .shard_for(&sandbox)
        .write(WriterUse::Network, |txn| txn.put_admission(&row))
        .context(StoreSnafu)?;
    kp::after_commit(operation);
    // The record says it now.
    core.cut_admissions.lock().remove(&sandbox);
    Ok(())
}

/// An admission that the network plane retired and whose record still says `open`, by its
/// generation and mark: the commit that ends the run or seals its pause records it.
pub(crate) type CutAdmission = (u64, u64);

/// Where an admission stands: as its record says, or retired where only the next commit of its
/// row records that.
fn phase_of<D: Driver + 'static>(core: &Core<D>, row: &NativeAdmission) -> AdmissionPhase {
    let cut = core.cut_admissions.lock().get(&row.sandbox_id).copied();
    if cut == Some((row.generation, row.mark)) {
        AdmissionPhase::Retired
    } else {
        AdmissionPhase::read(&row.phase)
    }
}

/// The admission `record` keeps, serving the export table `exports` and holding the guest to
/// `flows`. The record keeps neither: the sandbox's row is where they are read, or, for a table,
/// what a take is about to write there.
pub(crate) fn grant(
    sandbox: SandboxId,
    generation: u64,
    mark: u32,
    record: &AdmissionRecord,
    exports: Option<Vec<ExportTableEntry>>,
    flows: Option<FlowLimits>,
) -> EgressAdmission {
    EgressAdmission {
        sandbox,
        epoch: record.epoch,
        mark,
        generation,
        admission: record.admission,
        policy_digest: record.policy_digest.clone(),
        forwards: record.forwards.clone(),
        exports,
        flows,
        group: record.group,
    }
}

/// The limits of flows that the row of `sandbox` states.
fn flows_of<D: Driver + 'static>(core: &Core<D>, sandbox: &SandboxId) -> Option<FlowLimits> {
    core.row(sandbox)?.record.limits().flows()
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
            phase_of(core, &row),
            u32::try_from(row.mark).ok()?,
            record.policy_digest,
            row.generation,
        ))
    }))
}

/// The export table the row of `sandbox` states now.
fn table_of<D: Driver + 'static>(
    core: &Core<D>,
    sandbox: &SandboxId,
) -> Option<Vec<ExportTableEntry>> {
    crate::entry::toolkits::export_table_of(&*core.row(sandbox)?)
}

/// The admission a sandbox's record holds: its phase and the admission it names, with the
/// export table of the sandbox's row.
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
            phase_of(core, &row),
            grant(
                *sandbox,
                row.generation,
                mark,
                &record,
                table_of(core, sandbox),
                flows_of(core, sandbox),
            ),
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
            slot: core
                .network
                .held_slot(admission.sandbox, admission.generation),
            group: admission.group,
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
    // Judged after the row names the policy: a revocation that comes later finds the row.
    if let Some(why) = revocation_of(core, &sandbox, binding.stated.as_ref()) {
        return PolicyRevokedSnafu { sandbox, why }.fail();
    }
    if let Some(catalog) = &core.policies {
        restate(
            catalog,
            &sandbox,
            &binding.policy_digest,
            binding.stated.as_ref(),
        );
    }
    let previous = core
        .store
        .shard_for(&sandbox)
        .read(|view| view.admission(&sandbox))
        .context(StoreSnafu)?;
    let mut count = 1;
    if let Some(previous) = &previous {
        // A previous admission whose cut the kernel refused is still closing: no admission
        // opens over it.
        if phase_of(core, previous) != AdmissionPhase::Retired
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
    let (epoch, mark) = take_mark(core, operation, MarkUse::Admission)?;
    let mut record = AdmissionRecord {
        epoch: epoch.get(),
        admission: count,
        policy_digest: binding.policy_digest.clone(),
        forwards: forwards.to_vec(),
        slot: core.network.held_slot(sandbox, generation),
        group: None,
    };
    let mut admission = grant(
        sandbox,
        generation,
        mark,
        &record,
        exports.map(<[ExportTableEntry]>::to_vec),
        flows_of(core, &sandbox),
    );
    // A place in an egress worker group before anything records the admission open: with
    // none ready the start is refused, retryably, and the mark taken is never used.
    let placed = core.network.assign(&admission);
    let group = placed.map_err(|reason| EngineError::Recorded {
        operation: *operation,
        code: agentrun_error::InternalCode::NetworkUnavailable,
        message: format!("no egress worker place for {sandbox}: {reason}"),
        retryable: true,
        location: snafu::location!(),
    })?;
    (record.group, admission.group) = (group, group);
    // Nothing retires an admission that was not recorded, so its place goes back here.
    write_admission(
        core,
        operation,
        sandbox,
        generation,
        mark,
        AdmissionPhase::Open,
        &record,
    )
    .inspect_err(|_| core.network.unassign(&admission))?;
    // The queueing never fails: an error is the kernel's refusal of the binding or the gates,
    // and the admission does not stand. A create ends its run; a take destroys its stock.
    if let Err(error) = core.network.admit(&admission) {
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

/// The most a start waits until its run's admission is served.
const SERVED_BOUND: Duration = Duration::from_secs(10);

/// Waits until the egress worker serves the open admission of `sandbox`, before its guest is
/// asked to mount what it reaches through the worker's listeners (its live mounts, its
/// toolkits): the agent tries a mount once, and a listener that is not there yet refuses it.
/// The wait ends at `deadline`, and after 10 seconds. A run with no network waits for nothing.
///
/// An admission that is not served is this host's failure, and not the guest's: another node
/// may start the sandbox.
pub(crate) fn await_served<D: Driver + 'static>(
    core: &Core<D>,
    operation: &OperationId,
    sandbox: SandboxId,
    deadline: Instant,
) -> Result<()> {
    let asked = Instant::now();
    let served = match standing(core, &sandbox)? {
        None => return Ok(()),
        Some((AdmissionPhase::Open, admission)) => core
            .network
            .await_served(&admission, deadline.min(asked + SERVED_BOUND)),
        Some(_) => Err("its admission is not open".to_owned()),
    };
    PHASES.observe(PhaseLabel::NetworkServed, asked.elapsed());
    served.map_err(|reason| {
        tracing::warn!(%sandbox, %operation, %reason, "a run's network is not served: its guest is asked for no mount");
        EngineError::Recorded {
            operation: *operation,
            code: agentrun_error::InternalCode::NetworkUnavailable,
            message: format!("the network of {sandbox} is not served: {reason}"),
            retryable: true,
            location: snafu::location!(),
        }
    })
}

/// The NICs of a VM a start boots: the plane's guest NIC where the start binds a network and
/// the node runs a native one, else none. A restore keeps the NICs its checkpoint names. A guest
/// that is `told` its link at every start keeps none of it.
pub(crate) fn guest_nics(
    plane: &dyn crate::subsystems::NetworkPlane,
    binding: Option<&NetworkBinding>,
    told: bool,
) -> Vec<agentrun_vmm_ir::Nic> {
    match (binding, plane.native_guest()) {
        (Some(_), Some(guest)) => vec![own_nic(guest.nic, told)],
        _ => Vec::new(),
    }
}

/// The NIC this node gives, as a guest that is `told` its link at every start keeps it, or one
/// that is not.
fn own_nic(mut nic: agentrun_vmm_ir::Nic, told: bool) -> agentrun_vmm_ir::Nic {
    nic.link = nic.link.filter(|_| !told);
    nic
}

/// Gives the VM of saved disks the NIC of this node: it boots anew, and takes the link its boot
/// line names.
pub(crate) fn renew_nic(
    plane: &dyn crate::subsystems::NetworkPlane,
    spec: &mut agentrun_vmm_ir::VmSpec,
) {
    let told = crate::service_guest::is_service(spec);
    if let (Some(nic), Some(guest)) = (spec.nics.first_mut(), plane.native_guest()) {
        *nic = own_nic(guest.nic, told);
    }
}

/// Refuses a restore of a guest that holds another link than this node gives its guests, and of
/// one with none where the run is `networked`: its admission would be of a slot that no VM uses.
pub(crate) fn check_link(
    plane: &dyn crate::subsystems::NetworkPlane,
    spec: &agentrun_vmm_ir::VmSpec,
    networked: bool,
) -> Result<()> {
    let Some(guest) = plane.native_guest() else {
        return Ok(());
    };
    let Some(nic) = spec.nics.first() else {
        return match networked {
            false => Ok(()),
            true => Err(EngineError::Unsupported {
                what: "a network for a guest whose checkpoint has no NIC".to_owned(),
                location: snafu::location!(),
            }),
        };
    };
    match nic.first_difference(&guest.nic) {
        None => Ok(()),
        Some(part) => Err(EngineError::Unsupported {
            what: format!(
                "the checkpoint's guest holds another link than this node gives: {part} differs"
            ),
            location: snafu::location!(),
        }),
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
    until: std::time::Instant,
) -> Result<Option<crate::subsystems::LentNetwork>> {
    let queues: usize = spec
        .nics
        .iter()
        .map(|nic| usize::from(nic.queue_pairs))
        .sum();
    if queues == 0 {
        return Ok(None);
    }
    match core.network.lend(sandbox, generation, queues, until) {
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

/// The live mounts' servers that a run's next admission forwards to, as (gateway port, server
/// port).
#[derive(Clone, Copy, Debug)]
pub(crate) enum Forwards<'a> {
    /// Those of its last admission: no server was released or acquired since.
    Unchanged,
    /// These, which may be none. A port that a released server had may be another sandbox's by
    /// now, so a run whose servers were not acquired forwards none.
    To(&'a [(u16, u16)]),
}

/// Opens another admission of a run that goes on, or starts again, under the binding its row
/// names and with `forwards`: a pause whose capture failed, a resume, a rollback. A row that
/// names no network opens none, and one whose policy was revoked is recorded closed soon.
pub(crate) fn reopen_admission_with<D: Driver + 'static>(
    core: &Core<D>,
    operation: &OperationId,
    entry: &agentrun_node_store::SandboxEntry,
    generation: u64,
    forwards: Forwards<'_>,
) -> Result<Option<u32>> {
    let Some(binding) = binding_of(entry) else {
        return Ok(None);
    };
    let sandbox = entry.sandbox_id;
    let forwards = match forwards {
        Forwards::To(forwards) => forwards.to_vec(),
        Forwards::Unchanged => core
            .store
            .shard_for(&sandbox)
            .read(|view| view.admission(&sandbox))
            .context(StoreSnafu)?
            .and_then(|row| record_of(&row))
            .map(|record| record.forwards)
            .unwrap_or_default(),
    };
    // The run serves the same export table, its indexes kept: the guest's handles name them.
    let exports = crate::entry::toolkits::export_table_of(entry);
    let mark = open_admission(
        core,
        operation,
        sandbox,
        generation,
        &binding,
        &forwards,
        exports.as_deref(),
    )
    .inspect_err(|error| {
        if matches!(error, EngineError::PolicyRevoked { .. }) {
            core.revocations.owe(sandbox);
        }
    })?;
    // The run has a network. A binding that a failed live update closed stands again: its status
    // is to say so.
    core.network_mends.opened(&sandbox);
    if section_of(entry).is_some_and(|section| section.is_closed()) {
        core.network_mends.owe(sandbox);
    }
    Ok(Some(mark))
}

/// Closes the sandbox's admission where one may be open: recorded `closing`, retired by the
/// network plane, recorded `retired`. The retired record stays for the run's next admission,
/// which replaces it; the run's end removes it.
pub(crate) fn close_admission<D: Driver + 'static>(
    core: &Core<D>,
    operation: &OperationId,
    sandbox: SandboxId,
) -> Result<bool> {
    close(core, operation, sandbox, Close::Recorded)
}

/// Closes the sandbox's admission where one may be open, for a run that its row says goes no
/// further (`killing`, `pausing`), and leaves the record to the commit that ends the run or seals
/// its pause ([`drop_retired`], [`retire_cut`]). A process that ends in between leaves the record
/// `open` under a row that no run goes on under, which a restart closes as one that says
/// `closing`. Only a cut the kernel refuses is written here. Answers whether the admission is
/// closed.
pub(crate) fn cut_admission<D: Driver + 'static>(
    core: &Core<D>,
    operation: &OperationId,
    sandbox: SandboxId,
) -> Result<bool> {
    close(core, operation, sandbox, Close::WithTheRow)
}

/// How the end of an admission is recorded.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Close {
    /// `closing` before the cut, `retired` after it.
    Recorded,
    /// `closing` before the cut, and its record goes after it: no admission follows.
    Last,
    /// By the next commit of the sandbox's row.
    WithTheRow,
}

/// Closes the admission of a sandbox no run of which goes on (its row ended, or its start left
/// none) and removes its record: no admission opens over it again, so nothing is kept of it. A
/// cut the kernel refuses leaves the record `closing`, which a restart's reconciliation
/// finishes. Answers whether the admission is closed.
pub(crate) fn end_admission<D: Driver + 'static>(
    core: &Core<D>,
    operation: &OperationId,
    sandbox: SandboxId,
) -> Result<bool> {
    close(core, operation, sandbox, Close::Last)
}

fn close<D: Driver + 'static>(
    core: &Core<D>,
    operation: &OperationId,
    sandbox: SandboxId,
    how: Close,
) -> Result<bool> {
    let stored = core
        .store
        .shard_for(&sandbox)
        .read(|view| view.admission(&sandbox))
        .context(StoreSnafu)?;
    let Some(row) = stored else {
        return Ok(true);
    };
    if phase_of(core, &row) != AdmissionPhase::Retired {
        let Some(record) = record_of(&row) else {
            return Err(EngineError::invalid(format!(
                "the admission record of {sandbox} does not decode"
            )));
        };
        let mark =
            u32::try_from(row.mark).map_err(|_| EngineError::invalid("an admission mark"))?;
        let record_phase = |phase| {
            write_admission(
                core,
                operation,
                sandbox,
                row.generation,
                mark,
                phase,
                &record,
            )
        };
        if how != Close::WithTheRow {
            record_phase(AdmissionPhase::Closing)?;
        }
        // A refused cut leaves the admission closing, its mark still in the open sets: the
        // next close, or a restart's reconciliation, finishes it.
        if let Err(error) = core.network.retire(sandbox, record.epoch, mark) {
            tracing::warn!(%sandbox, mark, %error, "an admission's cut was refused: it stays closing");
            if how == Close::WithTheRow {
                record_phase(AdmissionPhase::Closing)?;
            }
            return Ok(false);
        }
        match how {
            Close::Recorded => record_phase(AdmissionPhase::Retired)?,
            Close::Last => {}
            Close::WithTheRow => {
                let cut = (row.generation, row.mark);
                core.cut_admissions.lock().insert(sandbox, cut);
            }
        }
    }
    if how == Close::Last {
        core.check_alive()?;
        kp::before_commit(operation);
        core.store
            .shard_for(&sandbox)
            .write(WriterUse::Network, |txn| txn.delete_admission(&sandbox))
            .context(StoreSnafu)?;
        kp::after_commit(operation);
    }
    Ok(true)
}

/// In the transaction that commits a row `ended`: the record of the admission its run's close
/// retired, or `cut`, goes with it. A record still `closing` (the kernel refused its cut) stays
/// for a restart's reconciliation.
pub(crate) fn drop_retired(
    txn: &mut agentrun_node_store::ShardTxn<'_>,
    sandbox: &SandboxId,
    cut: Option<CutAdmission>,
) -> agentrun_node_store::Result<()> {
    let retired = txn.view().admission(sandbox)?.is_some_and(|row| {
        cut == Some((row.generation, row.mark))
            || AdmissionPhase::read(&row.phase) == AdmissionPhase::Retired
    });
    if retired {
        txn.delete_admission(sandbox)?;
    }
    Ok(())
}

/// In the transaction that commits a row `paused`: the record of the admission that was `cut` for
/// the pause says `retired`, so the resume's admission may open.
pub(crate) fn retire_cut(
    txn: &mut agentrun_node_store::ShardTxn<'_>,
    sandbox: &SandboxId,
    cut: CutAdmission,
) -> agentrun_node_store::Result<()> {
    let held = txn.view().admission(sandbox)?;
    if let Some(mut row) = held.filter(|row| cut == (row.generation, row.mark)) {
        AdmissionPhase::Retired.as_str().clone_into(&mut row.phase);
        txn.put_admission(&row)?;
    }
    Ok(())
}

/// A binding that stands in a store across a restart.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StandingBinding {
    /// The sandbox.
    pub sandbox: SandboxId,
    /// The run whose admission it is.
    pub generation: u64,
    /// The admission's mark, whose gates are open.
    pub mark: u32,
    /// The effective policy digest it is admitted under.
    pub policy_digest: String,
    /// The new flows a second of the sandbox's own, where it has them.
    pub new_flows_per_sec: Option<u32>,
}

/// The bindings the runs of an earlier process left standing in `store`: each open admission of
/// a run that is recorded running, under the digest its row names. A run whose policy was being
/// updated is left out: which digest its kernel holds is decided when the update is settled, and
/// until then it stays denied.
pub fn standing_bindings(store: &agentrun_node_store::NodeStore) -> Vec<StandingBinding> {
    let mut standing = Vec::new();
    for shard in store.shards() {
        match shard.read(|view| view.admissions()) {
            Ok(rows) => standing.extend(rows.iter().filter_map(|row| standing_binding(store, row))),
            Err(error) => tracing::warn!(%error, "the admissions do not read"),
        }
    }
    standing
}

fn standing_binding(
    store: &agentrun_node_store::NodeStore,
    row: &NativeAdmission,
) -> Option<StandingBinding> {
    if AdmissionPhase::read(&row.phase) != AdmissionPhase::Open {
        return None;
    }
    let entry = store.row(&row.sandbox_id)?;
    let runs = matches!(entry.state, NodeState::Running | NodeState::Warm)
        && entry.record.execution_generation.0 == row.generation;
    let policy_digest = record_of(row)?.policy_digest;
    let mark = u32::try_from(row.mark).ok()?;
    let settled = section_of(&entry)
        .is_some_and(|section| section.policy_digest == policy_digest && !section.unsettled());
    (runs && settled).then_some(StandingBinding {
        sandbox: row.sandbox_id,
        generation: row.generation,
        mark,
        policy_digest,
        new_flows_per_sec: (entry.record.limits().flows()).and_then(|flows| flows.new_per_sec()),
    })
}

impl<D: Driver + 'static> Core<D> {
    /// Binds the slot of stock whose egress is withheld to the policy its row names, with no
    /// admission: no gate opens, and a take under that policy finds it bound.
    pub(crate) fn bind_withheld(
        &self,
        sandbox: SandboxId,
        generation: u64,
        binding: &NetworkBinding,
    ) -> std::result::Result<(), agentrun_error::BoxError> {
        let digest = &binding.policy_digest;
        if let Some(catalog) = &self.policies {
            restate(catalog, &sandbox, digest, binding.stated.as_ref());
            catalog.keep_now(digest);
        }
        self.network.bind(sandbox, generation, digest)
    }
}

/// Holds the policy binding `digest` again from the network its caller stated, where its file does
/// not read, and asks the cell for the contents that are gone with it. Answers whether it
/// resolves now, or will once the cell answered.
fn restate(
    catalog: &PolicyCatalog,
    sandbox: &SandboxId,
    digest: &str,
    stated: Option<&StatedNetwork>,
) -> bool {
    if catalog.binding(digest).is_some() {
        return true;
    }
    let network =
        stated.and_then(|stated| internal::NodeEffectiveNetwork::deserialize(&stated.0).ok());
    let Some(network) = network.filter(|network| catalog.restate(digest, network)) else {
        return false;
    };
    let missing = catalog.missing_of(&network.policy);
    if missing.is_empty() {
        // What is missing without a reference is the inline document, which no one else has.
        return catalog.binding(digest).is_some();
    }
    let tenant = sandbox.tenant();
    if catalog.hint(tenant, missing).is_err() {
        tracing::warn!(%tenant, "the queue of policy hints is full: the tenant's visit asks for what is missing");
    }
    true
}

/// Holds again the policy bindings of the runs in `store` that `catalog` does not read from its
/// own files: before the network plane takes the runs over. Answers the runs whose policy nobody
/// can tell, which stay denied until their next live update.
pub fn restate_bindings(
    catalog: &PolicyCatalog,
    store: &agentrun_node_store::NodeStore,
) -> Vec<SandboxId> {
    let runs = |entry: &agentrun_node_store::SandboxEntry| {
        let digest_and_statement = |section: NetworkSection| {
            let updated = section.update.as_ref().filter(|update| update.in_flight());
            let updated = updated.map(|update| update.digest.clone());
            let digests = std::iter::once(section.policy_digest.clone()).chain(updated);
            let named = digests.map(|digest| (section.stated_of(&digest), digest));
            named.collect::<Vec<_>>()
        };
        section_of(entry).map(digest_and_statement)
    };
    let live = store.live_rows();
    let running = live
        .iter()
        .filter(|entry| matches!(entry.state, NodeState::Running | NodeState::Warm));
    let lost = running.filter(|entry| {
        let mut named = runs(entry).into_iter().flatten();
        !named.all(|(stated, digest)| restate(catalog, &entry.sandbox_id, &digest, stated.as_ref()))
    });
    lost.map(|entry| entry.sandbox_id).collect()
}

/// What the rows of `store` name of the policy catalog.
pub(crate) fn name_policies(store: &agentrun_node_store::NodeStore, named: &mut NamedPolicies) {
    for section in store
        .live_rows()
        .iter()
        .filter_map(|entry| section_of(entry))
    {
        named.binding(&section.policy_digest);
        name_statement(section.stated.as_ref(), named);
        if let Some(update) = &section.update {
            named.binding(&update.digest);
            name_statement(update.stated.as_ref(), named);
        }
    }
}

/// Names the contents of a network as its caller stated it.
pub(crate) fn name_statement(stated: Option<&StatedNetwork>, named: &mut NamedPolicies) {
    if let Some(policy) = stated.and_then(policy_of) {
        named.stated(&policy);
    }
}

/// A slot a run of an earlier process holds, as the store names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StandingSlot {
    /// The sandbox.
    pub sandbox: SandboxId,
    /// The run that holds it.
    pub generation: u64,
    /// The slot.
    pub slot: HeldSlot,
}

/// The slots the runs of an earlier process hold by `store`: of each run whose row is neither
/// paused, being killed nor ended, the one its last admission names. A process that stopped
/// recorded every slot it held; one that was killed left this alone.
pub fn standing_slots(store: &agentrun_node_store::NodeStore) -> Vec<StandingSlot> {
    let mut standing = Vec::new();
    for shard in store.shards() {
        match shard.read(|view| view.admissions()) {
            Ok(rows) => standing.extend(rows.iter().filter_map(|row| standing_slot(store, row))),
            Err(error) => tracing::warn!(%error, "the admissions do not read"),
        }
    }
    standing
}

fn standing_slot(
    store: &agentrun_node_store::NodeStore,
    row: &NativeAdmission,
) -> Option<StandingSlot> {
    let entry = store.row(&row.sandbox_id)?;
    // A row that paused or ended gave its slot back, which another run may hold since; a kill
    // may have, and what is left of its run needs no network.
    let holds = !matches!(
        entry.state,
        NodeState::Paused | NodeState::Archiving | NodeState::Killing | NodeState::Ended
    ) && entry.record.execution_generation.0 == row.generation;
    let slot = record_of(row)?.slot?;
    holds.then_some(StandingSlot {
        sandbox: row.sandbox_id,
        generation: row.generation,
        slot,
    })
}

/// After a restart: an admission recorded open of a run the node holds, or may hold yet, is told to the network
/// plane again, unless its policy was revoked; every other admission that may be open is closed,
/// and the record of a sandbox with no live row is removed. Answers the admissions told.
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
            let held = core.row(&sandbox);
            if phase == AdmissionPhase::Retired && held.is_some() {
                continue;
            }
            // A guest whose capture runs again keeps its network, as in every capture; so does one
            // whose VM the node does not hold yet: nothing says that it does not run.
            let runs = held.as_ref().is_some_and(|entry| {
                matches!(
                    entry.state,
                    NodeState::Running
                        | NodeState::Warm
                        | NodeState::Snapshotting
                        | NodeState::Forking
                ) && entry.record.execution_generation.0 == row.generation
            }) && (core.live.filed(&sandbox).is_some() || core.is_unheld(&sandbox));
            let revoked = held.as_ref().and_then(|entry| lapsed(core, entry));
            if let Some(why) = &revoked {
                tracing::info!(%sandbox, %why, "a network does not open again after the start");
                core.revocations.owe(sandbox);
            }
            let runs = runs && revoked.is_none();
            match (phase, runs, record_of(&row), u32::try_from(row.mark)) {
                (AdmissionPhase::Open, true, Some(record), Ok(mark)) => {
                    let admission = grant(
                        sandbox,
                        row.generation,
                        mark,
                        &record,
                        table_of(core, &sandbox),
                        flows_of(core, &sandbox),
                    );
                    if let Err(error) = core.network.admit(&admission) {
                        tracing::warn!(%sandbox, %error, "an admission was not restated: it is tried again");
                        let reason = format!("its admission was not taken back: {error}");
                        core.network_mends
                            .owe_network(sandbox, reason, OwedMounts::default());
                    }
                    told += 1;
                }
                // A row that ended, or went, while the record stood: the close is its last.
                _ if held.is_none() => {
                    if let Err(error) = end_admission(core, &OperationId::new_create(), sandbox) {
                        tracing::warn!(%sandbox, %error, "an ended run's admission was not removed");
                    }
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
///
/// It holds a copy of the TAP queue of its run's slot from the moment it is taken, so the network
/// counts it from then on, and hears of its end from here where no VM came of it. A slot whose
/// queue a process may still hold is readied for no other run.
pub(crate) struct TakenProcess<'a, D: Driver> {
    driver: &'a D,
    network: &'a dyn NetworkPlane,
    operation: OperationId,
    run: (SandboxId, u64),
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
    Some(TakenProcess::of(
        core,
        *operation,
        (sandbox, generation),
        Some(backend_id),
    ))
}

impl<'a, D: Driver> TakenProcess<'a, D> {
    /// The process `backend_id` that `run` took. The launch of its VM counts it no second time.
    fn of(
        core: &'a Core<D>,
        operation: OperationId,
        run: (SandboxId, u64),
        backend_id: Option<agentrun_identity::BackendId>,
    ) -> Self {
        if let Some(backend_id) = backend_id {
            core.network.vmm_launched(run.0, run.1, backend_id);
        }
        TakenProcess {
            driver: &core.driver,
            network: core.network.as_ref(),
            operation,
            run,
            backend_id,
        }
    }

    /// Takes a process of the shape `spec` needs for `run`, with the TAP queues of `network`; a
    /// driver with no process to take answers none, and the start spawns at its call.
    pub(crate) fn take(
        core: &'a Core<D>,
        operation: OperationId,
        run: (SandboxId, u64),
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
        let backend_id = (core.driver)
            .take_process(operation, shape, &taps, deadline)
            .map_err(|source| EngineError::Driver {
                operation: "take a VMM process",
                source,
                location: snafu::location!(),
            })?;
        Ok(TakenProcess::of(core, operation, run, backend_id))
    }

    /// The start that claimed it failed, and no VM of it runs.
    pub(crate) fn left_no_vm(mut self) {
        if let Some(backend_id) = self.backend_id.take() {
            self.network.vmm_exited(self.run.0, self.run.1, backend_id);
        }
    }

    /// The process's ID, where one was taken.
    pub(crate) fn id(&self) -> Option<agentrun_identity::BackendId> {
        self.backend_id
    }
}

impl<D: Driver> Drop for TakenProcess<'_, D> {
    fn drop(&mut self) {
        if let Some(backend_id) = self.backend_id.take()
            && self.driver.give_back_process(self.operation, backend_id) == GivenBack::Ended
        {
            self.network.vmm_exited(self.run.0, self.run.1, backend_id);
        }
    }
}

#[cfg(test)]
#[path = "admit.test.rs"]
mod tests;
