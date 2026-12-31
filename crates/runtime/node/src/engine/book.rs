//! The capacity ledger as the node store keeps it beside its writers.
//!
//! The store hands the book every committed change of a row, under the writer that wrote it.
//! A step tells the book first, in its transaction and under the ledger, what its commit means:
//! the admission whose room in flight becomes the row's charge, and the VMM that still exits
//! and keeps what the row gives up charged until its exit. A change no step announced is charged
//! by the row's state alone.

use std::any::Any;
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Instant;

use agentrun_identity::{BackendId, OperationId, SandboxId, TenantId};
use agentrun_launch::{
    AdmissionId, AdmitConditions, CapacityLedger, Charge, ChargePolicy, ChargedState, LedgerView,
    PressureLevel, Refusal, SandboxDemand, StepAdmission,
};
use agentrun_node_store::{
    ChargeClass, LedgerBook, NodeState, RowChange, SandboxEntry, SandboxRecord,
};
use ahash::{AHashMap, AHashSet};

use crate::engine::Moves;

/// The most exits the book remembers that came before anything was kept for their VMM.
const EXITED_MEMORY: usize = 4_096;

/// What a step's commit means to the ledger.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Intent {
    /// The admission whose room in flight the commit settles.
    pub admission: Option<AdmissionId>,
    /// The VMM that still exits: what the row gives up stays charged to it until its exit.
    pub exiting: Option<BackendId>,
}

/// What the node states of its host beside its room. A scheduler reads both under one capacity
/// revision, so a change of either moves it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HostStanding {
    /// The host's pressure.
    pub pressure: PressureLevel,
    /// The size of the host's memory in MiB, and how much of it is stated as used; none before
    /// the first reading.
    pub memory: Option<(u64, u64)>,
    /// The node takes no placement: the operator's drain holds, or its placement stopped.
    pub draining: bool,
    /// The node's traffic is degraded.
    pub traffic_degraded: bool,
}

/// The room of the node at one capacity revision, read under one hold of the ledger. Room that is
/// set aside keeps the revision, so two standings of one revision may offer different rooms.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoomStanding {
    /// The capacity revision: a create refused at it for want of room finds none before it rises.
    pub revision: u64,
    /// The ledger's totals.
    pub view: LedgerView,
    /// What each tenant holds, by tenant.
    pub tenants: Vec<(TenantId, Charge)>,
    /// The live rows by what they do.
    pub rows: RowTally,
}

/// The live rows by what they do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RowTally {
    /// Running.
    pub running: usize,
    /// Paused, or being archived.
    pub paused: usize,
    /// In a transition.
    pub moving: usize,
}

impl RowTally {
    fn of(&mut self, state: NodeState) -> Option<&mut usize> {
        match state {
            NodeState::Running => Some(&mut self.running),
            NodeState::Paused | NodeState::Archiving => Some(&mut self.paused),
            NodeState::Ended | NodeState::Warm | NodeState::Quarantined => None,
            _ => Some(&mut self.moving),
        }
    }

    fn enter(&mut self, state: NodeState) {
        if let Some(count) = self.of(state) {
            *count += 1;
        }
    }

    fn leave(&mut self, state: NodeState) {
        if let Some(count) = self.of(state) {
            *count = count.saturating_sub(1);
        }
    }
}

/// The engine's book: the capacity ledger, the charge function, the steps' intents, and the
/// capacity revision, which rises with every change of the room held and where offered room is
/// given back.
#[derive(Debug)]
pub struct EngineBook {
    ledger: CapacityLedger,
    revision: u64,
    /// The room held and the room offered when they were last looked at.
    settled: (Option<Charge>, Charge),
    host: HostStanding,
    moves: Moves,
    rows: RowTally,
    /// The sandbox of each live row a placement operation created or took.
    placed: AHashMap<OperationId, SandboxId>,
    policy: ChargePolicy,
    intents: AHashMap<SandboxId, Intent>,
    /// The VMMs that keep a charge until they exited, and since when.
    exiting_since: AHashMap<BackendId, Instant>,
    exited: AHashSet<BackendId>,
    exited_order: VecDeque<BackendId>,
    unannounced: u64,
}

/// The disk a row is charged, which the engine records in the row's `rootfs` section.
pub(crate) fn disk_mib_of(record: &SandboxRecord) -> u64 {
    record
        .rootfs
        .as_ref()
        .and_then(|section| section.value().get("disk_mib"))
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(0)
}

