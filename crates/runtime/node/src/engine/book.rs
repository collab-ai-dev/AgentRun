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

use agentrun_identity::{BackendId, SandboxId};
use agentrun_launch::{
    AdmissionId, AdmitConditions, CapacityLedger, Charge, ChargePolicy, ChargedState, LedgerView,
    Refusal, SandboxDemand, StepAdmission,
};
use agentrun_node_store::{ChargeClass, LedgerBook, RowChange, SandboxEntry, SandboxRecord};
use ahash::{AHashMap, AHashSet};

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

/// The engine's book: the capacity ledger, the charge function, and the steps' intents.
#[derive(Debug)]
pub struct EngineBook {
    ledger: CapacityLedger,
    policy: ChargePolicy,
    intents: AHashMap<SandboxId, Intent>,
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

/// What a row's sandbox asks of the node.
pub(crate) fn demand_of(record: &SandboxRecord) -> SandboxDemand {
    SandboxDemand {
        vcpus: record.size.vcpus(),
        memory_mib: record.size.mem_mib(),
        disk_mib: disk_mib_of(record),
        scratch_mib: 0,
        // A row whose run is admitted under a network binding holds a network slot.
        native_network: record.network.is_some(),
    }
}

impl EngineBook {
    /// An empty book under `ceiling`.
    pub fn new(ceiling: Charge, policy: ChargePolicy) -> Self {
        EngineBook {
            ledger: CapacityLedger::new(ceiling),
            policy,
            intents: AHashMap::new(),
            exited: AHashSet::new(),
            exited_order: VecDeque::new(),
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
            ChargeClass::DiskOnly => ChargedState::Paused {
                keeps_scratch: false,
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
        operation: agentrun_identity::OperationId,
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
    pub fn release_offer(&mut self, operation: &agentrun_identity::OperationId) -> Option<Charge> {
        self.ledger.release_offer(operation)
    }

    /// A start that redeems the ready offer of `operation`: the offer's room becomes the
    /// start's room in flight, and the row's first commit settles it.
    pub fn redeem_offer(
        &mut self,
        operation: agentrun_identity::OperationId,
        sandbox: SandboxId,
        charge: Charge,
    ) -> Result<AdmissionId, Refusal> {
        let admission = self.ledger.redeem_offer(operation, sandbox, charge)?;
        self.intents.insert(
            sandbox,
            Intent {
                admission: Some(admission),
                exiting: None,
            },
        );
        Ok(admission)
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
    }

    fn committed(&mut self, change: &RowChange) {
        let intent = self.intents.remove(&change.sandbox_id).unwrap_or_default();
        let target = change
            .after
            .as_ref()
            .map_or(Charge::ZERO, |entry| self.charge_of(entry));
        self.apply(change.sandbox_id, target, intent);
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
