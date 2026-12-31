//! Placed creates the node answered for: their room, and the host memory they start with, are
//! held from the answer on, so what the node accepted it can also start.
//!
//! The room is found by the create's placement operation: the start's admission takes it, whatever
//! path the start came by. What the start did not take goes back when the guard is dropped, so a
//! worker that failed, or panicked, leaves nothing held.

use std::sync::Arc;

use agentrun_domain::SandboxClass;
use agentrun_identity::{OperationId, SandboxId, TenantId};
use agentrun_launch::{
    Addition, AdmitConditions, Charge, GateEntry, MemoryReservation, PressureLevel, Refusal,
    RefusalCode,
};
use agentrun_vmm_driver::Driver;

use super::{Core, Engine, FenceReason, RestorePlace};

/// A placed create as the node judges it before it answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlacedCreate {
    /// The placement operation.
    pub operation: OperationId,
    /// The tenant.
    pub tenant: TenantId,
    /// The room its row will be charged.
    pub charge: Charge,
    /// The guest's memory, in MiB.
    pub guest_mib: u64,
    /// Its class.
    pub class: SandboxClass,
    /// It builds warm stock.
    pub builds_stock: bool,
    /// It starts from a checkpoint, for which it takes a place in the restore gate.
    pub restores: bool,
}

/// The room and the host memory of an accepted create, until its start takes them or this is
/// dropped; and the place of a restore in the gate, for as long as this lives.
pub struct AcceptedCreate<D: Driver + 'static> {
    core: Arc<Core<D>>,
    operation: OperationId,
    revision: u64,
    place: Option<RestorePlace>,
}

impl<D: Driver + 'static> std::fmt::Debug for AcceptedCreate<D> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AcceptedCreate")
            .field("operation", &self.operation)
            .field("revision", &self.revision)
            .finish_non_exhaustive()
    }
}

impl<D: Driver + 'static> AcceptedCreate<D> {
    /// The operation.
    pub const fn operation(&self) -> OperationId {
        self.operation
    }

    /// The capacity revision from which on the node's reports contain the create.
    pub const fn revision(&self) -> u64 {
        self.revision
    }

    /// Whether the create holds a place in the restore gate, which its start then does not take.
    pub const fn holds_place(&self) -> bool {
        self.place.is_some()
    }
}

impl<D: Driver + 'static> Drop for AcceptedCreate<D> {
    fn drop(&mut self) {
        let reservation = self.core.accepted_memory.lock().remove(&self.operation);
        if let Some(reservation) = reservation {
            self.core.host_memory.give_back(&reservation);
        }
        self.core
            .with_book(|book| book.release_accepted(&self.operation));
    }
}

/// Idle stock held for the take that redeemed its offer, until the take is decided.
pub struct HeldStock<D: Driver + 'static> {
    core: Arc<Core<D>>,
    operation: OperationId,
}

impl<D: Driver + 'static> std::fmt::Debug for HeldStock<D> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HeldStock")
            .field("operation", &self.operation)
            .finish_non_exhaustive()
    }
}

impl<D: Driver + 'static> Drop for HeldStock<D> {
    fn drop(&mut self) {
        self.core.stock.release_offer(&self.operation);
    }
}