/// What a row's scratch disks are charged, which the engine records beside the root's disk.
pub fn scratch_mib_of(record: &SandboxRecord) -> u64 {
    record
        .rootfs
        .as_ref()
        .and_then(|section| section.value().get("scratch_mib"))
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(0)
}

/// What a row's sandbox asks of the node.
pub(crate) fn demand_of(record: &SandboxRecord) -> SandboxDemand {
    SandboxDemand {
        vcpus: record.size.vcpus(),
        memory_mib: record.size.mem_mib(),
        disk_mib: disk_mib_of(record),
        scratch_mib: scratch_mib_of(record),
        // A row whose run is admitted under a network binding holds a network slot.
        native_network: record.network.is_some(),
    }
}

impl EngineBook {
    /// An empty book under `ceiling`.
    pub fn new(ceiling: Charge, policy: ChargePolicy) -> Self {
        EngineBook {
            ledger: CapacityLedger::new(ceiling),
            revision: 1,
            settled: (Some(Charge::ZERO), Charge::ZERO),
            host: HostStanding::default(),
            moves: Moves::default(),
            rows: RowTally::default(),
            placed: AHashMap::new(),
            policy,
            intents: AHashMap::new(),
            exited: AHashSet::new(),
            exited_order: VecDeque::new(),
            exiting_since: AHashMap::new(),
            unannounced: 0,
        }
    }

    /// The charge of a row in its state: guest, overhead and disk for a row that may hold a VM;
    /// its disk for a paused one; nothing for an ended one.
    pub fn charge_of(&self, entry: &SandboxEntry) -> Charge {
        self.charge_in(&entry.record, entry.state.charge())
    }

    /// The charge of `record` in a state of `class`.
    pub fn charge_in(&self, record: &SandboxRecord, class: ChargeClass) -> Charge {
        let state = match class {
            ChargeClass::Full => ChargedState::Running,
            // A paused row keeps the room of its scratch disks: a pause in memory keeps the
            // disks, and a resume after any other lays them again.
            ChargeClass::DiskOnly => ChargedState::Paused {
                keeps_scratch: true,
            },
            ChargeClass::Nothing => ChargedState::Ended,
        };
        match self.policy.charge(&demand_of(record), state) {
            Ok(charge) => charge,
            Err(error) => {
                // Only an overflow of u64 fails: the ceiling refuses such a row anyway.
                tracing::error!(%error, "a row's charge overflows; it is charged nothing");
                Charge::ZERO
            }
        }
    }

    /// The charge of a demand in a state: an inbound move's room before it has a row.
    pub fn charge_demand(&self, demand: &SandboxDemand, state: ChargedState) -> Charge {
        match self.policy.charge(demand, state) {
            Ok(charge) => charge,
            Err(error) => {
                tracing::error!(%error, "a demand's charge overflows; it is charged nothing");
                Charge::ZERO
            }
        }
    }

    /// The ledger.
    pub fn ledger(&self) -> &CapacityLedger {
        &self.ledger
    }

    /// The ledger's totals.
    pub fn view(&self) -> LedgerView {
        self.ledger.view()
    }

    /// Counts the capacity revision from `revision`, and tells `moves` of each change.
    pub(crate) fn count_from(&mut self, revision: u64, moves: Moves) {
        self.revision = self.revision.max(revision);
        self.moves = moves;
    }

    /// The capacity revision: no standing read before the last change of the room held carries
    /// it, and every one read from now on carries it or a higher one.
    pub const fn revision(&self) -> u64 {
        self.revision
    }

    /// Raises the capacity revision where the room held changed or offered room was given back,
    /// and tells of every change. Room that only moved between two kinds a tenant holds is no
    /// change.
    ///
    /// Room set aside for an offer is told and raises nothing: a scheduler that was refused asks
    /// again when the revision rises, and an offer that takes room gives it no reason to.
    pub(crate) fn settle(&mut self) {
        let view = self.ledger.view();
        let now = (view.held(), view.offered);
        if now == self.settled {
            return;
        }
        let given_back = !self.settled.1.fits_within(&now.1);
        if now.0 != self.settled.0 || given_back {
            self.revision = self.revision.saturating_add(1);
        }
        self.settled = now;
        self.moves.note();
    }

