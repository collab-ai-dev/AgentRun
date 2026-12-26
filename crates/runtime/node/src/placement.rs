//! The node's room as its placement actor decides by it: the ledger, the host's memory and
//! pressure, the warm index and the drain fence of the engine.

use agentrun_identity::{OperationId, SandboxId, TenantId};
use agentrun_launch::{Charge, PressureLevel, Refusal};
use agentrun_placement_actor::{PlacementRoom, Refused};
use agentrun_vmm_driver::Driver;

use crate::engine::{AcceptedCreate, Engine, FenceReason, HeldStock};

/// A wait ticket as the transport decoded it.
pub type TicketRequest = agentrun_placement_actor::TicketRequest<Charge>;

impl<D: Driver + 'static> PlacementRoom for Engine<D> {
    type Charge = Charge;
    type Refusal = Refusal;
    type Accepted = AcceptedCreate<D>;
    type Stock = HeldStock<D>;

    fn refuse(&self, why: Refused) -> Refusal {
        match why.retry_after_ms() {
            Some(after) => Refusal::busy(why.detail(), after),
            None => Refusal::new(why.code().into(), why.detail()),
        }
    }

    fn capacity_revision(&self) -> u64 {
        Engine::capacity_revision(self)
    }

    fn moved(&self) {
        self.moves().note();
    }

    fn drains(&self) -> bool {
        self.fence().has(FenceReason::Drain)
    }

    fn fits_empty(&self, charge: &Charge) -> Result<(), Refusal> {
        Engine::fits_empty(self, charge)
    }

    fn free(&self) -> Charge {
        self.ledger_view().free()
    }

    fn rest(free: &Charge, charge: &Charge) -> Option<Charge> {
        charge
            .fits_within(free)
            .then(|| free.saturating_sub(charge))
    }

    fn adds_up(&self) -> Result<(), String> {
        let view = self.ledger_view();
        if view.held_and_offered_fit() || (view.offers == 0 && view.accepts == 0) {
            return Ok(());
        }
        Err(format!("{view:?}"))
    }

    fn pressure(&self) -> Result<PressureLevel, Refusal> {
        self.offer_pressure()
    }

    fn check_offer(
        &self,
        pressure: PressureLevel,
        guest_mib: u64,
        promised: u64,
    ) -> Result<(), Refusal> {
        Engine::check_offer(self, pressure, guest_mib, promised)
    }

    fn start_reservation(&self, guest_mib: u64) -> u64 {
        Engine::start_reservation(self, guest_mib)
    }

    fn reserve_offer(&self, operation: OperationId, room: Charge) -> Result<(), Refusal> {
        Engine::reserve_offer(self, operation, room)
    }

    fn release_offer(&self, operation: &OperationId) {
        self.with_book(|book| book.release_offer(operation));
    }

    fn accept_offer(
        &self,
        operation: OperationId,
        tenant: TenantId,
        guest_mib: u64,
    ) -> Result<AcceptedCreate<D>, Refusal> {
        Engine::accept_offer(self, operation, tenant, guest_mib)
    }

    fn hold_stock(&self, tenant: TenantId, key: &str, operation: OperationId) -> Option<SandboxId> {
        self.warm_index().hold_for_offer(tenant, key, operation)
    }

    fn release_stock(&self, operation: &OperationId) {
        self.warm_index().release_offer(operation);
    }

    fn held_stock(&self, operation: OperationId) -> HeldStock<D> {
        Engine::held_stock(self, operation)
    }
}

#[cfg(test)]
#[path = "placement.test.rs"]
mod tests;