impl<D: Driver + 'static> Engine<D> {
    /// Refuses a create this node cannot hold even empty.
    pub fn fits_empty(&self, charge: &Charge) -> Result<(), Refusal> {
        if charge.fits_within(&self.core.settings.ceiling) {
            return Ok(());
        }
        Err(Refusal::new(
            RefusalCode::StaticInfeasible,
            "the request does not fit this node even empty",
        ))
    }

    /// Takes the room and the host memory of a placed create, before the node answers that it
    /// creates.
    pub fn accept_create(&self, create: &PlacedCreate) -> Result<AcceptedCreate<D>, Refusal> {
        let core = &self.core;
        self.fits_empty(&create.charge)?;
        if core.fence.has(FenceReason::Drain) {
            return Err(Refusal::new(RefusalCode::NodeDraining, "the node drains"));
        }
        if create.builds_stock {
            core.pressure.lock().admits(Addition::WarmBuild)?;
        }
        // Taken now and not by the start, which waits for a worker and a lane first: another node
        // may have room while this one's queue is long.
        let place = create
            .restores
            .then(|| RestorePlace::enter(&core.restore_gate, GateEntry::Restore))
            .transpose()?;
        let reservation = core.reserve_memory(create.class, create.guest_mib)?;
        let conditions = core.conditions_with_disk();
        let accepted = core.with_book(|book| {
            book.accept(create.operation, create.tenant, create.charge, conditions)
        });
        core.keep_accepted(create.operation, reservation, accepted, place)
    }

    /// Takes the room of a live ready offer for the create that redeems it, with its host
    /// memory: the offer promised both, so neither is refused.
    pub(crate) fn accept_offer(
        &self,
        operation: OperationId,
        tenant: TenantId,
        guest_mib: u64,
    ) -> Result<AcceptedCreate<D>, Refusal> {
        let core = &self.core;
        let accepted = core.with_book(|book| book.accept_offer(operation, tenant));
        let reservation = core.host_memory.reserve_redeemed(guest_mib);
        core.keep_accepted(operation, reservation, accepted, None)
    }

    /// The pressure an offer's create would start under; the refusal where the host lets no
    /// start through. An offer names no class, so it is judged as the class refused last: its
    /// create is judged by its own.
    pub(crate) fn offer_pressure(&self) -> Result<PressureLevel, Refusal> {
        let pressure = self.core.pressure.lock();
        pressure
            .admits(Addition::Start(SandboxClass::LatencySensitive))
            .map(|()| pressure.level())
    }

    /// Refuses an offer whose guest the host's memory does not hold beside the `promised` bytes
    /// of the live offers.
    pub(crate) fn check_offer(
        &self,
        pressure: PressureLevel,
        guest_mib: u64,
        promised: u64,
    ) -> Result<(), Refusal> {
        self.core.host_memory.check(
            SandboxClass::LatencySensitive,
            pressure,
            guest_mib,
            promised,
        )
    }

    /// Reserves `room` for a ready offer of `operation`.
    pub(crate) fn reserve_offer(
        &self,
        operation: OperationId,
        room: Charge,
    ) -> Result<(), Refusal> {
        let conditions = self.core.conditions_with_disk();
        self.core
            .with_book(|book| book.reserve_offer(operation, room, conditions))
    }

    /// The hold the redeemed offer of `operation` leaves its take.
    pub(crate) fn held_stock(&self, operation: OperationId) -> HeldStock<D> {
        HeldStock {
            core: Arc::clone(&self.core),
            operation,
        }
    }

    /// The sandbox the placement operation `operation` created or took here, while its row lives.
    pub fn placed(&self, operation: &OperationId) -> Option<SandboxId> {
        self.core.with_book(|book| book.placed(operation))
    }

    /// Whether a take of `operation` runs, and the sandbox of stock it picked.
    pub fn taking(&self, operation: &OperationId) -> Option<Option<SandboxId>> {
        self.core.stock.taking(operation)
    }

    /// The host memory the start of a guest of `guest_mib` reserves, in bytes.
    pub(crate) fn start_reservation(&self, guest_mib: u64) -> u64 {
        self.core.host_memory.reservation_bytes(guest_mib)
    }
}

impl<D: Driver + 'static> Core<D> {
    /// What admission is decided under, with the disk: at its refusal threshold nothing that
    /// writes is promised.
    pub(crate) fn conditions_with_disk(&self) -> AdmitConditions {
        AdmitConditions {
            data_full: self.pressure.lock().disk_level() == PressureLevel::Critical,
            ..self.conditions()
        }
    }

    fn keep_accepted(
        self: &Arc<Self>,
        operation: OperationId,
        reservation: MemoryReservation,
        accepted: Result<u64, Refusal>,
        place: Option<RestorePlace>,
    ) -> Result<AcceptedCreate<D>, Refusal> {
        match accepted {
            Ok(revision) => {
                self.accepted_memory.lock().insert(operation, reservation);
                Ok(AcceptedCreate {
                    core: Arc::clone(self),
                    operation,
                    revision,
                    place,
                })
            }
            Err(refusal) => {
                self.host_memory.give_back(&reservation);
                Err(refusal)
            }
        }
    }

    /// The host memory a start of `class` begins with: what was reserved when the node accepted
    /// the placed create of `operation`, or a reservation now.
    pub(crate) fn start_memory(
        &self,
        operation: &OperationId,
        class: SandboxClass,
        guest_mib: u64,
    ) -> Result<MemoryReservation, Refusal> {
        let accepted = self.accepted_memory.lock().remove(operation);
        match accepted {
            Some(reservation) => Ok(reservation),
            None => self.reserve_memory(class, guest_mib),
        }
    }

    /// Whether the node holds the room of the placed create of `operation`.
    pub(crate) fn holds_accepted(&self, operation: &OperationId) -> bool {
        self.with_book(|book| book.holds_accepted(operation))
    }
}

#[cfg(test)]
#[path = "accepted.test.rs"]
mod tests;