    /// The room now, under the revision it is stated with, beside `host`: a standing of the
    /// host other than the last one stated raises the revision too.
    pub(crate) fn standing(&mut self, host: HostStanding) -> RoomStanding {
        self.settle();
        if host != self.host {
            self.host = host;
            self.revision = self.revision.saturating_add(1);
        }
        RoomStanding {
            revision: self.revision,
            view: self.ledger.view(),
            tenants: self
                .ledger
                .tenants()
                .map(|(tenant, held)| (*tenant, *held))
                .collect(),
            rows: self.rows,
        }
    }

    /// The sandbox the placement operation `operation` created or took here, while its row lives.
    pub fn placed(&self, operation: &OperationId) -> Option<SandboxId> {
        self.placed.get(operation).copied()
    }

    /// Follows a row from one entry to the next.
    fn follow(&mut self, before: Option<&SandboxEntry>, after: Option<&SandboxEntry>) {
        if let Some(row) = before {
            self.rows.leave(row.state);
            for operation in [row.placement_operation_id, row.take_operation_id]
                .into_iter()
                .flatten()
            {
                self.placed.remove(&operation);
            }
        }
        if let Some(row) = after {
            self.rows.enter(row.state);
            if row.state != NodeState::Ended {
                for operation in [row.placement_operation_id, row.take_operation_id]
                    .into_iter()
                    .flatten()
                {
                    self.placed.insert(operation, row.sandbox_id);
                }
            }
        }
    }

    /// Changes the book never had announced (a bookkeeping error, counted).
    pub fn unannounced(&self) -> u64 {
        self.unannounced
    }

    /// Step 3 of a start: takes `charge` as room in flight, and expects the row's first commit
    /// to settle it.
    pub fn admit_start(
        &mut self,
        sandbox: SandboxId,
        charge: Charge,
        conditions: AdmitConditions,
    ) -> Result<AdmissionId, Refusal> {
        let admission = self.ledger.admit_start(sandbox, charge, conditions)?;
        self.intents.insert(
            sandbox,
            Intent {
                admission: Some(admission),
                exiting: None,
            },
        );
        Ok(admission)
    }

    /// Step 3 of a start whose room the offer of `offer` holds: the offer's room and nobody
    /// else's is free for it. A start that is refused leaves the offer as it was.
    pub(crate) fn admit_held(
        &mut self,
        offer: &OperationId,
        sandbox: SandboxId,
        charge: Charge,
        conditions: AdmitConditions,
    ) -> Result<AdmissionId, Refusal> {
        let room = self.release_offer(offer);
        let admitted = self.admit_start(sandbox, charge, conditions);
        if admitted.is_err()
            && let Some(room) = room
        {
            self.reserve_offer(*offer, room, conditions)?;
        }
        admitted
    }

    /// A step of a charged row to `target`: admitted for what it adds, and expected to settle
    /// at the row's next commit.
    pub fn admit_step(
        &mut self,
        sandbox: SandboxId,
        target: Charge,
        conditions: AdmitConditions,
    ) -> Result<StepAdmission, Refusal> {
        let admitted = self.ledger.admit_step(sandbox, target, conditions)?;
        if let StepAdmission::Admitted(admission) = admitted {
            self.intents.insert(
                sandbox,
                Intent {
                    admission: Some(admission),
                    exiting: None,
                },
            );
        }
        Ok(admitted)
    }

    /// Promises `room` to the ready offer of `operation` (see
    /// [`CapacityLedger::reserve_offer`]).
    pub fn reserve_offer(
        &mut self,
        operation: OperationId,
        room: Charge,
        conditions: AdmitConditions,
    ) -> Result<(), Refusal> {
        self.ledger.reserve_offer(
            operation,
            room,
            agentrun_launch::OfferKind::Ready,
            conditions,
        )
    }

    /// Releases the offer of `operation`, if one is live: the room it held.
    pub fn release_offer(&mut self, operation: &OperationId) -> Option<Charge> {
        self.ledger.release_offer(operation)
    }

    /// Takes `room` for a placed create of `tenant` the node is about to answer for, and
    /// answers the capacity revision it counts from (see [`CapacityLedger::accept`]).
    pub(crate) fn accept(
        &mut self,
        operation: OperationId,
        tenant: TenantId,
        room: Charge,
        conditions: AdmitConditions,
    ) -> Result<u64, Refusal> {
        self.ledger.accept(operation, tenant, room, conditions)?;
        self.settle();
        Ok(self.revision)
    }

    /// A placed create of `tenant` redeems the ready offer of `operation`: the offer's room is
    /// the create's, from the capacity revision answered on.
    pub(crate) fn accept_offer(
        &mut self,
        operation: OperationId,
        tenant: TenantId,
    ) -> Result<u64, Refusal> {
        self.ledger.accept_offer(operation, tenant)?;
        self.settle();
        Ok(self.revision)
    }

    /// Whether room is held for the placed create of `operation`.
    pub(crate) fn holds_accepted(&self, operation: &OperationId) -> bool {
        self.ledger.accepted(operation).is_some()
    }

    /// Gives back the room of an accepted create that was never admitted.
    pub(crate) fn release_accepted(&mut self, operation: &OperationId) -> Option<Charge> {
        self.ledger.release_accepted(operation)
    }

    /// Step 3 of the start of an accepted create: the room held for it becomes its room in
    /// flight, and the row's first commit settles it.
    pub(crate) fn admit_accepted(
        &mut self,
        operation: &OperationId,
        sandbox: SandboxId,
        charge: Charge,
    ) -> Result<AdmissionId, Refusal> {
        let admission = self.ledger.admit_accepted(operation, sandbox, charge)?;
        self.intents.insert(
            sandbox,
            Intent {
                admission: Some(admission),
                exiting: None,
            },
        );
        Ok(admission)
    }

    /// Charges the node `room` for what the ended sandbox `sandbox` still has on its disk, in
    /// place of what was charged for that before.
    pub(crate) fn charge_left(&mut self, sandbox: SandboxId, room: Charge) {
        if let Err(error) = self.ledger.set_left(sandbox, room) {
            tracing::error!(%sandbox, %error, "what an ended sandbox left on the disk is charged as before");
        }
    }

    /// Expects the row's next commit to mean `intent`.
    pub fn expect(&mut self, sandbox: SandboxId, intent: Intent) {
        self.intents.insert(sandbox, intent);
    }

    /// A step whose commit failed: its room in flight goes back. Idempotent.
    pub fn forget(&mut self, sandbox: &SandboxId) {
        if let Some(intent) = self.intents.remove(sandbox)
            && let Some(admission) = intent.admission
        {
            self.ledger.abandon(admission);
        }
    }

    /// A VMM exited: what it kept charged goes back. An exit before anything was kept for the
    /// VMM is remembered, so a later commit that names it keeps nothing.
    pub fn release_exited(&mut self, vmm: BackendId) -> Option<Charge> {
        let released = self.ledger.release_exited(&vmm);
        if let Some(since) = self.exiting_since.remove(&vmm) {
            (crate::METRICS.exit_release_seconds).observe_duration(since.elapsed());
        }
        if released.is_none() && self.exited.insert(vmm) {
            self.exited_order.push_back(vmm);
            while self.exited_order.len() > EXITED_MEMORY {
                if let Some(oldest) = self.exited_order.pop_front() {
                    self.exited.remove(&oldest);
                }
            }
        }
        released
    }

    /// The VMM `vmm`, kept charged to its exit, runs the guest of `record`'s row again: what it
    /// kept is the room in flight of the row's step to its full charge, which the commit that
    /// carries the answered intent settles. `None` where the VMM keeps too little for that.
    pub fn runs_again(
        &mut self,
        sandbox: SandboxId,
        vmm: BackendId,
        record: &SandboxRecord,
    ) -> Option<Intent> {
        let full = self.charge_in(record, ChargeClass::Full);
        self.exiting_since.remove(&vmm);
        let admission = self.ledger.readmit_exiting(&vmm, sandbox, full);
        if admission.is_none() {
            self.ledger.release_exited(&vmm);
        }
        admission.map(|admission| Intent {
            admission: Some(admission),
            exiting: None,
        })
    }

    /// What a still-exiting VMM keeps charged, if anything.
    pub fn exiting(&self, vmm: &BackendId) -> Option<Charge> {
        self.ledger.exiting(vmm)
    }

    /// Keeps `charge` of a row charged to a VMM that still exits, as a restart finds it: what a
    /// row gave up while its VMM still ran.
    pub fn keep_exiting(&mut self, sandbox: SandboxId, vmm: BackendId, full: Charge) {
        let current = self.ledger.row_charge(&sandbox).unwrap_or(Charge::ZERO);
        let given_up = full.saturating_sub(&current);
        if given_up.is_zero() {
            return;
        }
        // The row's charge rises to the full charge for a moment and falls back with the
        // difference kept under the VMM: the ledger keeps one path for what an exit holds.
        let admitted = match self.ledger.row_charge(&sandbox) {
            Some(_) => self
                .ledger
                .admit_step(sandbox, full, AdmitConditions::OPEN)
                .ok()
                .and_then(|step| match step {
                    StepAdmission::Admitted(admission) => Some(admission),
                    StepAdmission::NotNeeded => None,
                }),
            None => self
                .ledger
                .admit_start(sandbox, full, AdmitConditions::OPEN)
                .ok(),
        };
        let Some(admission) = admitted else {
            tracing::warn!(%sandbox, %vmm, "no room to keep an exiting VMM's charge");
            return;
        };
        let kept = self.ledger.commit(admission).and_then(|()| {
            if current.is_zero() {
                self.ledger.release_row(&sandbox, Some(vmm)).map(|_| ())
            } else {
                self.ledger.set_row_charge(sandbox, current, Some(vmm))
            }
        });
        if let Err(error) = kept {
            tracing::error!(%sandbox, %vmm, %error, "cannot keep an exiting VMM's charge");
        }
    }

    fn apply(&mut self, sandbox: SandboxId, target: Charge, intent: Intent) {
        let exiting = intent.exiting.filter(|vmm| !self.exited.remove(vmm));
        let result = match (intent.admission, self.ledger.row_charge(&sandbox)) {
            (Some(admission), _) => self.ledger.commit(admission).and_then(|()| {
                match self.ledger.row_charge(&sandbox) {
                    Some(now) if now != target && target.fits_within(&now) => {
                        if target.is_zero() {
                            self.ledger.release_row(&sandbox, exiting).map(|_| ())
                        } else {
                            self.ledger.set_row_charge(sandbox, target, exiting)
                        }
                    }
                    _ => Ok(()),
                }
            }),
            (None, None) if target.is_zero() => Ok(()),
            (None, None) => {
                self.unannounced += 1;
                tracing::warn!(%sandbox, "a row was charged with no admission announced");
                self.force(sandbox, target)
            }
            (None, Some(_)) if target.is_zero() => {
                self.ledger.release_row(&sandbox, exiting).map(|_| ())
            }
            (None, Some(current)) if target.fits_within(&current) => {
                self.ledger.set_row_charge(sandbox, target, exiting)
            }
            (None, Some(_)) => {
                self.unannounced += 1;
                tracing::warn!(%sandbox, "a row's charge rose with no admission announced");
                self.force(sandbox, target)
            }
        };
        if let Err(error) = result {
            self.unannounced += 1;
            tracing::error!(%sandbox, %error, "the ledger refused a committed change");
        }
        if let Some(vmm) = exiting.filter(|vmm| self.ledger.exiting(vmm).is_some()) {
            self.exiting_since.entry(vmm).or_insert_with(Instant::now);
        }
    }

    /// Charges a committed row `target` with no admission announced: a bookkeeping error, which
    /// is counted; the row is charged where the ceiling has room.
    fn force(&mut self, sandbox: SandboxId, target: Charge) -> agentrun_launch::Result<()> {
        self.ledger.release_row(&sandbox, None)?;
        match self
            .ledger
            .admit_start(sandbox, target, AdmitConditions::OPEN)
        {
            Ok(admission) => self.ledger.commit(admission),
            Err(refusal) => {
                tracing::error!(%sandbox, %refusal, "a committed row does not fit the ceiling");
                Ok(())
            }
        }
    }
}

impl LedgerBook for EngineBook {
    fn rebuild(&mut self, rows: &[Arc<SandboxEntry>]) {
        let charged: Vec<(SandboxId, Charge)> = rows
            .iter()
            .map(|row| (row.sandbox_id, self.charge_of(row)))
            .filter(|(_, charge)| !charge.is_zero())
            .collect();
        match CapacityLedger::rebuild(self.ledger.ceiling(), charged) {
            Ok(ledger) => self.ledger = ledger,
            Err(error) => tracing::error!(%error, "the ledger cannot be rebuilt from the rows"),
        }
        self.intents.clear();
        self.rows = RowTally::default();
        self.placed.clear();
        for row in rows {
            self.follow(None, Some(row));
        }
        self.settle();
    }

    fn committed(&mut self, change: &RowChange) {
        let intent = self.intents.remove(&change.sandbox_id).unwrap_or_default();
        let target = change
            .after
            .as_ref()
            .map_or(Charge::ZERO, |entry| self.charge_of(entry));
        self.apply(change.sandbox_id, target, intent);
        self.follow(change.before.as_deref(), change.after.as_deref());
        self.settle();
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

#[cfg(test)]
#[path = "book.test.rs"]
mod tests;
